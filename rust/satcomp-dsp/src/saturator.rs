//! The saturator block: optional HP/LP split (only the middle band is shaped, the rest is added back), drive + bias into a
//! waveshaper LUT (optionally 2x/4x oversampled), DC blocker, tone low-pass, dry/wet mix, then SAT OUT gain.
//! Reports its latency and a smoothed output mean-square level (for the level match). Stereo, f64.

use crate::biquad::{self, bq, bq_settle, Coef};
use crate::delay::StereoDelay;
use crate::halfband::{Oversampler, Taps};
use crate::level::{ms_step, one_pole, LN10_20};
use crate::shapers::{Curve, ShaperLut};
use crate::DENORM;
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SatParams {
    pub shape: i32,
    /// user curve, used when `shape` is the custom shaper
    pub curve: Curve,
    /// 0..100 %
    pub drive: f64,
    /// -100..100 %
    pub bias: f64,
    /// 20..2000 Hz (<= 20.5 = off)
    pub hp: f64,
    /// 200..20000 Hz (>= 19900 = off)
    pub lp: f64,
    /// 1000..20000 Hz (>= 19900 = off)
    pub tone: f64,
    /// 0 off, 1 x2, 2 x4 (3 = x8, SatLim only)
    pub os: i32,
    /// 0..100 %
    pub mix: f64,
    /// dB
    pub out_db: f64,
    /// Even / odd split of the shaper: `None` = the plain shaper (legacy). `Some(a)`, a in 0..100 %: output = odd part +
    /// a * (even part high-passed at `EVEN_HP_HZ`). The even part of an asymmetric curve is what carries DC and
    /// envelope-following sub-audio pulses (they sink the waveform into the headroom); 0 % drops it altogether.
    pub asym: Option<f64>,
    /// HP / LP as 48 dB/oct Butterworth (8th order, flat passband, no corner peak) instead of the legacy 12 dB biquad.
    pub steep: bool,
}

/// Section Qs of an 8th-order Butterworth (48 dB/oct): maximally flat, the high-Q sections cancel each other's peaks.
const BUTTER8_Q: [f64; 4] = [0.509_795_579_104_159_3, 0.601_344_886_935_045_2, 0.899_976_223_136_415_6, 2.562_915_447_741_505];

/// Corner of the high-pass on the even part of the shaper (2nd order), Hz.
pub const EVEN_HP_HZ: f64 = 25.0;

/// ASYM (as 0..1) below which the polarity balancer fades in: full at ASYM 0. Above it ASYM only scales the even part.
pub const BAL_FROM: f64 = 0.25;
/// Release of the balancer's half-wave peak followers, s.
pub const BAL_RELEASE_S: f64 = 0.3;
/// Corner of the DC blocker after the balancer, Hz (lower than the stage blocker: a higher one tilts flat-topped waves).
pub const BAL_DC_HZ: f64 = 2.0;

impl Default for SatParams {
    fn default() -> Self {
        Self { shape: 0, curve: Curve::linear(), drive: 25.0, bias: 0.0, hp: 20.0, lp: 20000.0, tone: 20000.0, os: 0, mix: 100.0, out_db: 0.0, asym: None, steep: false }
    }
}

