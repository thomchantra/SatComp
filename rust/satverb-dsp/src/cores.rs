//! The algo cores. Each takes the (pre-delayed) stereo input and the block's `Knobs` and returns the wet signal. Freeze
//! (TAIL) comes in as `frz` 0..1 (ramped by the engine): the core's loop gain goes to 1 and its damping opens as it rises.

use crate::blocks::{coef, Ap, Ap1, Line, LoopShaper, OnePole, Rng, Shifter, Wob};

/// Per-block values the cores read (derived by the engine from `VerbParams`).
#[derive(Clone, Copy)]
pub struct Knobs {
    pub sr: f64,
    /// ECHO / PING / SMEAR / GRAIN: the delay time in samples
    pub time: f64,
    /// 0..1, the algo's size range
    pub size: f64,
    /// FEEDBACK 0..1.2 (past 1 = growth held by the loop shaper)
    pub fb: f64,
    /// FEEDBACK as a decay time (s) for the verbs, below 1
    pub rt: f64,
    pub diff: f64,
    /// damping low-pass coefficient (1 = open) and the fixed loop high-pass
    pub damp_a: f64,
    pub hp_a: f64,
    /// the algo's character cells, 0..1 each (bipolar ones read 0.5 as centre)
    pub c: [f64; 3],
    /// WOBBLE depth in samples, its LFO increment, sine (else smooth random), and where it goes
    pub wob: f64,
    pub wob_inc: f64,
    pub wob_sine: bool,
    pub wob_lines: bool,
    pub wob_diff: bool,
    pub sh: LoopShaper,
    /// time-slew coefficient (delay-time changes glide, tape style)
    pub slew: f64,
}

/// Loop gain toward 1 and damping toward open while frozen.
#[inline]
fn frz_g(g: f64, frz: f64) -> f64 {
    if frz <= 0.0 {
        g
    } else {
        g + (1.0 - g) * frz
    }
}

#[inline]
fn frz_a(a: f64, frz: f64) -> f64 {
    a + (1.0 - a) * frz
}

/// Feedback gain of a loop `len` samples long for decay time `rt` (s), or FEEDBACK itself at 1 and past.
#[inline]
pub fn loop_gain(k: &Knobs, len: f64) -> f64 {
    if k.fb >= 1.0 {
        k.fb
    } else {
        10f64.powf(-3.0 * len / (k.rt * k.sr))
    }
}

// ------------------------------------------------------------------------------------------------ ECHO / PING / SMEAR

pub const ECHO: u8 = 0;
pub const PING: u8 = 1;
pub const SMEAR: u8 = 2;

const SMEAR_MS: [f64; 4] = [4.7, 7.9, 11.3, 15.1];
const IN_DIFF_MS: [f64; 2] = [3.1, 5.3];

/// Stereo delay. ECHO: two lines, input diffusion softens the attacks. PING: the input enters the left line, the lines feed
/// each other. SMEAR: four allpasses in each loop, so every repeat is more diffuse than the last (echoes melt into a wash).
/// c1 = L/R OFFSET (0.5 = none), c2 = TAPE (wow + darker repeats), c3 unused.
pub struct Echo {
    pub mode: u8,
    l: [Line; 2],
    cur: [f64; 2],
    damp: [OnePole; 2],
    hp: [OnePole; 2],
    wob: [Wob; 2],
    smear: [[Ap; 4]; 2],
    indiff: [[Ap; 2]; 2],
}

impl Echo {
    pub fn new(sr: f64) -> Self {
        let mk = |ms: f64| Ap::new((ms * 0.001 * sr * 1.6) as usize + 16);
        Self {
            mode: ECHO,
            l: [Line::new((4.2 * sr) as usize), Line::new((4.2 * sr) as usize)],
            cur: [0.0; 2],
            damp: [OnePole::default(); 2],
            hp: [OnePole::default(); 2],
            wob: [Wob::new(11), Wob::new(12)],
            smear: [SMEAR_MS.map(mk), SMEAR_MS.map(mk)],
            indiff: [IN_DIFF_MS.map(mk), IN_DIFF_MS.map(mk)],
        }
    }

