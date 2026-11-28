//! SatEQ engine: two EQ sets of 7 bands (set 1 = SUM or MID, set 2 = SIDE), each band with an optional saturator
//! (`band::Stage`), run inside one oversampled chain (x1 / x2 / x4) with a fixed, reported latency per oversampling setting.
//!
//! ```text
//! IN > [x2 / x4 up] > SET 1 > M/S encode > SET 2 on S > M/S decode > [down] > OUT GAIN > OUT MIX vs delayed IN > BYPASS
//! ```
//!
//! Default op modes are SUM + SIDE: set 1 runs on L and R (stereo-linked), set 2 on the side signal. With `mid_side` set the
//! pair is isolated MID + SIDE: encode first, set 1 on M, set 2 on S. Dynamics, tilt, A/B and auto gain come later.

use crate::band::{chain_coefs, tilt_coefs, Band, BandCfg, Ramped};
use satcomp_dsp::biquad::mag_db;
use satcomp_dsp::delay::StereoDelay;
use satcomp_dsp::halfband::{latency, Hb, Taps};
use satcomp_dsp::level::{one_pole, LN10_20};
use satcomp_dsp::TapRing;
use std::sync::Arc;

pub const NB: usize = 7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EqParams {
    pub sets: [[BandCfg; NB]; 2],
    /// per set, dB
    pub set_gain: [f64; 2],
    /// 0 x1, 1 x2, 2 x4
    pub os: i32,
    pub out_gain: f64,
    /// 0..100 %
    pub out_mix: f64,
    pub bypass: bool,
    /// MID + SIDE instead of SUM + SIDE
    pub mid_side: bool,
    /// auto gain: the opposite of the EQ curve's perceived level change
    pub gain_match: bool,
    /// per set: tilt (dB) and the frequency it turns about
    pub tilt: [f64; 2],
    pub pivot: [f64; 2],
    /// band solo: 0 off, else 1 + set * 7 + band: the output is the band alone (its key plus its gain, dynamics and saturation)
    pub solo: u8,
    /// GR DELTA: 0 off, else 1 + set * 7 + band: the output is what that band's dynamics add to / take from the signal
    pub gr_delta: u8,
}

/// Factory band: band 1 HPF, bands 2-6 bells, band 7 LPF, all off, spread over the spectrum.
pub fn default_band(b: usize) -> BandCfg {
    const F: [f64; NB] = [30.0, 120.0, 400.0, 1200.0, 3500.0, 8000.0, 16000.0];
    // the outer bands are shelves (low, high), the five between them bells
    let kind = match b {
        0 => 2,
        6 => 3,
        _ => 4,
    };
    BandCfg { on: false, kind, freq: F[b], gain: 0.0, q: if kind <= 3 { 0.707 } else { 1.0 }, sat_on: false, drive: 20.0, stage: crate::band::Stage::Resid, os: 0, ..BandCfg::default() }
}

impl Default for EqParams {
    fn default() -> Self {
        let set: [BandCfg; NB] = std::array::from_fn(default_band);
        Self { sets: [set, set], set_gain: [0.0; 2], os: 0, out_gain: 0.0, out_mix: 100.0, bypass: false, mid_side: false, gain_match: false, tilt: [0.0; 2], pivot: [1000.0; 2], solo: 0, gr_delta: 0 }
    }
}

/// Combined magnitude in dB of a set's active bands at `f` Hz (the linear part: saturation does not change it).
pub fn curve_db(set: &[BandCfg; NB], f: f64, sr: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * f / sr;
    set.iter()
        .filter(|b| b.on)
        .map(|b| {
            let (c, n) = chain_coefs(b.kind, b.freq.clamp(10.0, sr * 0.45), b.gain, b.q.clamp(0.1, 18.0), b.wet, b.slope, sr);
            c[..n].iter().map(|c| mag_db(c, w)).sum::<f64>()
        })
        .sum()
}

#[derive(Default)]
struct Ov {
    a: Hb<24, 48>,
    b: Hb<8, 16>,
}

/// Level followers of the IN>OUT readout: power of the aligned input and of the final output.
#[derive(Default)]
struct Gm {
    pin: f64,
    fin: f64,
    lp: f64,
}

/// Points of the loudness grid (log-spaced, 20 Hz to 20 kHz).
const LW_N: usize = 96;

/// The weights the auto gain averages the EQ curve with: equal weight per octave (a pink spectrum, the average programme
/// material) times a K-weighting-like loudness curve (little below ~40 Hz, a lift above ~2 kHz, a roll-off at the top),
/// normalised to a sum of 1.
fn loudness_grid(rate: f64) -> Vec<(f64, f64)> {
    let top = (rate * 0.45).min(20000.0);
    let mut v: Vec<(f64, f64)> = (0..LW_N)
        .map(|i| {
            let f = 20.0 * (top / 20.0).powf(i as f64 / (LW_N - 1) as f64);
            let x = (f / 38.0).powi(4);
            let hp = x / (1.0 + x);
            let shelf = 1.0 + 1.512 * f * f / (f * f + 1681.0 * 1681.0);
            let lp = 1.0 / (1.0 + (f / 14000.0).powi(4));
            (f, hp * shelf * lp)
        })
        .collect();
    let sum: f64 = v.iter().map(|p| p.1).sum();
    for p in v.iter_mut() {
        p.1 /= sum;
    }
    v
}

