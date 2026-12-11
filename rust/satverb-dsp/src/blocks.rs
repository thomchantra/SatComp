//! Building blocks shared by the algos: a fractional delay line, the Schroeder allpass, one-poles, the wobble LFO, the
//! level-neutral loop shaper and a two-grain pitch shifter. f64, no allocation after `new`.

use satcomp_dsp::shapers::shaper;
use std::f64::consts::{PI, TAU};

/// Samples mirrored past the end of a `Line`'s buffer (a read's four taps never wrap).
const MIRROR: usize = 4;

/// A delay line with 4-point Hermite reads, stored as f32 (half the memory; the math stays f64). Read before you push: `read(d)` is the sample written `d` pushes ago, counted
/// from the push that comes next (so `d` = the delay in samples), `d` >= 2.
pub struct Line {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
}

impl Line {
    pub fn new(max: usize) -> Self {
        let n = (max + 8).next_power_of_two();
        // MIRROR samples past the end copy the first ones, so a read's four taps are contiguous (no wrap)
        Self { buf: vec![0.0f32; n + MIRROR], mask: n - 1, w: 0 }
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    /// The longest delay `read` can serve.
    pub fn cap(&self) -> f64 {
        (self.mask - 4) as f64
    }

    #[inline]
    pub fn push(&mut self, x: f64) {
        self.w = (self.w + 1) & self.mask;
        // SAFETY: w <= mask < buf.len(); w + mask + 1 < mask + 1 + MIRROR = buf.len() when w < MIRROR
        unsafe {
            *self.buf.get_unchecked_mut(self.w) = x as f32;
            if self.w < MIRROR {
                *self.buf.get_unchecked_mut(self.w + self.mask + 1) = x as f32;
            }
        }
    }

    /// The sample `d` pushes old (d >= 1, integer).
    #[inline]
    pub fn tap(&self, d: usize) -> f64 {
        self.buf[(self.w + self.mask + 1 - ((d - 1) & self.mask)) & self.mask] as f64
    }

    #[inline]
    pub fn read(&self, d: f64) -> f64 {
        let d = d.clamp(2.0, self.cap());
        let i = d as usize;
        let f = d - i as f64;
        // the four taps (i - 1 .. i + 2 pushes old) sit at q + 3 .. q, q = w + 1 - (i + 2) (mod n): contiguous thanks to the mirror
        let q = (self.w + 2 * (self.mask + 1) - ((i + 1) & self.mask)) & self.mask;
        // SAFETY: q <= mask, so q + 3 < mask + 1 + MIRROR = buf.len()
        let t = unsafe { self.buf.get_unchecked(q..q + 4) };
        let (x2, x1, x0, xm1) = (t[0] as f64, t[1] as f64, t[2] as f64, t[3] as f64);
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }
}

/// Schroeder allpass around a delay line: v = x + g z, y = z - g v.
pub struct Ap {
    pub line: Line,
}

impl Ap {
    pub fn new(max: usize) -> Self {
        Self { line: Line::new(max) }
    }

    #[inline]
    pub fn tick(&mut self, x: f64, d: f64, g: f64) -> f64 {
        let z = self.line.read(d);
        let v = x + g * z;
        self.line.push(v);
        z - g * v
    }
}

/// One-pole low-pass `y += a (x - y)`; the high-pass is `x - lp(x)`.
#[derive(Clone, Copy, Default)]
pub struct OnePole {
    y: f64,
}

impl OnePole {
    #[inline]
    pub fn lp(&mut self, x: f64, a: f64) -> f64 {
        self.y += a * (x - self.y) + 1e-24;
        self.y
    }

    #[inline]
    pub fn hp(&mut self, x: f64, a: f64) -> f64 {
        x - self.lp(x, a)
    }

    pub fn reset(&mut self) {
        self.y = 0.0;
    }
}

/// One-pole coefficient for a cutoff (1 = open).
pub fn coef(fc: f64, sr: f64) -> f64 {
    1.0 - (-TAU * fc.min(sr * 0.49) / sr).exp()
}

/// xorshift64*, values in -1..1.
#[derive(Clone, Copy)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    #[inline]
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        v as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// sin(pi u) for |u| <= 0.5: odd Taylor series to the 13th power (error < 1e-9), no libm call.
#[inline]
pub fn sin_pi_half(u: f64) -> f64 {
    let x = PI * u;
    let x2 = x * x;
    x * (1.0
        + x2 * (-1.0 / 6.0
            + x2 * (1.0 / 120.0
                + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362880.0 + x2 * (-1.0 / 39916800.0 + x2 * (1.0 / 6227020800.0)))))))
}