    pub fn clear(&mut self) {
        for c in 0..2 {
            self.l[c].clear();
            self.damp[c].reset();
            self.hp[c].reset();
            self.smear[c].iter_mut().for_each(|a| a.line.clear());
            self.indiff[c].iter_mut().for_each(|a| a.line.clear());
            self.cur[c] = 0.0;
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        let off = (k.c[0] - 0.5) * 2.0; // -1..1
        let tape = k.c[1];
        // positive OFFSET: the right line longer (up to +50 %), negative: the left one
        let target = [k.time * (1.0 + 0.5 * (-off).max(0.0)), k.time * (1.0 + 0.5 * off.max(0.0))];
        let ms = k.sr * 0.001;
        let mut y = [0.0; 2];
        let wob_depth = k.wob + tape * 2.5 * ms;
        for c in 0..2 {
            if self.cur[c] == 0.0 {
                self.cur[c] = target[c];
            }
            self.cur[c] += (target[c] - self.cur[c]) * k.slew;
            let w = if k.wob_lines || tape > 0.0 { self.wob[c].tick(k.wob_inc * (1.0 + tape), k.wob_sine) * wob_depth } else { 0.0 };
            // ECHO's input allpasses delay by their lengths (8.4 ms): the line gives it back so TIME stays exact
            let comp = if self.mode == ECHO { (IN_DIFF_MS[0] + IN_DIFF_MS[1]) * ms } else { 0.0 };
            y[c] = self.l[c].read((self.cur[c] - comp + w + wob_depth).clamp(2.0, self.l[c].cap()));
        }
        let damp_a = frz_a(k.damp_a * (1.0 - 0.6 * tape), frz);
        let hp_a = k.hp_a * (1.0 - frz);
        let g = frz_g(k.fb, frz);
        let mut f = [0.0; 2];
        for c in 0..2 {
            let mut v = self.hp[c].hp(self.damp[c].lp(y[c], damp_a), hp_a);
            if self.mode == SMEAR {
                let gd = 0.72 * k.diff;
                for (i, a) in self.smear[c].iter_mut().enumerate() {
                    let wd = if k.wob_diff { self.wob[c].tick(0.0, k.wob_sine) * k.wob * 0.3 } else { 0.0 };
                    v = a.tick(v, SMEAR_MS[i] * ms * (0.6 + 0.8 * k.size) + wd, gd);
                }
            }
            f[c] = k.sh.tick(v * g);
        }
        let inx = if self.mode == ECHO {
            let gd = 0.6 * k.diff;
            let mut u = x;
            for c in 0..2 {
                for (i, a) in self.indiff[c].iter_mut().enumerate() {
                    u[c] = a.tick(u[c], IN_DIFF_MS[i] * ms, gd);
                }
            }
            u
        } else {
            x
        };
        let inx = [inx[0] * (1.0 - frz), inx[1] * (1.0 - frz)];
        if self.mode == PING {
            self.l[0].push(0.5 * (inx[0] + inx[1]) + f[1]);
            self.l[1].push(f[0]);
        } else {
            self.l[0].push(inx[0] + f[0]);
            self.l[1].push(inx[1] + f[1]);
        }
        y
    }
}

// ------------------------------------------------------------------------------------------------ FDN

pub const ROOM: u8 = 0;
pub const HALL: u8 = 1;
pub const CLOUD: u8 = 2;
pub const TANK: u8 = 3;
pub const SHIMMER: u8 = 4;

/// Line lengths (ms) at SIZE 1x, mutually prime-ish, and each kind's size range.
const FDN_MS: [[f64; 8]; 4] = [
    [7.1, 11.3, 13.7, 17.9, 19.3, 23.1, 27.7, 31.3],
    [29.7, 37.1, 41.1, 43.7, 53.3, 61.9, 71.3, 79.7],
    [61.3, 73.1, 89.9, 101.3, 127.1, 149.3, 167.9, 199.1],
    [29.7, 37.1, 41.1, 43.7, 0.0, 0.0, 0.0, 0.0],
];
const FDN_SIZE: [(f64, f64); 4] = [(0.4, 1.6), (0.5, 2.0), (0.6, 2.5), (0.3, 2.0)];
const FDN_AP_MS: [f64; 4] = [1.3, 2.9, 4.3, 6.1];
/// ROOM's early reflections (ms, gain) per side.
const ER: [[(f64, f64); 6]; 2] = [
    [(4.3, 0.84), (9.7, -0.63), (15.1, 0.51), (21.7, -0.41), (28.9, 0.3), (37.3, -0.22)],
    [(5.9, 0.8), (11.9, -0.66), (17.3, 0.48), (24.1, -0.38), (31.7, 0.28), (40.1, -0.2)],
];

/// The feedback delay network behind ROOM, HALL, CLOUD, TANK and SHIMMER: 8 lines (TANK: SatFilt's 4), Householder mix, a
/// damping low-pass and a fixed low cut in each line, the loop shaper on every line, 4 input allpasses per side.
/// Character cells: ROOM c1 = EARLY (reflections level); CLOUD c1 = SPREAD (extra wobble), c2 = BLOOM (diffusion inside the
/// loop); SHIMMER c1 = PITCH (-24..+24 st, snapped by the UI), c2 = SHIFT MIX (share of the feedback shifted).
pub struct Fdn {
    pub kind: u8,
    n: usize,
    lines: Vec<Line>,
    len: [f64; 8],
    damp: [OnePole; 8],
    hp: [OnePole; 8],
    wob: [Wob; 8],
    inap: [[Ap; 4]; 2],
    bloom: Vec<Ap>,
    shift: [Shifter; 2],
    er: [Line; 2],
}

impl Fdn {
    pub fn new(sr: f64) -> Self {
        let max = (0.2 * 2.5 * sr) as usize + (0.02 * sr) as usize;
        let ap = |ms: f64| Ap::new((ms * 0.001 * sr * 2.0) as usize + 16);
        Self {
            kind: HALL,
            n: 8,
            lines: (0..8).map(|_| Line::new(max)).collect(),
            len: [0.0; 8],
            damp: [OnePole::default(); 8],
            hp: [OnePole::default(); 8],
            wob: core::array::from_fn(|i| Wob::new(100 + i as u64)),
            inap: [FDN_AP_MS.map(ap), [1.7, 3.3, 4.9, 6.7].map(ap)],
            bloom: [3.7, 5.3, 7.1, 8.9, 4.1, 5.9, 7.7, 9.7].iter().map(|&m| ap(m)).collect(),
            shift: [Shifter::new(sr), Shifter::new(sr)],
            er: [Line::new((0.05 * sr) as usize), Line::new((0.05 * sr) as usize)],
        }
    }