pub struct Engine {
    gm: Gm,
    /// tilt shelves per set, and whether a set's tilt runs in this block
    tilt: [[Ramped; 2]; 2],
    tilt_on: [bool; 2],
    solo_idx: u8,
    gr_idx: u8,
    /// auto gain per set: smoothed and target (linear) and its smoothing coefficient
    ag: [f64; 2],
    ag_t: [f64; 2],
    ag_c: f64,
    lw: Vec<(f64, f64)>,
    sr: f64,
    p: EqParams,
    have_p: bool,
    /// on the heap: 14 bands are ~225 KB, too much for a host thread's stack (Windows gives REAPER's scan 1 MB; built inline,
    /// with the moves, `Engine::new` needed over 1 MB and SatEQ failed to load there)
    bands: Box<[[Band; NB]; 2]>,
    taps: Taps,
    ov: [Ov; 2],
    /// the external sidechain's own oversampler (only runs while a band's detector listens to it) and its current sample
    ovs: [Ov; 2],
    sc: [f64; 2],
    dry: StereoDelay<128>,
    lat: usize,
    sg: [f64; 2],
    sg_t: [f64; 2],
    sg_c: f64,
    og: f64,
    og_t: f64,
    og_c: f64,
    mix: f64,
    mix_t: f64,
    byp: f64,
    byp_t: f64,
    ctl_c: f64,
    /// output peaks since the owner last reset them (L, R), linear
    pub opk: [f64; 2],
    pub tap_out: Arc<TapRing>,
    /// the input, delayed to line up with the output: the gain-difference shading compares the two spectra
    pub tap_dry: Arc<TapRing>,
    /// the same two, for the side signal ((L - R) / 2)
    pub tap_s_out: Arc<TapRing>,
    pub tap_s_dry: Arc<TapRing>,
    pub tap_on: bool,
    /// output level against input level, dB (slow), for the IN>OUT readout
    pub io_db: f32,
    /// output level (mean square of the two channels, 0.4 s), dB
    pub rms_db: f32,
    /// the dynamics' gain move per band at the end of the last block, dB
    pub dyn_db: [[f32; NB]; 2],
    /// peak into each band's shaper since the host last took it (set, band), linear
    pub sat_pk: [[f32; NB]; 2],
}

/// Both sets' bands, built one band at a time straight into their heap slot: no stack temporary bigger than one band.
fn band_sets(sr: f64, sets: &[[BandCfg; NB]; 2]) -> Box<[[Band; NB]; 2]> {
    let mut bx = Box::<[[Band; NB]; 2]>::new_uninit();
    let ptr = bx.as_mut_ptr() as *mut Band;
    for s in 0..2 {
        for b in 0..NB {
            // SAFETY: `[[Band; NB]; 2]` is 2 * NB contiguous `Band`s; every slot is written exactly once before `assume_init`
            unsafe { ptr.add(s * NB + b).write(Band::new(sr, BandCfg { os: 0, ..sets[s][b] })) };
        }
    }
    // SAFETY: all 2 * NB slots were initialised above
    unsafe { bx.assume_init() }
}

impl Engine {
    pub fn new(sr: f64) -> Self {
        let p = EqParams::default();
        let mut e = Self {
            sr,
            p,
            have_p: false,
            bands: band_sets(sr, &p.sets),
            taps: Taps::new(),
            ov: [Ov::default(), Ov::default()],
            ovs: [Ov::default(), Ov::default()],
            sc: [0.0; 2],
            dry: StereoDelay::new(),
            lat: 0,
            sg: [1.0; 2],
            sg_t: [1.0; 2],
            sg_c: 0.0,
            og: 1.0,
            og_t: 1.0,
            og_c: 0.0,
            mix: 1.0,
            mix_t: 1.0,
            byp: 0.0,
            byp_t: 0.0,
            ctl_c: 0.0,
            opk: [0.0; 2],
            tap_out: Arc::new(TapRing::new()),
            tap_dry: Arc::new(TapRing::new()),
            tap_s_out: Arc::new(TapRing::new()),
            tap_s_dry: Arc::new(TapRing::new()),
            tap_on: false,
            io_db: 0.0,
            rms_db: -120.0,
            gm: Gm::default(),
            tilt: [[Ramped::new(); 2]; 2],
            tilt_on: [false; 2],
            solo_idx: 0,
            gr_idx: 0,
            ag: [1.0; 2],
            ag_t: [1.0; 2],
            ag_c: 0.0,
            lw: Vec::new(),
            dyn_db: [[0.0; NB]; 2],
            sat_pk: [[0.0; NB]; 2],
        };
        e.set_params(&p);
        // the defaults only make the engine usable: the first real `set_params` still snaps (a host reset rebuilds the engine
        // mid-playback; ramping every band from the defaults to the session's settings was an audible spike on each seek)
        e.have_p = false;
        e
    }

    pub fn sample_rate(&self) -> f64 {
        self.sr
    }

    /// PDC latency in samples: the halfband chain for the oversampling setting, whatever the bands do.
    pub fn latency(&self) -> u32 {
        self.lat as u32
    }

