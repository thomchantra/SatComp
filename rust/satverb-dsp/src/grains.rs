//! The grain engine behind VAPORIZE and SHIMMER (spec 19.4). A 4.5 s stereo buffer, up to `VOICES` grains reading it, each
//! with its own read position, pitch, direction, length, pan, gain and FX wet, all fixed at the grain's birth.
//!
//! Randomness: every RAND'd parameter draws from its own seeded generator (no two params share a draw); the draws are
//! sample-and-held at RAND RATE, and grains born in between read the held values. At `RATE_PER_GRAIN` and above every grain
//! draws fresh. Spawning itself carries a fixed 25 % timing jitter (regular births at DENSITY would buzz at that rate).
//!
//! A grain plays forward (its read position drifts by 1 - ratio per sample) or reversed (it walks back through the buffer,
//! drift 1 + ratio); its start is clamped so the whole grain stays inside what has been written.

use crate::blocks::{Line, Rng};
use satcomp_dsp::shapers::shaper;
use std::f64::consts::PI;

pub const VOICES: usize = 64;
pub const SHAPE_NAMES: [&str; 8] = ["HANN", "TRIANGLE", "SAW UP", "SAW DOWN", "SQUARE", "TRAPEZOID", "EXP RISE", "EXP FALL"];
pub const FX_NAMES: [&str; 5] = ["OFF", "LPF", "BPF", "HPF", "SAT"];
pub const FX_OFF: u8 = 0;
pub const FX_LPF: u8 = 1;
pub const FX_BPF: u8 = 2;
pub const FX_HPF: u8 = 3;
pub const FX_SAT: u8 = 4;
/// The interval sets (spec 21.4, label SET): PITCH and its random draws land on these intervals from what plays (no key:
/// the shift is relative). Chord tones, not scales: a random draw stays consonant and turns any material into a chord.
pub const SET_NAMES: [&str; 11] = ["OCT", "5TH", "4TH", "SUS", "MAJ", "MIN", "7TH", "DOM7", "MAJ7", "MIN7", "CHROM"];
const SET_STEPS: [&[i32]; 11] = [
    &[0],
    &[0, 7],
    &[0, 5],
    &[0, 5, 7],
    &[0, 4, 7],
    &[0, 3, 7],
    &[0, 7, 10],
    &[0, 4, 7, 10],
    &[0, 4, 7, 11],
    &[0, 3, 7, 10],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
];
/// every semitone (SHIMMER's grains, which take no draw)
pub const SET_CHROM: u8 = 10;
/// the most entries a random pitch pool holds: CHROM over +-24 st (49) plus the root's four octaves
pub const POOL_CAP: usize = 64;

/// The random pitch pool for `set` within +-`range` semitones of `center` (PITCH, already on the set): every set member in
/// reach (counted from what plays, so a draw never leaves the set), and once the range passes an octave PITCH's octaves
/// (+-12, +-24 in reach) a second time, so draws double the root more often ("wider pitch doubling", owner 21.10). A draw
/// picks one entry, evenly; entries are absolute semitones.
pub fn pitch_pool(set: u8, center: f64, range: f64) -> ([i8; POOL_CAP], u8) {
    let steps = SET_STEPS[(set as usize).min(SET_STEPS.len() - 1)];
    let c = center.round().clamp(-24.0, 24.0) as i32;
    let r = range.clamp(0.0, 24.0).floor() as i32;
    let mut pool = [0i8; POOL_CAP];
    let mut n = 0usize;
    for st in (c - r)..=(c + r) {
        if steps.contains(&st.rem_euclid(12)) && n < POOL_CAP {
            pool[n] = st as i8;
            n += 1;
        }
    }
    if r > 12 {
        for o in [-24i32, -12, 12, 24] {
            if o.abs() <= r && n < POOL_CAP {
                pool[n] = (c + o) as i8;
                n += 1;
            }
        }
    }
    (pool, n as u8)
}