    pub fn clear(&mut self) {
        self.lines.iter_mut().for_each(|l| l.clear());
        self.damp.iter_mut().for_each(|d| d.reset());
        self.hp.iter_mut().for_each(|d| d.reset());
        self.inap.iter_mut().flatten().for_each(|a| a.line.clear());
        self.bloom.iter_mut().for_each(|a| a.line.clear());
        self.shift.iter_mut().for_each(|s| s.clear());
        self.er.iter_mut().for_each(|l| l.clear());
    }

    /// The line lengths for this kind and SIZE (call per block).
    pub fn set(&mut self, k: &Knobs) {
        let ki = if self.kind == SHIMMER { HALL } else { self.kind } as usize;
        self.n = if self.kind == TANK { 4 } else { 8 };
        let (lo, hi) = FDN_SIZE[ki];
        let s = lo * (hi / lo).powf(k.size);
        for i in 0..self.n {
            self.len[i] = (FDN_MS[ki][i] * 0.001 * k.sr * s).min(self.lines[i].cap() - k.wob * 2.0 - 4.0);
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        let ms = k.sr * 0.001;
        let n = self.n;
        // input diffusion
        let gd = 0.7 * k.diff;
        let mut u = [x[0] * (1.0 - frz), x[1] * (1.0 - frz)];
        for c in 0..2 {
            for i in 0..4 {
                let wd = if k.wob_diff { self.wob[i + 4 * c].tick(0.0, k.wob_sine) * k.wob * 0.25 } else { 0.0 };
                let base = if c == 0 { FDN_AP_MS[i] } else { [1.7, 3.3, 4.9, 6.7][i] };
                u[c] = self.inap[c][i].tick(u[c], base * ms + wd + 4.0, gd);
            }
        }
        // read the lines
        let depth = k.wob * if self.kind == CLOUD { 1.0 + 3.0 * k.c[0] } else { 1.0 };
        let mut r = [0.0; 8];
        for i in 0..n {
            let w = if k.wob_lines { self.wob[i].tick(k.wob_inc * (0.8 + 0.06 * i as f64), k.wob_sine) * depth } else { 0.0 };
            r[i] = self.lines[i].read(self.len[i] + w + depth + 2.0);
        }
        // outputs: even lines left, odd lines right, alternating signs
        let sc = if n == 8 { 0.5 } else { 0.7 };
        let mut out = [0.0; 2];
        for i in 0..n {
            let s = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
            out[i % 2] += s * r[i] * sc;
        }
        if self.kind == ROOM && k.c[0] > 0.0 {
            for c in 0..2 {
                self.er[c].push(x[c]);
                let mut e = 0.0;
                for (t, g) in ER[c] {
                    e += self.er[c].read(t * ms * (0.5 + k.size)) * g;
                }
                out[c] += e * k.c[0] * 0.7;
            }
        }
        // damping, decay, Householder mix
        let a = frz_a(k.damp_a, frz);
        let hp_a = k.hp_a * (1.0 - frz);
        let mut f = [0.0; 8];
        let mut sum = 0.0;
        for i in 0..n {
            let g = frz_g(loop_gain(k, self.len[i]), frz);
            f[i] = self.hp[i].hp(self.damp[i].lp(r[i], a), hp_a) * g;
            sum += f[i];
        }
        let h = 2.0 / n as f64 * sum;
        for v in f.iter_mut().take(n) {
            *v -= h;
        }
        if self.kind == CLOUD && k.c[1] > 0.0 {
            let gb = 0.6 * k.c[1];
            for i in 0..n {
                let base = [3.7, 5.3, 7.1, 8.9, 4.1, 5.9, 7.7, 9.7][i];
                f[i] = self.bloom[i].tick(f[i], base * ms, gb);
            }
        }
        if self.kind == SHIMMER && k.c[1] > 0.0 {
            let ratio = 2f64.powf((k.c[0] - 0.5) * 48.0 / 12.0);
            let m = k.c[1];
            for c in 0..2 {
                let mut side = 0.0;
                for i in (c..n).step_by(2) {
                    side += f[i];
                }
                let s = self.shift[c].tick(side / (n / 2) as f64, ratio);
                for i in (c..n).step_by(2) {
                    f[i] = f[i] * (1.0 - m) + s * m;
                }
            }
        }
        for i in 0..n {
            let v = k.sh.tick(f[i]);
            self.lines[i].push(v + u[i % 2] * 0.5);
        }
        out
    }
}

// ------------------------------------------------------------------------------------------------ PLATE (Dattorro 1997)

const P_SR: f64 = 29761.0;
const P_IN: [(f64, f64); 4] = [(142.0, 0.75), (107.0, 0.75), (379.0, 0.625), (277.0, 0.625)];

/// Dattorro's plate ("Effect Design Part 1", JAES 1997): input diffusers, then a figure-eight tank of two halves, each a
/// modulated allpass, a delay, damping, decay, a second allpass and a delay. Output taps as in the paper. Mono in, stereo out.
/// DIFFUSION scales the allpass gains (0 = bare delays, metallic). c1 = BANDWIDTH (input low-pass).
pub struct Plate {
    inap: [Ap; 4],
    bw: OnePole,
    map: [Ap; 2],
    d1: [Line; 2],
    ap2: [Ap; 2],
    d2: [Line; 2],
    damp: [OnePole; 2],
    wob: [Wob; 2],
    last: [f64; 2],
    s: f64,
}

impl Plate {
    pub fn new(sr: f64) -> Self {
        let n = |v: f64| (v * sr / P_SR * 1.6) as usize + 64;
        Self {
            inap: P_IN.map(|(l, _)| Ap::new(n(l))),
            bw: OnePole::default(),
            map: [Ap::new(n(672.0 + 120.0)), Ap::new(n(908.0 + 120.0))],
            d1: [Line::new(n(4453.0)), Line::new(n(4217.0))],
            ap2: [Ap::new(n(1800.0)), Ap::new(n(2656.0))],
            d2: [Line::new(n(3720.0)), Line::new(n(3163.0))],
            damp: [OnePole::default(); 2],
            wob: [Wob::new(201), Wob::new(202)],
            last: [0.0; 2],
            s: 1.0,
        }
    }