    fn rate(&self) -> f64 {
        self.sr * (1 << self.p.os) as f64
    }

    pub fn set_params(&mut self, p: &EqParams) {

        let os = p.os.clamp(0, 2);
        let p = EqParams { os, ..*p };
        let rebuild = !self.have_p || os != self.p.os;
        let snap = !self.have_p;
        let old = self.p;
        self.p = p;
        self.have_p = true;
        let sr = self.rate();
        self.lat = latency(os);
        if rebuild {
            // in place, one band at a time (no allocation: this runs on the audio thread when the oversampling changes)
            for s in 0..2 {
                for b in 0..NB {
                    self.bands[s][b] = Band::new(sr, BandCfg { os: 0, ..p.sets[s][b] });
                }
            }
            self.ov = [Ov::default(), Ov::default()];
            self.ovs = [Ov::default(), Ov::default()];
            self.dry.clear();
        } else {
            for s in 0..2 {
                for b in 0..NB {
                    let cfg = BandCfg { os: 0, ..p.sets[s][b] };
                    if snap || cfg != (BandCfg { os: 0, ..old.sets[s][b] }) {
                        self.bands[s][b].set(cfg, snap);
                    }
                }
            }
        }
        for s in 0..2 {
            self.sg_t[s] = (p.set_gain[s].clamp(-24.0, 24.0) * LN10_20).exp();
        }
        self.og_t = (p.out_gain.clamp(-24.0, 12.0) * LN10_20).exp();
        self.mix_t = (p.out_mix * 0.01).clamp(0.0, 1.0);
        self.byp_t = if p.bypass { 1.0 } else { 0.0 };
        self.sg_c = one_pole(sr, 0.02);
        self.og_c = one_pole(self.sr, 0.02);
        self.ctl_c = one_pole(self.sr, 0.01);
        self.gm.lp = one_pole(self.sr, 0.4);
        self.ag_c = one_pole(sr, 0.1);
        if self.lw.is_empty() || rebuild {
            self.lw = loudness_grid(sr);
        }
        if !p.gain_match {
            self.ag_t = [1.0; 2];
        }
        for s in 0..2 {
            let c = tilt_coefs(p.tilt[s], p.pivot[s], sr);
            self.tilt[s][0].set(c[0], snap);
            self.tilt[s][1].set(c[1], snap);
        }
        // band solo: only the soloed band runs (key + what the band does, see `Band::tick_solo`)
        self.solo_idx = p.solo.min((2 * NB) as u8);
        self.gr_idx = p.gr_delta.min((2 * NB) as u8);
        for s in 0..2 {
            for b in 0..NB {
                self.bands[s][b].set_solo(self.solo_idx as usize == 1 + s * NB + b);
                self.bands[s][b].set_gr(self.gr_idx as usize == 1 + s * NB + b);
            }
        }
        if snap {
            self.sg = self.sg_t;
            self.ag = self.ag_t;
            self.og = self.og_t;
            self.mix = self.mix_t;
            self.byp = self.byp_t;
        }
    }

    /// Perceived level change of set `s` in dB for the curve as it is right now (the band gains plus the dynamics' live moves),
    /// averaged over `loudness_grid` in the power domain. The auto gain applies the opposite.
    fn auto_gain_db(&self, s: usize) -> f64 {
        let rate = self.rate();
        let mut cs = [[0.0f64; 5]; NB * crate::band::MAX_STAGES + 2];
        let mut n = 0;
        for b in 0..NB {
            let c = self.p.sets[s][b];
            if !c.on {
                continue;
            }
            let g = c.gain + self.bands[s][b].dyn_db();
            let (ch, k) = chain_coefs(c.kind, c.freq.clamp(10.0, rate * 0.45), g, c.q.clamp(0.1, 18.0), c.wet, c.slope, rate);
            for st in &ch[..k] {
                cs[n] = *st;
                n += 1;
            }
        }
        if self.p.tilt[s] != 0.0 {
            for c in tilt_coefs(self.p.tilt[s], self.p.pivot[s], rate) {
                cs[n] = c;
                n += 1;
            }
        }
        if n == 0 {
            return 0.0;
        }
        let mut acc = 0.0;
        for &(f, w) in &self.lw {
            let wk = 2.0 * std::f64::consts::PI * f / rate;
            let db: f64 = cs[..n].iter().map(|c| mag_db(c, wk)).sum();
            acc += w * (db * 0.1 * std::f64::consts::LN_10).exp();
        }
        (10.0 * acc.max(1e-6).log10()).clamp(-24.0, 24.0)
    }

    fn set_active(&self, s: usize) -> bool {
        self.p.sets[s].iter().any(|b| b.on) || (self.sg[s] - 1.0).abs() > 1e-6 || self.sg_t[s] != 1.0 || (self.ag[s] - 1.0).abs() > 1e-6 || self.p.tilt[s] != 0.0 || self.tilt[s][0].cur != Ramped::FLAT
    }