/// VAPORIZE's chord tones (pass 8): the set's members above PITCH within its octave, the root left out (OCT: the root only,
/// for the octave stack to double). A grain that leaves PITCH (CHANCE) picks one evenly.
pub fn chord_pool(set: u8, center: f64) -> ([i8; POOL_CAP], u8) {
    let steps = SET_STEPS[(set as usize).min(SET_STEPS.len() - 1)];
    let c = center.round().clamp(-24.0, 24.0) as i32;
    let mut pool = [0i8; POOL_CAP];
    let mut n = 0usize;
    for &st in steps.iter().filter(|&&s| s != 0 || steps.len() == 1) {
        pool[n] = (c + st) as i8;
        n += 1;
    }
    (pool, n as u8)
}

/// The octave stack's names (VAPORIZE OCT): a grain on a chord tone may also move an octave down, up, or either.
pub const OCT_NAMES: [&str; 4] = ["OFF", "-1", "+1", "BOTH"];

/// `st` semitones moved to the nearest interval of `scale` (an interval set; ties go toward 0).
pub fn snap_scale(scale: u8, st: f64) -> f64 {
    let steps = SET_STEPS[(scale as usize).min(SET_STEPS.len() - 1)];
    let c = st.round() as i32;
    let mut best = 0i32;
    let mut bd = f64::MAX;
    for n in (c - 12)..=(c + 12) {
        if steps.contains(&n.rem_euclid(12)) {
            let d = (n as f64 - st).abs() + if n.abs() > (st.abs().round() as i32) { 1e-9 } else { 0.0 };
            if d < bd {
                bd = d;
                best = n;
            }
        }
    }
    best as f64
}

/// RAND RATE at or above this: every grain draws fresh.
pub const RATE_PER_GRAIN: f64 = 100.0;
pub const BUF_S: f64 = 4.5;
/// Hard edges (SQUARE, the saws) get this fade, s.
const EDGE_S: f64 = 0.001;

/// The window of `shape` at `t` 0..1.
#[inline]
pub fn window(shape: u8, t: f64) -> f64 {
    match shape {
        1 => 1.0 - (2.0 * t - 1.0).abs(),
        2 => t,
        3 => 1.0 - t,
        4 => 1.0,
        5 => (4.0 * t).min(4.0 * (1.0 - t)).min(1.0),
        6 => ((4.0 * t).exp() - 1.0) / (4f64.exp() - 1.0),
        7 => ((4.0 * (1.0 - t)).exp() - 1.0) / (4f64.exp() - 1.0),
        // Hann: 0.5 - 0.5 cos(2 pi t) = sin(pi t)^2 (the polynomial sine, no libm call)
        _ => {
            let s = crate::blocks::sin_pi_half(0.5 - (t - 0.5).abs());
            s * s
        }
    }
}

/// Mean square of each window over a grain (for the overlap normalisation).
const WIN_MS: [f64; 8] = [0.375, 1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 1.0, 5.0 / 6.0, 0.2, 0.2];

/// What the engine reads per sample (derived by VAPORIZE / SHIMMER from their params).
#[derive(Clone, Copy, Debug)]
pub struct GrainSet {
    pub shape: u8,
    /// grains per second
    pub density: f64,
    /// grain length, s, and its random range 0..1 (up to x/÷ 3)
    pub len: f64,
    pub len_rand: f64,
    /// pitch, semitones (on the set); CHANCE 0..1 (how often a grain leaves it for one of `pool`, `chord_pool`) and the
    /// octave stack (OCT_NAMES); DETUNE = random cents (0..100)
    pub sem: f64,
    pub sem_rand: f64,
    pub oct: u8,
    pub pool: [i8; POOL_CAP],
    pub n_pool: u8,
    pub detune_ct: f64,
    /// SET_NAMES index
    pub scale: u8,
    /// DUAL: each grain goes +sem or -sem alternately
    pub dual: bool,
    /// the reversed share 0..1
    pub rev: f64,
    /// how far back grains start, s, and its random range 0..1 (back to 0 .. 2x)
    pub pos: f64,
    pub pos_rand: f64,
    /// -1..1 and random range 0..1
    pub pan: f64,
    pub pan_rand: f64,
    /// linear gain and its random range 0..1 (down to silence at 1)
    pub gain: f64,
    pub gain_rand: f64,
    /// sample-and-hold rate, Hz (>= RATE_PER_GRAIN: per grain)
    pub rand_rate: f64,
    /// per-grain FX: kind, the shaper (FX_SAT), DRIVE 0..1 (cutoff for the filters), RAND = per-grain wet range
    pub fx: u8,
    pub fx_shape: i32,
    pub fx_drive: f64,
    pub fx_rand: f64,
    /// extra timing jitter on top of the fixed 25 % (SHIMMER's roughness)
    pub jitter: f64,
}