pub struct Saturator {
    lut: ShaperLut,
    lut_cnt: u32,
    taps: Taps,
    ov: [Oversampler; 2],
    /// down-filter state of the even part (see `Oversampler::process_fe`)
    ove: [Oversampler; 2],
    asym_k: Option<f64>,
    evc: Coef,
    evs: [[f64; 2]; 2],
    /// The bias-centred even part (`Oversampler::process_fe2`): its down filters, its high-pass state and DC offset. Only
    /// runs while ASYM is below 100 % and BIAS is not 0 (with no bias it equals the even part about 0).
    ove1: [Oversampler; 2],
    evs1: [[f64; 2]; 2],
    ev1_adj: [f64; 2],
    /// whether the bias-centred chain ran on the previous sample (re-settled when it starts again)
    e1_on: bool,
    pre: f64,
    pre_t: f64,
    bias: f64,
    bias_t: f64,
    on: bool,
    use_hp: bool,
    use_lp: bool,
    use_tone: bool,
    hpc: [Coef; 4],
    lpc: [Coef; 4],
    /// sections used by the HP / LP: 1 (12 dB) or 4 (48 dB)
    n_filt: usize,
    tnc: Coef,
    hps: [[[f64; 2]; 4]; 2],
    lps: [[[f64; 2]; 4]; 2],
    tns: [[f64; 2]; 2],
    os: i32,
    last_os: i32,
    lat: usize,
    dc_r: f64,
    dcx: [f64; 2],
    dcy: [f64; 2],
    /// True until the first saturated sample: a fresh engine (REAPER rebuilds it on every FX enable) must start the
    /// oversampler and DC blocker in their settled state, else the saturator's constant output (bias) leaks as a step.
    dc_warm: bool,
    /// DC compensation (off by default; see `set_dc_comp`): ring of the recent band-limited inputs per channel (before DRIVE and
    /// BIAS), the Hann weights over it, the offsets taken off the blocker input / the asym high-pass input, what the shaper was
    /// last evaluated with (drive, bias, table) and the evaluation cadence.
    dc_comp: bool,
    hist: [Vec<f64>; 2],
    hist_i: usize,
    hann: Vec<f64>,
    dc_adj: [f64; 2],
    ev_adj: [f64; 2],
    adj_dec: f64,
    m_cnt: u32,
    m_pre: f64,
    m_bias: f64,
    m_table: Vec<f64>,
    m_periodic: bool,
    m_lut_dirty: bool,
    was_on: bool,
    /// per block: the shaper is odd and the even-part filters have rung out, so `process_fe`'s even chain would add nothing
    even_skip: bool,
    dry: StereoDelay<64>,
    res: StereoDelay<64>,
    band: StereoDelay<64>,
    mix: f64,
    mix_t: f64,
    gain: f64,
    gain_t: f64,
    out_db: f64,
    sm_c: f64,
    gain_c: f64,
    ms_c: f64,
    /// Smoothed mean-square level of the stage output before SAT OUT (reference for the sat level-match).
    pub ms: f64,
    /// Polarity balancer, the bottom quarter of ASYM (see `balance`): target / smoothed amount 0..1, peak followers of the
    /// positive and negative half-waves (stereo-linked), their gains, the follower release and gain glide coefficients, and the
    /// DC blocker after it (scaling the two halves differently makes DC).
    bal_t: f64,
    bal: f64,
    bal_ep: f64,
    bal_en: f64,
    bal_gp: f64,
    bal_gn: f64,
    bal_rel: f64,
    bal_gc: f64,
    bal_x: [f64; 2],
    bal_y: [f64; 2],
    bal_r: f64,
    /// Peak of the shaped band since the owner last cleared it (UI meter).
    pub blk: f64,
    /// as `blk`, but reset by the engine once per meter bucket (2 ms) instead of once per host block
    pub bk: f64,
}

/// samples of recent shaper input kept to estimate a shaper's DC on the live signal
const HIST_LEN: usize = 512;
/// Samples a re-warm feeds the oversampler on a constant input. The stages are FIRs: once every history holds the settled values
/// (x8 needs ~60 base samples: 24 + 24 for stage a, a few for b / c) more samples change nothing, bit for bit.
const OS_WARM: usize = 96;
/// samples between two looks at whether the shaper's DC moved (a multiple of `DC_STRIDE`, so the decimated points are the same ones
/// at every look)
const DC_EVERY: u32 = 32;
/// the DC of the shaper is estimated on every `DC_STRIDE`-th sample of the history: only the DIFFERENCE between the old and the new
/// parameters is used, taken over the same points, so the decimation costs next to no accuracy and divides the work
const DC_STRIDE: usize = 2;

impl Default for Saturator {
    fn default() -> Self {
        Self::new()
    }
}

impl Saturator {
    pub fn new() -> Self {
        Self {
            lut: ShaperLut::new(0),
            lut_cnt: 0,
            taps: Taps::new(),
            ov: [Oversampler::default(), Oversampler::default()],
            ove: [Oversampler::default(), Oversampler::default()],
            asym_k: None,
            evc: biquad::IDENTITY,
            evs: [[0.0; 2]; 2],
            ove1: [Oversampler::default(), Oversampler::default()],
            evs1: [[0.0; 2]; 2],
            ev1_adj: [0.0; 2],
            e1_on: false,
            pre: 1.0,
            pre_t: 1.0,
            bias: 0.0,
            bias_t: 0.0,
            on: false,
            use_hp: false,
            use_lp: false,
            use_tone: false,
            hpc: [biquad::IDENTITY; 4],
            lpc: [biquad::IDENTITY; 4],
            n_filt: 1,
            tnc: biquad::IDENTITY,
            hps: [[[0.0; 2]; 4]; 2],
            lps: [[[0.0; 2]; 4]; 2],
            tns: [[0.0; 2]; 2],
            os: 0,
            last_os: -1,
            lat: 0,
            dc_r: 1.0,
            dcx: [0.0; 2],
            dcy: [0.0; 2],
            dc_warm: true,
            dc_comp: false,
            hist: [vec![0.0; HIST_LEN], vec![0.0; HIST_LEN]],
            hist_i: 0,
            hann: (0..HIST_LEN).map(|k| 0.5 - 0.5 * (2.0 * PI * (k as f64 + 0.5) / HIST_LEN as f64).cos()).collect(),
            dc_adj: [0.0; 2],
            ev_adj: [0.0; 2],
            adj_dec: 1.0,
            m_cnt: 0,
            m_pre: 1.0,
            m_bias: 0.0,
            m_table: Vec::new(),
            m_periodic: false,
            m_lut_dirty: false,
            was_on: false,
            even_skip: false,
            dry: StereoDelay::new(),
            res: StereoDelay::new(),
            band: StereoDelay::new(),
            mix: 1.0,
            mix_t: 1.0,
            gain: 1.0,
            gain_t: 1.0,
            out_db: 0.0,
            sm_c: 0.0,
            gain_c: 0.0,
            ms_c: 0.0,
            ms: 1e-9,
            bal_t: 0.0,
            bal: 0.0,
            bal_ep: 1e-9,
            bal_en: 1e-9,
            bal_gp: 1.0,
            bal_gn: 1.0,
            bal_rel: 0.0,
            bal_gc: 0.0,
            bal_x: [0.0; 2],
            bal_y: [0.0; 2],
            bal_r: 1.0,
            blk: 0.0,
            bk: 0.0,
        }
    }