    /// One sample through both sets (at the oversampled rate).
    #[inline]
    fn chain(&mut self, x: [f64; 2], act: [bool; 2]) -> [f64; 2] {
        for s in 0..2 {
            self.sg[s] += (self.sg_t[s] - self.sg[s]) * self.sg_c;
            self.ag[s] += (self.ag_t[s] - self.ag[s]) * self.ag_c;
        }
        if self.gr_idx > 0 {
            return self.gr_tick(x);
        }
        if self.solo_idx > 0 {
            return self.solo_tick(x);
        }
        if !act[0] && !act[1] {
            return x;
        }
        let g = [self.sg[0] * self.ag[0], self.sg[1] * self.ag[1]];
        // each set's detector hears the sidechain the way the set hears the signal (SIDE: the side of it, MID: the mid)
        let sc = self.sc;
        let (scm, scs) = ((sc[0] + sc[1]) * 0.5, (sc[0] - sc[1]) * 0.5);
        if self.p.mid_side {
            let (m, s) = ((x[0] + x[1]) * 0.5, (x[0] - x[1]) * 0.5);
            let m2 = if act[0] { self.run_set(0, [m, m], [scm; 2])[0] * g[0] } else { m };
            let s2 = if act[1] { self.run_set(1, [s, s], [scs; 2])[0] * g[1] } else { s };
            [m2 + s2, m2 - s2]
        } else {
            let y = if act[0] { let y = self.run_set(0, x, sc); [y[0] * g[0], y[1] * g[0]] } else { x };
            if !act[1] {
                return y;
            }
            let (m, s) = ((y[0] + y[1]) * 0.5, (y[0] - y[1]) * 0.5);
            let s2 = self.run_set(1, [s, s], [scs; 2])[0] * g[1];
            [m + s2, m - s2]
        }
    }

    #[inline]
    fn run_set(&mut self, s: usize, mut x: [f64; 2], k: [f64; 2]) -> [f64; 2] {
        for b in self.bands[s].iter_mut() {
            x = b.tick(x, k);
        }
        if self.tilt_on[s] {
            x = self.tilt[s][0].run(x);
            x = self.tilt[s][1].run(x);
        }
        x
    }

