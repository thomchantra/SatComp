//! BOUNCE (spec 22.4, the DELAY family): echoes spaced like a ball coming to rest. The first hit comes DROP after the
//! input, every next gap is the last one times the ELASTICITY ratio (t_n = t_0 r^n summed: an exponential curve), and each
//! hit is quieter by the same ratio (the impact speed falls with the bounce height). STIFF sets the tone of a hit: a hard
//! ball clicks bright every time, a rubber one thuds darker and duller as it slows. SPREAD throws the hits across the
//! stereo field (alternating sides), JITTER roughens the timing (an uneven floor). The band filters the whole train.
//!
//! The input is summed to mono into one line; every hit is a tap with its own gain, one-pole tone and pan.

use crate::blocks::{coef, Line, OnePole, Rng};
use crate::filter::{Band, BandFilter};
use crate::module::Ctx;

/// The most hits, and the longest train (s).
pub const MAX_HITS: usize = 48;
/// the line: 5.4 s fits 2^18 samples at 48 kHz (`Line` rounds up to a power of two; 6 s took twice that)
const MAX_S: f64 = 5.4;
/// The train stops once a gap falls under this (s): the ball rests.
const MIN_GAP_S: f64 = 0.0015;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BounceParams {
    /// SYNC (the first drop on a division) or FREE ms
    pub sync: bool,
    pub drop_ms: f64,
    pub div: usize,
    /// 0..1 = a ratio 0.3 .. 0.95 per bounce
    pub elastic: f64,
    /// 2..48
    pub hits: usize,
    /// 0 rubber .. 1 hard
    pub stiff: f64,
    pub spread: f64,
    pub jitter: f64,
    pub band: Band,
}

impl Default for BounceParams {
    fn default() -> Self {
        Self { sync: false, drop_ms: 300.0, div: 7, elastic: 0.6, hits: 24, stiff: 0.5, spread: 0.5, jitter: 0.0, band: Band { freq: 2000.0, bw: 1.0 } }
    }
}

impl BounceParams {
    /// The bounce ratio.
    pub fn ratio(&self) -> f64 {
        0.3 + 0.65 * self.elastic.clamp(0.0, 1.0)
    }

    /// The hit times (s from the input), for the editor: `out` filled, the count returned.
    pub fn hit_times(&self, drop_s: f64, out: &mut [f64; MAX_HITS]) -> usize {
        let r = self.ratio();
        let (mut t, mut gap, mut n) = (0.0, drop_s.max(0.001), 0);
        while n < self.hits.clamp(2, MAX_HITS) && gap >= MIN_GAP_S {
            t += gap;
            if t > MAX_S {
                break;
            }
            out[n] = t;
            n += 1;
            gap *= r;
        }
        n
    }
}

#[derive(Clone, Copy, Default)]
struct Hit {
    d: f64,
    g: f64,
    a: f64,
    pl: f64,
    pr: f64,
}

pub struct Bounce {
    sr: f64,
    line: Line,
    hits: [Hit; MAX_HITS],
    n: usize,
    tone: [OnePole; MAX_HITS],
    band: BandFilter,
    /// the drop time the hits were laid out for (s) and the parameters
    p: BounceParams,
    drop_s: f64,
}

impl Bounce {
    pub fn new(sr: f64) -> Self {
        let mut b = Self {
            sr,
            line: Line::new((MAX_S * sr) as usize + 8),
            hits: [Hit::default(); MAX_HITS],
            n: 0,
            tone: [OnePole::default(); MAX_HITS],
            band: BandFilter::default(),
            p: BounceParams::default(),
            drop_s: 0.0,
        };
        b.set(&BounceParams::default(), &Ctx::new(sr));
        b
    }

    pub fn clear(&mut self) {
        self.line.clear();
        self.tone.iter_mut().for_each(|t| t.reset());
        self.band.clear();
    }