    /// Length of the shaper-table crossfade in `FADE_EVERY`-sample updates (default `FADE_STEPS`, ~10 ms). A longer one turns the
    /// DC change between two shapers into a ramp the DC blocker can follow instead of a step it rings on.
    pub fn set_morph_steps(&mut self, n: u32) {
        self.lut.fade_steps = n.max(1);
    }

    /// Keep the output free of the thumps a change of the shaper's DC otherwise makes (a different shaper or tile mode, a drawn
    /// curve edit, DRIVE, BIAS): the DC blocker and the asym high-pass ring on any DC step. While the shaper moves, its DC on the
    /// recent input is evaluated before and after each small move and the difference is taken off the filters' inputs as it
    /// happens (no lag, and it works in silence, where the DC is just the shaper at the bias), then released slowly.
    pub fn set_dc_comp(&mut self, on: bool) {
        self.dc_comp = on;
    }

    /// DC of the blocker input and of the even part over the recent input, for table `t` at the given drive and bias.
    /// Hann-weighted, oldest sample first. Only differences of it are used, so its leakage from loud low tones cancels.
    /// The third value is the DC of the even part about the operating point (the high-pass input of the bias-centred chain).
    fn shaper_dc(&self, t: &[f64], periodic: bool, pre: f64, bias: f64, c: usize) -> (f64, f64, f64) {
        let (mut f_sum, mut e_sum, mut e1_sum, mut odd_sum, mut wsum) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for k in (0..HIST_LEN).step_by(DC_STRIDE) {
            let x = self.hist[c][(self.hist_i + k) % HIST_LEN] * pre + bias;
            let w = self.hann[k];
            let f = ShaperLut::eval_table(t, periodic, x);
            let e = 0.5 * (f + ShaperLut::eval_table(t, periodic, -x));
            f_sum += w * f;
            e_sum += w * e;
            if self.asym_k.is_some() {
                e1_sum += w * 0.5 * (f + ShaperLut::eval_table(t, periodic, 2.0 * bias - x));
            }
            odd_sum += w * (f - e);
            wsum += w;
        }
        if self.asym_k.is_some() {
            (odd_sum / wsum, e_sum / wsum, e1_sum / wsum)
        } else {
            (f_sum / wsum, 0.0, 0.0)
        }
    }

    /// Every `DC_EVERY` samples: if drive, bias or the table moved since the last look, add the change in the shaper's DC to the
    /// offsets taken off the filter inputs.
    fn dc_track(&mut self) {
        self.m_cnt += 1;
        if self.m_cnt < DC_EVERY {
            return;
        }
        self.m_cnt = 0;
        if self.m_table.len() != self.lut.table.len() {
            self.m_table = self.lut.table.clone();
            self.m_periodic = self.lut.periodic;
            self.m_pre = self.pre;
            self.m_bias = self.bias;
            self.m_lut_dirty = false;
            return;
        }
        let moved = self.m_lut_dirty || (self.pre - self.m_pre).abs() > 1e-9 * self.pre.max(1.0) || (self.bias - self.m_bias).abs() > 1e-9;
        if !moved {
            return;
        }
        for c in 0..2 {
            let (d0, e0, g0) = self.shaper_dc(&self.m_table, self.m_periodic, self.m_pre, self.m_bias, c);
            let (d1, e1, g1) = self.shaper_dc(&self.lut.table, self.lut.periodic, self.pre, self.bias, c);
            self.dc_adj[c] += d1 - d0;
            self.ev_adj[c] += e1 - e0;
            self.ev1_adj[c] += g1 - g0;
        }
        self.m_table.copy_from_slice(&self.lut.table);
        self.m_periodic = self.lut.periodic;
        self.m_pre = self.pre;
        self.m_bias = self.bias;
        self.m_lut_dirty = false;
    }

    /// Settle the DC blocker and the oversampler on the next sample, as after a stretch off (for a second saturator that was idle).
    pub fn rewarm(&mut self) {
        self.dc_warm = true;
    }

    /// Whether the shaper is doing anything (DRIVE or BIAS non-zero): when not, `tick_split` returns the clean delayed input twice.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// PDC latency of the oversampler, samples.
    pub fn latency(&self) -> usize {
        self.lat
    }

