//! One EQ band with a saturator in one of four arrangements, for the saturation-stage audit.
//!
//! ```text
//! Off    x > FILTER                                      > y        (plain band, aligned to the other modes)
//! Pre    x > SAT > FILTER                                > y        drive does not follow the band gain
//! Post   x > FILTER > SAT                                > y        drive follows the band gain (console style)
//! Delta  x > FILTER > (- x) > SAT > (+ x)                > y        only the band's own contribution is shaped
//! DeltaH as Delta, plus (1 - g) * delta, g = the shaper's slowly tracked effective gain on the delta
//! ```
//!
//! One more arrangement, Resid. Every
//! harmonic residue is high-passed (4th order, 0.7 x band freq, floor 40 Hz) so nothing lands below the band, in particular no
//! sub-bass bump from an asymmetric shaper.
//!
//! DELTA shapes the band's contribution `d = filter(x) - x` and adds it back, so the distortion stays inside the band. The
//! shaper compresses `d`, which makes a cut shallower (a notch fills in) at level. DELTA-H cancels that: the component of the
//! shaper's output that is in phase with `d` (its effective gain `g`, a regression of the output on `d` over ~60 ms) is put back
//! to exactly 1, so the band keeps its set depth and only the harmonics and intermodulation the shaper adds remain.
//!
//! The saturator is the SatComp block (shaper LUT, halfband oversampling, DC blocker). Its small-signal gain is the drive
//! pre-gain, so by default SAT OUT is set to cancel it (`BandCfg::comp`): at low level every arrangement collapses to the
//! plain band, which keeps the arrangements comparable.
//! All arrangements have the same latency (the saturator's oversampler), so outputs line up with each other.

use satcomp_dsp::biquad::{bq, eq_coef, Coef};
use satcomp_dsp::delay::StereoDelay;
use satcomp_dsp::shapers::Curve;
use satcomp_dsp::{SatParams, Saturator};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Off,
    Pre,
    Post,
    Delta,
    DeltaH,
    /// harmonic residue of the band's key (band-pass / low-pass / high-pass at the band) added to the EQ output; independent
    /// of the band gain
    Resid,
    /// RESID with the harmonics kept only above twice the band frequency (air / bite from a low or mid band)
    Excite,
}

pub const STAGES: [Stage; 7] = [Stage::Off, Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid, Stage::Excite];

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Off => "OFF",
            Stage::Pre => "PRE",
            Stage::Post => "POST",
            Stage::Delta => "DELTA",
            Stage::DeltaH => "DELTA-H",
            Stage::Resid => "RESID",
            Stage::Excite => "EXCITE",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BandCfg {
    /// the band is in the signal path (off = bypassed, smoothly)
    pub on: bool,
    /// 0 HPF, 1 LPF, 2 low shelf, 3 high shelf, 4 bell, 5 all-pass, 6 band-pass, 7 notch
    pub kind: u8,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
    pub stage: Stage,
    /// the saturator is in the band at all (off: the plain filter, whatever `stage` says)
    pub sat_on: bool,
    /// shaper index (`satcomp_dsp::shapers::SHAPER_NAMES`)
    pub shape: i32,
    /// 0..100 %
    pub drive: f64,
    pub bias: f64,
    /// 0..100 %: how much of the shaper's even part is kept (SatComp's ASYM; the even part carries the DC / sub-audio pulses)
    pub asym: f64,
    /// the drawn transfer curve, used when `shape` is the custom shaper
    pub curve: Curve,
    /// oversampling inside the band's saturator: 0 off, 1 x2, 2 x4. The engine oversamples the whole chain instead and
    /// leaves this at 0.
    pub os: i32,
    /// cancel the drive pre-gain with SAT OUT so the small-signal gain is 1
    pub comp: bool,
    /// overdrive: gain of the harmonic residue in the DELTA / DELTA-H / RESID stages, 0..36 dB
    pub amount: f64,
    /// 0..100 %: intensity of the band-pass / notch / all-pass curve (blends the filter's response with unity, before the
    /// shaper). Other kinds ignore it.
    pub wet: f64,
    /// HPF / LPF slope: 0 6 dB/oct, 1 12 (the plain biquad, Q applies), 2 24, 3 48. Other kinds ignore it.
    pub slope: u8,
    /// Q of the shaper's key as an octave offset from the band Q (0 = the band's own Q): the key is the band's own filter
    /// delta (DELTA stages) or the band-pass (RESID) at Q * 2^key_q
    pub key_q: f64,
    /// dynamic EQ on this band (bell and shelves only): the detector listens to the band's key and moves the band gain
    pub dyn_on: bool,
    /// 0 downward (gain goes down above the threshold), 1 upward (gain goes up below it), 2 both
    pub dyn_mode: u8,
    /// the detector listens to the external sidechain instead of the band's own input
    pub ext: bool,
    /// detector threshold, dB
    pub thres: f64,
    /// 1..20 : 1
    pub ratio: f64,
    /// detector attack / release, ms
    pub atk: f64,
    pub rel: f64,
    /// most the dynamics may move the gain, dB
    pub range: f64,
}

impl Default for BandCfg {
    fn default() -> Self {
        Self { on: true, kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, stage: Stage::Off, sat_on: true, shape: 1, drive: 20.0, bias: 0.0, asym: 100.0, curve: Curve::linear(), os: 2, comp: true, amount: 0.0, wet: 100.0, slope: 1, key_q: 0.0, dyn_on: false, dyn_mode: 0, ext: false, thres: -24.0, ratio: 3.0, atk: 10.0, rel: 150.0, range: 12.0 }
    }
}

