//! RESONATOR (spec 19.4, METAL promoted): a modal bank struck by the input. Ten modes, each a pair of two-pole resonators
//! detuned apart (the beating of a real bowl), panned alternately. INHARM moves the mode ratios from a singing bowl (0)
//! through a bell (0.5) to a cymbal's dense cluster (1); TUNE sets the lowest mode (a note); DECAY the ring time; BRIGHT
//! how long and loud the upper modes ring against the lowest. Noise-normalised resonators (a broadband strike rings at about
//! its own level) behind a soft ceiling at the output.

use std::f64::consts::{PI, TAU};

pub const MODES: usize = 10;
const BOWL: [f64; MODES] = [1.0, 2.71, 5.03, 7.91, 11.3, 15.2, 19.6, 24.5, 29.9, 35.8];
const BELL: [f64; MODES] = [1.0, 2.0, 2.38, 3.0, 4.0, 5.0, 5.33, 6.0, 8.0, 10.66];
const CYMBAL: [f64; MODES] = [1.0, 1.47, 1.98, 2.44, 2.89, 3.47, 4.11, 4.62, 5.31, 6.07];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResoParams {
    /// the lowest mode as a MIDI note (24..96, fractional)
    pub tune: f64,
    /// 0 bowl .. 0.5 bell .. 1 cymbal
    pub inharm: f64,
    /// 0..1 = 0.2 .. 20 s
    pub decay: f64,
    /// pair detune 0..1 (up to +-0.6 %)
    pub detune: f64,
    pub bright: f64,
}

impl Default for ResoParams {
    fn default() -> Self {
        Self { tune: 48.0, inharm: 0.0, decay: 0.7, detune: 0.35, bright: 0.5 }
    }
}

/// The mode ratio for an INHARM.
pub fn ratio(i: usize, inharm: f64) -> f64 {
    let h = inharm.clamp(0.0, 1.0) * 2.0;
    let (a, b, t) = if h <= 1.0 { (BOWL[i], BELL[i], h) } else { (BELL[i], CYMBAL[i] * 2.3, h - 1.0) };
    (a.ln() + (b.ln() - a.ln()) * t).exp()
}

#[derive(Clone, Copy, Default)]
struct Res {
    c1: f64,
    c2: f64,
    g: f64,
    y1: f64,
    y2: f64,
    x1: f64,
    x2: f64,
}

impl Res {
    fn set(&mut self, f: f64, t60: f64, sr: f64) {
        let r = 10f64.powf(-3.0 / (t60 * sr));
        let w = TAU * f / sr;
        self.c1 = 2.0 * r * w.cos();
        self.c2 = -r * r;
        // noise-normalised: white noise in gives about its own power out (a long mode is audible from a broadband strike)
        self.g = (2.0 * (1.0 - r * r)).sqrt() * 0.5;
    }

    #[inline]
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.g * (x - self.x2) + self.c1 * self.y1 + self.c2 * self.y2 + 1e-24;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

pub struct Resonator {
    sr: f64,
    r: [[Res; 2]; MODES],
    amp: [f64; MODES],
    on: [bool; MODES],
    pan: [(f64, f64); MODES],
}

impl Resonator {
    pub fn new(sr: f64) -> Self {
        let pan = core::array::from_fn(|i| {
            let p = if i % 2 == 0 { 0.85 } else { -0.85 };
            let a = (p + 1.0) * 0.25 * PI;
            (a.cos(), a.sin())
        });
        let mut s = Self { sr, r: [[Res::default(); 2]; MODES], amp: [0.0; MODES], on: [false; MODES], pan };
        s.set(&ResoParams::default());
        s
    }

    pub fn clear(&mut self) {
        for p in self.r.iter_mut().flatten() {
            *p = Res { y1: 0.0, y2: 0.0, x1: 0.0, x2: 0.0, ..*p };
        }
    }

    pub fn set(&mut self, p: &ResoParams) {
        let f0 = 440.0 * 2f64.powf((p.tune.clamp(24.0, 96.0) - 69.0) / 12.0);
        let t60 = 0.2 * 100f64.powf(p.decay.clamp(0.0, 1.0));
        let br = p.bright.clamp(0.0, 1.0);
        let dt = 0.006 * p.detune.clamp(0.0, 1.0);
        for i in 0..MODES {
            let f = f0 * ratio(i, p.inharm);
            self.on[i] = f < self.sr * 0.45;
            // upper modes ring shorter and softer the darker it is
            let k = i as f64 / (MODES - 1) as f64;
            let t = t60 / (1.0 + 4.0 * k * (1.0 - br));
            self.amp[i] = 1.0 / (1.0 + 6.0 * k * (1.0 - br) * (1.0 - br)) / (1.0 + i as f64 * 0.15);
            let d = dt * (1.0 + 0.3 * k);
            self.r[i][0].set(f * (1.0 + d), t, self.sr);
            self.r[i][1].set(f * (1.0 - d), t, self.sr);
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let s = 0.5 * (x[0] + x[1]);
        let mut out = [0.0; 2];
        for i in 0..MODES {
            if !self.on[i] {
                continue;
            }
            // the pair split across the sides (the beating moves in the stereo field), each mode panned
            let a = self.r[i][0].tick(s) * self.amp[i];
            let b = self.r[i][1].tick(s) * self.amp[i];
            out[0] += (a + 0.5 * b) * self.pan[i].0;
            out[1] += (b + 0.5 * a) * self.pan[i].1;
        }
        // soft ceiling: a tone landing on a long mode rings loud, as a struck bowl does, but stays bounded
        out.map(|v| {
            let a = v.abs();
            if a < 0.5 {
                v
            } else {
                v.signum() * (0.5 + 0.5 * ((a - 0.5) / 0.5).tanh())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rings_at_the_tuned_note_and_bounds_its_gain() {
        let sr = 48000.0;
        let mut r = Resonator::new(sr);
        r.set(&ResoParams { tune: 57.0, decay: 0.5, ..ResoParams::default() });
        let mut y = Vec::new();
        for i in 0..48000 {
            y.push(r.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] })[0]);
        }
        let g = |f: f64| {
            let w = TAU * f / sr;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in y[4800..].iter().enumerate() {
                re += v * (w * i as f64).cos();
                im += v * (w * i as f64).sin();
            }
            (re * re + im * im).sqrt()
        };
        assert!(g(220.0) > 5.0 * g(300.0), "A3 rings");
        // a full-scale sine at the mode stays below the strike's own level
        let mut r = Resonator::new(sr);
        r.set(&ResoParams { tune: 57.0, decay: 1.0, detune: 0.0, ..ResoParams::default() });
        let pk = (0..96000).map(|i| r.tick([(TAU * 220.0 * i as f64 / sr).sin(); 2])[0].abs()).fold(0.0, f64::max);
        assert!(pk < 1.5, "{pk}");
    }
}