/// sin(2 pi ph) for ph in 0..1 (folded onto `sin_pi_half`).
#[inline]
pub fn sin_turn(ph: f64) -> f64 {
    let v = 2.0 * ph;
    let (w, s) = if v < 1.0 { (v, 1.0) } else { (v - 1.0, -1.0) };
    // sin(pi w), w in 0..1 = sin(pi (0.5 - |w - 0.5|))
    s * sin_pi_half(0.5 - (w - 0.5).abs())
}

/// WOBBLE's LFO: smooth random (cosine between random targets) or a sine, -1..1, each instance on its own phase.
#[derive(Clone, Copy)]
pub struct Wob {
    ph: f64,
    a: f64,
    b: f64,
    rng: Rng,
}

impl Wob {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let ph = (rng.next() + 1.0) * 0.5;
        let (a, b) = (rng.next(), rng.next());
        Self { ph, a, b, rng }
    }

    /// `inc` = rate / sr.
    #[inline]
    pub fn tick(&mut self, inc: f64, sine: bool) -> f64 {
        self.tick_mix(inc, if sine { 0.0 } else { 1.0 })
    }

    /// `tick` with the shape as a blend: `rnd` 0 = the sine, 1 = the smooth random (exactly either at the ends).
    #[inline]
    pub fn tick_mix(&mut self, inc: f64, rnd: f64) -> f64 {
        self.ph += inc;
        if self.ph >= 1.0 {
            self.ph -= 1.0;
            self.a = self.b;
            self.b = self.rng.next();
        }
        let sine = || sin_turn(self.ph);
        // 0.5 - 0.5 cos(pi ph) = 0.5 + 0.5 sin(pi (ph - 0.5))
        let rand = || self.a + (self.b - self.a) * (0.5 + 0.5 * sin_pi_half(self.ph - 0.5));
        if rnd >= 1.0 {
            rand()
        } else if rnd <= 0.0 {
            sine()
        } else {
            sine() + (rand() - sine()) * rnd
        }
    }
}

/// A `Wob` at control rate: the owner calls `aim` every WOB_STEP samples (one counter for all its wobbles) and `next` every
/// sample, a linear ramp between the evaluated points. The wobble moves at ~0.1 .. 10 Hz, so over 16 samples the line is its
/// curve (renders differ from the per-sample wobble by about -140 dB); it saves a sine per sample per wobble.
pub struct WobRamp {
    w: Wob,
    v: f64,
    d: f64,
}

pub const WOB_STEP: u32 = 16;

impl WobRamp {
    pub fn new(seed: u64) -> Self {
        let mut w = Wob::new(seed);
        let v = w.tick(0.0, false);
        Self { w, v, d: 0.0 }
    }

    /// Aim at the value WOB_STEP samples on (`inc` = rate / sr per sample, `rnd` the shape, as `Wob::tick_mix`).
    #[inline]
    pub fn aim(&mut self, inc: f64, rnd: f64) {
        let t = self.w.tick_mix(inc * WOB_STEP as f64, rnd);
        self.d = (t - self.v) * (1.0 / WOB_STEP as f64);
    }

    /// Advance one sample and return the value (what `Wob::tick` returns after its advance).
    #[inline]
    pub fn next(&mut self) -> f64 {
        self.v += self.d;
        self.v
    }

    /// The current value (no advance).
    #[inline]
    pub fn value(&self) -> f64 {
        self.v
    }
}

/// tanh(u) for |u| < 1.5: Lambert's continued fraction to 7 terms as a rational (error < 4e-10 there).
#[inline]
pub fn tanh_small(u: f64) -> f64 {
    let u2 = u * u;
    u * (135135.0 + u2 * (17325.0 + u2 * (378.0 + u2))) / (135135.0 + u2 * (62370.0 + u2 * (3150.0 + 28.0 * u2)))
}

/// The shaper in a feedback loop (TANK's rule from satfilt-dsp fx.rs): level-neutral, small-signal gain 1 whatever the drive,
/// so the loop gain stays the feedback gain and DRIVE only sets how hard loud tails get bitten. A soft ceiling at +-2..3 keeps
/// feedback past 100 % bounded even with the shaper at its cleanest.
#[derive(Clone, Copy, Debug)]
pub struct LoopShaper {
    pub sel: i32,
    pub g: f64,
}

impl Default for LoopShaper {
    fn default() -> Self {
        Self { sel: 1, g: 0.25 }
    }
}

impl LoopShaper {
    /// DRIVE 0..1: gain 0.25 (clean below about -6 dBFS in the loop) .. 8.
    pub fn new(sel: i32, drive: f64) -> Self {
        Self { sel, g: 0.25 * 32f64.powf(drive.clamp(0.0, 1.0)) }
    }

