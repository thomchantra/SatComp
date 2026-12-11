//! WATERDROP (spec 22.4, reframed for texture in 23.1): drops keep falling while the input sounds over SENS, at DENSITY
//! drops a second (random times), each a bubble ping (van den Doel's bubble model: a sine whose pitch rises while it dies
//! away fast; the Minnaert pitch of a bubble falls with its size), its level following the input's envelope (silence in =
//! silence out, like RAIN's FLOOR). Every drop draws its own pitch (SIZE with RAND), pan (WIDTH), level, ring and glide.
//! Attacks add a burst on top: STRIKE sets its level (0 = none), COUNT its drops, SPREAD the time they scatter over (COUNT and
//! SPREAD also shape the steady fall: each event is a cluster of COUNT drops over SPREAD, at DENSITY / COUNT events a second). RISE
//! is the upward glide, DECAY the ring; CAVE sends the drops into a small, dark echo space (CAVE SIZE), the band shapes
//! the result.

use crate::blocks::{coef, Line, OnePole, Rng};
use crate::filter::{Band, BandFilter};
use std::f64::consts::TAU;

const VOICES: usize = 32;
const QUEUE: usize = 64;
/// the cave's four combs, ms at CAVE SIZE 1
const CAVE_MS: [f64; 4] = [37.1, 43.7, 53.9, 61.3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropParams {
    /// the attack threshold, dB
    pub sens_db: f64,
    /// 0 large (low) .. 1 small (high)
    pub size: f64,
    pub size_rand: f64,
    pub rise: f64,
    /// 0..1 = 10 .. 400 ms
    pub decay: f64,
    /// drops per attack, 1..12
    pub count: usize,
    /// 0..1 = 0 .. 800 ms scatter
    pub spread: f64,
    pub width: f64,
    pub cave: f64,
    pub cave_size: f64,
    pub band: Band,
    /// 0..1 = 0.5 .. 80 drops/s while the input sounds (0 = none)
    pub density: f64,
    /// the attack burst's level, 0 = no bursts
    pub strike: f64,
}

impl Default for DropParams {
    fn default() -> Self {
        Self { sens_db: -30.0, size: 0.5, size_rand: 0.4, rise: 0.5, decay: 0.4, count: 4, spread: 0.35, width: 0.8, cave: 0.3, cave_size: 0.5, band: Band { freq: 2000.0, bw: 1.0 }, density: 0.55, strike: 0.3 }
    }
}

impl DropParams {
    pub fn decay_s(&self) -> f64 {
        0.01 * 40f64.powf(self.decay.clamp(0.0, 1.0))
    }

    pub fn spread_s(&self) -> f64 {
        0.8 * self.spread.clamp(0.0, 1.0)
    }

    /// The steady rate, drops/s (DENSITY 0 = none: attack bursts only, the pass-5 behaviour).
    pub fn rate(&self) -> f64 {
        if self.density <= 0.0 { 0.0 } else { 0.5 * 160f64.powf(self.density.min(1.0)) }
    }

    /// The centre pitch, Hz.
    pub fn freq(&self) -> f64 {
        400.0 * 10f64.powf(self.size.clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy, Default)]
struct Bubble {
    on: bool,
    ph: f64,
    f: f64,
    /// pitch rise per sample (multiplier on the frequency's growth), level, decay per sample, attack ramp
    df: f64,
    a: f64,
    d: f64,
    ramp: f64,
    pl: f64,
    pr: f64,
}

pub struct Drops {
    sr: f64,
    p: DropParams,
    v: [Bubble; VOICES],
    /// scheduled drops: (samples to go, level)
    q: [(f64, f64); QUEUE],
    nq: usize,
    fast: f64,
    slow: f64,
    fa: f64,
    fr: f64,
    /// the slow follower is a peak follower too (attack 10 ms, release 300 ms): on a held note it sits at the fast one's
    /// level, so only a real attack (a jump over it) strikes; an average would let a waveform's own crest re-strike
    sa: f64,
    sr_: f64,
    hold: f64,
    thr: f64,
    /// the input's envelope the steady drops follow (10 ms up, 250 ms down)
    env: f64,
    ea: f64,
    er: f64,
    rng: Rng,
    cave: [Line; 4],
    cave_lp: [OnePole; 4],
    cave_a: f64,
    band: BandFilter,
}

impl Drops {
    pub fn new(sr: f64) -> Self {
        let n = (0.07 * 2.0 * sr) as usize + 8;
        let mut d = Self {
            sr,
            p: DropParams::default(),
            v: [Bubble::default(); VOICES],
            q: [(0.0, 0.0); QUEUE],
            nq: 0,
            fast: 0.0,
            slow: 0.0,
            fa: 1.0 - (-1.0 / (0.0005 * sr)).exp(),
            fr: 1.0 - (-1.0 / (0.03 * sr)).exp(),
            sa: 1.0 - (-1.0 / (0.01 * sr)).exp(),
            sr_: 1.0 - (-1.0 / (0.3 * sr)).exp(),
            hold: 0.0,
            thr: 0.03,
            env: 0.0,
            ea: 1.0 - (-1.0 / (0.01 * sr)).exp(),
            er: 1.0 - (-1.0 / (0.25 * sr)).exp(),
            rng: Rng::new(29),
            cave: core::array::from_fn(|_| Line::new(n)),
            cave_lp: [OnePole::default(); 4],
            cave_a: coef(2500.0, sr),
            band: BandFilter::default(),
        };
        d.set(&DropParams::default());
        d
    }

    pub fn clear(&mut self) {
        self.v = [Bubble::default(); VOICES];
        self.nq = 0;
        self.fast = 0.0;
        self.slow = 0.0;
        self.hold = 0.0;
        self.env = 0.0;
        self.cave.iter_mut().for_each(|l| l.clear());
        self.cave_lp.iter_mut().for_each(|f| f.reset());
        self.band.clear();
    }

    pub fn set(&mut self, p: &DropParams) {
        self.p = *p;
        self.thr = 10f64.powf(p.sens_db.clamp(-80.0, 0.0) / 20.0);
        self.band.set(&p.band, false, self.sr);
    }

    fn strike(&mut self, lvl: f64) {
        let lvl = lvl * self.p.strike.clamp(0.0, 1.0);
        if lvl <= 0.0 {
            return;
        }
        let n = self.p.count.clamp(1, 12);
        let sp = self.p.spread_s() * self.sr;
        for i in 0..n {
            if self.nq >= QUEUE {
                break;
            }
            // the first drop lands on the attack, the rest scatter after it
            let t = if i == 0 { 0.0 } else { 0.5 * (self.rng.next() + 1.0) * sp };
            let g = lvl * (0.5 + 0.5 * self.rng.next().abs());
            self.q[self.nq] = (t, g);
            self.nq += 1;
        }
    }

    fn spawn(&mut self, lvl: f64) {
        let Some(i) = self.v.iter().position(|b| !b.on) else { return };
        let p = self.p;
        let sr = self.sr;
        let f = (p.freq() * 2f64.powf(p.size_rand.clamp(0.0, 1.0) * 1.5 * self.rng.next())).clamp(150.0, sr * 0.4);
        // smaller bubbles ring shorter; each drop rings and glides a little differently (+-30 %)
        let tau = p.decay_s() * (1000.0 / f).sqrt().clamp(0.3, 2.0) * (1.0 + 0.3 * self.rng.next());
        // the glide: up to about an octave and a half over the ring time
        let rise = p.rise.clamp(0.0, 1.0) * 1.5 * (1.0 + 0.3 * self.rng.next()) / (tau * sr);
        let pan = self.rng.next() * p.width.clamp(0.0, 1.0);
        let a = (pan + 1.0) * 0.25 * std::f64::consts::PI;
        self.v[i] = Bubble { on: true, ph: 0.0, f, df: rise, a: lvl, d: (-1.0 / (tau * sr)).exp(), ramp: 0.0, pl: a.cos(), pr: a.sin() };
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let a = x[0].abs().max(x[1].abs()) * (1.0 - frz);
        self.fast += (a - self.fast) * if a > self.fast { self.fa } else { self.fr };
        self.slow += (a - self.slow) * if a > self.slow { self.sa } else { self.sr_ };
        if self.hold > 0.0 {
            self.hold -= 1.0;
        } else if self.fast > self.thr && self.fast > 1.8 * self.slow + 1e-4 {
            self.strike(self.fast.min(1.5));
            self.hold = 0.04 * self.sr;
        }
        // the steady fall: random times at DENSITY while the envelope is over SENS (eased in over the first 6 dB), the
        // level following the envelope
        self.env += (a - self.env) * if a > self.env { self.ea } else { self.er };
        if self.env > self.thr {
            let over = (self.env / self.thr - 1.0).min(1.0);
            // COUNT drops a cluster, SPREAD the time it scatters over: the events come at DENSITY / COUNT, so the overall
            // density holds (COUNT 1 = single drops, as before); the first drop of a cluster lands at once
            let n = self.p.count.clamp(1, 12);
            let pr = self.p.rate() / n as f64 / self.sr * over;
            if 0.5 * (self.rng.next() + 1.0) < pr {
                let g = self.env.min(1.5) * (0.35 + 0.65 * self.rng.next().abs());
                self.spawn(g);
                let sp = self.p.spread_s() * self.sr;
                for _ in 1..n {
                    if self.nq >= QUEUE {
                        break;
                    }
                    let t = 0.5 * (self.rng.next() + 1.0) * sp;
                    let g = self.env.min(1.5) * (0.35 + 0.65 * self.rng.next().abs());
                    self.q[self.nq] = (t, g);
                    self.nq += 1;
                }
            }
        }
        // the queue
        let mut i = 0;
        while i < self.nq {
            self.q[i].0 -= 1.0;
            if self.q[i].0 <= 0.0 {
                let g = self.q[i].1;
                self.nq -= 1;
                self.q[i] = self.q[self.nq];
                self.spawn(g);
            } else {
                i += 1;
            }
        }
        let ramp_inc = 1.0 / (0.0004 * self.sr);
        let inv = 1.0 / self.sr;
        let mut y = [0.0; 2];
        for b in self.v.iter_mut().filter(|b| b.on) {
            let s = (TAU * b.ph).sin() * b.a * b.ramp;
            b.ph += b.f * inv;
            if b.ph >= 1.0 {
                b.ph -= 1.0;
            }
            b.f *= 1.0 + b.df;
            b.ramp = (b.ramp + ramp_inc).min(1.0);
            b.a *= b.d;
            if b.a < 1e-5 || b.f > self.sr * 0.45 {
                b.on = false;
            }
            y[0] += s * b.pl;
            y[1] += s * b.pr;
        }
        let c = self.p.cave.clamp(0.0, 1.0);
        if c > 0.0 {
            let ms = self.sr * 0.001 * (0.3 + 0.7 * self.p.cave_size.clamp(0.0, 1.0));
            let mut acc = [0.0; 2];
            let send = 0.5 * (y[0] + y[1]);
            for k in 0..4 {
                let z = self.cave[k].read(CAVE_MS[k] * ms);
                let v = self.cave_lp[k].lp(z, self.cave_a);
                self.cave[k].push(send + v * (0.55 + 0.3 * c));
                acc[k % 2] += z;
            }
            y[0] += acc[0] * c * 0.5;
            y[1] += acc[1] * c * 0.5;
        }
        self.band.tick(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_tone_keeps_drops_falling_and_silence_stops_them() {
        let sr = 48000.0;
        let mut d = Drops::new(sr);
        d.set(&DropParams { cave: 0.0, strike: 0.0, count: 1, ..DropParams::default() });
        let y: Vec<f64> = (0..96000).map(|i| d.tick(if i < 48000 { [(TAU * 220.0 * i as f64 / sr).sin() * 0.5; 2] } else { [0.0; 2] }, 0.0)[0]).collect();
        // every quarter second of the held tone has drops in it
        for q in 1..4 {
            let e: f64 = y[q * 12000..(q + 1) * 12000].iter().map(|v| v * v).sum();
            assert!(e > 1e-4, "quarter {q}: {e}");
        }
        // a second after the input stopped: silence
        let tail: f64 = y[84000..].iter().map(|v| v * v).sum();
        assert!(tail < 1e-9, "{tail}");
        // and under SENS nothing falls
        d.clear();
        let quiet: f64 = (0..48000).map(|i| d.tick([(TAU * 220.0 * i as f64 / sr).sin() * 0.01; 2], 0.0)[0].powi(2)).sum();
        assert!(quiet < 1e-12, "{quiet}");
    }

    #[test]
    fn count_and_spread_shape_the_steady_fall_with_strike_at_zero() {
        let sr = 48000.0;
        let run = |count: usize, spread: f64| {
            let mut d = Drops::new(sr);
            d.set(&DropParams { cave: 0.0, strike: 0.0, count, spread, ..DropParams::default() });
            (0..96000).map(|i| d.tick([(TAU * 220.0 * i as f64 / sr).sin() * 0.5; 2], 0.0)[0]).collect::<Vec<f64>>()
        };
        let (one, many, tight) = (run(1, 0.35), run(8, 0.35), run(8, 0.0));
        assert!(one != many && many != tight, "COUNT and SPREAD are not a no-op");
        // the same density: similar energy overall (clusters, not more drops)
        let e = |y: &[f64]| y.iter().map(|v| v * v).sum::<f64>();
        let (a, b) = (e(&one), e(&many));
        assert!(b > a * 0.2 && b < a * 5.0, "{a} {b}");
    }

    #[test]
    fn attacks_strike_bursts_on_top_of_the_steady_fall() {
        let sr = 48000.0;
        let mut d = Drops::new(sr);
        // no steady fall (DENSITY 0), bursts only
        d.set(&DropParams { cave: 0.0, density: 0.0, strike: 1.0, ..DropParams::default() });
        // a steady sine: after the onset nothing new
        let y: Vec<f64> = (0..48000).map(|i| d.tick([(TAU * 220.0 * i as f64 / sr).sin() * 0.5; 2], 0.0)[0]).collect();
        let late: f64 = y[36000..].iter().map(|v| v * v).sum();
        let early: f64 = y[..24000].iter().map(|v| v * v).sum();
        assert!(early > 1e-3, "the onset strikes: {early}");
        assert!(late < early * 1e-3, "no drops on a held tone without DENSITY: {late} vs {early}");
        // clicks every 100 ms keep striking
        d.clear();
        let y: Vec<f64> = (0..48000).map(|i| d.tick(if i % 4800 < 48 { [0.8; 2] } else { [0.0; 2] }, 0.0)[0]).collect();
        let e: f64 = y[36000..].iter().map(|v| v * v).sum();
        assert!(e > 1e-3, "{e}");
        assert!(y.iter().all(|v| v.is_finite() && v.abs() < 8.0));
        // STRIKE 0: the clicks strike nothing
        d.clear();
        d.set(&DropParams { cave: 0.0, density: 0.0, strike: 0.0, ..DropParams::default() });
        let e: f64 = (0..48000).map(|i| d.tick(if i % 4800 < 48 { [0.8; 2] } else { [0.0; 2] }, 0.0)[0].powi(2)).sum();
        assert!(e < 1e-3, "{e}");
    }
}
