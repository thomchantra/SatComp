//! RESONATOR (spec 19.4, METAL promoted): a modal bank struck by the input. Ten modes, each a pair of two-pole resonators
//! detuned apart (the beating of a real bowl), panned alternately. INHARM moves the mode ratios from a singing bowl (0)
//! through a bell (0.5) to a cymbal's dense cluster (1); TUNE sets the lowest mode (a note); DECAY the ring time; BRIGHT
//! how long and loud the upper modes ring against the lowest. Noise-normalised resonators (a broadband strike rings at about
//! its own level) behind a soft ceiling at the output.
//!
//! Pass 3 (spec 20.5): MOD / RATE = a vibrato on the output (a modulated delay per side, a quarter cycle apart), TAME = a
//! limiter on each of the two lowest modes at the source: the accent mode (TUNE, the loudest and longest) and its neighbour.
//! A tone landing on a long mode gains roughly with sqrt(T60) (about +50 dB at 20 s); TAME holds those modes down while
//! they ring loud, so a broadband strike rings as before and the other partials never pump.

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
    /// vibrato depth 0..1 (0 .. 50 cents) and rate (Hz)
    pub mod_depth: f64,
    pub mod_rate: f64,
    /// 0..1
    pub tame: f64,
}

impl Default for ResoParams {
    fn default() -> Self {
        Self { tune: 48.0, inharm: 0.0, decay: 0.7, detune: 0.35, bright: 0.5, mod_depth: 0.0, mod_rate: 5.0, tame: 0.25 }
    }
}

/// The TAME weight of each mode: full on the accent (mode 0), half on its neighbour.
const TAME_W: [f64; 2] = [1.0, 0.5];
/// The vibrato's longest swing, s.
const VIB_MAX_S: f64 = 0.04;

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
    /// TAME: per tamed mode its level follower and gain; the threshold, the ratio exponent per mode, follower coefficients
    env: [f64; 2],
    tg: [f64; 2],
    thr: f64,
    tame: f64,
    att: f64,
    rel: f64,
    /// vibrato: the delay lines, phase, increment and swing (samples)
    vib: [crate::blocks::Line; 2],
    ph: f64,
    vinc: f64,
    vamp: f64,
}

impl Resonator {
    pub fn new(sr: f64) -> Self {
        let pan = core::array::from_fn(|i| {
            let p = if i % 2 == 0 { 0.85 } else { -0.85 };
            let a = (p + 1.0) * 0.25 * PI;
            (a.cos(), a.sin())
        });
        let n = (VIB_MAX_S * 2.0 * sr) as usize + 8;
        let mut s = Self {
            sr,
            r: [[Res::default(); 2]; MODES],
            amp: [0.0; MODES],
            on: [false; MODES],
            pan,
            env: [0.0; 2],
            tg: [1.0; 2],
            thr: 1.0,
            tame: 0.0,
            att: 1.0 - (-1.0 / (0.004 * sr)).exp(),
            rel: 1.0 - (-1.0 / (0.15 * sr)).exp(),
            vib: [crate::blocks::Line::new(n), crate::blocks::Line::new(n)],
            ph: 0.0,
            vinc: 0.0,
            vamp: 0.0,
        };
        s.set(&ResoParams::default());
        s
    }

    pub fn clear(&mut self) {
        for p in self.r.iter_mut().flatten() {
            *p = Res { y1: 0.0, y2: 0.0, x1: 0.0, x2: 0.0, ..*p };
        }
        self.env = [0.0; 2];
        self.tg = [1.0; 2];
        self.vib.iter_mut().for_each(|l| l.clear());
    }