    /// The first drop, s.
    pub fn drop_s(p: &BounceParams, ctx: &Ctx) -> f64 {
        (ctx.time_ms(p.sync, p.drop_ms, p.div) * 0.001).clamp(0.005, 3.0)
    }

    pub fn set(&mut self, p: &BounceParams, ctx: &Ctx) {
        let sr = self.sr;
        let drop_s = Self::drop_s(p, ctx);
        self.band.set(&p.band, false, sr);
        if *p == self.p && drop_s == self.drop_s && self.n > 0 {
            return;
        }
        self.p = *p;
        self.drop_s = drop_s;
        let mut t = [0.0; MAX_HITS];
        let n = p.hit_times(drop_s, &mut t);
        let r = p.ratio();
        let stiff = p.stiff.clamp(0.0, 1.0);
        let spread = p.spread.clamp(0.0, 1.0);
        let jit = p.jitter.clamp(0.0, 1.0);
        // the same jitter / pan draws for the same settings (no re-roll while a knob is still)
        let mut rng = Rng::new(77);
        let mut e = 0.0;
        for (k, h) in self.hits.iter_mut().enumerate().take(n) {
            let v = r.powi(k as i32);
            let gap = if k == 0 { t[0] } else { t[k] - t[k - 1] };
            let tj = t[k] + jit * 0.35 * gap * rng.next();
            // hard: bright at every speed; rubber: a dull thud that darkens as the ball slows
            let soft_fc = 600.0 + 3400.0 * v.sqrt();
            let fc = soft_fc * (16000.0 / soft_fc).powf(stiff);
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let pan = (spread * side * (0.6 + 0.4 * rng.next().abs())).clamp(-1.0, 1.0);
            let a = (pan + 1.0) * 0.25 * std::f64::consts::PI;
            *h = Hit { d: (tj * sr).clamp(2.0, self.line.cap()), g: v, a: coef(fc, sr), pl: a.cos(), pr: a.sin() };
            e += v * v;
        }
        // about the input's level for the whole train (the first hit loudest)
        let norm = 1.0 / e.max(1.0).sqrt() * std::f64::consts::SQRT_2;
        for h in self.hits.iter_mut().take(n) {
            h.g *= norm;
        }
        self.n = n;
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        self.line.push(0.5 * (x[0] + x[1]) * (1.0 - frz));
        let mut y = [0.0; 2];
        for k in 0..self.n {
            let h = self.hits[k];
            let v = self.tone[k].lp(self.line.read(h.d), h.a) * h.g;
            y[0] += v * h.pl;
            y[1] += v * h.pr;
        }
        self.band.tick(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gaps_shrink_by_the_ratio_and_the_hits_get_quieter() {
        let p = BounceParams { drop_ms: 400.0, elastic: 0.5, hits: 8, ..BounceParams::default() };
        let mut t = [0.0; MAX_HITS];
        let n = p.hit_times(0.4, &mut t);
        assert_eq!(n, 8);
        let r = p.ratio();
        for k in 2..n {
            let (g0, g1) = (t[k - 1] - t[k - 2], t[k] - t[k - 1]);
            assert!((g1 / g0 - r).abs() < 1e-9);
        }
        // an impulse: hits at the times, falling
        let sr = 48000.0;
        let mut b = Bounce::new(sr);
        b.set(&BounceParams { stiff: 1.0, spread: 0.0, ..p }, &Ctx::new(sr));
        let y: Vec<f64> = (0..(1.2 * sr) as usize).map(|i| b.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] }, 0.0)[0]).collect();
        let at = |s: f64| {
            let c = (s * sr) as usize;
            y[c.saturating_sub(40)..c + 40].iter().fold(0.0f64, |m, v| m.max(v.abs()))
        };
        assert!(at(t[0]) > 0.05, "first hit");
        assert!(at(t[0]) > at(t[2]) && at(t[2]) > at(t[5]), "falling: {} {} {}", at(t[0]), at(t[2]), at(t[5]));
        assert!(at(t[0] * 0.5) < 1e-6, "silent before the first hit");
    }
}
