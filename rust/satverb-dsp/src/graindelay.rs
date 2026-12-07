//! GRAIN DELAY (spec 22.4, the DELAY family): VAPORIZE's grain engine as a delay, about timing only (no pitch). Grains
//! read the input TIME back (SYNC or FREE), SIZE long, DENSITY per second, scattered around TIME by SPRAY; REVERSE plays a
//! share backwards; SPREAD pans them. FEEDBACK writes the grains back into the buffer through the band (the repeats
//! darken / thin), so each pass is grained again. STACK puts a second grain delay after the first, its TIME the first's
//! times RATIO (a dotted or triplet stack), with the same grain settings and feedback.

use crate::filter::{Band, BandFilter};
use crate::grains::{GrainSet, Grains, BUF_S, RATE_PER_GRAIN};
use crate::module::{frz_g, Ctx};

pub const RATIO_NAMES: [&str; 9] = ["1/4", "1/3", "1/2", "2/3", "3/4", "3/2", "2", "3", "4"];
const RATIOS: [f64; 9] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.5, 2.0, 3.0, 4.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrainDelayParams {
    pub sync: bool,
    pub time_ms: f64,
    pub div: usize,
    /// 0..1 = 10 .. 500 ms grains
    pub size: f64,
    /// 0..1 = 2 .. 100 grains/s
    pub density: f64,
    pub spray: f64,
    /// 0..1.1
    pub feedback: f64,
    pub reverse: f64,
    pub spread: f64,
    pub stack: bool,
    /// RATIO_NAMES index
    pub ratio: u8,
    pub band: Band,
}

impl Default for GrainDelayParams {
    fn default() -> Self {
        Self { sync: true, time_ms: 375.0, div: 7, size: 0.45, density: 0.55, spray: 0.15, feedback: 0.4, reverse: 0.0, spread: 0.6, stack: false, ratio: 5, band: Band { freq: 1500.0, bw: 0.85 } }
    }
}

impl GrainDelayParams {
    pub fn size_s(&self) -> f64 {
        0.01 * 50f64.powf(self.size.clamp(0.0, 1.0))
    }

    pub fn density_hz(&self) -> f64 {
        2.0 * 50f64.powf(self.density.clamp(0.0, 1.0))
    }

    pub fn ratio_f(&self) -> f64 {
        RATIOS[(self.ratio as usize).min(RATIOS.len() - 1)]
    }
}

struct Unit {
    g: Box<Grains>,
    gs: GrainSet,
    band: BandFilter,
    last: [f64; 2],
}

impl Unit {
    fn new(sr: f64, seed: u64) -> Self {
        let mut g = Box::new(Grains::new(sr, seed));
        g.fill();
        Self { g, gs: GrainSet::default(), band: BandFilter::default(), last: [0.0; 2] }
    }

    fn clear(&mut self) {
        self.g.clear();
        self.g.fill();
        self.band.clear();
        self.last = [0.0; 2];
    }

    fn set(&mut self, p: &GrainDelayParams, time_s: f64, sr: f64) {
        let len = p.size_s();
        self.gs = GrainSet {
            shape: 0,
            density: p.density_hz(),
            len,
            len_rand: 0.15,
            rev: p.reverse.clamp(0.0, 1.0),
            // the grain is centred on TIME (its middle plays TIME after the input)
            pos: (time_s + 0.5 * len).min(BUF_S - 0.2),
            pos_rand: p.spray.clamp(0.0, 1.0) * 0.5,
            pan: 0.0,
            pan_rand: p.spread.clamp(0.0, 1.0),
            rand_rate: RATE_PER_GRAIN,
            jitter: 0.3,
            ..GrainSet::default()
        };
        self.band.set(&p.band, true, sr);
    }

    #[inline]
    fn tick(&mut self, x: [f64; 2], fb: f64, frz: f64) -> [f64; 2] {
        let w = [x[0] * (1.0 - frz) + self.last[0] * fb, x[1] * (1.0 - frz) + self.last[1] * fb];
        let y = self.g.tick(w, true, &self.gs);
        self.last = self.band.tick(y);
        // past 100 % the repeats would grow: a soft ceiling holds them
        for v in self.last.iter_mut() {
            *v = v.clamp(-4.0, 4.0);
            *v -= *v * *v * *v / 48.0;
        }
        y
    }
}

pub struct GrainDelay {
    sr: f64,
    a: Unit,
    b: Unit,
    p: GrainDelayParams,
    fb: f64,
    frz_tg: f64,
}

impl GrainDelay {
    pub fn new(sr: f64) -> Self {
        let mut d = Self { sr, a: Unit::new(sr, 61), b: Unit::new(sr, 67), p: GrainDelayParams::default(), fb: 0.0, frz_tg: 1.0 };
        d.set(&GrainDelayParams::default(), &Ctx::new(sr));
        d
    }

    pub fn clear(&mut self) {
        self.a.clear();
        self.b.clear();
    }

    /// TIME, s (and the stacked unit's).
    pub fn times(p: &GrainDelayParams, ctx: &Ctx) -> (f64, f64) {
        let t = (ctx.time_ms(p.sync, p.time_ms, p.div) * 0.001).clamp(0.002, 2.5);
        (t, (t * p.ratio_f()).clamp(0.002, 3.5))
    }

    pub fn set(&mut self, p: &GrainDelayParams, ctx: &Ctx) {
        let (ta, tb) = Self::times(p, ctx);
        self.a.set(p, ta, self.sr);
        self.b.set(p, tb, self.sr);
        if p.stack && !self.p.stack {
            self.b.clear();
        }
        self.p = *p;
        self.fb = p.feedback.clamp(0.0, 1.1);
        self.frz_tg = ctx.frz_tg;
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let fb = frz_g(self.fb, frz, self.frz_tg);
        let y = self.a.tick(x, fb, frz);
        if self.p.stack {
            // the second unit takes the first's grains and adds its own repeats; both heard
            let z = self.b.tick(y, fb, frz);
            [0.7 * (y[0] + z[0]), 0.7 * (y[1] + z[1])]
        } else {
            y
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_grains_arrive_around_time_and_feedback_repeats() {
        let sr = 48000.0;
        let ctx = Ctx::new(sr);
        let p = GrainDelayParams { sync: false, time_ms: 250.0, spray: 0.0, size: 0.3, density: 0.8, feedback: 0.6, ..GrainDelayParams::default() };
        let mut d = GrainDelay::new(sr);
        d.set(&p, &ctx);
        // a 50 ms burst
        let mut r = crate::blocks::Rng::new(3);
        let y: Vec<f64> = (0..sr as usize).map(|i| d.tick(if i < 2400 { [r.next() * 0.5; 2] } else { [0.0; 2] }, 0.0)[0]).collect();
        let e = |a: f64, b: f64| y[(a * sr) as usize..(b * sr) as usize].iter().map(|v| v * v).sum::<f64>();
        assert!(e(0.0, 0.15) < 1e-6 * e(0.2, 0.35).max(1e-12) + 1e-9, "nothing before TIME");
        assert!(e(0.2, 0.35) > 1e-3, "grains around TIME: {}", e(0.2, 0.35));
        assert!(e(0.45, 0.6) > 1e-5, "a repeat: {}", e(0.45, 0.6));
        assert!(y.iter().all(|v| v.is_finite()));
    }
}