    pub fn set(&mut self, p: &ResoParams) {
        let f0 = 440.0 * 2f64.powf((p.tune.clamp(24.0, 96.0) - 69.0) / 12.0);
        let t60 = 0.2 * 100f64.powf(p.decay.clamp(0.0, 1.0));
        let br = p.bright.clamp(0.0, 1.0);
        let dt = 0.006 * p.detune.clamp(0.0, 1.0);
        // TAME 0 = off; up to 1 the limit falls from -6 to -24 dBFS per tamed mode
        self.tame = p.tame.clamp(0.0, 1.0);
        self.thr = 10f64.powf(-(6.0 + 18.0 * self.tame) / 20.0);
        // vibrato: a sine swing whose pitch deviation is MOD x 50 cents at any rate (dev = 2 pi f A / sr)
        let rate = p.mod_rate.clamp(0.05, 20.0);
        let dev = (2f64.powf(0.5 * p.mod_depth.clamp(0.0, 1.0) / 12.0) - 1.0).max(0.0);
        self.vinc = rate / self.sr;
        self.vamp = (dev * self.sr / (TAU * rate)).min(VIB_MAX_S * self.sr);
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
            let mut a = self.r[i][0].tick(s) * self.amp[i];
            let mut b = self.r[i][1].tick(s) * self.amp[i];
            if i < 2 && self.tame > 0.0 {
                let l = a.abs().max(b.abs());
                let c = if l > self.env[i] { self.att } else { self.rel };
                self.env[i] += (l - self.env[i]) * c;
                // over the limit: pull down by (thr / env)^w (w = 1 a hard limit on the accent, 0.5 half as much on its neighbour)
                let want = if self.env[i] > self.thr { (self.thr / self.env[i]).powf(TAME_W[i]) } else { 1.0 };
                let c = if want < self.tg[i] { self.att } else { self.rel };
                self.tg[i] += (want - self.tg[i]) * c;
                a *= self.tg[i];
                b *= self.tg[i];
            }
            out[0] += (a + 0.5 * b) * self.pan[i].0;
            out[1] += (b + 0.5 * a) * self.pan[i].1;
        }
        // the lines always run, so turning MOD up starts from the ring itself
        self.vib[0].push(out[0]);
        self.vib[1].push(out[1]);
        if self.vamp > 0.0 {
            self.ph += self.vinc;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
            }
            for c in 0..2 {
                let t = self.vamp * (1.0 + (TAU * (self.ph + 0.25 * c as f64)).sin()) + 2.0;
                out[c] = self.vib[c].read(t);
            }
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

    #[test]
    fn tame_holds_a_tone_on_the_accent_mode_and_leaves_a_strike_alone() {
        let sr = 48000.0;
        let p = ResoParams { tune: 57.0, decay: 1.0, detune: 0.0, ..ResoParams::default() };
        let tone_pk = |tame: f64| {
            let mut r = Resonator::new(sr);
            r.set(&ResoParams { tame, ..p });
            (0..96000).map(|i| r.tick([0.25 * (TAU * 220.0 * i as f64 / sr).sin(); 2])[0].abs()).skip(48000).fold(0.0, f64::max)
        };
        let (open, tamed) = (tone_pk(0.0), tone_pk(1.0));
        assert!(tamed < 0.5 * open, "tamed {tamed} vs {open}");
        // a single click rings under the limit: TAME changes nothing
        let strike = |tame: f64| {
            let mut r = Resonator::new(sr);
            r.set(&ResoParams { tame, ..p });
            (0..24000).map(|i| r.tick(if i == 0 { [0.5; 2] } else { [0.0; 2] })[0]).collect::<Vec<_>>()
        };
        let d: f64 = strike(0.0).iter().zip(strike(0.5)).map(|(a, b)| (a - b).abs()).sum();
        assert!(d < 1e-6, "{d}");
    }

    #[test]
    fn vibrato_moves_the_ring() {
        let sr = 48000.0;
        let run = |m: f64| {
            let mut r = Resonator::new(sr);
            r.set(&ResoParams { tune: 57.0, mod_depth: m, mod_rate: 5.0, ..ResoParams::default() });
            (0..24000).map(|i| r.tick(if i == 0 { [0.5; 2] } else { [0.0; 2] })[0]).collect::<Vec<_>>()
        };
        let d: f64 = run(0.0).iter().zip(run(1.0)).map(|(a, b)| (a - b).abs()).sum();
        assert!(d > 0.1, "{d}");
    }
}
