//! One EQ band with a saturator in one of four arrangements, for the saturation-stage audit.
//!
//! ```text
//! Off    x > FILTER                                      > y        (plain band, aligned to the other modes)
//! Pre    x > SAT > FILTER                                > y        drive does not follow the band gain
//! Post   x > FILTER > SAT                                > y        drive follows the band gain (console style)
//! Delta  x > FILTER > (- x) > SAT > (+ x)                > y        only the band's own contribution is shaped
//! ```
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
}

pub const STAGES: [Stage; 4] = [Stage::Off, Stage::Pre, Stage::Post, Stage::Delta];

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Off => "OFF",
            Stage::Pre => "PRE",
            Stage::Post => "POST",
            Stage::Delta => "DELTA",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BandCfg {
    /// 0 HPF, 1 LPF, 2 low shelf, 3 high shelf, 4 bell, 5 all-pass, 6 band-pass, 7 notch
    pub kind: u8,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
    pub stage: Stage,
    /// shaper index (`satcomp_dsp::shapers::SHAPER_NAMES`)
    pub shape: i32,
    /// 0..100 %
    pub drive: f64,
    pub bias: f64,
    /// oversampling: 0 off, 1 x2, 2 x4
    pub os: i32,
    /// cancel the drive pre-gain with SAT OUT so the small-signal gain is 1
    pub comp: bool,
}

impl Default for BandCfg {
    fn default() -> Self {
        Self { kind: 4, freq: 1000.0, gain: 0.0, q: 1.0, stage: Stage::Off, shape: 1, drive: 20.0, bias: 0.0, os: 2, comp: true }
    }
}

pub struct Band {
    cfg: BandCfg,
    coef: Coef,
    st: [[f64; 2]; 2],
    sat: Saturator,
    dly: StereoDelay<256>,
    lat: usize,
}

impl Band {
    pub fn new(sr: f64, cfg: BandCfg) -> Self {
        let mut sat = Saturator::new();
        let out_db = if cfg.comp { -(cfg.drive * 0.01 * 36.0) } else { 0.0 };
        let p = SatParams { shape: cfg.shape, drive: cfg.drive, bias: cfg.bias, os: cfg.os, out_db, steep: true, ..SatParams::default() };
        sat.derive(&p, sr, true, false);
        let lat = sat.latency();
        Self { cfg, coef: eq_coef(cfg.kind, cfg.freq, cfg.gain, cfg.q, sr), st: [[0.0; 2]; 2], sat, dly: StereoDelay::new(), lat }
    }

    pub fn latency(&self) -> usize {
        self.lat
    }

    pub fn begin_block(&mut self) {
        self.sat.begin_block();
    }

    #[inline]
    fn filt(&mut self, x: [f64; 2]) -> [f64; 2] {
        [bq(&mut self.st[0], &self.coef, x[0]), bq(&mut self.st[1], &self.coef, x[1])]
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.dly.advance();
        match self.cfg.stage {
            Stage::Off => {
                let f = self.filt(x);
                self.dly.put(f);
                self.dly.tap(self.lat)
            }
            Stage::Pre => {
                let s = self.sat.tick(x, false);
                self.filt(s)
            }
            Stage::Post => {
                let f = self.filt(x);
                self.sat.tick(f, false)
            }
            Stage::Delta => {
                let f = self.filt(x);
                self.dly.put(x);
                let d = [f[0] - x[0], f[1] - x[1]];
                let s = self.sat.tick(d, false);
                let xd = self.dly.tap(self.lat);
                [xd[0] + s[0], xd[1] + s[1]]
            }
        }
    }
}

/// Renders a mono signal through one band (left = right in, left out), in 512-sample blocks.
pub fn render(cfg: BandCfg, sr: f64, x: &[f64]) -> Vec<f64> {
    let mut b = Band::new(sr, cfg);
    let mut out = Vec::with_capacity(x.len());
    for blk in x.chunks(512) {
        b.begin_block();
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
        for st in [Stage::Pre, Stage::Post, Stage::Delta] {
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
        for st in [Stage::Pre, Stage::Post, Stage::Delta] {
            let s = Spec::new(&run(st, &x, cfg), N, SR);
            for f in [f1, f2] {
                assert!((s.db_at(f) - off.db_at(f)).abs() < 0.1, "{st:?} {f}: {} vs {}", s.db_at(f), off.db_at(f));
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
    fn only_delta_keeps_the_distortion_inside_the_band() {
        // a 100 Hz band: the 1 kHz tone's 3rd harmonic (3 kHz) is generated by a full-band saturator, not by the delta
        let (_, f2, x) = two_tone(-12.0);
        let cfg = peaking_100();
        let h3 = |st| Spec::new(&run(st, &x, cfg), N, SR).db_at(3.0 * f2);
        let (pre, post, delta) = (h3(Stage::Pre), h3(Stage::Post), h3(Stage::Delta));
        assert!(delta < pre - 20.0 && delta < post - 20.0, "pre {pre} post {post} delta {delta}");
    }
}
