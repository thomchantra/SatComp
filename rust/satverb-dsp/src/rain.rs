//! RAIN (spec 22.4, the TEXTURE family): noise added under the signal so what follows (a reverb most of all) has a floor
//! to work on. MODE FLOOR: the noise follows the input's level (LEVEL dB under it, RESPONSE = how fast it follows), so
//! silence in stays silence; MODE GEN: a steady noise at LEVEL, a generator. COLOR: WHITE, PINK, BROWN. CRACKLE mixes in
//! droplets (short random clicks, DENSITY per second) on top of the bed. WIDTH: mono .. two independent sides. MOD / RATE:
//! slow random swells of the level (gusts). The band shapes the noise (high-pass / low-pass). The member adds its noise to
//! the dry: MIX is the noise amount and never thins the signal (TextureModule).

use crate::blocks::{Rng, Wob};
use crate::filter::{Band, BandFilter};

pub const MODE_FLOOR: u8 = 0;
pub const MODE_GEN: u8 = 1;
pub const MODE_NAMES: [&str; 2] = ["FLOOR", "GEN"];
pub const COLOR_NAMES: [&str; 3] = ["WHITE", "PINK", "BROWN"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RainParams {
    pub mode: u8,
    pub color: u8,
    /// dB: FLOOR = under the input's level, GEN = absolute
    pub level_db: f64,
    /// 0..1 = 5 .. 2000 ms
    pub response: f64,
    pub crackle: f64,
    /// 0..1 = 2 .. 400 droplets/s
    pub density: f64,
    pub width: f64,
    pub mod_depth: f64,
    pub mod_rate: f64,
    pub band: Band,
}

impl Default for RainParams {
    fn default() -> Self {
        Self { mode: MODE_FLOOR, color: 1, level_db: -24.0, response: 0.35, crackle: 0.2, density: 0.5, width: 1.0, mod_depth: 0.2, mod_rate: 0.3f32 as f64, band: Band { freq: 2500.0, bw: 0.85 } }
    }
}

impl RainParams {
    pub fn response_s(&self) -> f64 {
        0.005 * 400f64.powf(self.response.clamp(0.0, 1.0))
    }

    pub fn density_hz(&self) -> f64 {
        2.0 * 200f64.powf(self.density.clamp(0.0, 1.0))
    }
}

/// One noise stream in the three colours (Kellet's pink, a leaky integrator for brown), each about the same RMS.
#[derive(Clone, Copy)]
struct Noise {
    rng: Rng,
    b: [f64; 7],
    brown: f64,
}

impl Noise {
    fn new(seed: u64) -> Self {
        Self { rng: Rng::new(seed), b: [0.0; 7], brown: 0.0 }
    }

    #[inline]
    fn tick(&mut self, color: u8) -> f64 {
        let w = self.rng.next() * 1.732; // uniform -1..1 scaled to unit RMS
        match color {
            1 => {
                let b = &mut self.b;
                b[0] = 0.99886 * b[0] + w * 0.0555179;
                b[1] = 0.99332 * b[1] + w * 0.0750759;
                b[2] = 0.96900 * b[2] + w * 0.1538520;
                b[3] = 0.86650 * b[3] + w * 0.3104856;
                b[4] = 0.55000 * b[4] + w * 0.5329522;
                b[5] = -0.7616 * b[5] - w * 0.0168980;
                let p = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
                b[6] = w * 0.115926;
                p * 0.33
            }
            2 => {
                self.brown = (self.brown + w * 0.02) * 0.9985;
                self.brown * 3.2
            }
            _ => w,
        }
    }
}

pub struct Rain {
    sr: f64,
    p: RainParams,
    n: [Noise; 3],
    env: f64,
    att: f64,
    rel: f64,
    lvl: f64,
    band: BandFilter,
    wob: Wob,
    wob_inc: f64,
    /// CRACKLE: the next droplet countdown (samples), the live one's level, decay, side gains
    crk_rng: Rng,
    crk_next: f64,
    crk_a: f64,
    crk_d: f64,
    crk_p: (f64, f64),
}

impl Rain {
    pub fn new(sr: f64) -> Self {
        let mut r = Self {
            sr,
            p: RainParams::default(),
            n: [Noise::new(11), Noise::new(23), Noise::new(37)],
            env: 0.0,
            att: 1.0 - (-1.0 / (0.002 * sr)).exp(),
            rel: 0.0,
            lvl: 0.0,
            band: BandFilter::default(),
            wob: Wob::new(9),
            wob_inc: 0.0,
            crk_rng: Rng::new(41),
            crk_next: 0.0,
            crk_a: 0.0,
            crk_d: 0.0,
            crk_p: (1.0, 1.0),
        };
        r.set(&RainParams::default());
        r
    }

    pub fn clear(&mut self) {
        self.env = 0.0;
        self.crk_a = 0.0;
        self.band.clear();
    }

    pub fn set(&mut self, p: &RainParams) {
        self.p = *p;
        self.rel = 1.0 - (-1.0 / (p.response_s() * self.sr)).exp();
        self.lvl = 10f64.powf(p.level_db.clamp(-80.0, 6.0) / 20.0);
        self.band.set(&p.band, false, self.sr);
        self.wob_inc = p.mod_rate.clamp(0.01, 20.0) / self.sr;
    }

    /// The noise for one sample (the wet; the module adds it to the dry). `frz`: a frozen tail holds FLOOR's level.
    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let p = &self.p;
        let g = if p.mode == MODE_GEN {
            self.lvl
        } else {
            if frz < 0.999 {
                let a = x[0].abs().max(x[1].abs());
                let c = if a > self.env { self.att } else { self.rel };
                self.env += (a - self.env) * c;
            }
            self.env * self.lvl
        };
        // gusts: up to -18 dB dips
        let m = p.mod_depth.clamp(0.0, 1.0);
        let gust = if m > 0.0 { 10f64.powf(-0.45 * m * (1.0 - self.wob.tick(self.wob_inc, false))) } else { 1.0 };
        let g = g * gust;
        if g < 1e-7 && self.crk_a < 1e-6 {
            return self.band.tick([0.0; 2]);
        }
        let c = p.color.min(2);
        let mid = self.n[0].tick(c);
        let w = p.width.clamp(0.0, 1.0);
        let (l, r) = if w > 0.0 { (self.n[1].tick(c), self.n[2].tick(c)) } else { (mid, mid) };
        let mut y = [(mid * (1.0 - w) + l * w) * g, (mid * (1.0 - w) + r * w) * g];
        if p.crackle > 0.0 {
            self.crk_next -= 1.0;
            if self.crk_next <= 0.0 {
                let u = 0.5 * (self.crk_rng.next() + 1.0);
                self.crk_next = (-(u.max(1e-6)).ln() * self.sr / p.density_hz()).max(1.0);
                self.crk_a = (0.4 + 0.6 * self.crk_rng.next().abs()) * 4.0;
                self.crk_d = (-1.0 / ((0.0003 + 0.0015 * self.crk_rng.next().abs()) * self.sr)).exp();
                let pan = self.crk_rng.next() * w;
                let a = (pan + 1.0) * 0.25 * std::f64::consts::PI;
                self.crk_p = (a.cos() * std::f64::consts::SQRT_2, a.sin() * std::f64::consts::SQRT_2);
            }
            if self.crk_a > 1e-6 {
                let v = self.crk_rng.next() * self.crk_a * p.crackle * g;
                self.crk_a *= self.crk_d;
                y[0] += v * self.crk_p.0;
                y[1] += v * self.crk_p.1;
            }
        }
        self.band.tick(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(v: &[f64]) -> f64 {
        (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
    }

    #[test]
    fn floor_follows_the_input_and_gen_plays_alone() {
        let sr = 48000.0;
        let open = Band { freq: 1000.0, bw: 1.0 };
        let mut r = Rain::new(sr);
        r.set(&RainParams { crackle: 0.0, mod_depth: 0.0, band: open, ..RainParams::default() });
        let y: Vec<f64> = (0..48000).map(|i| r.tick(if i < 24000 { [0.5; 2] } else { [0.0; 2] }, 0.0)[0]).collect();
        let (on, off) = (rms(&y[12000..24000]), rms(&y[45000..]));
        let want = 0.5 * 10f64.powf(-24.0 / 20.0);
        assert!((on / want).log10().abs() < 0.2, "FLOOR level {on} vs {want}");
        assert!(off < on * 0.01, "silence in = silence out: {off}");
        for color in 0..3 {
            let mut g = Rain::new(sr);
            g.set(&RainParams { mode: MODE_GEN, color, level_db: -12.0, crackle: 0.0, mod_depth: 0.0, band: open, ..RainParams::default() });
            let y: Vec<f64> = (0..48000).map(|_| g.tick([0.0; 2], 0.0)[0]).collect();
            let want = 10f64.powf(-12.0 / 20.0);
            assert!((rms(&y[4800..]) / want).log10().abs() < 0.25, "GEN colour {color}: {}", rms(&y[4800..]));
        }
    }
}