    #[inline]
    pub fn tick(&self, x: f64) -> f64 {
        let u = x * self.g;
        // Tanh (the default ceiling, in every reverb loop even with the strip off): a rational form below |u| 1.5
        // (error < 4e-10), libm's exp past it. Below 1e-12 it flushes to 0 as the exp form did (exp(2u) rounds to 1),
        // which keeps the loops' 1e-24 anti-denormal offsets from circulating: silence stays exactly silent.
        let y = if self.sel == 1 && u.abs() < 1.5 {
            if u.abs() < 1e-12 {
                0.0
            } else {
                tanh_small(u)
            }
        } else {
            shaper(self.sel, u)
        } / self.g;
        let a = y.abs();
        if a < 2.0 {
            y
        } else {
            y.signum() * (2.0 + (a - 2.0).tanh())
        }
    }
}

/// Two read heads crossfaded with Hann windows over a 50 ms grain (the classic delay-line pitch shifter). Cheap and smooth in
/// a diffuse tail, which hides its grain rate.
pub struct Shifter {
    line: Line,
    ph: f64,
    win: f64,
}

impl Shifter {
    pub fn new(sr: f64) -> Self {
        let win = (0.05 * sr).round();
        Self { line: Line::new(win as usize + 8), ph: 0.0, win }
    }

    pub fn clear(&mut self) {
        self.line.clear();
    }

    /// `ratio` = the pitch ratio (2 = an octave up).
    #[inline]
    pub fn tick(&mut self, x: f64, ratio: f64) -> f64 {
        self.line.push(x);
        self.ph = (self.ph + (1.0 - ratio) / self.win).rem_euclid(1.0);
        let p2 = (self.ph + 0.5) % 1.0;
        let w1 = 0.5 - 0.5 * (TAU * self.ph).cos();
        let w2 = 0.5 - 0.5 * (TAU * p2).cos();
        self.line.read(2.0 + self.ph * self.win) * w1 + self.line.read(2.0 + p2 * self.win) * w2
    }
}

/// First-order allpass (a + z^-1) / (1 + a z^-1): the spring's dispersion stage.
#[derive(Clone, Copy, Default)]
pub struct Ap1 {
    s: f64,
}

impl Ap1 {
    #[inline]
    pub fn tick(&mut self, x: f64, a: f64) -> f64 {
        let y = a * x + self.s;
        self.s = x - a * y + 1e-24;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_sines_match_libm() {
        for i in 0..=10000 {
            let ph = i as f64 / 10000.0 * 0.99999;
            assert!((sin_turn(ph) - (TAU * ph).sin()).abs() < 1e-8, "{ph}");
            let u = ph - 0.5;
            assert!((sin_pi_half(u) - (PI * u).sin()).abs() < 1e-8, "{u}");
        }
    }

    #[test]
    fn the_small_tanh_matches_the_shaper() {
        for i in -15000..15000 {
            let u = i as f64 / 10000.0;
            assert!((tanh_small(u) - shaper(1, u)).abs() < 4e-10, "{u}");
        }
    }

    #[test]
    fn a_line_delays_by_whole_and_fractional_samples() {
        let mut l = Line::new(64);
        for i in 0..40 {
            l.push(i as f64);
        }
        // the next push would be 40: 10 samples back from it is 30
        assert!((l.read(10.0) - 30.0).abs() < 1e-9);
        assert!((l.read(10.5) - 29.5).abs() < 1e-9, "linear data reads linear: {}", l.read(10.5));
        assert_eq!(l.tap(1), 39.0);
    }

    #[test]
    fn the_allpass_keeps_energy() {
        let mut a = Ap::new(256);
        let (mut ein, mut eout) = (0.0, 0.0);
        let mut r = Rng::new(3);
        for i in 0..48000 {
            let x = if i < 4000 { r.next() } else { 0.0 };
            let y = a.tick(x, 113.0, 0.6);
            ein += x * x;
            eout += y * y;
        }
        assert!((eout / ein - 1.0).abs() < 0.01, "{}", eout / ein);
    }

    #[test]
    fn the_loop_shaper_is_unity_small_and_bounded_large() {
        for d in [0.0, 0.5, 1.0] {
            let s = LoopShaper::new(1, d);
            assert!((s.tick(1e-4) / 1e-4 - 1.0).abs() < 1e-3);
            assert!(s.tick(1e6).abs() <= 3.0);
        }
    }

    #[test]
    fn the_shifter_moves_a_tone_an_octave_up() {
        let sr = 48000.0;
        let mut s = Shifter::new(sr);
        let f = 440.0;
        let n = 48000;
        let y: Vec<f64> = (0..n).map(|i| s.tick((TAU * f * i as f64 / sr).sin(), 2.0)).collect();
        // energy at 880 vs 440 over the second half (Goertzel)
        let g = |fq: f64| {
            let w = TAU * fq / sr;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in y[n / 2..].iter().enumerate() {
                re += v * (w * i as f64).cos();
                im += v * (w * i as f64).sin();
            }
            (re * re + im * im).sqrt()
        };
        assert!(g(880.0) > 4.0 * g(440.0), "880 {} 440 {}", g(880.0), g(440.0));
    }
}