    pub fn clear(&mut self) {
        self.inap.iter_mut().for_each(|a| a.line.clear());
        self.map.iter_mut().for_each(|a| a.line.clear());
        self.ap2.iter_mut().for_each(|a| a.line.clear());
        self.d1.iter_mut().for_each(|l| l.clear());
        self.d2.iter_mut().for_each(|l| l.clear());
        self.damp.iter_mut().for_each(|d| d.reset());
        self.bw.reset();
        self.last = [0.0; 2];
    }

    pub fn set(&mut self, k: &Knobs) {
        self.s = k.sr / P_SR * (0.5 * 3f64.powf(k.size)).min(1.55);
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        const MAP: [f64; 2] = [672.0, 908.0];
        const D1: [f64; 2] = [4453.0, 4217.0];
        const AP2: [f64; 2] = [1800.0, 2656.0];
        const D2: [f64; 2] = [3720.0, 3163.0];
        let s = self.s;
        let r = k.sr / P_SR;
        let mut v = self.bw.lp(0.5 * (x[0] + x[1]) * (1.0 - frz), coef(1000.0 * 18f64.powf(1.0 - k.c[0]), k.sr));
        for (i, a) in self.inap.iter_mut().enumerate() {
            v = a.tick(v, P_IN[i].0 * r, P_IN[i].1 * k.diff);
        }
        // decay per half (each half is about two of the four delays long)
        let g = frz_g(if k.fb >= 1.0 { k.fb } else { 10f64.powf(-3.0 * (4453.0 + 3720.0) * s / (k.rt * k.sr)) }, frz);
        let a = frz_a(k.damp_a, frz);
        let wn = (k.wob / (0.003 * k.sr)).min(1.0);
        let ex = 16.0 * s * (1.0 + 2.0 * wn);
        let (dd1, dd2) = (0.7 * k.diff, 0.5 * k.diff);
        let inputs = [v + self.last[1], v + self.last[0]];
        for h in 0..2 {
            let m = self.wob[h].tick((1.0 / k.sr).max(k.wob_inc) * (1.0 + 0.3 * h as f64), k.wob_sine) * ex;
            let t = self.map[h].tick(inputs[h], MAP[h] * s + m + ex + 2.0, -dd1);
            let d = self.d1[h].read(D1[h] * s);
            self.d1[h].push(t);
            let d = self.damp[h].lp(d, a) * g;
            let t2 = self.ap2[h].tick(d, AP2[h] * s, dd2);
            let e = self.d2[h].read(D2[h] * s);
            self.d2[h].push(t2);
            self.last[h] = k.sh.tick(e * g);
        }
        let (d1, ap, d2) = (&self.d1, &self.ap2, &self.d2);
        let t = |l: &Line, n: f64| l.read(n * s);
        let yl = t(&d1[1], 266.0) + t(&d1[1], 2974.0) - t(&ap[1].line, 1913.0) + t(&d2[1], 1996.0) - t(&d1[0], 1990.0) - t(&ap[0].line, 187.0) - t(&d2[0], 1066.0);
        let yr = t(&d1[0], 353.0) + t(&d1[0], 3627.0) - t(&ap[0].line, 1228.0) + t(&d2[0], 2673.0) - t(&d1[1], 2111.0) - t(&ap[1].line, 335.0) - t(&d2[1], 121.0);
        [0.6 * yl, 0.6 * yr]
    }
}

// ------------------------------------------------------------------------------------------------ GRAIN

const GRAINS: usize = 16;

#[derive(Clone, Copy, Default)]
struct G {
    on: bool,
    d: f64,
    len: f64,
    age: f64,
    /// read-position drift per sample (pitch: 1 - ratio)
    drift: f64,
}

/// Granular delay: a 4 s buffer per side fed with the input plus the feedback; grains spawn at DENSITY, read from TIME back
/// (plus SCATTER of it at random), last SIZE ms under a Hann window. WOBBLE detunes each grain at random. FREEZE holds the
/// buffer (no writes): the grains keep scrubbing it.
/// c1 = SIZE (10..500 ms), c2 = DENSITY (1..60 grains/s), c3 = SCATTER.
pub struct Grain {
    buf: [Line; 2],
    g: [[G; GRAINS]; 2],
    spawn: [f64; 2],
    last: [f64; 2],
    rng: Rng,
    damp: [OnePole; 2],
    hp: [OnePole; 2],
}

impl Grain {
    pub fn new(sr: f64) -> Self {
        Self {
            buf: [Line::new((4.6 * sr) as usize), Line::new((4.6 * sr) as usize)],
            g: [[G::default(); GRAINS]; 2],
            spawn: [0.0, 0.5],
            last: [0.0; 2],
            rng: Rng::new(77),
            damp: [OnePole::default(); 2],
            hp: [OnePole::default(); 2],
        }
    }

    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|l| l.clear());
        self.g = [[G::default(); GRAINS]; 2];
        self.last = [0.0; 2];
        self.damp.iter_mut().for_each(|d| d.reset());
        self.hp.iter_mut().for_each(|d| d.reset());
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        let size = 0.01 * 50f64.powf(k.c[0]) * k.sr;
        let dens = 60f64.powf(k.c[1]);
        let scat = k.c[2];
        let g = frz_g(k.fb, frz);
        let a = frz_a(k.damp_a, frz);
        let hp_a = k.hp_a * (1.0 - frz);
        let norm = 1.0 / (dens * size / k.sr).max(1.0).sqrt();
        let cap = self.buf[0].cap();
        let mut out = [0.0; 2];
        for c in 0..2 {
            // frozen: the buffer stops taking writes and the grains keep scrubbing what it holds
            if frz < 0.999 {
                let fbk = k.sh.tick(self.hp[c].hp(self.damp[c].lp(self.last[c], a), hp_a) * g);
                self.buf[c].push(x[c] * (1.0 - frz) + fbk);
            }
            self.spawn[c] += dens / k.sr;
            if self.spawn[c] >= 1.0 {
                self.spawn[c] -= 1.0;
                if let Some(slot) = self.g[c].iter_mut().find(|q| !q.on) {
                    let r = (self.rng.next() + 1.0) * 0.5;
                    let d = (k.time * (1.0 - scat * r) + size).clamp(size + 4.0, cap - size * 2.0 - 8.0);
                    let semis = self.rng.next() * 6.0 * (k.wob / (0.003 * k.sr)).min(1.0);
                    *slot = G { on: true, d, len: size, age: 0.0, drift: 1.0 - 2f64.powf(semis / 12.0) };
                }
            }
            let mut y = 0.0;
            for q in self.g[c].iter_mut().filter(|q| q.on) {
                let t = q.age / q.len;
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * t).cos();
                y += self.buf[c].read(q.d) * w;
                q.d = (q.d + q.drift).clamp(4.0, cap);
                q.age += 1.0;
                if q.age >= q.len {
                    q.on = false;
                }
            }
            out[c] = y * norm;
            self.last[c] = out[c];
        }
        out
    }
}

