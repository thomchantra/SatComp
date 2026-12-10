//! PUNCH: a fixed punch compressor with auto make-up, for percussive material (SatVerb's delay repeats first).
//! A peak detector, an attack long enough to let each hit's front through, then a hard clamp on its tail; the release follows
//! the repeat time so the gain is back before the next hit. The auto make-up rides the average gain reduction (a slow
//! follower, ~400 ms), so the level stays near and only the shape changes: hits stand out, tails sit down. Off = a
//! pass-through (bit-exact). One op mode on purpose (owner, 2026-12-11): glue on the whole wet is OUT COMP's low half.

use crate::compressor::{CompParams, Compressor};

pub struct Punch {
    c: Compressor,
    sr: f64,
    on: bool,
    release: f64,
    /// the average GR (dB) the make-up follows, its coefficient, and the make-up gain now (linear)
    avg: f64,
    avg_a: f64,
    /// the most GR (dB) since the last `take_gr`
    gr: f64,
}

/// The most the auto make-up adds, dB.
pub const MAKEUP_MAX: f64 = 12.0;

impl Punch {
    pub fn new(sr: f64) -> Self {
        let mut s = Self { c: Compressor::new(), sr, on: false, release: -1.0, avg: 0.0, avg_a: 1.0 - (-1.0 / (0.4 * sr)).exp(), gr: 0.0 };
        s.set(false, 250.0);
        s
    }

    /// The compressor settings for a repeat time of `period_ms` (the release: 60 % of it, 40..250 ms).
    pub fn params(period_ms: f64) -> CompParams {
        CompParams {
            thresh: -28.0,
            ratio: 6.0,
            attack: 12.0,
            release: (0.6 * period_ms).clamp(40.0, 250.0),
            knee: 4.0,
            detector: 90.0,
            ff_fb: 0.0,
            ..CompParams::default()
        }
    }

    /// On / off and the repeat time (ms) the release follows.
    pub fn set(&mut self, on: bool, period_ms: f64) {
        let rel = Self::params(period_ms).release;
        if on && !self.on {
            self.c = Compressor::new();
            self.avg = 0.0;
            self.release = -1.0;
        }
        self.on = on;
        if on && (rel - self.release).abs() > 0.5 {
            self.release = rel;
            self.c.derive(&Self::params(period_ms), self.sr);
        }
    }

    pub fn reset(&mut self) {
        self.c = Compressor::new();
        self.avg = 0.0;
        self.release = -1.0;
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.on {
            return x;
        }
        let o = self.c.tick(x, x, None);
        let g = o.g[0].max(o.g[1]);
        self.gr = self.gr.max(g);
        self.avg += (g - self.avg) * self.avg_a;
        let mk = 10f64.powf(self.avg.min(MAKEUP_MAX) / 20.0);
        [o.y[0] * mk, o.y[1] * mk]
    }

    /// The most gain reduction (dB, >= 0) since the last call.
    pub fn take_gr(&mut self) -> f64 {
        std::mem::take(&mut self.gr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 ms hits of a 220 Hz tone at -6 dBFS with a 150 ms decaying tail, every 250 ms
    fn hits(i: usize) -> f64 {
        let t = i as f64 / 48000.0;
        let p = t % 0.25;
        let a = if p < 0.02 { 0.5 } else { 0.5 * (-(p - 0.02) / 0.05).exp() };
        a * (std::f64::consts::TAU * 220.0 * t).sin()
    }

    #[test]
    fn off_is_a_pass_through() {
        let mut p = Punch::new(48000.0);
        for i in 0..4800 {
            let x = [hits(i), -hits(i)];
            assert_eq!(p.tick(x), x);
        }
        assert_eq!(p.take_gr(), 0.0);
    }

    #[test]
    fn hits_stand_out_from_their_tails_at_a_similar_level() {
        let sr = 48000.0;
        let mut p = Punch::new(sr);
        p.set(true, 250.0);
        let (mut front, mut tail, mut front_in, mut tail_in, mut e_in, mut e_out) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0, 0.0);
        // settle 2 s, then measure 2 s
        for i in 0..(4.0 * sr) as usize {
            let x = hits(i);
            let y = p.tick([x; 2])[0];
            assert!(y.is_finite() && y.abs() < 4.0);
            if i < (2.0 * sr) as usize {
                continue;
            }
            let ph = (i as f64 / sr) % 0.25;
            if ph < 0.01 {
                front = front.max(y.abs());
                front_in = front_in.max(x.abs());
            } else if (0.1..0.12).contains(&ph) {
                tail = tail.max(y.abs());
                tail_in = tail_in.max(x.abs());
            }
            e_in += x * x;
            e_out += y * y;
        }
        // the tail comes down against the front
        assert!(front / tail > 1.5 * front_in / tail_in, "front/tail {} vs dry {}", front / tail, front_in / tail_in);
        // the make-up keeps the energy within 6 dB
        let d = 10.0 * (e_out / e_in).log10();
        assert!(d.abs() < 6.0, "level change {d} dB");
        assert!(p.take_gr() > 3.0);
    }
}