/// The tilt filter of a set as two shelves around `pivot`: low shelf at -tilt / 2 and high shelf at +tilt / 2 (dB), wide (Q 0.4),
/// so the curve turns about the pivot.
pub fn tilt_coefs(tilt: f64, pivot: f64, sr: f64) -> [Coef; 2] {
    let pv = pivot.clamp(20.0, sr * 0.45);
    let t = tilt.clamp(-12.0, 12.0);
    [eq_coef(2, pv, -t * 0.5, 0.4, sr), eq_coef(3, pv, t * 0.5, 0.4, sr)]
}

/// Most biquads in series in one band (the 48 dB/oct cut).
pub const MAX_STAGES: usize = 4;
/// Slope labels of the HPF / LPF selector.
pub const SLOPE_NAMES: [&str; 4] = ["6 dB/oct", "12 dB/oct", "24 dB/oct", "48 dB/oct"];
/// Butterworth section Q values for the 24 and 48 dB/oct cuts (4th and 8th order).
const BW4: [f64; 2] = [0.5412, 1.3066];
const BW8: [f64; 4] = [0.5098, 0.6013, 0.9000, 2.5629];

fn one_pole(kind: u8, f: f64, sr: f64) -> Coef {
    let k = (std::f64::consts::PI * f.min(sr * 0.45) / sr).tan();
    let n = 1.0 / (1.0 + k);
    if kind == 0 {
        [n, -n, 0.0, (k - 1.0) * n, 0.0]
    } else {
        [k * n, k * n, 0.0, (k - 1.0) * n, 0.0]
    }
}

/// Blend a section's response with unity: H' = 1 + w (H - 1), exactly, as one biquad.
fn wet_blend(c: Coef, w: f64) -> Coef {
    [(1.0 - w) + w * c[0], (1.0 - w) * c[3] + w * c[1], (1.0 - w) * c[4] + w * c[2], c[3], c[4]]
}

/// The biquads in series that make band `kind` (the linear part of the band, the UI curve uses it too) and how many are in use.
/// Cut filters take the slope (24 / 48 dB/oct are Butterworth, the band Q scales the sharpest section); band-pass, notch and
/// all-pass take `wet` (0..100 %).
pub fn chain_coefs(kind: u8, f: f64, gain: f64, q: f64, wet: f64, slope: u8, sr: f64) -> ([Coef; MAX_STAGES], usize) {
    let mut out = [Ramped::FLAT; MAX_STAGES];
    let qs = q / 0.7071;
    let n = match kind {
        0 | 1 => match slope {
            0 => {
                out[0] = one_pole(kind, f, sr);
                1
            }
            2 => {
                for (i, bq) in BW4.iter().enumerate() {
                    out[i] = eq_coef(kind, f, 0.0, if i == 1 { bq * qs } else { *bq }, sr);
                }
                2
            }
            3 => {
                for (i, bq) in BW8.iter().enumerate() {
                    out[i] = eq_coef(kind, f, 0.0, if i == 3 { bq * qs } else { *bq }, sr);
                }
                4
            }
            _ => {
                out[0] = eq_coef(kind, f, 0.0, q, sr);
                1
            }
        },
        5..=7 => {
            out[0] = wet_blend(eq_coef(kind, f, 0.0, q, sr), (wet * 0.01).clamp(0.0, 1.0));
            1
        }
        _ => {
            out[0] = eq_coef(kind, f, gain, q, sr);
            1
        }
    };
    (out, n)
}

/// Averaging time of the DELTA-H gain tracker, seconds.
const TRACK_S: f64 = 0.06;
/// Crossfade time of the band on / off switch, seconds.
const EN_S: f64 = 0.01;

/// Harmonic clean-up high-pass: Butterworth 4th order as two biquads.
const HP_Q: [f64; 2] = [0.5412, 1.3066];

/// A biquad whose coefficients ramp linearly over each host block (like the band filter), with its own stereo state.
#[derive(Clone, Copy)]
pub(crate) struct Ramped {
    pub(crate) cur: Coef,
    pub(crate) tgt: Coef,
    dc: Coef,
    st: [[f64; 2]; 2],
}

impl Ramped {
    pub(crate) const FLAT: Coef = [1.0, 0.0, 0.0, 0.0, 0.0];
    pub(crate) fn new() -> Self {
        Self { cur: Self::FLAT, tgt: Self::FLAT, dc: [0.0; 5], st: [[0.0; 2]; 2] }
    }
    pub(crate) fn set(&mut self, c: Coef, snap: bool) {
        self.tgt = c;
        if snap {
            self.cur = c;
        }
    }
    pub(crate) fn begin(&mut self, rn: f64, used: bool) {
        if used {
            for i in 0..5 {
                self.dc[i] = (self.tgt[i] - self.cur[i]) * rn;
            }
        } else {
            // not in the signal path in this stage: park at the target with clean state
            self.cur = self.tgt;
            self.dc = [0.0; 5];
            self.st = [[0.0; 2]; 2];
        }
    }
    #[inline]
    pub(crate) fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        for i in 0..5 {
            self.cur[i] += self.dc[i];
        }
        let c = self.cur;
        [bq(&mut self.st[0], &c, x[0]), bq(&mut self.st[1], &c, x[1])]
    }
}