// ------------------------------------------------------------------------------------------------ METAL

const METAL_N: usize = 6;
const HARM: [f64; METAL_N] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
/// circular-plate / bell partials
const BELL: [f64; METAL_N] = [1.0, 2.756, 5.404, 8.933, 13.34, 18.64];

/// Tuned resonators: six feedback combs per side at TUNE times the partial ratios, which CLANG moves from harmonic (a string-y
/// pipe) to a bell's inharmonic set; SPREAD detunes the right side. FEEDBACK = ring time, DIFFUSION = two allpasses after.
/// c1 = CLANG, c2 = TUNE (40 Hz .. 2 kHz), c3 = SPREAD.
pub struct Metal {
    comb: [[Line; METAL_N]; 2],
    damp: [[OnePole; METAL_N]; 2],
    ap: [[Ap; 2]; 2],
    wob: [Wob; 2],
}

impl Metal {
    pub fn new(sr: f64) -> Self {
        let max = (sr / 40.0) as usize + 64;
        Self {
            comb: core::array::from_fn(|_| core::array::from_fn(|_| Line::new(max))),
            damp: [[OnePole::default(); METAL_N]; 2],
            ap: core::array::from_fn(|_| [Ap::new((0.012 * sr) as usize), Ap::new((0.012 * sr) as usize)]),
            wob: [Wob::new(301), Wob::new(302)],
        }
    }

