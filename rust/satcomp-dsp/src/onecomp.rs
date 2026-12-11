//! The one-knob compressor: one AMOUNT, 0..1, over the family compressor (`compressor.rs`). The low half levels (an RMS
//! detector, soft knee, a slow release with a share of feedback: a tail evens out without pumping); towards the top it turns
//! to punch (a peak detector, an attack slow enough to let the transient through, a fast release, a higher ratio). The
//! threshold falls with AMOUNT and a partial make-up keeps the level near. AMOUNT 0 is a pass-through (bit-exact).
//! SPEED (SatGate's COMP SPEED) trims the timing: 0.5 = as above; towards 0 the attack and release lengthen up to x4 and the ratio
//! eases (glue), towards 1 they shorten to / 4 and the ratio rises (flatten).
//! A standalone block: SatVerb's OUT COMP first, SatGate's COMP, the 8ightFX strip's COMPRESS slot later.

use crate::compressor::{CompParams, Compressor};

pub struct OneComp {
    c: Compressor,
    sr: f64,
    amt: f64,
    speed: f64,
    makeup: f64,
    /// the most GR (dB) since the last `take_gr`
    gr: f64,
}

/// 0 at `a`, 1 at `b`, smooth between.
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl OneComp {
    pub fn new(sr: f64) -> Self {
        let mut s = Self { c: Compressor::new(), sr, amt: -1.0, speed: 0.5, makeup: 1.0, gr: 0.0 };
        s.set(0.0);
        s
    }

    /// The compressor settings at AMOUNT `a` (and the make-up, dB).
    pub fn params(a: f64) -> (CompParams, f64) {
        let a = a.clamp(0.0, 1.0);
        // 0 = leveling, 1 = punch
        let s = smoothstep(0.35, 0.95, a);
        let lerp = |x: f64, y: f64| x + (y - x) * s;
        let thresh = -8.0 - 24.0 * a;
        let ratio = 1.4 + 2.6 * a + 2.0 * s;
        let p = CompParams {
            thresh,
            ratio,
            attack: lerp(12.0, 35.0),
            release: lerp(450.0, 90.0),
            knee: lerp(12.0, 4.0),
            detector: lerp(0.0, 85.0),
            ff_fb: lerp(50.0, 0.0),
            ..CompParams::default()
        };
        let makeup = (-thresh - 8.0).max(0.0) * (1.0 - 1.0 / ratio) * 0.35;
        (p, makeup)
    }

    /// The compressor settings at AMOUNT `a` and SPEED `s` (0..1, 0.5 = `params(a)`), and the make-up (dB).
    pub fn params_speed(a: f64, s: f64) -> (CompParams, f64) {
        let (mut p, _) = Self::params(a);
        let s = s.clamp(0.0, 1.0);
        if s != 0.5 {
            let k = 4f64.powf(1.0 - 2.0 * s);
            p.attack *= k;
            p.release *= k;
            p.ratio = 1.0 + (p.ratio - 1.0) * 1.6f64.powf(2.0 * s - 1.0);
        }
        let makeup = (-p.thresh - 8.0).max(0.0) * (1.0 - 1.0 / p.ratio) * 0.35;
        (p, makeup)
    }

    pub fn set(&mut self, amount: f64) {
        self.set_speed(amount, self.speed);
    }

    /// AMOUNT and SPEED together.
    pub fn set_speed(&mut self, amount: f64, speed: f64) {
        let a = amount.clamp(0.0, 1.0);
        let sp = speed.clamp(0.0, 1.0);
        if a == self.amt && sp == self.speed {
            return;
        }
        self.speed = sp;
        if self.amt <= 0.0 && a > 0.0 {
            self.c = Compressor::new();
        }
        self.amt = a;
        let (p, mk) = Self::params_speed(a, sp);
        self.c.derive(&p, self.sr);
        self.makeup = 10f64.powf(mk / 20.0);
    }

    pub fn reset(&mut self) {
        self.c = Compressor::new();
        let a = self.amt;
        self.amt = -1.0;
        self.set(a);
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        if self.amt <= 0.0 {
            return x;
        }
        let o = self.c.tick(x, x, None);
        self.gr = self.gr.max(o.g[0].max(o.g[1]));
        [o.y[0] * self.makeup, o.y[1] * self.makeup]
    }

    /// The most gain reduction (dB, >= 0) since the last call.
    pub fn take_gr(&mut self) -> f64 {
        std::mem::take(&mut self.gr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn burst(i: usize) -> f64 {
        // a 220 Hz tone at -6 dBFS in 50 ms hits, 200 ms apart, over a -30 dBFS bed
        let t = i as f64 / 48000.0;
        let hit = (t % 0.2) < 0.05;
        let a = if hit { 0.5 } else { 0.03 };
        a * (std::f64::consts::TAU * 220.0 * t).sin()
    }

    #[test]
    fn zero_is_a_pass_through() {
        let mut c = OneComp::new(48000.0);
        for i in 0..4800 {
            let x = [burst(i), -burst(i)];
            assert_eq!(c.tick(x), x);
        }
        assert_eq!(c.take_gr(), 0.0);
    }

    #[test]
    fn more_amount_takes_more_and_stays_finite() {
        let mut last = -1.0;
        for a in [0.25, 0.5, 0.75, 1.0] {
            let mut c = OneComp::new(48000.0);
            c.set(a);
            let mut gr: f64 = 0.0;
            for i in 0..48000 {
                let y = c.tick([burst(i); 2]);
                assert!(y[0].is_finite() && y[0].abs() < 4.0);
                if i % 512 == 0 {
                    gr = gr.max(c.take_gr());
                }
            }
            assert!(gr > last, "amount {a}: GR {gr} over {last}");
            last = gr;
        }
    }

    #[test]
    fn speed_half_is_the_plain_one_knob_and_the_ends_move_the_timing() {
        for a in [0.2, 0.6, 1.0] {
            let (p, m) = OneComp::params(a);
            let (q, n) = OneComp::params_speed(a, 0.5);
            assert_eq!((p.attack, p.release, p.ratio, m), (q.attack, q.release, q.ratio, n));
            let (slow, _) = OneComp::params_speed(a, 0.0);
            let (fast, _) = OneComp::params_speed(a, 1.0);
            assert!(slow.attack > p.attack * 3.9 && fast.attack < p.attack / 3.9);
            assert!(slow.ratio < p.ratio && fast.ratio > p.ratio);
        }
    }

    #[test]
    fn punch_lets_the_attack_through_that_leveling_holds() {
        // the first 5 ms of a hit against the hit's last 5 ms: punch keeps a larger front than leveling
        let ratio = |a: f64| {
            let mut c = OneComp::new(48000.0);
            c.set(a);
            let y: Vec<f64> = (0..48000).map(|i| c.tick([burst(i); 2])[0]).collect();
            let pk = |r: std::ops::Range<usize>| y[r].iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let hit = 4 * 9600; // the fifth hit
            pk(hit..hit + 240) / pk(hit + 2160..hit + 2400)
        };
        assert!(ratio(1.0) > ratio(0.3), "punch {} vs leveling {}", ratio(1.0), ratio(0.3));
    }
}