pub struct Band {
    cfg: BandCfg,
    sr: f64,
    cur: Coef,
    tgt: Coef,
    dc: Coef,
    st: [[f64; 2]; 2],
    sat: Saturator,
    dly: StereoDelay<256>,
    dly_d: StereoDelay<256>,
    dly_f: StereoDelay<256>,
    /// band key (Resid) and the delta-stage filter at the key Q
    ky: Ramped,
    kf: Ramped,
    kf_on: bool,
    /// further sections of a steep cut, and how many of them run
    ex: [Ramped; MAX_STAGES - 1],
    ex_n: usize,
    /// dynamics: detector key filter and state, envelope (linear peak), its attack / release, the gain move in dB
    det: Coef,
    det_st: [[f64; 2]; 2],
    env: f64,
    env_a: f64,
    env_r: f64,
    dyn_on: bool,
    dyn_db: f64,
    /// peak of the signal that reached the shaper since the last `take_sat_pk` (drives the editor's shaper animation)
    sat_pk: f64,
    /// band frequency and Q as set (the dynamics re-derive the filter from them every block)
    f0: f64,
    q0: f64,
    /// residue trim (linear, smoothed) and its target
    amt: f64,
    amt_t: f64,
    /// harmonic clean-up high-pass: coefficients and state per biquad
    hp: [Coef; 2],
    hps: [[[f64; 2]; 2]; 2],
    lat: usize,
    en: f64,
    en_t: f64,
    en_c: f64,
    running: bool,
    num: [f64; 2],
    den: [f64; 2],
    tc: f64,
    /// band solo: the band's key at the band's own Q, and the input / key delayed to line up with the band's output
    solo: bool,
    gr: bool,
    /// the band at its set gain (no dynamics), the reference of GR DELTA
    gs: Ramped,
    sk: Ramped,
    dly_s: StereoDelay<256>,
    dly_k: StereoDelay<256>,
}

impl Band {
    pub fn new(sr: f64, cfg: BandCfg) -> Self {
        let mut b = Self {
            cfg,
            sr,
            cur: [1.0, 0.0, 0.0, 0.0, 0.0],
            tgt: [1.0, 0.0, 0.0, 0.0, 0.0],
            dc: [0.0; 5],
            st: [[0.0; 2]; 2],
            sat: Saturator::new(),
            dly: StereoDelay::new(),
            dly_d: StereoDelay::new(),
            dly_f: StereoDelay::new(),
            ky: Ramped::new(),
            kf: Ramped::new(),
            kf_on: false,
            ex: [Ramped::new(); MAX_STAGES - 1],
            ex_n: 0,
            det: Ramped::FLAT,
            det_st: [[0.0; 2]; 2],
            env: 0.0,
            env_a: 0.0,
            env_r: 0.0,
            dyn_on: false,
            dyn_db: 0.0,
            sat_pk: 0.0,
            f0: 1000.0,
            q0: 1.0,
            amt: 1.0,
            amt_t: 1.0,
            hp: [Ramped::FLAT; 2],
            hps: [[[0.0; 2]; 2]; 2],
            lat: 0,
            en: 0.0,
            en_t: 0.0,
            en_c: 0.0,
            running: false,
            num: [0.0; 2],
            den: [0.0; 2],
            tc: 0.0,
            solo: false,
            gr: false,
            gs: Ramped::new(),
            sk: Ramped::new(),
            dly_s: StereoDelay::new(),
            dly_k: StereoDelay::new(),
        };
        b.set(cfg, true);
        b
    }

