//! PUNCH: an OTT-style three-band upward + downward compressor with auto make-up, for SatVerb's delay repeats (and later
//! 8ightFX). The signal splits at 88 Hz and 2.5 kHz (Linkwitz-Riley 4th order; the low band gets the upper split's allpass so
//! the three bands sum flat). Each band is pulled toward a level window: above `DOWN_DB` it is pressed down hard, below
//! `UP_DB` it is lifted (capped at `LIFT_MAX`, faded out toward `FLOOR_DB` so silence and hiss are not pumped up). Repeats
//! come out dense and even: the fronts sit down, the decays and the room between them come up, the top end gets that
//! familiar OTT sheen. The auto make-up matches the output's slow energy to the input's (within +-`MAKEUP_MAX` dB), so the
//! level stays near and only the density changes. The release follows the repeat time. Off = a pass-through (bit-exact).
//!
//! History: 2026-12-11 first cut was a single-band punch compressor (-28 dB, 6:1, 12 ms attack); the owner found it too
//! subtle to hear, and chose this OTT-style rework with auto make-up the same day.

use crate::biquad::{allpass, bq, hp, lp, Coef};

/// crossover frequencies (Hz)
pub const XO: [f64; 2] = [88.0, 2500.0];
/// the level window per band (dBFS of the band's envelope): pressed down above DOWN_DB, lifted below UP_DB
pub const DOWN_DB: f64 = -28.0;
pub const UP_DB: f64 = -28.0;
/// downward and upward ratios
const DOWN_R: f64 = 20.0;
const UP_R: f64 = 4.0;
/// the most a band is lifted, dB, and the envelope level the lift has faded out at (fade over the 12 dB above it)
pub const LIFT_MAX: f64 = 18.0;
pub const FLOOR_DB: f64 = -72.0;
/// The most the auto make-up adds or takes, dB.
pub const MAKEUP_MAX: f64 = 12.0;
/// attack (ms) per band, and the release scale per band against the repeat-time release
const ATTACK_MS: [f64; 3] = [6.0, 2.5, 1.0];
const REL_SCALE: [f64; 3] = [1.5, 1.0, 0.7];

const BW_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;

fn coef(ms: f64, sr: f64) -> f64 {
    1.0 - (-1.0 / (ms * 0.001 * sr)).exp()
}

/// One channel's three-band split: 4th order Linkwitz-Riley at XO[0] and XO[1].
#[derive(Clone, Copy, Default)]
struct Split {
    lo: [[f64; 2]; 2],
    hi: [[f64; 2]; 2],
    mid: [[f64; 2]; 2],
    top: [[f64; 2]; 2],
    ap: [f64; 2],
}

struct Coefs {
    lp1: Coef,
    hp1: Coef,
    lp2: Coef,
    hp2: Coef,
    ap2: Coef,
}

impl Split {
    #[inline]
    fn tick(&mut self, c: &Coefs, x: f64) -> [f64; 3] {
        let l = bq(&mut self.lo[0], &c.lp1, x);
        let l = bq(&mut self.lo[1], &c.lp1, l);
        let l = bq(&mut self.ap, &c.ap2, l);
        let r = bq(&mut self.hi[0], &c.hp1, x);
        let r = bq(&mut self.hi[1], &c.hp1, r);
        let m = bq(&mut self.mid[0], &c.lp2, r);
        let m = bq(&mut self.mid[1], &c.lp2, m);
        let h = bq(&mut self.top[0], &c.hp2, r);
        let h = bq(&mut self.top[1], &c.hp2, h);
        [l, m, h]
    }
}

pub struct Punch {
    sr: f64,
    on: bool,
    period: f64,
    c: Coefs,
    split: [Split; 2],
    /// per band: the envelope (linear peak), attack and release coefficients
    env: [f64; 3],
    att: [f64; 3],
    rel: [f64; 3],
    /// slow energy of the input and of the processed signal (make-up), their coefficient, and the make-up gain (dB) now
    e_in: f64,
    e_out: f64,
    e_a: f64,
    mk_db: f64,
    /// the largest band gain change (dB, either way) since the last `take_gr`
    gr: f64,
    /// control rate: the gains (band 0..2, make-up 3) now and their per-sample step toward the next control point, and the
    /// samples left until it
    g: [f64; 4],
    dg: [f64; 4],
    left: u32,
}