impl Default for GrainSet {
    fn default() -> Self {
        Self {
            shape: 0,
            density: 25.0,
            len: 0.15,
            len_rand: 0.0,
            sem: 0.0,
            sem_rand: 0.0,
            oct: 0,
            detune_ct: 0.0,
            pool: [0; POOL_CAP],
            n_pool: 0,
            scale: SET_CHROM,
            dual: false,
            rev: 0.0,
            pos: 0.1,
            pos_rand: 0.0,
            pan: 0.0,
            pan_rand: 0.0,
            gain: 1.0,
            gain_rand: 0.0,
            rand_rate: RATE_PER_GRAIN,
            fx: FX_OFF,
            fx_shape: 0,
            fx_drive: 0.5,
            fx_rand: 0.0,
            jitter: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    on: bool,
    d: f64,
    /// the right side reads this much further back (PAN RAND spreads a mono source in time as well as level)
    off: f64,
    step: f64,
    len: f64,
    /// 1 / len
    inv_len: f64,
    age: f64,
    gl: f64,
    gr: f64,
    wet: f64,
    /// SVF coefficients (g, k) and state per channel
    g: f64,
    k: f64,
    s: [[f64; 2]; 2],
    pre: f64,
    comp: f64,
}

/// The random streams, one per parameter.
const R_LEN: usize = 0;
const R_SEM: usize = 1;
const R_POS: usize = 2;
const R_PAN: usize = 3;
const R_GAIN: usize = 4;
const R_DET: usize = 5;
const R_FX: usize = 6;
const R_REV: usize = 7;
const STREAMS: usize = 8;

pub struct Grains {
    sr: f64,
    buf: [Line; 2],
    written: f64,
    v: [Voice; VOICES],
    spawn: f64,
    next: f64,
    jit: Rng,
    rng: [Rng; STREAMS],
    held: [f64; STREAMS],
    clock: f64,
    flip: bool,
    /// 1 / the hard-edge fade length (samples)
    inv_edge: f64,
}

impl Grains {
    /// `seed` keeps engines apart (each instance its own streams).
    pub fn new(sr: f64, seed: u64) -> Self {
        let mut rng: [Rng; STREAMS] = core::array::from_fn(|i| Rng::new(seed * 131 + 17 + i as u64 * 7919));
        let held = core::array::from_fn(|i| rng[i].next());
        Self {
            sr,
            buf: [Line::new((BUF_S * sr) as usize), Line::new((BUF_S * sr) as usize)],
            written: 0.0,
            v: [Voice::default(); VOICES],
            spawn: 0.0,
            next: 1.0,
            jit: Rng::new(seed * 7 + 3),
            rng,
            held,
            clock: 0.0,
            flip: false,
            inv_edge: 1.0 / (EDGE_S * sr),
        }
    }

    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|l| l.clear());
        self.v = [Voice::default(); VOICES];
        self.written = 0.0;
        self.spawn = 0.0;
    }

    /// Treat the whole (silent) buffer as written: grains may read anywhere back at once (GRAIN DELAY: a grain TIME back
    /// reads silence until the input gets there, instead of being pulled forward onto the fresh input).
    pub fn fill(&mut self) {
        self.written = self.buf[0].cap();
    }