    /// New settings. `snap` jumps the smoothed values (coefficients, drive, on / off) to the targets (first call, offline use).
    pub fn set(&mut self, cfg: BandCfg, snap: bool) {
        self.cfg = cfg;
        let sr = self.sr;
        let f = cfg.freq.clamp(10.0, sr * 0.45);
        let q = cfg.q.clamp(0.1, 18.0);
        let (chain, _) = chain_coefs(cfg.kind, f, cfg.gain, q, cfg.wet, cfg.slope, sr);
        self.tgt = chain[0];
        for i in 0..MAX_STAGES - 1 {
            self.ex[i].set(chain[i + 1], snap);
        }
        self.f0 = f;
        self.q0 = q;
        self.dyn_on = cfg.dyn_on && matches!(cfg.kind, 2..=4);
        if !self.dyn_on {
            self.dyn_db = 0.0;
        }
        self.det = match cfg.kind {
            2 => eq_coef(1, f, 0.0, 0.7071, sr),
            3 => eq_coef(0, f, 0.0, 0.7071, sr),
            _ => eq_coef(6, f, 0.0, q, sr),
        };
        self.env_a = satcomp_dsp::level::one_pole(sr, (cfg.atk * 0.001).max(0.00005));
        self.env_r = satcomp_dsp::level::one_pole(sr, (cfg.rel * 0.001).max(0.001));
        let qk = (q * 2f64.powf(cfg.key_q)).clamp(0.1, 18.0);
        // key: the part of the spectrum the band acts on (low-pass for HPF / low shelf, high-pass for LPF / high shelf)
        let key = match cfg.kind {
            0 | 2 => eq_coef(1, f, 0.0, 0.7071, sr),
            1 | 3 => eq_coef(0, f, 0.0, 0.7071, sr),
            _ => eq_coef(6, f, 0.0, qk, sr),
        };
        // the key of a band-pass / notch / all-pass follows its WET
        let sk = match cfg.kind {
            0 | 2 => eq_coef(1, f, 0.0, 0.7071, sr),
            1 | 3 => eq_coef(0, f, 0.0, 0.7071, sr),
            _ => eq_coef(6, f, 0.0, q, sr),
        };
        self.sk.set(sk, snap);
        self.gs.set(chain[0], snap);
        let kw = if matches!(cfg.kind, 5..=7) { (cfg.wet * 0.01).clamp(0.0, 1.0) } else { 1.0 };
        self.ky.set([key[0] * kw, key[1] * kw, key[2] * kw, key[3], key[4]], snap);
        // a key at its own Q is only possible while the band is a single section
        self.kf_on = cfg.key_q != 0.0 && !(cfg.kind <= 1 && cfg.slope != 1);
        self.kf.set(chain_coefs(cfg.kind, f, cfg.gain, qk, cfg.wet, 1, sr).0[0], snap);
        self.amt_t = (cfg.amount.clamp(0.0, 36.0) * satcomp_dsp::level::LN10_20).exp();
        let hc = if cfg.stage == Stage::Excite { (2.0 * f).max(80.0).min(sr * 0.4) } else { (0.7 * f).max(40.0).min(sr * 0.2) };
        self.hp = [eq_coef(0, hc, 0.0, HP_Q[0], sr), eq_coef(0, hc, 0.0, HP_Q[1], sr)];
        let drive = if cfg.sat_on { cfg.drive } else { 0.0 };
        let bias = if cfg.sat_on { cfg.bias } else { 0.0 };
        let p = SatParams { shape: cfg.shape, curve: cfg.curve, drive, bias, os: cfg.os, steep: true, asym: Some(cfg.asym.clamp(0.0, 100.0)), ..SatParams::default() };
        self.sat.derive(&p, sr, snap, !snap);
        // Saturator::derive only latches SAT OUT on a snap; the target has to follow the parameter every time
        self.sat.set_out_db(if cfg.comp { -(drive * 0.01 * 36.0) } else { 0.0 });
        self.lat = self.sat.latency();
        self.en_t = if cfg.on { 1.0 } else { 0.0 };
        self.en_c = satcomp_dsp::level::one_pole(sr, EN_S);
        self.tc = satcomp_dsp::level::one_pole(sr, TRACK_S);
        if snap {
            self.cur = self.tgt;
            self.amt = self.amt_t;
            self.en = self.en_t;
        }
    }

    /// Band solo on / off (the engine sets it for the soloed band only).
    pub fn set_solo(&mut self, on: bool) {
        self.solo = on;
    }

    /// Solo sample: the band's key plus what the band does to the signal (`tick` output minus its input), so the soloed band
    /// sounds with its gain, its dynamics and its saturation (harmonics included) and nothing else.
    #[inline]
    pub fn tick_solo(&mut self, x: [f64; 2], sc: [f64; 2]) -> [f64; 2] {
        let y = self.tick(x, sc);
        self.dly_s.advance();
        self.dly_k.advance();
        let k = self.sk.run(x);
        self.dly_s.put(x);
        self.dly_k.put(k);
        let (xd, kd) = if self.lat == 0 { (x, k) } else { (self.dly_s.tap(self.lat), self.dly_k.tap(self.lat)) };
        if !self.running {
            return kd;
        }
        [kd[0] + y[0] - xd[0], kd[1] + y[1] - xd[1]]
    }

    pub fn latency(&self) -> usize {
        self.lat
    }

    /// Gain the dynamics add to the band right now, dB (negative = cut by the detector, positive = lift).
    pub fn dyn_db(&self) -> f64 {
        self.dyn_db
    }

    /// Per host block of `n` samples (at this band's rate): coefficient ramp and sleep decision.
    pub fn begin_block(&mut self, n: usize) {
        self.sat.begin_block();
        let rn = 1.0 / n.max(1) as f64;
        if self.dyn_on && self.running {
            // the gain follows the detector: re-derive the band filter at the moved gain (it ramps over the block)
            let c = self.cfg;
            let lvl = 20.0 * (self.env + 1e-9).log10();
            let sl = 1.0 - 1.0 / c.ratio.clamp(1.0, 20.0);
            let range = c.range.clamp(0.0, 36.0);
            let down = if c.dyn_mode != 1 { ((lvl - c.thres) * sl).clamp(0.0, range) } else { 0.0 };
            let up = if c.dyn_mode != 0 { ((c.thres - lvl) * sl).clamp(0.0, range) } else { 0.0 };
            self.dyn_db = up - down;
            let g = (c.gain + self.dyn_db).clamp(-36.0, 36.0);
            self.tgt = chain_coefs(c.kind, self.f0, g, self.q0, c.wet, c.slope, self.sr).0[0];
            if self.kf_on {
                let qk = (self.q0 * 2f64.powf(c.key_q)).clamp(0.1, 18.0);
                self.kf.set(chain_coefs(c.kind, self.f0, g, qk, c.wet, 1, self.sr).0[0], false);
            }
        }
        for i in 0..5 {
            self.dc[i] = (self.tgt[i] - self.cur[i]) * rn;
        }
        self.ex_n = (0..MAX_STAGES - 1).rev().find(|&i| self.ex[i].tgt != Ramped::FLAT || self.ex[i].cur != Ramped::FLAT).map_or(0, |i| i + 1);
        for i in 0..MAX_STAGES - 1 {
            let used = i < self.ex_n;
            self.ex[i].begin(rn, used);
        }
        let stg = self.cfg.stage;
        self.ky.begin(rn, matches!(stg, Stage::Resid | Stage::Excite));
        self.sk.begin(rn, self.solo);
        self.gs.begin(rn, self.gr);
        self.kf.begin(rn, matches!(stg, Stage::Delta | Stage::DeltaH) && self.kf_on);
        if (self.en - self.en_t).abs() < 1e-6 {
            self.en = self.en_t;
        }
        let was = self.running;
        self.running = self.en > 0.0 || self.en_t > 0.0;
        if self.running && !was {
            // waking from sleep: clean filter state, coefficients straight at the target
            self.st = [[0.0; 2]; 2];
            self.cur = self.tgt;
            self.dc = [0.0; 5];
            self.sat.rewarm();
            self.num = [0.0; 2];
            self.den = [0.0; 2];
            self.hps = [[[0.0; 2]; 2]; 2];
            for e in self.ex.iter_mut() {
                e.cur = e.tgt;
                e.dc = [0.0; 5];
                e.st = [[0.0; 2]; 2];
            }
        }
    }