    /// Effective SAT OUT in dB (the parameter, or a finished level match).
    pub fn out_db(&self) -> f64 {
        self.out_db
    }

    pub fn set_out_db(&mut self, db: f64) {
        self.out_db = db;
    }

    /// `snap` jumps the smoothed drive / bias / mix / out gain to their targets. `smoothing` false also commits the shaper
    /// table at once (no morph) and disables the per-sample glide.
    pub fn derive(&mut self, p: &SatParams, sr: f64, snap: bool, smoothing: bool) {
        self.lut.fade = smoothing;
        // asym_k decides which DC the tracker looks at: set it before the shaper table moves
        self.asym_k = p.asym.map(|a| (a * 0.01).clamp(0.0, 1.0));
        if self.lut.sync(p.shape, &p.curve) {
            self.m_lut_dirty = true;
        }
        // the offsets are only ever a DC the filters would remove anyway: release them very slowly (they just must not run away)
        self.adj_dec = 1.0 - 1.0 / (30.0 * sr);
        self.pre_t = (p.drive * 0.01 * 36.0 * LN10_20).exp();
        self.bias_t = p.bias * 0.01;
        self.on = p.drive > 0.0 || p.bias != 0.0;
        self.use_hp = p.hp > 20.5;
        self.n_filt = if p.steep { 4 } else { 1 };
        if self.use_hp {
            for k in 0..self.n_filt {
                self.hpc[k] = biquad::hp(p.hp, if p.steep { BUTTER8_Q[k] } else { 0.70710678 }, sr);
            }
        }
        self.use_lp = p.lp < 19900.0;
        if self.use_lp {
            for k in 0..self.n_filt {
                self.lpc[k] = biquad::lp(p.lp, if p.steep { BUTTER8_Q[k] } else { 0.70710678 }, sr);
            }
        }
        self.use_tone = p.tone < 19900.0;
        if self.use_tone {
            self.tnc = biquad::lp(p.tone, 0.70710678, sr);
        }
        self.asym_k = p.asym.map(|a| (a * 0.01).clamp(0.0, 1.0));
        if self.asym_k.is_some() {
            self.evc = biquad::hp(EVEN_HP_HZ, 0.70710678, sr);
        }
        self.bal_t = self.asym_k.map_or(0.0, |k| ((BAL_FROM - k) / BAL_FROM).clamp(0.0, 1.0));
        self.bal_rel = (-1.0 / (BAL_RELEASE_S * sr)).exp();
        self.bal_gc = one_pole(sr, 0.02);
        self.bal_r = 1.0 - 2.0 * PI * BAL_DC_HZ / sr;
        if snap {
            self.bal = self.bal_t;
        }
        self.os = (p.os as f64 + 0.5).floor() as i32;
        if self.os != self.last_os {
            self.last_os = self.os;
            self.ov[0].clear();
            self.ov[1].clear();
            self.ove[0].clear();
            self.ove[1].clear();
            self.ove1[0].clear();
            self.ove1[1].clear();
            self.e1_on = false;
            self.res.clear();
        }
        self.lat = crate::halfband::latency(self.os);
        self.dc_r = 1.0 - 2.0 * PI * 5.0 / sr;
        self.mix_t = p.mix * 0.01;
        self.gain_c = one_pole(sr, 0.02);
        self.sm_c = one_pole(sr, 0.02);
        self.ms_c = one_pole(sr, 0.5);
        if snap {
            self.pre = self.pre_t;
            self.bias = self.bias_t;
            self.mix = self.mix_t;
            self.out_db = p.out_db;
            self.gain = (self.out_db * LN10_20).exp();
            self.gain_t = self.gain;
        }
    }

    /// Polarity balancer on the stage output (both channels, linked): follow the peaks of the positive and the
    /// negative half-waves and bring the louder side down to the quieter one, by the smoothed amount, then block the DC this
    /// makes. The asymmetry a lopsided curve leaves even after its even part is gone (a folder fed a dispersed or lopsided
    /// input) is only reachable here. Idle (amount 0): the input passes untouched while the followers and the blocker keep
    /// tracking, so engaging starts settled.
    #[inline]
    fn balance(&mut self, ys: &mut [f64; 2]) {
        if self.dc_warm {
            // a rewarm starts the blocker settled on this sample too (it may hold audio from before a stretch idle)
            for c in 0..2 {
                self.bal_x[c] = ys[c];
                self.bal_y[c] = 0.0;
            }
        }
        self.bal += (self.bal_t - self.bal) * self.sm_c;
        let hi = ys[0].max(ys[1]).max(0.0);
        let lo = (-ys[0].min(ys[1])).max(0.0);
        self.bal_ep = hi.max(self.bal_ep * self.bal_rel).max(1e-9);
        self.bal_en = lo.max(self.bal_en * self.bal_rel).max(1e-9);
        if self.bal_t == 0.0 && self.bal < 1e-4 {
            self.bal = 0.0;
            self.bal_gp = 1.0;
            self.bal_gn = 1.0;
            for c in 0..2 {
                let o = ys[c] - self.bal_x[c] + self.bal_r * self.bal_y[c] + DENORM;
                self.bal_x[c] = ys[c];
                self.bal_y[c] = o;
            }
            return;
        }
        let tp = (self.bal_en / self.bal_ep).min(1.0);
        let tn = (self.bal_ep / self.bal_en).min(1.0);
        self.bal_gp += (1.0 + self.bal * (tp - 1.0) - self.bal_gp) * self.bal_gc;
        self.bal_gn += (1.0 + self.bal * (tn - 1.0) - self.bal_gn) * self.bal_gc;
        for c in 0..2 {
            let z = if ys[c] > 0.0 { ys[c] * self.bal_gp } else { ys[c] * self.bal_gn };
            let o = z - self.bal_x[c] + self.bal_r * self.bal_y[c] + DENORM;
            self.bal_x[c] = z;
            self.bal_y[c] = o;
            ys[c] = o;
        }
    }