/// samples per control point: the gains (logs and powers) are computed this often and ramped linearly in between
const CTRL: u32 = 8;

impl Punch {
    pub fn new(sr: f64) -> Self {
        let c = Coefs { lp1: lp(XO[0], BW_Q, sr), hp1: hp(XO[0], BW_Q, sr), lp2: lp(XO[1], BW_Q, sr), hp2: hp(XO[1], BW_Q, sr), ap2: allpass(XO[1], BW_Q, sr) };
        let mut s = Self {
            sr,
            on: false,
            period: -1.0,
            c,
            split: [Split::default(); 2],
            env: [0.0; 3],
            att: [0.0; 3],
            rel: [0.0; 3],
            e_in: 0.0,
            e_out: 0.0,
            e_a: coef(300.0, sr),
            mk_db: 0.0,
            gr: 0.0,
            g: [1.0; 4],
            dg: [0.0; 4],
            left: 0,
        };
        for b in 0..3 {
            s.att[b] = coef(ATTACK_MS[b], sr);
        }
        s.set(false, 250.0);
        s
    }

    /// The mid band's release (ms) for a repeat time of `period_ms`: 12 % of it, 15..60 ms (fast, as OTT: the envelope follows
    /// each repeat's decay instead of holding the front over it); the low band's is longer, the high band's shorter.
    pub fn release_ms(period_ms: f64) -> f64 {
        (0.12 * period_ms).clamp(15.0, 60.0)
    }

    /// On / off and the repeat time (ms) the release follows.
    pub fn set(&mut self, on: bool, period_ms: f64) {
        if on && !self.on {
            self.reset();
        }
        self.on = on;
        if on && (period_ms - self.period).abs() > 0.5 {
            self.period = period_ms;
            let r = Self::release_ms(period_ms);
            for b in 0..3 {
                self.rel[b] = coef(r * REL_SCALE[b], self.sr);
            }
        }
    }

    pub fn reset(&mut self) {
        self.split = [Split::default(); 2];
        self.env = [0.0; 3];
        self.e_in = 0.0;
        self.e_out = 0.0;
        self.mk_db = 0.0;
        self.period = -1.0;
        self.g = [1.0; 4];
        self.dg = [0.0; 4];
        self.left = 0;
    }