    #[inline]
    fn shape(&mut self, key: [f64; 2]) -> [f64; 2] {
        self.sat_pk = self.sat_pk.max(key[0].abs()).max(key[1].abs());
        self.sat.tick(key, true)
    }

    /// Peak that reached the shaper since the last call (linear), then cleared.
    pub fn take_sat_pk(&mut self) -> f64 {
        std::mem::take(&mut self.sat_pk)
    }

    /// Harmonic part of the shaper output `s` against its linear reference `r` (the shaper input, delayed to line up): the
    /// slowly tracked in-phase gain `g` is taken out and the rest is high-passed. Returns (cleaned residue, g).
    #[inline]
    fn harm(&mut self, s: [f64; 2], r: [f64; 2]) -> ([f64; 2], [f64; 2]) {
        let mut g = [1.0; 2];
        let mut h = [0.0; 2];
        for c in 0..2 {
            self.num[c] += (s[c] * r[c] - self.num[c]) * self.tc;
            self.den[c] += (r[c] * r[c] - self.den[c]) * self.tc;
            g[c] = if self.den[c] > 1e-14 { (self.num[c] / self.den[c]).clamp(0.0, 2.0) } else { 1.0 };
            let mut v = s[c] - g[c] * r[c];
            for k in 0..2 {
                v = bq(&mut self.hps[k][c], &self.hp[k], v);
            }
            h[c] = v * self.amt;
        }
        (h, g)
    }


    #[inline]
    fn filt(&mut self, x: [f64; 2]) -> [f64; 2] {
        let c = self.cur;
        let mut y = [bq(&mut self.st[0], &c, x[0]), bq(&mut self.st[1], &c, x[1])];
        for i in 0..self.ex_n {
            y = self.ex[i].run(y);
        }
        y
    }

    /// The dynamics' detector: the band's key level into the envelope.
    #[inline]
    fn detect(&mut self, x: [f64; 2]) {
        if self.dyn_on {
            let d = self.det;
            let k0 = bq(&mut self.det_st[0], &d, x[0]).abs();
            let k1 = bq(&mut self.det_st[1], &d, x[1]).abs();
            let l = k0.max(k1);
            self.env += (l - self.env) * if l > self.env { self.env_a } else { self.env_r };
        }
    }

    /// GR DELTA on / off (the engine sets it for the monitored band only).
    pub fn set_gr(&mut self, on: bool) {
        self.gr = on;
    }

    /// GR DELTA sample: what the dynamics do to the signal, the band at its moved gain minus the band at its set gain (linear
    /// part only: the saturator is left out). Silent while the dynamics are off or the band is.
    #[inline]
    pub fn tick_gr(&mut self, x: [f64; 2], k: [f64; 2]) -> [f64; 2] {
        if !self.running || !self.dyn_on {
            return [0.0; 2];
        }
        for i in 0..5 {
            self.cur[i] += self.dc[i];
        }
        self.detect(if self.cfg.ext { k } else { x });
        let f = self.filt(x);
        let s = self.gs.run(x);
        [f[0] - s[0], f[1] - s[1]]
    }