    pub fn clear(&mut self) {
        self.comb.iter_mut().flatten().for_each(|l| l.clear());
        self.damp.iter_mut().flatten().for_each(|d| d.reset());
        self.ap.iter_mut().flatten().for_each(|a| a.line.clear());
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        let f0 = 40.0 * 50f64.powf(k.c[1]);
        let a = frz_a(k.damp_a, frz);
        let mut out = [0.0; 2];
        for c in 0..2 {
            let det = if c == 1 { 1.0 + 0.03 * k.c[2] } else { 1.0 };
            let w = if k.wob_lines { 1.0 + self.wob[c].tick(k.wob_inc, k.wob_sine) * (k.wob / (0.003 * k.sr)).min(1.0) * 0.01 } else { 1.0 };
            let mut y = 0.0;
            for i in 0..METAL_N {
                let ratio = HARM[i] + (BELL[i] - HARM[i]) * k.c[0];
                let d = (k.sr / (f0 * ratio * det * w)).max(2.0).min(self.comb[c][i].cap());
                let z = self.comb[c][i].read(d);
                let g = frz_g(loop_gain(k, d), frz);
                let v = x[c] * (1.0 - frz) + k.sh.tick(self.damp[c][i].lp(z, a) * g);
                self.comb[c][i].push(v);
                y += z * (1.0 - 0.7 * g.min(1.0)) / (1.0 + i as f64 * 0.35);
            }
            let gd = 0.6 * k.diff;
            for (j, ap) in self.ap[c].iter_mut().enumerate() {
                y = ap.tick(y, [4.3, 7.7][j] * 0.001 * k.sr, gd);
            }
            out[c] = y * 0.8;
        }
        out
    }
}

