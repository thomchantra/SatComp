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
//! Four more arrangements, all added in the SatEQ prototype pass (see the stage docs on `Stage`): Resid, Emph, Curve. Every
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
    /// +12 dB band emphasis > shaper > inverse emphasis > band filter: the band is driven harder, the net response stays the EQ
    Emph,
    /// like Resid, but the residue is injected before the band filter, so the band's own curve scales the harmonics
    Curve,
}

pub const STAGES: [Stage; 8] = [Stage::Off, Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid, Stage::Emph, Stage::Curve];

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Off => "OFF",
            Stage::Pre => "PRE",
            Stage::Post => "POST",
            Stage::Delta => "DELTA",
            Stage::DeltaH => "DELTA-H",
            Stage::Resid => "RESID",
            Stage::Emph => "EMPH",
            Stage::Curve => "CURVE",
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
    /// oversampling inside the band's saturator: 0 off, 1 x2, 2 x4. The engine oversamples the whole chain instead and
    /// leaves this at 0.
    pub os: i32,
    /// cancel the drive pre-gain with SAT OUT so the small-signal gain is 1
    pub comp: bool,
}

impl Default for BandCfg {
    fn default() -> Self {
        Self { on: true, kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, stage: Stage::Off, sat_on: true, shape: 1, drive: 20.0, bias: 0.0, os: 2, comp: true }
    }
}

/// Averaging time of the DELTA-H gain tracker, seconds.
const TRACK_S: f64 = 0.06;
/// Crossfade time of the band on / off switch, seconds.
const EN_S: f64 = 0.01;

/// Emphasis amount of `Stage::Emph`, dB.
const EMPH_DB: f64 = 12.0;
/// Harmonic clean-up high-pass: Butterworth 4th order as two biquads.
const HP_Q: [f64; 2] = [0.5412, 1.3066];

/// A biquad whose coefficients ramp linearly over each host block (like the band filter), with its own stereo state.
#[derive(Clone, Copy)]
struct Ramped {
    cur: Coef,
    tgt: Coef,
    dc: Coef,
    st: [[f64; 2]; 2],
}

impl Ramped {
    const FLAT: Coef = [1.0, 0.0, 0.0, 0.0, 0.0];
    fn new() -> Self {
        Self { cur: Self::FLAT, tgt: Self::FLAT, dc: [0.0; 5], st: [[0.0; 2]; 2] }
    }
    fn set(&mut self, c: Coef, snap: bool) {
        self.tgt = c;
        if snap {
            self.cur = c;
        }
    }
    fn begin(&mut self, rn: f64, used: bool) {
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
    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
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
    /// band key (Resid / Curve), emphasis and its inverse (Emph)
    ky: Ramped,
    em: Ramped,
    ei: Ramped,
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
            em: Ramped::new(),
            ei: Ramped::new(),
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
        self.tgt = eq_coef(cfg.kind, f, cfg.gain, q, sr);
        // key: the part of the spectrum the band acts on (low-pass for HPF / low shelf, high-pass for LPF / high shelf)
        let key = match cfg.kind {
            0 | 2 => eq_coef(1, f, 0.0, 0.7071, sr),
            1 | 3 => eq_coef(0, f, 0.0, 0.7071, sr),
            _ => eq_coef(6, f, 0.0, q, sr),
        };
        self.ky.set(key, snap);
        let ek = match cfg.kind {
            0 | 2 => 2,
            1 | 3 => 3,
            _ => 4,
        };
        self.em.set(eq_coef(ek, f, EMPH_DB, q, sr), snap);
        self.ei.set(eq_coef(ek, f, -EMPH_DB, q, sr), snap);
        let hc = (0.7 * f).max(40.0).min(sr * 0.2);
        self.hp = [eq_coef(0, hc, 0.0, HP_Q[0], sr), eq_coef(0, hc, 0.0, HP_Q[1], sr)];
        let drive = if cfg.sat_on { cfg.drive } else { 0.0 };
        let bias = if cfg.sat_on { cfg.bias } else { 0.0 };
        let p = SatParams { shape: cfg.shape, drive, bias, os: cfg.os, steep: true, ..SatParams::default() };
        self.sat.derive(&p, sr, snap, !snap);
        // Saturator::derive only latches SAT OUT on a snap; the target has to follow the parameter every time
        self.sat.set_out_db(if cfg.comp { -(drive * 0.01 * 36.0) } else { 0.0 });
        self.lat = self.sat.latency();
        self.en_t = if cfg.on { 1.0 } else { 0.0 };
        self.en_c = satcomp_dsp::level::one_pole(sr, EN_S);
        self.tc = satcomp_dsp::level::one_pole(sr, TRACK_S);
        if snap {
            self.cur = self.tgt;
            self.en = self.en_t;
        }
    }

    pub fn latency(&self) -> usize {
        self.lat
    }