    /// One sample; `sc` is the external sidechain sample (used by the detector when the band's source is EXT).
    #[inline]
    pub fn tick(&mut self, x: [f64; 2], sc: [f64; 2]) -> [f64; 2] {
        if !self.running {
            return x;
        }
        for i in 0..5 {
            self.cur[i] += self.dc[i];
        }
        self.dly.advance();
        self.dly_d.advance();
        self.dly_f.advance();
        self.amt += (self.amt_t - self.amt) * self.en_c;
        self.detect(if self.cfg.ext { sc } else { x });
        let sat = self.cfg.sat_on;
        let y = match (self.cfg.stage, sat) {
            (Stage::Off, _) | (_, false) => {
                let f = self.filt(x);
                self.dly.put(f);
                self.dly.tap(self.lat)
            }
            (Stage::Pre, _) => {
                self.dly.put(x);
                let s = self.shape(x);
                self.filt(s)
            }
            (Stage::Post, _) => {
                self.dly.put(x);
                let f = self.filt(x);
                self.shape(f)
            }
            (Stage::Delta, _) | (Stage::DeltaH, _) => {
                // the EQ stays exactly linear; the shaper only adds a cleaned harmonic residue (and, for DELTA, the tracked
                // in-band gain change of the shaper on the key delta). The key delta is the band's own filter delta, or that
                // of the same filter at the key Q.
                let f = self.filt(x);
                let kfx = if self.kf_on { self.kf.run(x) } else { f };
                self.dly.put(x);
                self.dly_f.put(f);
                let d = [kfx[0] - x[0], kfx[1] - x[1]];
                self.dly_d.put(d);
                let s = self.shape(d);
                let fd = self.dly_f.tap(self.lat);
                let dd = self.dly_d.tap(self.lat);
                let (r, g) = self.harm(s, dd);
                let a = if self.cfg.stage == Stage::Delta { g } else { [1.0; 2] };
                [fd[0] + (a[0] - 1.0) * dd[0] + r[0], fd[1] + (a[1] - 1.0) * dd[1] + r[1]]
            }
            (Stage::Resid | Stage::Excite, _) => {
                let f = self.filt(x);
                self.dly.put(x);
                self.dly_f.put(f);
                let k = self.ky.run(x);
                self.dly_d.put(k);
                let s = self.shape(k);
                let kd = self.dly_d.tap(self.lat);
                let fd = self.dly_f.tap(self.lat);
                let (r, _) = self.harm(s, kd);
                [fd[0] + r[0], fd[1] + r[1]]
            }
        };
        self.en += (self.en_t - self.en) * self.en_c;
        if self.en >= 1.0 {
            y
        } else {
            let xd = if self.lat == 0 { x } else { self.dly.tap(self.lat) };
            [xd[0] + (y[0] - xd[0]) * self.en, xd[1] + (y[1] - xd[1]) * self.en]
        }
    }
}