    /// The live grains for the editor, without allocating: per grain (position back in the buffer 0..1, negative for a
    /// reversed grain; age 0..1; pan -1..1).
    /// Returns how many were written.
    pub fn snapshot(&self, out: &mut [[f32; 3]]) -> usize {
        let cap = self.buf[0].cap();
        let mut n = 0;
        for v in self.v.iter().filter(|v| v.on) {
            if n == out.len() {
                break;
            }
            let pan = (v.gr - v.gl) / (v.gr + v.gl).max(1e-9);
            // a reversed grain (it walks back through the buffer) is published with its position negated
            let pos = ((v.d / cap) as f32).max(1e-6);
            out[n] = [if v.step > 1.0 { -pos } else { pos }, (v.age / v.len) as f32, pan as f32];
            n += 1;
        }
        n
    }

    /// A draw in -1..1 from stream `i`: the held value, or fresh per grain.
    #[inline]
    fn draw(&mut self, i: usize, per_grain: bool) -> f64 {
        if per_grain {
            self.rng[i].next()
        } else {
            self.held[i]
        }
    }

    fn spawn_one(&mut self, s: &GrainSet) {
        let Some(slot) = self.v.iter().position(|v| !v.on) else { return };
        let pg = s.rand_rate >= RATE_PER_GRAIN;
        let sr = self.sr;
        let u = |x: f64| 0.5 * (x + 1.0);
        let len = (s.len * 3f64.powf(s.len_rand.clamp(0.0, 1.0) * self.draw(R_LEN, pg))).clamp(0.004, 2.0) * sr;
        let mut sem = s.sem;
        if s.sem_rand > 0.0 && s.n_pool > 0 {
            // one draw (RAND RATE holds it): under CHANCE a chord tone, its remainder the octave
            let v = u(self.draw(R_SEM, pg));
            let ch = s.sem_rand.min(1.0);
            if v < ch {
                let n = s.n_pool as usize;
                let x = (v / ch) * n as f64;
                let k = (x as usize).min(n - 1);
                let f = x - k as f64;
                let o = match s.oct {
                    1 if f < 0.5 => -12.0,
                    2 if f < 0.5 => 12.0,
                    3 if f < 1.0 / 3.0 => -12.0,
                    3 if f < 2.0 / 3.0 => 12.0,
                    _ => 0.0,
                };
                sem = s.pool[k] as f64 + o;
            }
        }
        if s.dual {
            self.flip = !self.flip;
            if self.flip {
                sem = -sem;
            }
        }
        sem += s.detune_ct.clamp(0.0, 100.0) * 0.01 * self.draw(R_DET, pg);
        let r = 2f64.powf(sem / 12.0);
        let rev = u(self.draw(R_REV, pg)) < s.rev;
        let step = if rev { 1.0 + r } else { 1.0 - r };
        let cap = self.buf[0].cap() - 8.0;
        let back = s.pos * (1.0 + s.pos_rand.clamp(0.0, 1.0) * self.draw(R_POS, pg));
        let mut d = (back * sr).max(4.0);
        // keep the whole grain inside the written part of the buffer
        let travel = len * step;
        if travel < 0.0 {
            d = d.max(-travel + 4.0);
        }
        let limit = self.written.min(cap);
        if d + travel.max(0.0) > limit {
            d = (limit - travel.max(0.0)).max(4.0);
        }
        if d + travel.max(0.0) > limit + 1.0 || d < 4.0 + (-travel).max(0.0) - 1.0 {
            return; // not enough written yet
        }
        let pan = (s.pan + s.pan_rand.clamp(0.0, 1.0) * self.draw(R_PAN, pg)).clamp(-1.0, 1.0);
        let a = (pan + 1.0) * 0.25 * PI;
        let gain = s.gain * (1.0 - s.gain_rand.clamp(0.0, 1.0) * u(self.draw(R_GAIN, pg)));
        let wet = 1.0 - s.fx_rand.clamp(0.0, 1.0) * u(self.draw(R_FX, pg));
        let off = (s.pan_rand.clamp(0.0, 1.0) * 0.012 * sr * u(self.jit.next())).min((limit - d - travel.max(0.0) - 2.0).max(0.0));
        let (g, k) = match s.fx {
            FX_LPF | FX_BPF | FX_HPF => {
                let fc = (20.0 * 1000f64.powf(s.fx_drive.clamp(0.0, 1.0))).min(sr * 0.45);
                ((PI * fc / sr).tan(), if s.fx == FX_BPF { 1.0 / 1.5 } else { std::f64::consts::SQRT_2 })
            }
            _ => (0.0, 0.0),
        };
        let pre = 10f64.powf(36.0 * s.fx_drive.clamp(0.0, 1.0) / 20.0);
        let comp = if s.fx == FX_SAT { crate::strip::comp_gain(s.fx_shape, s.fx_drive) } else { 1.0 };
        self.v[slot] = Voice {
            on: true,
            d,
            off,
            step,
            len,
            inv_len: 1.0 / len,
            age: 0.0,
            gl: a.cos() * std::f64::consts::SQRT_2 * gain,
            gr: a.sin() * std::f64::consts::SQRT_2 * gain,
            wet,
            g,
            k,
            s: [[0.0; 2]; 2],
            pre,
            comp,
        };
    }