    /// Per host block.
    pub fn begin_block(&mut self) {
        self.gain_t = (self.out_db * LN10_20).exp();
        // an odd shaper (7 of the 15 factory ones) has no even part: skip its even-part oversampling chain once the filters of the
        // previous one have rung out (until then the even part carries on exactly as before)
        // (the bias-centred even part has its own chain, see `tick_split`)
        self.even_skip = self.asym_k.is_some() && self.lut.is_odd() && self.ove[0].down_quiet(1e-12) && self.ove[1].down_quiet(1e-12);
    }

    /// Off (no drive, no bias), no oversampler latency, and the smoothers and the shape crossfade at rest: `tick` would hand the
    /// input back times the SAT OUT gain, and `idle_tick` may stand in for it.
    pub fn idle_settled(&self) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b.abs().max(1.0);
        !self.on && self.lat == 0 && self.lut.morph_left() == 0 && near(self.pre, self.pre_t) && near(self.bias, self.bias_t) && near(self.mix, self.mix_t) && self.gain == self.gain_t
    }

    /// `tick` for an `idle_settled` saturator, keeping only the state a later `tick` reads (the DC tracker's history, the
    /// rings, the crossfade clock): what is skipped is the settled smoothers, SAT OUT's glide, the offsets' release and the
    /// output level meter (`ms`, left where it was). With DC compensation on, the output is `tick`'s bit for bit while idle, and
    /// within rounding after the drive comes back (`idle_settled` allows the smoothers to sit a few ulps off).
    #[inline]
    pub fn idle_tick(&mut self, inp: [f64; 2]) -> [f64; 2] {
        self.lut_cnt += 1;
        if self.lut_cnt >= crate::shapers::FADE_EVERY {
            self.lut_cnt = 0;
            self.lut.step();
        }
        if self.dc_comp {
            // (the offsets' slow release is skipped: switching on from here rewarms, which resets them)
            self.was_on = false;
            self.hist[0][self.hist_i] = inp[0];
            self.hist[1][self.hist_i] = inp[1];
            self.hist_i = (self.hist_i + 1) % HIST_LEN;
        }
        self.dry.advance();
        self.res.advance();
        self.band.advance();
        self.dry.put(inp);
        self.res.put([0.0, 0.0]);
        [inp[0] * self.gain, inp[1] * self.gain]
    }

    /// One stereo sample in -> shaped stereo sample out (after SAT OUT), delayed by `latency()`.
    #[inline]
    pub fn tick(&mut self, inp: [f64; 2], smoothing: bool) -> [f64; 2] {
        let (cc, _) = self.tick_split(inp, smoothing);
        let g = self.gain_step();
        [cc[0] * g, cc[1] * g]
    }

    /// The SAT OUT gain for this sample (smoothed). `tick` = `tick_split` then this.
    #[inline]
    pub fn gain_step(&mut self) -> f64 {
        self.gain += (self.gain_t - self.gain) * self.gain_c;
        self.gain
    }

    /// As `tick`, but before SAT OUT and also returning the clean (unsaturated) input delayed by `latency()`:
    /// `(shaped, clean)`. Their difference is the content the saturator added (the owner may filter it).
    #[inline]
    pub fn tick_split(&mut self, inp: [f64; 2], smoothing: bool) -> ([f64; 2], [f64; 2]) {
        self.lut_cnt += 1;
        if self.lut_cnt >= crate::shapers::FADE_EVERY {
            self.lut_cnt = 0;
            if self.lut.morph_left() > 0 {
                self.m_lut_dirty = true;
            }
            self.lut.step();
        }
        if self.dc_comp {
            for c in 0..2 {
                self.dc_adj[c] *= self.adj_dec;
                self.ev_adj[c] *= self.adj_dec;
                self.ev1_adj[c] *= self.adj_dec;
            }
        }
        if smoothing {
            let c = self.sm_c;
            self.pre += (self.pre_t - self.pre) * c;
            self.bias += (self.bias_t - self.bias) * c;
            self.mix += (self.mix_t - self.mix) * c;
        } else {
            self.pre = self.pre_t;
            self.bias = self.bias_t;
            self.mix = self.mix_t;
        }

        if self.dc_comp {
            if self.on && !self.was_on {
                self.dc_warm = true; // switching on after a stretch off: the blocker and the oversampler start from a settled state
            }
            self.was_on = self.on;
            if self.on {
                self.dc_track();
            }
        }

        self.dry.advance();
        self.res.advance();
        self.band.advance();
        self.dry.put(inp);
        let dl = self.dry.tap(self.lat);

        let mut cc = [0.0f64; 2];
        if self.on {
            let mut bp = inp;
            if self.use_hp {
                for c in 0..2 {
                    for k in 0..self.n_filt {
                        bp[c] = bq(&mut self.hps[c][k], &self.hpc[k], bp[c]);
                    }
                }
            }
            if self.use_lp {
                for c in 0..2 {
                    for k in 0..self.n_filt {
                        bp[c] = bq(&mut self.lps[c][k], &self.lpc[k], bp[c]);
                    }
                }
            }
            self.res.put([inp[0] - bp[0], inp[1] - bp[1]]);
            self.band.put(bp);
            let m = bp[0].abs().max(bp[1].abs());
            self.blk = self.blk.max(m);
            self.bk = self.bk.max(m);
            if self.dc_comp {
                self.hist[0][self.hist_i] = bp[0];
                self.hist[1][self.hist_i] = bp[1];
                self.hist_i = (self.hist_i + 1) % HIST_LEN;
            }
            let rd_band = self.band.tap(self.lat);
            let rd_res = self.res.tap(self.lat);
            // ASYM below 100 %: the part taken away is the even part about the operating point (bias-centred chain). At 100 %
            // only the legacy sub-audio high-pass of the even part about 0 acts, bit for bit as before.
            let e1_want = self.asym_k.is_some_and(|k| k < 1.0);
            let e1_start = e1_want && !self.e1_on;
            self.e1_on = e1_want;
            for c in 0..2 {
                let xin = bp[c] * self.pre + self.bias;
                if self.dc_warm {
                    // the tracked DC offsets belong to the stretch before the idle: the settled filters start from here instead
                    self.dc_adj[c] = 0.0;
                    self.ev_adj[c] = 0.0;
                    self.ev1_adj[c] = 0.0;
                }
                let sh = if let (Some(k), true) = (self.asym_k, e1_want) {
                    // out = f - LP(e0) - (1 - k) HP(e1): f - e0 + HP(e0) is the legacy ASYM 100 %, and with no bias e1 = e0, so
                    // this is the legacy f - e0 + k HP(e0); at 0 % it is the odd part about the operating point
                    if self.dc_warm {
                        for _ in 0..OS_WARM {
                            self.ov[c].process_fe2(&self.taps, &self.lut, self.os, xin, self.bias, &mut self.ove[c], &mut self.ove1[c]);
                        }
                    } else if e1_start {
                        self.ove1[c].clear();
                    }
                    let (f, e, e1) = self.ov[c].process_fe2(&self.taps, &self.lut, self.os, xin, self.bias, &mut self.ove[c], &mut self.ove1[c]);
                    if self.dc_warm {
                        bq_settle(&mut self.evs[c], &self.evc, e);
                    }
                    if self.dc_warm || e1_start {
                        bq_settle(&mut self.evs1[c], &self.evc, e1 - self.ev1_adj[c]);
                    }
                    f - e + bq(&mut self.evs[c], &self.evc, e - self.ev_adj[c]) - (1.0 - k) * bq(&mut self.evs1[c], &self.evc, e1 - self.ev1_adj[c])
                } else if let Some(k) = self.asym_k {
                    if self.dc_warm {
                        for _ in 0..OS_WARM {
                            self.ov[c].process_fe(&self.taps, &self.lut, self.os, xin, &mut self.ove[c]);
                        }
                    }
                    let (f, e) = if self.even_skip && !self.dc_warm {
                        (self.ov[c].process(&self.taps, &self.lut, self.os, xin), 0.0)
                    } else {
                        self.ov[c].process_fe(&self.taps, &self.lut, self.os, xin, &mut self.ove[c])
                    };
                    if self.dc_warm {
                        // settle the even-part high-pass on its constant input (output 0)
                        bq_settle(&mut self.evs[c], &self.evc, e);
                    }
                    f - e + k * bq(&mut self.evs[c], &self.evc, e - self.ev_adj[c])
                } else {
                    if self.dc_warm {
                        for _ in 0..OS_WARM {
                            self.ov[c].process(&self.taps, &self.lut, self.os, xin);
                        }
                    }
                    self.ov[c].process(&self.taps, &self.lut, self.os, xin)
                };
                let sh = sh - self.dc_adj[c];
                if self.dc_warm {
                    self.dcx[c] = sh;
                    self.dcy[c] = 0.0;
                }
                let mut y = sh - self.dcx[c] + self.dc_r * self.dcy[c] + DENORM;
                self.dcx[c] = sh;
                self.dcy[c] = y;
                if self.use_tone {
                    y = bq(&mut self.tns[c], &self.tnc, y);
                }
                if self.mix < 0.999 {
                    y = rd_band[c] + (y - rd_band[c]) * self.mix;
                }
                cc[c] = rd_res[c] + y;
            }
            // on the whole stage output: the band SAT HP / LP keep out of the shaper (and SAT MIX's dry) is added back above
            // and can lopside the sum on its own
            self.balance(&mut cc);
            self.dc_warm = false;
        } else {
            self.res.put([0.0, 0.0]);
            cc = dl;
            if self.dc_comp {
                self.hist[0][self.hist_i] = inp[0];
                self.hist[1][self.hist_i] = inp[1];
                self.hist_i = (self.hist_i + 1) % HIST_LEN;
            }
        }

        ms_step(&mut self.ms, cc[0], cc[1], self.ms_c);
        (cc, dl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapers::CUSTOM;

    /// `idle_tick` stands in for `tick` while `idle_settled`: bit for bit while idle, within rounding once the drive is back
    /// (through drive switching on and off and a shape change while idle).
    #[test]
    fn idle_tick_is_tick_while_settled() {
        let mk = || {
            let mut s = Saturator::new();
            s.set_dc_comp(true);
            s.set_morph_steps(20);
            s
        };
        let (mut a, mut b) = (mk(), mk());
        let mut skipped = 0;
        let mut skipped_late = 0;
        for blk in 0..240 {
            let p = SatParams { shape: if blk < 120 { 13 } else { 6 }, drive: if (30..60).contains(&blk) || (200..210).contains(&blk) { 50.0 } else { 0.0 }, mix: 100.0, asym: Some(100.0), ..SatParams::default() };
            a.derive(&p, 48000.0, blk == 0, true);
            b.derive(&p, 48000.0, blk == 0, true);
            a.begin_block();
            b.begin_block();
            for i in 0..256 {
                let x = 0.6 * ((blk * 256 + i) as f64 * std::f64::consts::TAU * 110.0 / 48000.0).sin();
                let ya = a.tick([x, -x], true);
                let yb = if b.idle_settled() {
                    skipped += 1;
                    if blk > 60 {
                        skipped_late += 1;
                    }
                    b.idle_tick([x, -x])
                } else {
                    b.tick([x, -x], true)
                };
                // exact while idle; once the drive comes back, the smoothers the skip left a few ulps off make rounding-size
                // differences
                assert!((ya[0] - yb[0]).abs() < 1e-12 && (ya[1] - yb[1]).abs() < 1e-12, "block {blk} sample {i}: {ya:?} {yb:?}");
                if b.idle_settled() {
                    assert_eq!(ya, yb, "idle: block {blk} sample {i}");
                }
            }
        }
        assert!(skipped > 12000 && skipped_late > 6000, "{skipped} {skipped_late}");
    }

    /// A saturator left idle mid-signal (SatGate rests its targets) and rewarmed on silence comes back silent: no DC hump from
    /// the offsets it tracked before (DIODE and SINE FOLD, x1 and x4, ASYM 100 % and 40 %).
    #[test]
    fn rewarm_after_a_loud_stretch_comes_back_silent() {
        for (shape, os, asym) in [(13, 0, 100.0), (13, 2, 100.0), (6, 2, 100.0), (13, 2, 40.0)] {
            let p = SatParams { shape, drive: 40.0, os, mix: 100.0, asym: Some(asym), ..SatParams::default() };
            let mut s = Saturator::new();
            s.set_dc_comp(true);
            s.set_morph_steps(10);
            s.derive(&p, 48000.0, true, true);
            for i in 0..9600 {
                if i % 512 == 0 {
                    s.begin_block();
                }
                let x = 0.8 * (i as f64 * std::f64::consts::TAU * 300.0 / 48000.0).sin();
                s.tick([x, x], true);
            }
            s.rewarm();
            let mut pk = 0.0f64;
            for i in 0..9600 {
                if i % 512 == 0 {
                    s.begin_block();
                }
                pk = pk.max(s.tick([0.0, 0.0], true)[0].abs());
            }
            assert!(pk < 1e-6, "shape {shape} os {os} asym {asym}: {pk}");
        }
    }

    /// Kick-like loop through the user's zig-zag custom curve: (min of the 20 Hz low-passed output, peak) per ASYM setting.
    fn run(asym: Option<f64>, os: i32) -> (f64, f64, f64) {
        let sr = 48000.0;
        let curve = Curve::from_points(&[(-1.0, -1.0), (-0.6, -0.2), (-0.35, -0.8), (0.0, 0.1), (0.3, 0.7), (0.5, 0.1), (0.8, 0.8), (1.0, 0.9)]);
        let p = SatParams { shape: CUSTOM, curve, drive: 16.0, bias: 0.0, os, mix: 100.0, asym, ..SatParams::default() };
        let mut s = Saturator::new();
        s.derive(&p, sr, true, false);
        let lp = biquad::lp(6.0, 0.70710678, sr);
        let (mut st, mut lo, mut hi, mut pk) = ([0.0; 2], 0.0f64, 0.0f64, 0.0f64);
        let n = (sr * 2.0) as usize;
        for i in 0..n {
            let t = (i as f64 / sr) % 0.345;
            let f = 55.0 + 90.0 * (-t / 0.02).exp();
            let ph = 2.0 * PI * (55.0 * t + 90.0 * 0.02 * (1.0 - (-t / 0.02).exp()));
            let _ = f;
            let x = 0.9 * (-t / 0.08).exp() * ph.sin() + 0.1 * (2.0 * PI * 3000.0 * i as f64 / sr).sin() * (-t / 0.1).exp();
            let y = if asym == Some(-1.0) { x } else { s.tick([x, x], false)[0] };
            let l = bq(&mut st, &lp, y);
            if i > n / 2 {
                lo = lo.min(l);
                hi = hi.max(l);
                pk = pk.max(y.abs());
            }
        }
        (lo, hi, pk)
    }

    #[test]
    fn asym_tames_sub_audio_offset_of_a_lopsided_curve() {
        for os in [0, 2] {
            let legacy = run(None, os);
            let full = run(Some(100.0), os);
            let none = run(Some(0.0), os);
            eprintln!("input only {:?}", run(Some(-1.0), os));
            eprintln!("os {os}: legacy {legacy:?}  asym100 {full:?}  asym0 {none:?}");
            let swing = |r: (f64, f64, f64)| r.1 - r.0;
            assert!(swing(full) < 0.5 * swing(legacy), "asym 100 low-passed swing {full:?} vs legacy {legacy:?}");
        }
    }

    /// Band-limited saw through an odd zig-zag curve with a bias and SAT HP 70 Hz (the SatDiff "Zap" preset without its
    /// diffusor): (positive peak, negative peak, rms)
    /// after the first 0.5 s, per ASYM.
    fn zap(asym: f64, os: i32, dir: f64) -> (f64, f64, f64) {
        let sr = 48000.0;
        let curve = Curve::from_parts(&[(-1.0, -1.0), (-0.2676, 0.6665), (0.2676, -0.6665), (1.0, 1.0)], &[1.0, 0.0, 0.0, 0.0]);
        let p = SatParams { shape: CUSTOM, curve, drive: 3.0, bias: 19.0, hp: 70.0, os, mix: 100.0, asym: Some(asym), ..SatParams::default() };
        let mut s = Saturator::new();
        s.derive(&p, sr, true, true);
        let (mut hi, mut lo, mut sq, mut n) = (0.0f64, 0.0f64, 0.0, 0.0);
        let w = 2.0 * PI * 110.0 / sr;
        for i in 0..72000 {
            if i % 256 == 0 {
                s.begin_block();
            }
            let x: f64 = (1..=196).map(|k| (w * k as f64 * i as f64).sin() / k as f64 * if k % 2 == 1 { 1.0 } else { -1.0 }).sum::<f64>() * dir * 0.8 * 2.0 / PI;
            let y = s.tick([x, x], true)[0];
            if i >= 24000 {
                hi = hi.max(y);
                lo = lo.max(-y);
                sq += y * y;
                n += 1.0;
            }
        }
        (hi, lo, (sq / n).sqrt())
    }

    #[test]
    fn asym_evens_out_the_lopsidedness_a_bias_gives_an_odd_curve() {
        let db = |x: f64| 20.0 * x.log10();
        for os in [0, 1] {
            for dir in [1.0, -1.0] {
                let r: Vec<(f64, f64, f64)> = [100.0, 25.0, 0.0].iter().map(|&a| zap(a, os, dir)).collect();
                let lop = |t: (f64, f64, f64)| (db(t.0) - db(t.1)).abs();
                let crest = |t: (f64, f64, f64)| db(t.0.max(t.1)) - db(t.2);
                eprintln!("os {os} dir {dir}: lopsided by {:.2} / {:.2} / {:.2} dB, crest {:.2} / {:.2} / {:.2} dB (asym 100 / 25 / 0)",
                    lop(r[0]), lop(r[1]), lop(r[2]), crest(r[0]), crest(r[1]), crest(r[2]));
                // the old ASYM saw no even part in an odd curve and left this untouched. Judged on headroom (crest), not on the
                // two peaks matching: the balancer's DC blocker re-centres the wave after scaling the halves
                assert!(crest(r[2]) < crest(r[0]) - 0.5, "asym 0 must win headroom (0.9 to 5.6 dB when written): {r:?}");
            }
        }
    }
}