    /// The static gain (dB) for a band envelope level (dB): the downward press above DOWN_DB, the upward lift below UP_DB.
    pub fn gain_db(lv: f64) -> f64 {
        if lv > DOWN_DB {
            -(lv - DOWN_DB) * (1.0 - 1.0 / DOWN_R)
        } else if lv < UP_DB {
            let lift = ((UP_DB - lv) * (1.0 - 1.0 / UP_R)).min(LIFT_MAX);
            lift * ((lv - FLOOR_DB) / 12.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.on {
            return x;
        }
        let bl = self.split[0].tick(&self.c, x[0]);
        let br = self.split[1].tick(&self.c, x[1]);
        // linked peak envelope per band (every sample)
        for b in 0..3 {
            let pk = bl[b].abs().max(br[b].abs());
            let e = &mut self.env[b];
            *e += (pk - *e) * if pk > *e { self.att[b] } else { self.rel[b] };
        }
        if self.left == 0 {
            // a control point: the band gains and the make-up for CTRL samples on, ramped from where they are
            self.left = CTRL;
            let mut most = 0.0f64;
            for b in 0..3 {
                let g_db = Self::gain_db(20.0 * self.env[b].max(1e-9).log10());
                most = most.max(g_db.abs());
                self.dg[b] = (10f64.powf(g_db / 20.0) - self.g[b]) / CTRL as f64;
            }
            self.gr = self.gr.max(most);
            if self.e_in > 1e-10 && self.e_out > 1e-12 {
                let want = (10.0 * (self.e_in / self.e_out).log10()).clamp(-MAKEUP_MAX, MAKEUP_MAX);
                self.mk_db += (want - self.mk_db) * self.e_a * CTRL as f64;
            }
            self.dg[3] = (10f64.powf(self.mk_db / 20.0) - self.g[3]) / CTRL as f64;
        }
        self.left -= 1;
        let mut y = [0.0f64; 2];
        for b in 0..3 {
            self.g[b] += self.dg[b];
            y[0] += bl[b] * self.g[b];
            y[1] += br[b] * self.g[b];
        }
        // auto make-up: the processed signal's slow energy matched to the input's (held through silence)
        self.e_in += (x[0] * x[0] + x[1] * x[1] - self.e_in) * self.e_a;
        self.e_out += (y[0] * y[0] + y[1] * y[1] - self.e_out) * self.e_a;
        self.g[3] += self.dg[3];
        [y[0] * self.g[3], y[1] * self.g[3]]
    }

    /// The largest band gain change (dB, >= 0, press or lift) since the last call.
    pub fn take_gr(&mut self) -> f64 {
        std::mem::take(&mut self.gr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 ms hits of a 220 Hz tone at -6 dBFS with a decaying tail (50 ms time constant), every 250 ms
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
    fn the_bands_sum_flat_when_nothing_is_compressed() {
        // a signal inside the window in every band gets gain 0 dB: the split alone must be (nearly) transparent in level
        let sr = 48000.0;
        let c = Coefs { lp1: lp(XO[0], BW_Q, sr), hp1: hp(XO[0], BW_Q, sr), lp2: lp(XO[1], BW_Q, sr), hp2: hp(XO[1], BW_Q, sr), ap2: allpass(XO[1], BW_Q, sr) };
        for f in [40.0, 88.0, 300.0, 1000.0, 2500.0, 8000.0] {
            let mut s = Split::default();
            let (mut ex, mut ey) = (0.0, 0.0);
            for i in 0..(sr as usize) {
                let x = (std::f64::consts::TAU * f * i as f64 / sr).sin();
                let b = s.tick(&c, x);
                if i > 12000 {
                    ex += x * x;
                    ey += (b[0] + b[1] + b[2]).powi(2);
                }
            }
            let d = 10.0 * (ey / ex).log10();
            assert!(d.abs() < 0.1, "{f} Hz: {d} dB");
        }
    }

    #[test]
    fn decays_come_up_against_the_fronts_at_a_similar_level() {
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
            // energy over the body of each hit (after its first 3 ms) and over a stretch of its decay
            if (0.003..0.018).contains(&ph) {
                front += y * y;
                front_in += x * x;
            } else if (0.16..0.20).contains(&ph) {
                tail += y * y;
                tail_in += x * x;
            }
            e_in += x * x;
            e_out += y * y;
        }
        // the decay (-30 .. -36 dB, where the lift works) comes up against the body by a clearly audible amount (dB of energy
        // ratio; measured 23.2 dry > 9.4 punched at the 2026-12-11 settings)
        let (dry, wet) = (10.0 * (front_in / tail_in).log10(), 10.0 * (front / tail).log10());
        assert!(dry - wet > 10.0, "front/tail dry {dry} dB vs punched {wet} dB");
        // the make-up keeps the energy within 3 dB
        let d = 10.0 * (e_out / e_in).log10();
        assert!(d.abs() < 3.0, "level change {d} dB");
        assert!(p.take_gr() > 6.0);
    }

    #[test]
    fn silence_stays_silent_and_hiss_is_not_pumped_up() {
        let sr = 48000.0;
        let mut p = Punch::new(sr);
        p.set(true, 250.0);
        for _ in 0..48000 {
            let y = p.tick([0.0; 2]);
            assert!(y[0].abs() < 1e-20 && y[1].abs() < 1e-20, "{y:?}"); // the biquads' DENORM offset only
        }
        // -90 dBFS noise-like signal: under the floor, so no lift (the make-up may only track it within its range)
        let mut seed = 1u32;
        let mut peak = 0.0f64;
        for i in 0..(2.0 * sr) as usize {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = ((seed >> 8) as f64 / (1u32 << 24) as f64 - 0.5) * 2.0 * 3.0e-5;
            let y = p.tick([x; 2]);
            if i > 48000 {
                peak = peak.max(y[0].abs());
            }
        }
        assert!(peak < 3.0e-5 * 4.0, "hiss came up to {peak}");
    }
}