// ------------------------------------------------------------------------------------------------ SPRING

const SPRING_AP: usize = 48;

/// Spring tank: a long chain of first-order allpasses (dispersion: low frequencies arrive late, the chirp) in a feedback loop
/// with a delay of the spring's length and a ~5 kHz band limit; the sides differ in length. c1 = CHIRP (allpass amount),
/// c2 = TENSION (shorter, tighter spring as it rises).
pub struct Spring {
    ap: [[Ap1; SPRING_AP]; 2],
    d: [Line; 2],
    lp: [OnePole; 2],
    lp2: [OnePole; 2],
    damp: [OnePole; 2],
    hp: [OnePole; 2],
    wob: [Wob; 2],
}

impl Spring {
    pub fn new(sr: f64) -> Self {
        Self {
            ap: [[Ap1::default(); SPRING_AP]; 2],
            d: [Line::new((0.12 * sr) as usize), Line::new((0.12 * sr) as usize)],
            lp: [OnePole::default(); 2],
            lp2: [OnePole::default(); 2],
            damp: [OnePole::default(); 2],
            hp: [OnePole::default(); 2],
            wob: [Wob::new(401), Wob::new(402)],
        }
    }

    pub fn clear(&mut self) {
        self.ap = [[Ap1::default(); SPRING_AP]; 2];
        self.d.iter_mut().for_each(|l| l.clear());
        for v in [&mut self.lp, &mut self.lp2, &mut self.damp, &mut self.hp] {
            v.iter_mut().for_each(|d| d.reset());
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        let am = -(0.3 + 0.55 * k.c[0]);
        let len_s = 0.085 * 0.3f64.powf(k.c[1]);
        let a = frz_a(k.damp_a, frz);
        let hp_a = k.hp_a * (1.0 - frz);
        let bl = coef(5000.0, k.sr);
        let mut out = [0.0; 2];
        for c in 0..2 {
            let d = len_s * k.sr * if c == 1 { 1.13 } else { 1.0 };
            let w = if k.wob_lines { self.wob[c].tick(k.wob_inc, k.wob_sine) * k.wob } else { 0.0 };
            let z = self.d[c].read((d + w + k.wob + 2.0).min(self.d[c].cap()));
            let g = frz_g(loop_gain(k, d), frz);
            let fbk = k.sh.tick(self.hp[c].hp(self.damp[c].lp(z, a), hp_a) * g);
            let mut v = x[c] * (1.0 - frz) + fbk;
            for s in self.ap[c].iter_mut() {
                v = s.tick(v, am);
            }
            v = self.lp2[c].lp(self.lp[c].lp(v, bl), bl);
            self.d[c].push(v);
            out[c] = v;
        }
        out
    }
}