    /// One sample: `x` goes into the buffer when `write` (SHIMMER feeds its loop, VAPORIZE its input), the grains out.
    #[inline]
    pub fn tick(&mut self, x: [f64; 2], write: bool, s: &GrainSet) -> [f64; 2] {
        if write {
            self.buf[0].push(x[0]);
            self.buf[1].push(x[1]);
            self.written += 1.0;
        }
        // the sample-and-hold clock
        if s.rand_rate < RATE_PER_GRAIN {
            self.clock += s.rand_rate.max(0.0) / self.sr;
            if self.clock >= 1.0 {
                self.clock -= self.clock.floor();
                for i in 0..STREAMS {
                    self.held[i] = self.rng[i].next();
                }
            }
        }
        self.spawn += s.density.clamp(0.1, 400.0) / self.sr;
        if self.spawn >= self.next {
            self.spawn -= self.next;
            self.next = (1.0 + (0.25 + s.jitter.clamp(0.0, 1.0) * 0.6) * self.jit.next()).max(0.05);
            self.spawn_one(s);
        }
        // the grains that can overlap: no more than the voices (past that the extra spawns are dropped)
        let overlap = (s.density * s.len).clamp(1.0, VOICES as f64);
        let norm = 1.0 / (overlap * WIN_MS[s.shape.min(7) as usize]).sqrt().max(0.3);
        let mut out = [0.0; 2];
        let cap = self.buf[0].cap();
        let fx = s.fx;
        let sel = s.fx_shape;
        for v in self.v.iter_mut().filter(|v| v.on) {
            let t = v.age * v.inv_len;
            let mut w = window(s.shape, t);
            let e = (v.age.min(v.len - v.age) * self.inv_edge).min(1.0);
            w *= e;
            let mut y = [self.buf[0].read(v.d.clamp(2.0, cap)), self.buf[1].read((v.d + v.off).clamp(2.0, cap))];
            if fx != FX_OFF {
                for c in 0..2 {
                    let z = match fx {
                        FX_SAT => shaper(sel, (y[c] * v.pre).clamp(-8.0, 8.0)) * v.comp,
                        _ => {
                            // Simper's TPT state-variable filter
                            let [s1, s2] = v.s[c];
                            let h = 1.0 / (1.0 + v.g * (v.g + v.k));
                            let hp = (y[c] - (v.g + v.k) * s1 - s2) * h;
                            let bp = v.g * hp + s1;
                            let lp = v.g * bp + s2;
                            v.s[c] = [v.g * hp + bp, v.g * bp + lp];
                            match fx {
                                FX_LPF => lp,
                                FX_HPF => hp,
                                _ => bp * v.k,
                            }
                        }
                    };
                    y[c] += (z - y[c]) * v.wet;
                }
            }
            out[0] += y[0] * w * v.gl;
            out[1] += y[1] * w * v.gr;
            v.d += v.step;
            v.age += 1.0;
            if v.age >= v.len {
                v.on = false;
            }
        }
        [out[0] * norm, out[1] * norm]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn tone(sr: f64, f: f64, n: usize) -> Vec<f64> {
        (0..n).map(|i| (TAU * f * i as f64 / sr).sin() * 0.5).collect()
    }

    fn goertzel(y: &[f64], f: f64, sr: f64) -> f64 {
        let w = TAU * f / sr;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            re += v * (w * i as f64).cos();
            im += v * (w * i as f64).sin();
        }
        (re * re + im * im).sqrt()
    }