    /// GR DELTA: what the monitored band's dynamics change, on the signal its set sees.
    #[inline]
    fn gr_tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let i = self.gr_idx as usize - 1;
        let (set, band) = (i / NB, i % NB);
        if set == 1 {
            let k = self.bands[1][band].tick_gr([(x[0] - x[1]) * 0.5; 2], [(self.sc[0] - self.sc[1]) * 0.5; 2])[0];
            [k, k]
        } else if self.p.mid_side {
            let k = self.bands[0][band].tick_gr([(x[0] + x[1]) * 0.5; 2], [(self.sc[0] + self.sc[1]) * 0.5; 2])[0];
            [k, k]
        } else {
            self.bands[0][band].tick_gr(x, self.sc)
        }
    }

    /// Band solo: the soloed band alone, on the signal its set sees (SIDE: the side signal, on both channels).
    #[inline]
    fn solo_tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let i = self.solo_idx as usize - 1;
        let (set, band) = (i / NB, i % NB);
        if set == 1 {
            let k = self.bands[1][band].tick_solo([(x[0] - x[1]) * 0.5; 2], [(self.sc[0] - self.sc[1]) * 0.5; 2])[0];
            [k, k]
        } else if self.p.mid_side {
            let k = self.bands[0][band].tick_solo([(x[0] + x[1]) * 0.5; 2], [(self.sc[0] + self.sc[1]) * 0.5; 2])[0];
            [k, k]
        } else {
            self.bands[0][band].tick_solo(x, self.sc)
        }
    }

    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.process_sc(left, right, None);
    }

    /// Whether a running band's detector listens to the external sidechain.
    pub fn uses_sidechain(&self) -> bool {
        self.p.sets.iter().flatten().any(|b| b.on && b.dyn_on && b.ext)
    }

    /// `process` with the host's sidechain input (two channels at the host rate; `None` = no sidechain bus, EXT bands then
    /// hear silence).
    pub fn process_sc(&mut self, left: &mut [f32], right: &mut [f32], sc: Option<(&[f32], &[f32])>) {
        let n = left.len().min(right.len());
        let use_sc = self.uses_sidechain();
        let os = self.p.os;
        let nb = n << os;
        for s in self.bands.iter_mut() {
            for b in s.iter_mut() {
                b.begin_block(nb);
            }
        }
        {
            let rn = 1.0 / nb.max(1) as f64;
            for s in 0..2 {
                let on = self.p.tilt[s] != 0.0 || self.tilt[s][0].cur != Ramped::FLAT || self.tilt[s][1].cur != Ramped::FLAT;
                self.tilt_on[s] = on;
                for k in 0..2 {
                    self.tilt[s][k].begin(rn, on);
                }
            }
        }
        if self.p.gain_match {
            for s in 0..2 {
                self.ag_t[s] = (-self.auto_gain_db(s) * LN10_20).exp();
            }
        }
        let act = [self.set_active(0), self.set_active(1)];
        let (ha, hb) = (self.taps.ha.clone(), self.taps.hb.clone());
        for i in 0..n {
            let x = [left[i] as f64, right[i] as f64];
            self.dry.advance();
            self.dry.put(x);
            let sx = match sc {
                Some((a, b)) if use_sc && i < a.len() && i < b.len() => [a[i] as f64, b[i] as f64],
                _ => [0.0; 2],
            };
            let y = match os {
                0 => {
                    self.sc = sx;
                    self.chain(x, act)
                }
                1 => {
                    let (l0, l1) = self.ov[0].a.up(&ha, x[0]);
                    let (r0, r1) = self.ov[1].a.up(&ha, x[1]);
                    let mut sub_sc = [sx; 2];
                    if use_sc {
                        let (a0, a1) = self.ovs[0].a.up(&ha, sx[0]);
                        let (b0, b1) = self.ovs[1].a.up(&ha, sx[1]);
                        sub_sc = [[a0, b0], [a1, b1]];
                    }
                    self.sc = sub_sc[0];
                    let y0 = self.chain([l0, r0], act);
                    self.sc = sub_sc[1];
                    let y1 = self.chain([l1, r1], act);
                    [self.ov[0].a.down(&ha, y0[0], y1[0]), self.ov[1].a.down(&ha, y0[1], y1[1])]
                }
                _ => {
                    let mut sub = [[0.0f64; 2]; 4];
                    for c in 0..2 {
                        let (a0, a1) = self.ov[c].a.up(&ha, x[c]);
                        let (b0, b1) = self.ov[c].b.up(&hb, a0);
                        let (b2, b3) = self.ov[c].b.up(&hb, a1);
                        sub[0][c] = b0;
                        sub[1][c] = b1;
                        sub[2][c] = b2;
                        sub[3][c] = b3;
                    }
                    let mut sub_sc = [sx; 4];
                    if use_sc {
                        for c in 0..2 {
                            let (a0, a1) = self.ovs[c].a.up(&ha, sx[c]);
                            let (b0, b1) = self.ovs[c].b.up(&hb, a0);
                            let (b2, b3) = self.ovs[c].b.up(&hb, a1);
                            sub_sc[0][c] = b0;
                            sub_sc[1][c] = b1;
                            sub_sc[2][c] = b2;
                            sub_sc[3][c] = b3;
                        }
                    }
                    let mut y = [[0.0f64; 2]; 4];
                    for k in 0..4 {
                        self.sc = sub_sc[k];
                        y[k] = self.chain(sub[k], act);
                    }
                    let mut o = [0.0; 2];
                    for c in 0..2 {
                        let c0 = self.ov[c].b.down(&hb, y[0][c], y[1][c]);
                        let c1 = self.ov[c].b.down(&hb, y[2][c], y[3][c]);
                        o[c] = self.ov[c].a.down(&ha, c0, c1);
                    }
                    o
                }
            };
            let dd = self.dry.tap(self.lat);
            self.og += (self.og_t - self.og) * self.og_c;
            self.mix += (self.mix_t - self.mix) * self.ctl_c;
            self.byp += (self.byp_t - self.byp) * self.ctl_c;
            self.gm.pin += ((dd[0] * dd[0] + dd[1] * dd[1]) * 0.5 - self.gm.pin) * self.gm.lp;
            let ga = self.og;
            let mut out = [0.0; 2];
            for c in 0..2 {
                let wet = y[c] * ga;
                let mixed = dd[c] + (wet - dd[c]) * if self.solo_idx > 0 || self.gr_idx > 0 { 1.0 } else { self.mix };
                out[c] = mixed + (dd[c] - mixed) * self.byp;
            }
            left[i] = out[0] as f32;
            right[i] = out[1] as f32;
            self.gm.fin += ((out[0] * out[0] + out[1] * out[1]) * 0.5 - self.gm.fin) * self.gm.lp;
            self.opk[0] = self.opk[0].max(out[0].abs());
            self.opk[1] = self.opk[1].max(out[1].abs());
            if self.tap_on {
                self.tap_out.push(((out[0] + out[1]) * 0.5) as f32);
                self.tap_dry.push(((dd[0] + dd[1]) * 0.5) as f32);
                self.tap_s_out.push(((out[0] - out[1]) * 0.5) as f32);
                self.tap_s_dry.push(((dd[0] - dd[1]) * 0.5) as f32);
            }
        }
        self.io_db = if self.gm.pin > 1e-10 && self.gm.fin > 1e-14 { (10.0 * (self.gm.fin / self.gm.pin).log10()).clamp(-24.0, 24.0) as f32 } else { 0.0 };
        self.rms_db = if self.gm.fin > 1e-12 { (10.0 * self.gm.fin.log10()) as f32 } else { -120.0 };
        for s in 0..2 {
            for b in 0..NB {
                self.dyn_db[s][b] = self.bands[s][b].dyn_db() as f32;
                self.sat_pk[s][b] = self.sat_pk[s][b].max(self.bands[s][b].take_sat_pk() as f32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::*;
    use crate::band::Stage;

    const SR: f64 = 48000.0;

    fn run(p: &EqParams, l: &[f64], r: &[f64]) -> (Vec<f32>, Vec<f32>, u32) {
        let mut e = Engine::new(SR);
        e.set_params(p);
        let (mut a, mut b): (Vec<f32>, Vec<f32>) = (l.iter().map(|v| *v as f32).collect(), r.iter().map(|v| *v as f32).collect());
        for (x, y) in a.chunks_mut(256).zip(b.chunks_mut(256)) {
            e.process(x, y);
        }
        (a, b, e.latency())
    }

    fn tone(n: usize) -> Vec<f64> {
        add(&sine(997.0, -12.0, n, SR), &sine(123.0, -15.0, n, SR))
    }

    #[test]
    fn the_editor_readouts_follow_the_shaper_input_and_the_output_level() {
        let x = tone(16384);
        let mut p = EqParams::default();
        p.sets[0][3] = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 6.0, q: 1.0, sat_on: true, drive: 40.0, stage: crate::band::Stage::Resid, ..default_band(3) };
        let mut e = Engine::new(SR);
        e.set_params(&p);
        let (mut a, mut b): (Vec<f32>, Vec<f32>) = (x.iter().map(|v| *v as f32).collect(), x.iter().map(|v| *v as f32).collect());
        for (l, r) in a.chunks_mut(256).zip(b.chunks_mut(256)) {
            e.process(l, r);
        }
        assert!(e.sat_pk[0][3] > 0.05, "the saturated band saw the signal: {}", e.sat_pk[0][3]);
        assert_eq!(e.sat_pk[0][0], 0.0, "a band without a saturator reports nothing");
        assert!(e.rms_db > -30.0 && e.rms_db < 0.0, "output rms {}", e.rms_db);
    }

    #[test]
    fn a_set_with_nothing_in_it_sleeps() {
        // SUM bands only: the SIDE set has no band, no gain, no tilt, so it is skipped (it used to run on every sample: a 0 dB
        // tilt shelf never read as idle)
        assert_eq!(crate::band::tilt_coefs(0.0, 1000.0, SR), [crate::band::Ramped::FLAT; 2]);
        let mut p = EqParams::default();
        p.sets[0][3] = BandCfg { on: true, gain: 4.0, ..default_band(3) };
        let mut e = Engine::new(SR);
        e.set_params(&p);
        let (mut l, mut r) = (vec![0.1f32; 256], vec![0.1f32; 256]);
        e.process(&mut l, &mut r);
        assert!(e.set_active(0) && !e.set_active(1), "SUM runs, SIDE sleeps");
        // and with nothing on at all, neither runs
        e.set_params(&EqParams::default());
        for _ in 0..20 {
            e.process(&mut l, &mut r);
        }
        assert!(!e.set_active(0) && !e.set_active(1));
        // a tilt wakes its set
        let mut p = EqParams::default();
        p.tilt[1] = 2.0;
        e.set_params(&p);
        e.process(&mut l, &mut r);
        assert!(e.set_active(1));
    }

    #[test]
    fn nothing_on_is_the_input_delayed_by_the_latency() {
        let x = tone(8192);
        for os in 0..3 {
            let p = EqParams { os, ..EqParams::default() };
            let (l, _, lat) = run(&p, &x, &x);
            let lat = lat as usize;
            let err = (lat + 400..x.len()).map(|i| (l[i] as f64 - x[i - lat]).abs()).fold(0.0, f64::max);
            assert!(err < 2e-3, "os {os} lat {lat} err {err}");
        }
    }

    #[test]
    fn latency_does_not_depend_on_the_bands_or_the_saturator() {
        let peak_at = |p: &EqParams| {
            let mut imp = vec![0.0; 1024];
            imp[100] = 1e-3; // small enough for the shapers to be linear
            let (l, _, lat) = run(p, &imp, &imp);
            (l.iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m }).0 as i64 - 100, lat)
        };
        for os in 1..3 {
            let mut p = EqParams { os, ..EqParams::default() };
            let flat = peak_at(&p);
            for b in 1..NB - 1 {
                // flat bells (gain 0): only the saturators are in play, so the impulse peak marks the latency
                p.sets[0][b].on = true;
                p.sets[0][b].sat_on = true;
                p.sets[0][b].stage = Stage::Resid;
            }
            let busy = peak_at(&p);
            assert_eq!(flat.1, busy.1);
            assert_eq!(flat.0, busy.0, "os {os}: the peak moved");
            assert_eq!(flat.0 as u32, flat.1);
        }
    }

    #[test]
    fn the_side_set_leaves_mono_alone_and_boosts_side() {
        let x = tone(16384);
        let mut p = EqParams::default();
        p.sets[1][3] = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 9.0, q: 1.0, sat_on: false, ..BandCfg::default() };
        let (l, r, _) = run(&p, &x, &x);
        for i in 8000..16000 {
            assert!((l[i] - r[i]).abs() < 1e-6);
            assert!((l[i] as f64 - x[i]).abs() < 1e-5, "mono changed at {i}");
        }
        // pure side: L = x, R = -x
        let nx: Vec<f64> = x.iter().map(|v| -v).collect();
        let (l2, _, _) = run(&p, &x, &nx);
        let a = Spec::new(&l2.iter().map(|v| *v as f64).collect::<Vec<_>>(), 8192, SR).db_at(997.0);
        let b = Spec::new(&x, 8192, SR).db_at(997.0);
        assert!((a - b - 9.0).abs() < 0.3, "{a} {b}");
    }

    #[test]
    fn bypass_is_the_delayed_input() {
        let x = tone(16384);
        let mut p = EqParams { os: 1, bypass: true, ..EqParams::default() };
        p.sets[0][2] = BandCfg { on: true, gain: 12.0, ..default_band(2) };
        let (l, _, lat) = run(&p, &x, &x);
        let lat = lat as usize;
        let err = (lat + 8000..x.len()).map(|i| (l[i] as f64 - x[i - lat]).abs()).fold(0.0, f64::max);
        assert!(err < 1e-5, "{err}");
    }

    #[test]
    fn curve_db_sums_active_bands_only() {
        let mut s: [BandCfg; NB] = std::array::from_fn(default_band);
        assert!(curve_db(&s, 1000.0, SR).abs() < 1e-9);
        s[3] = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 6.0, q: 1.0, ..s[3] };
        assert!((curve_db(&s, 1000.0, SR) - 6.0).abs() < 0.05);
    }

    #[test]
    fn auto_gain_pulls_the_rest_of_the_spectrum_down_when_the_lows_are_boosted() {
        let n = 48000 * 2;
        let rms = |v: &[f32]| (v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let mut p = EqParams::default();
        p.sets[0][1] = BandCfg { on: true, kind: 2, freq: 200.0, gain: 9.0, q: 0.7, sat_on: false, ..BandCfg::default() };
        // a tone well above the shelf: the plain EQ leaves it alone, the auto gain lowers it
        let x = sine(5000.0, -12.0, n, SR);
        let xf: Vec<f32> = x.iter().map(|v| *v as f32).collect();
        let level = |p: &EqParams| {
            let (l, _, _) = run(p, &x, &x);
            20.0 * (rms(&l[n - 24000..]) / rms(&xf[n - 24000..])).log10()
        };
        let off = level(&p);
        p.gain_match = true;
        let on = level(&p);
        assert!(off.abs() < 0.3, "off {off}");
        assert!(on < -1.0 && on > -9.0, "on {on}");
        // a cut raises the rest instead
        p.sets[0][1].gain = -9.0;
        assert!(level(&p) > 0.5);
        // a flat curve is untouched
        let flat = EqParams { gain_match: true, ..EqParams::default() };
        assert!(level(&flat).abs() < 0.05);
    }

    #[test]
    fn tilt_turns_the_spectrum_about_the_pivot() {
        let n = 48000;
        let level = |f: f64, tilt: f64| {
            let x = sine(f, -12.0, n, SR);
            let mut p = EqParams::default();
            p.tilt = [tilt, 0.0];
            p.pivot = [1000.0, 1000.0];
            let (l, _, _) = run(&p, &x, &x);
            let rms = |v: &[f32]| (v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
            let xf: Vec<f32> = x.iter().map(|v| *v as f32).collect();
            20.0 * (rms(&l[n - 12000..]) / rms(&xf[n - 12000..])).log10()
        };
        // +6 dB tilt: lows down, highs up, about nothing at the pivot
        assert!(level(60.0, 6.0) < -2.0, "{}", level(60.0, 6.0));
        assert!(level(12000.0, 6.0) > 2.0, "{}", level(12000.0, 6.0));
        assert!(level(1000.0, 6.0).abs() < 0.5, "{}", level(1000.0, 6.0));
        assert!(level(1000.0, 0.0).abs() < 0.05);
    }

    #[test]
    fn solo_is_the_band_alone_with_its_gain() {
        let n = 48000;
        let mut p = EqParams::default();
        p.sets[0][3] = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 6.0, q: 4.0, sat_on: false, ..BandCfg::default() };
        p.solo = 1 + 3;
        let rms = |v: &[f32]| (v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let lvl = |f: f64| {
            let x = sine(f, -12.0, n, SR);
            let (l, _, _) = run(&p, &x, &x);
            let xf: Vec<f32> = x.iter().map(|v| *v as f32).collect();
            20.0 * (rms(&l[n - 12000..]) / rms(&xf[n - 12000..])).log10()
        };
        // the band's +6 dB is part of the solo
        assert!((lvl(1000.0) - 6.0).abs() < 1.0, "at the band {}", lvl(1000.0));
        assert!(lvl(100.0) < -20.0 && lvl(10000.0) < -20.0, "{} {}", lvl(100.0), lvl(10000.0));
    }

    #[test]
    fn solo_carries_the_bands_dynamics_and_saturation() {
        let n = 48000;
        let level = |p: &EqParams, f: f64, db: f64| {
            let x = sine(f, db, n, SR);
            let (l, _, _) = run(p, &x, &x);
            let v = &l[n - 12000..];
            let xf: Vec<f64> = x[n - 12000..].to_vec();
            let r = |s: &mut dyn Iterator<Item = f64>| { let (mut a, mut c) = (0.0, 0.0); for v in s { a += v * v; c += 1.0; } (a / c).sqrt() };
            20.0 * (r(&mut v.iter().map(|s| *s as f64)) / r(&mut xf.iter().copied())).log10()
        };
        // dynamics: a downward band with no static gain cuts a loud tone, so its solo is quieter than the plain key
        let mut p = EqParams::default();
        p.sets[0][3] = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, sat_on: false, dyn_on: true, dyn_mode: 0, thres: -40.0, ratio: 20.0, atk: 1.0, rel: 50.0, range: 12.0, ..BandCfg::default() };
        p.solo = 1 + 3;
        assert!(level(&p, 1000.0, -10.0) < -6.0, "loud {}", level(&p, 1000.0, -10.0));
        assert!(level(&p, 1000.0, -70.0).abs() < 1.5, "quiet {}", level(&p, 1000.0, -70.0));
        // saturation: the residue's 3rd harmonic is in the solo
        let mut q = EqParams::default();
        q.sets[0][3] = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, sat_on: true, drive: 70.0, stage: crate::band::Stage::Resid, ..BandCfg::default() };
        q.solo = 1 + 3;
        let x = sine(1000.0, -12.0, 1 << 15, SR);
        let (l, _, _) = run(&q, &x, &x);
        let sp = crate::analysis::Spec::new(&l.iter().map(|v| *v as f64).collect::<Vec<_>>(), 1 << 14, SR);
        assert!(sp.db_at(3000.0) > sp.db_at(1000.0) - 40.0 && sp.db_at(3000.0) > -50.0, "3k {} 1k {}", sp.db_at(3000.0), sp.db_at(1000.0));
    }

    #[test]
    fn gr_delta_is_what_the_dynamics_change() {
        let n = 48000;
        let band = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, sat_on: false, dyn_on: true, dyn_mode: 0, thres: -40.0, ratio: 20.0, atk: 1.0, rel: 50.0, range: 12.0, ..BandCfg::default() };
        let rms_of = |p: &EqParams, db: f64| {
            let x = sine(1000.0, db, n, SR);
            let (l, _, _) = run(p, &x, &x);
            let v = &l[n - 12000..];
            20.0 * ((v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt() + 1e-9).log10()
        };
        let mut p = EqParams::default();
        p.sets[0][3] = band;
        p.gr_delta = 1 + 3;
        // loud: the band cuts ~12 dB, so the delta is most of the signal; quiet: nothing moves, nothing is heard
        assert!(rms_of(&p, -10.0) > -16.0, "loud {}", rms_of(&p, -10.0));
        assert!(rms_of(&p, -70.0) < -100.0, "quiet {}", rms_of(&p, -70.0));
        // dynamics off: silence
        p.sets[0][3].dyn_on = false;
        assert!(rms_of(&p, -10.0) < -100.0, "off {}", rms_of(&p, -10.0));
    }

    #[test]
    fn an_ext_band_follows_the_sidechain_not_its_own_input() {
        let n = 48000;
        let band = BandCfg { on: true, kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, sat_on: false, dyn_on: true, dyn_mode: 0, ext: true, thres: -40.0, ratio: 20.0, atk: 1.0, rel: 50.0, range: 12.0, ..BandCfg::default() };
        let quiet = sine(1000.0, -50.0, n, SR);
        let loud: Vec<f32> = sine(1000.0, -6.0, n, SR).iter().map(|v| *v as f32).collect();
        let silent = vec![0.0f32; n];
        let level_with = |os: i32, sc: &[f32]| {
            let mut p = EqParams { os, ..EqParams::default() };
            p.sets[0][3] = band;
            let mut e = Engine::new(SR);
            e.set_params(&p);
            let mut a: Vec<f32> = quiet.iter().map(|v| *v as f32).collect();
            let mut b = a.clone();
            for ((x, y), k) in a.chunks_mut(256).zip(b.chunks_mut(256)).zip(sc.chunks(256)) {
                e.process_sc(x, y, Some((k, k)));
            }
            let v = &a[n - 12000..];
            20.0 * ((v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()).log10() + 50.0 + 3.0
        };
        for os in 0..3 {
            // the quiet input alone never reaches the threshold: only the loud sidechain makes the band cut it
            assert!(level_with(os, &silent).abs() < 1.0, "os {os} silent sc {}", level_with(os, &silent));
            assert!(level_with(os, &loud) < -6.0, "os {os} loud sc {}", level_with(os, &loud));
        }
    }

    /// A host reset rebuilds the engine mid-playback (REAPER on a seek): the fresh engine must start at the session's settings,
    /// saturated bands included, with no overshoot over the steady output (was up to +19 dB for ~4 ms at RESID, drive 70,
    /// AMOUNT 12: SAT OUT latched 0 dB and the bands ramped from the defaults).
    #[test]
    fn a_fresh_engine_starts_without_a_spike() {
        let n = (SR * 0.8) as usize;
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / SR;
                (0.7 * (0.6 * (std::f64::consts::TAU * 150.0 * t).sin() + 0.4 * (std::f64::consts::TAU * 1300.0 * t).sin())) as f32
            })
            .collect();
        for stage in [Stage::Resid, Stage::DeltaH, Stage::Delta, Stage::Excite] {
            let mut p = EqParams::default();
            for b in [1usize, 3] {
                p.sets[0][b] = BandCfg { on: true, gain: 3.0, sat_on: true, drive: 70.0, amount: 12.0, stage, ..default_band(b) };
            }
            let mut e = Engine::new(SR);
            e.set_params(&p);
            let (mut l, mut r) = (x.clone(), x.clone());
            for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                e.process(cl, cr);
            }
            let pk = |a: usize, b: usize| l[a..b].iter().fold(0f32, |m, v| m.max(v.abs()));
            let excess = 20.0 * (pk(0, (SR * 0.15) as usize) / pk((SR * 0.4) as usize, n)).log10();
            assert!(excess < 1.5, "{stage:?}: start {excess:+.1} dB over steady");
        }
    }
}