/// Renders a mono signal through one band (left = right in, left out), in 512-sample blocks.
pub fn render(cfg: BandCfg, sr: f64, x: &[f64]) -> Vec<f64> {
    let mut b = Band::new(sr, cfg);
    let mut out = Vec::with_capacity(x.len());
    for blk in x.chunks(512) {
        b.begin_block(blk.len());
        for &s in blk {
            out.push(b.tick([s, s], [s, s])[0]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::*;

    const SR: f64 = 48000.0;
    const N: usize = 1 << 15;
    const WARM: usize = 1 << 13;

    fn two_tone(db: f64) -> (f64, f64, Vec<f64>) {
        let (f1, f2) = (bin_freq(100.0, N, SR), bin_freq(1000.0, N, SR));
        (f1, f2, add(&sine(f1, db, N + WARM, SR), &sine(f2, db, N + WARM, SR)))
    }

    fn run(stage: Stage, x: &[f64], mut cfg: BandCfg) -> Vec<f64> {
        cfg.stage = stage;
        render(cfg, SR, x)
    }

    fn peaking_100() -> BandCfg {
        BandCfg { kind: 4, freq: 100.0, gain: 9.0, q: 1.0, ..BandCfg::default() }
    }

    #[test]
    fn drive_zero_is_the_plain_band_in_every_stage() {
        let (_, _, x) = two_tone(-12.0);
        let cfg = BandCfg { drive: 0.0, ..peaking_100() };
        let off = run(Stage::Off, &x, cfg);
        for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid] {
            let y = run(st, &x, cfg);
            let err = y.iter().zip(&off).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(err < 1e-9, "{st:?} {err}");
        }
    }

    #[test]
    fn small_signals_collapse_to_the_plain_band() {
        let (f1, f2, x) = two_tone(-70.0);
        let cfg = peaking_100();
        let off = Spec::new(&run(Stage::Off, &x, cfg), N, SR);
        for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid] {
            let s = Spec::new(&run(st, &x, cfg), N, SR);
            for f in [f1, f2] {
                // 0.5 dB: the residue high-pass turns the shaper tracker's start-up error (-75 dB) at the band frequency
                // into a small non-cancelling term
                assert!((s.db_at(f) - off.db_at(f)).abs() < 0.5, "{st:?} {f}: {} vs {}", s.db_at(f), off.db_at(f));
            }
        }
    }

    #[test]
    fn delta_with_a_flat_band_is_a_pure_delay() {
        let (_, _, x) = two_tone(-6.0);
        let cfg = BandCfg { gain: 0.0, ..peaking_100() };
        let off = run(Stage::Off, &x, cfg);
        let y = run(Stage::Delta, &x, cfg);
        let err = y.iter().zip(&off).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(err < 1e-6, "{err}");
    }

    #[test]
    fn delta_h_keeps_the_depth_of_a_cut_that_delta_fills_in() {
        // a 1 kHz notch on a 1 kHz tone: DELTA's shaper compresses the removed part, so the notch fills in; DELTA-H restores it
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -12.0, N + WARM, SR);
        let cfg = BandCfg { kind: 7, freq: 1000.0, q: 2.0, ..BandCfg::default() };
        let at = |st| Spec::new(&run(st, &x, cfg), N, SR).db_at(f);
        let (off, delta, dh) = (at(Stage::Off), at(Stage::Delta), at(Stage::DeltaH));
        assert!(delta > off + 15.0, "off {off} delta {delta}");
        assert!(dh < off + 15.0 && dh < delta - 15.0, "off {off} delta {delta} delta-h {dh}");
    }

    #[test]
    fn delta_h_still_adds_harmonics() {
        let (f1, _, x) = two_tone(-12.0);
        let cfg = peaking_100();
        let h3 = Spec::new(&run(Stage::DeltaH, &x, cfg), N, SR).db_at(3.0 * f1);
        let off = Spec::new(&run(Stage::Off, &x, cfg), N, SR).db_at(3.0 * f1);
        assert!(h3 > off + 40.0, "{h3} vs {off}");
    }

    #[test]
    fn only_delta_keeps_the_distortion_inside_the_band() {
        // a 100 Hz band: the 1 kHz tone's 3rd harmonic (3 kHz) is generated by a full-band saturator, not by the delta
        let (_, f2, x) = two_tone(-12.0);
        let cfg = peaking_100();
        let h3 = |st| Spec::new(&run(st, &x, cfg), N, SR).db_at(3.0 * f2);
        let (pre, post, delta) = (h3(Stage::Pre), h3(Stage::Post), h3(Stage::Delta));
        assert!(delta < pre - 20.0 && delta < post - 20.0, "pre {pre} post {post} delta {delta}");
    }

    #[test]
    fn resid_saturates_a_flat_band_delta_does_not() {
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -12.0, N + WARM, SR);
        let cfg = BandCfg { kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, ..BandCfg::default() };
        let h3 = |st| Spec::new(&run(st, &x, cfg), N, SR).db_at(3.0 * f);
        let off = h3(Stage::Off);
        assert!(h3(Stage::DeltaH) < off + 10.0, "delta-h {}", h3(Stage::DeltaH));
        assert!(h3(Stage::Resid) > off + 40.0, "resid {}", h3(Stage::Resid));
    }

    #[test]
    fn residue_stages_stay_quiet_below_the_band() {
        // a biased shaper makes DC and sub-bass; nothing below the clean-up corner may come out of the residue stages
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -6.0, N + WARM, SR);
        let cfg = BandCfg { kind: 4, freq: 1000.0, gain: 9.0, q: 1.0, drive: 80.0, bias: 60.0, ..BandCfg::default() };
        let sub = bin_freq(20.0, N, SR);
        for st in [Stage::Delta, Stage::DeltaH, Stage::Resid] {
            let s = Spec::new(&run(st, &x, cfg), N, SR);
            assert!(s.db_at(sub) < s.db_at(f) - 60.0, "{st:?}: 20 Hz {} vs tone {}", s.db_at(sub), s.db_at(f));
        }
    }

    #[test]
    fn amount_scales_the_harmonics_only() {
        let (f1, _, x) = two_tone(-12.0);
        let base = peaking_100();
        let h3 = |a: f64| Spec::new(&run(Stage::DeltaH, &x, BandCfg { amount: a, ..base }), N, SR).db_at(3.0 * f1);
        let f_at = |a: f64| Spec::new(&run(Stage::DeltaH, &x, BandCfg { amount: a, ..base }), N, SR).db_at(f1);
        assert!((h3(12.0) - h3(0.0) - 12.0).abs() < 0.5, "{} {}", h3(12.0), h3(0.0));
        // the fundamental moves a little: the residue also carries the two-tone intermod modulation of its gain
        assert!((f_at(12.0) - f_at(0.0)).abs() < 1.0, "{} {}", f_at(12.0), f_at(0.0));
    }

    #[test]
    fn wet_scales_the_curve_of_a_notch_and_flattens_an_all_pass() {
        let f = bin_freq(1000.0, N, SR);
        let cfg = |kind: u8, wet: f64| BandCfg { kind, freq: 1000.0, q: 2.0, wet, drive: 0.0, ..BandCfg::default() };
        let at = |kind: u8, wet: f64| {
            let x = sine(f, -12.0, N + WARM, SR);
            let sp = Spec::new(&run(Stage::Off, &x, cfg(kind, wet)), N, SR);
            sp.db_at(f)
        };
        let ref_db = at(4, 100.0); // a 0 dB bell is flat: the level of the tone
        let full = at(7, 100.0) - ref_db;
        let half = at(7, 50.0) - ref_db;
        let none = at(7, 0.0) - ref_db;
        assert!(full < -40.0, "full notch {full}");
        assert!((half - (-6.0)).abs() < 1.0, "half notch {half}");
        assert!(none.abs() < 0.1, "wet 0 {none}");
        // an all-pass at WET 100 % keeps the level; at 50 % it still notches near its phase crossover
        assert!(at(5, 100.0) - ref_db > -0.1);
        assert!(at(5, 50.0) - ref_db < -6.0);
    }

    #[test]
    fn steeper_cut_slopes_attenuate_more_an_octave_below_the_corner() {
        let f = bin_freq(250.0, N, SR);
        let x = sine(f, -12.0, N + WARM, SR);
        let at = |slope: u8| {
            let cfg = BandCfg { kind: 0, freq: 1000.0, q: 0.7071, slope, drive: 0.0, ..BandCfg::default() };
            Spec::new(&run(Stage::Off, &x, cfg), N, SR).db_at(f)
        };
        let (a, b, c, d) = (at(0), at(1), at(2), at(3));
        assert!(a > b && b > c && c > d, "{a} {b} {c} {d}");
        // two octaves below the corner a 24 dB/oct cut is roughly 48 dB down, a 6 dB/oct one 12 dB
        assert!(a - d > 35.0, "{a} {d}");
    }

    #[test]
    fn dynamic_gain_moves_down_above_and_up_below_the_threshold() {
        let f = bin_freq(1000.0, N, SR);
        let gain_at = |db: f64, gain: f64, mode: u8| {
            let cfg = BandCfg { kind: 4, freq: 1000.0, gain, q: 1.0, drive: 0.0, dyn_on: true, dyn_mode: mode, thres: -30.0, ratio: 10.0, atk: 2.0, rel: 100.0, range: 12.0, ..BandCfg::default() };
            let x = sine(f, db, N + WARM, SR);
            Spec::new(&run(Stage::Off, &x, cfg), N, SR).db_at(f) - db
        };
        // downward: a +12 dB bell is full size for a quiet tone and squashed to ~0 dB for a loud one
        let (q, l) = (gain_at(-60.0, 12.0, 0), gain_at(-10.0, 12.0, 0));
        assert!(q > 11.0 && l < 3.0, "down quiet {q} loud {l}");
        // upward: a flat bell lifts a quiet tone by the range and leaves a loud one alone
        let (q, l) = (gain_at(-60.0, 0.0, 1), gain_at(-10.0, 0.0, 1));
        assert!(q > 10.0 && l.abs() < 1.0, "up quiet {q} loud {l}");
        // off: the static bell
        let cfg = BandCfg { kind: 4, freq: 1000.0, gain: 12.0, q: 1.0, drive: 0.0, dyn_on: false, ..BandCfg::default() };
        let x = sine(f, -10.0, N + WARM, SR);
        let st = Spec::new(&run(Stage::Off, &x, cfg), N, SR).db_at(f) + 10.0;
        assert!((st - 12.0).abs() < 0.3, "static {st}");
    }

    #[test]
    fn key_q_offset_changes_the_key_but_not_the_eq() {
        let (f1, f2, x) = two_tone(-12.0);
        let base = BandCfg { drive: 60.0, ..peaking_100() };
        let wide = BandCfg { key_q: -3.0, ..base };
        let (a, b) = (Spec::new(&run(Stage::DeltaH, &x, base), N, SR), Spec::new(&run(Stage::DeltaH, &x, wide), N, SR));
        // the linear EQ is the same at the tones; the harmonics differ
        assert!((a.db_at(f1) - b.db_at(f1)).abs() < 0.5 && (a.db_at(f2) - b.db_at(f2)).abs() < 0.5);
        assert!((a.db_at(3.0 * f1) - b.db_at(3.0 * f1)).abs() > 0.5);
    }

    #[test]
    fn excite_keeps_only_what_lies_above_twice_the_band() {
        // two tones at 1000 / 1300 Hz through a 1 kHz band: the 3rd-order product at 700 Hz is below the band; RESID passes
        // it (corner 700 Hz), EXCITE (corner 2 kHz) does not, while the harmonics above 2 kHz stay
        let (f1, f2) = (bin_freq(1000.0, N, SR), bin_freq(1300.0, N, SR));
        let x = add(&sine(f1, -12.0, N + WARM, SR), &sine(f2, -12.0, N + WARM, SR));
        let cfg = BandCfg { kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, drive: 70.0, ..BandCfg::default() };
        let im = bin_freq(700.0, N, SR);
        let r = Spec::new(&run(Stage::Resid, &x, cfg), N, SR);
        let e = Spec::new(&run(Stage::Excite, &x, cfg), N, SR);
        assert!(e.db_at(im) < r.db_at(im) - 20.0, "700 Hz: resid {} excite {}", r.db_at(im), e.db_at(im));
        let h = bin_freq(3900.0, N, SR);
        assert!(e.db_at(h) > r.db_at(h) - 3.0, "3.9 kHz: resid {} excite {}", r.db_at(h), e.db_at(h));
    }

    #[test]
    fn asym_zero_removes_the_even_harmonic_of_a_lopsided_shaper() {
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -6.0, N + WARM, SR);
        let base = BandCfg { kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, drive: 60.0, bias: 0.0, shape: 0, ..BandCfg::default() };
        let h2 = |a: f64| Spec::new(&run(Stage::Post, &x, BandCfg { asym: a, ..base }), N, SR).db_at(2.0 * f);
        assert!(h2(0.0) < h2(100.0) - 15.0, "asym 0 {} asym 100 {}", h2(0.0), h2(100.0));
    }

    #[test]
    fn a_drawn_curve_is_the_shaper_of_the_custom_slot() {
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -12.0, N + WARM, SR);
        let base = BandCfg { kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, drive: 10.0, shape: satcomp_dsp::shapers::CUSTOM, ..BandCfg::default() };
        let h3 = |c: Curve| Spec::new(&run(Stage::Post, &x, BandCfg { curve: c, ..base }), N, SR).db_at(3.0 * f);
        let lin = h3(Curve::linear());
        let s = h3(Curve::from_points(&[(-1.0, -1.0), (-0.2, -0.9), (0.2, 0.9), (1.0, 1.0)]));
        assert!(s > lin + 30.0, "linear {lin} stepped {s}");
    }
}