    /// Per host block of `n` samples (at this band's rate): coefficient ramp and sleep decision.
    pub fn begin_block(&mut self, n: usize) {
        self.sat.begin_block();
        let rn = 1.0 / n.max(1) as f64;
        for i in 0..5 {
            self.dc[i] = (self.tgt[i] - self.cur[i]) * rn;
        }
        let stg = self.cfg.stage;
        self.ky.begin(rn, matches!(stg, Stage::Resid | Stage::Curve));
        self.em.begin(rn, stg == Stage::Emph);
        self.ei.begin(rn, stg == Stage::Emph);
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
        }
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
            h[c] = v;
        }
        (h, g)
    }

    #[inline]
    fn filt(&mut self, x: [f64; 2]) -> [f64; 2] {
        let c = self.cur;
        [bq(&mut self.st[0], &c, x[0]), bq(&mut self.st[1], &c, x[1])]
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.running {
            return x;
        }
        for i in 0..5 {
            self.cur[i] += self.dc[i];
        }
        self.dly.advance();
        self.dly_d.advance();
        self.dly_f.advance();
        let sat = self.cfg.sat_on;
        let y = match (self.cfg.stage, sat) {
            (Stage::Off, _) | (_, false) => {
                let f = self.filt(x);
                self.dly.put(f);
                self.dly.tap(self.lat)
            }
            (Stage::Pre, _) => {
                self.dly.put(x);
                let s = self.sat.tick(x, true);
                self.filt(s)
            }
            (Stage::Post, _) => {
                self.dly.put(x);
                let f = self.filt(x);
                self.sat.tick(f, true)
            }
            (Stage::Delta, _) | (Stage::DeltaH, _) => {
                // the EQ stays exactly linear; the shaper only adds a cleaned harmonic residue (and, for DELTA, the tracked
                // in-band gain change of the shaper on the band's contribution)
                let f = self.filt(x);
                self.dly.put(x);
                let d = [f[0] - x[0], f[1] - x[1]];
                self.dly_d.put(d);
                let s = self.sat.tick(d, true);
                let xd = self.dly.tap(self.lat);
                let dd = self.dly_d.tap(self.lat);
                let (r, g) = self.harm(s, dd);
                let a = if self.cfg.stage == Stage::Delta { g } else { [1.0; 2] };
                [xd[0] + a[0] * dd[0] + r[0], xd[1] + a[1] * dd[1] + r[1]]
            }
            (Stage::Resid, _) => {
                let f = self.filt(x);
                self.dly.put(x);
                self.dly_f.put(f);
                let k = self.ky.run(x);
                self.dly_d.put(k);
                let s = self.sat.tick(k, true);
                let kd = self.dly_d.tap(self.lat);
                let fd = self.dly_f.tap(self.lat);
                let (r, _) = self.harm(s, kd);
                [fd[0] + r[0], fd[1] + r[1]]
            }
            (Stage::Curve, _) => {
                self.dly.put(x);
                let k = self.ky.run(x);
                self.dly_d.put(k);
                let s = self.sat.tick(k, true);
                let kd = self.dly_d.tap(self.lat);
                let xd = self.dly.tap(self.lat);
                let (r, _) = self.harm(s, kd);
                self.filt([xd[0] + r[0], xd[1] + r[1]])
            }
            (Stage::Emph, _) => {
                self.dly.put(x);
                let e = self.em.run(x);
                let s = self.sat.tick(e, true);
                let u = self.ei.run(s);
                self.filt(u)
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
            out.push(b.tick([s, s])[0]);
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
        for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid, Stage::Emph, Stage::Curve] {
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
        for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid, Stage::Emph, Stage::Curve] {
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
    fn resid_and_curve_saturate_a_flat_band_delta_does_not() {
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -12.0, N + WARM, SR);
        let cfg = BandCfg { kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, ..BandCfg::default() };
        let h3 = |st| Spec::new(&run(st, &x, cfg), N, SR).db_at(3.0 * f);
        let off = h3(Stage::Off);
        assert!(h3(Stage::DeltaH) < off + 10.0, "delta-h {}", h3(Stage::DeltaH));
        assert!(h3(Stage::Resid) > off + 40.0, "resid {}", h3(Stage::Resid));
        assert!(h3(Stage::Curve) > off + 40.0, "curve {}", h3(Stage::Curve));
        assert!(h3(Stage::Emph) > off + 40.0, "emph {}", h3(Stage::Emph));
    }

    #[test]
    fn residue_stages_stay_quiet_below_the_band() {
        // a biased shaper makes DC and sub-bass; nothing below the clean-up corner may come out of the residue stages
        let f = bin_freq(1000.0, N, SR);
        let x = sine(f, -6.0, N + WARM, SR);
        let cfg = BandCfg { kind: 4, freq: 1000.0, gain: 9.0, q: 1.0, drive: 80.0, bias: 60.0, ..BandCfg::default() };
        let sub = bin_freq(20.0, N, SR);
        for st in [Stage::Delta, Stage::DeltaH, Stage::Resid, Stage::Curve] {
            let s = Spec::new(&run(st, &x, cfg), N, SR);
            assert!(s.db_at(sub) < s.db_at(f) - 60.0, "{st:?}: 20 Hz {} vs tone {}", s.db_at(sub), s.db_at(f));
        }
    }
}