    #[test]
    fn grains_shift_pitch_forward_and_reversed() {
        let sr = 48000.0;
        let x = tone(sr, 440.0, 96000);
        for rev in [0.0, 1.0] {
            let mut g = Grains::new(sr, 1);
            let s = GrainSet { sem: 12.0, rev, density: 40.0, len: 0.08, pos: 0.05, ..GrainSet::default() };
            let y: Vec<f64> = x.iter().map(|&v| g.tick([v, v], true, &s)[0]).collect();
            let t = &y[48000..];
            assert!(goertzel(t, 880.0, sr) > 4.0 * goertzel(t, 440.0, sr), "rev {rev}: an octave up");
        }
    }

    #[test]
    fn chord_tones_sit_above_pitch_and_oct_keeps_the_root() {
        let maj = SET_NAMES.iter().position(|&n| n == "MAJ").unwrap() as u8;
        let (p, n) = chord_pool(maj, 2.0);
        assert_eq!(&p[..n as usize], &[6, 9]);
        let (p, n) = chord_pool(0, -12.0);
        assert_eq!(&p[..n as usize], &[-12]);
    }

    /// CHANCE 100 % on MAJ: the grains sit on the third and the fifth, not the root; OCT +1 adds the octave above them.
    #[test]
    fn chance_draws_chord_tones_and_oct_stacks_them() {
        let sr = 48000.0;
        let x = tone(sr, 440.0, 144000);
        let maj = SET_NAMES.iter().position(|&n| n == "MAJ").unwrap() as u8;
        let run = |oct: u8| {
            let mut g = Grains::new(sr, 3);
            let (pool, n_pool) = chord_pool(maj, 0.0);
            let s = GrainSet { scale: maj, sem_rand: 1.0, oct, pool, n_pool, density: 40.0, len: 0.08, pos: 0.05, ..GrainSet::default() };
            let y: Vec<f64> = x.iter().map(|&v| g.tick([v, v], true, &s)[0]).collect();
            y[48000..].to_vec()
        };
        let f = |st: f64| 440.0 * 2f64.powf(st / 12.0);
        let t = run(0);
        let (root, third, fifth) = (goertzel(&t, f(0.0), sr), goertzel(&t, f(4.0), sr), goertzel(&t, f(7.0), sr));
        assert!(third > 4.0 * root && fifth > 4.0 * root, "root {root:.0}, third {third:.0}, fifth {fifth:.0}");
        let up = run(2);
        assert!(goertzel(&up, f(16.0), sr) + goertzel(&up, f(19.0), sr) > 4.0 * (goertzel(&t, f(16.0), sr) + goertzel(&t, f(19.0), sr)), "OCT +1 adds the octave above");
    }

    #[test]
    fn dense_grains_hold_a_steady_level() {
        let sr = 48000.0;
        let mut g = Grains::new(sr, 2);
        let mut r = Rng::new(9);
        let s = GrainSet { density: 25.0, len: 0.16, pos: 0.3, pos_rand: 0.5, ..GrainSet::default() };
        let y: Vec<f64> = (0..96000).map(|_| g.tick([r.next() * 0.3; 2], true, &s)[0]).collect();
        // 20 ms RMS frames over the second half: spread in dB
        let db: Vec<f64> = y[48000..].chunks(960).map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f64>() / 960.0).log10()).collect();
        let m = db.iter().sum::<f64>() / db.len() as f64;
        let sd = (db.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / db.len() as f64).sqrt();
        assert!(sd < 3.0, "envelope spread {sd:.2} dB");
    }
}
