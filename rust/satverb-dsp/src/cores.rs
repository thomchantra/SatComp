//! The algo cores. Each takes the (pre-delayed) stereo input and the block's `Knobs` and returns the wet signal. Freeze
//! (TAIL) comes in as `frz` 0..1 (ramped by the engine): the core's loop gain goes to 1 and its damping opens as it rises.

use crate::blocks::{coef, Ap, Ap1, Line, LoopShaper, OnePole, Rng, Shifter, Wob, WobRamp, WOB_STEP};
use satcomp_dsp::eq::EqSection;
use satcomp_dsp::EqStageParams;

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
    /// the wobble's shape: 0 = sine, 1 = smooth random (WOBBLE's DEPTH), as `Wob::tick_mix`
    pub wob_rnd: f64,
    pub wob_lines: bool,
    pub wob_diff: bool,
    /// the loop shaper: scene A, scene B and the morph between them (set per sample), and how much of it is heard
    pub sh: LoopShaper,
    pub sh_b: LoopShaper,
    pub m: f64,
    pub sh_mix: f64,
    /// WEAR (spec 19.6): the quantiser step after the loop shaper (0 = none)
    pub q: f64,
    /// TAIL freeze targets: the loop gain (FRZ DECAY) and the loop high-pass (FRZ FILTER, 0 = none)
    pub frz_tg: f64,
    pub frz_hp: f64,
    /// time-slew coefficient (delay-time changes glide, tape style)
    pub slew: f64,
}

impl Knobs {
    /// The loop shaper: scene A blended to B by the morph, mixed with the clean signal by SAT MIX.
    #[inline]
    pub fn shape(&self, x: f64) -> f64 {
        let a = self.sh.tick(x);
        let y = if self.m <= 0.0 { a } else { a + (self.sh_b.tick(x) - a) * self.m.min(1.0) };
        let y = if self.q > 0.0 { (y / self.q).round() * self.q } else { y };
        if self.sh_mix >= 1.0 {
            y
        } else {
            // the clean share still gets the safety ceiling
            let c = LoopShaper::default().tick(x);
            c + (y - c) * self.sh_mix
        }
    }

    /// Neutral knobs (clean loop, no wobble, open damping, an 8 Hz loop high-pass) for the modules to fill in.
    pub fn base(sr: f64) -> Self {
        Knobs {
            sr,
            time: 0.38 * sr,
            size: 0.5,
            fb: 0.5,
            rt: 2.0,
            diff: 0.7,
            damp_a: 1.0,
            hp_a: crate::blocks::coef(crate::filter::FLOOR_HZ, sr),
            c: [0.5; 3],
            wob: 0.0,
            wob_inc: 0.5 / sr,
            wob_rnd: 1.0,
            wob_lines: true,
            wob_diff: true,
            sh: LoopShaper::default(),
            sh_b: LoopShaper::default(),
            m: 0.0,
            sh_mix: 1.0,
            q: 0.0,
            frz_tg: 1.0,
            frz_hp: 0.0,
            slew: 1.0 - (-1.0 / (0.08 * sr)).exp(),
        }
    }

    /// The loop high-pass coefficient while TAIL-frozen by `frz`.
    #[inline]
    pub fn hp(&self, frz: f64) -> f64 {
        self.hp_a + (self.frz_hp - self.hp_a) * frz
    }
}

/// Loop gain toward the freeze target (FRZ DECAY, 1 = hold) and damping toward open while frozen.
#[inline]
fn frz_g(g: f64, frz: f64, tg: f64) -> f64 {
    if frz <= 0.0 {
        g
    } else {
        g + (tg - g) * frz
    }
}

/// The IN-LOOP EQ: one stereo SatComp EQ section per pair of loop signals.
pub struct LoopEq {
    s: Vec<EqSection<5>>,
}

impl LoopEq {
    pub fn new(pairs: usize) -> Self {
        Self { s: (0..pairs).map(|_| EqSection::default()).collect() }
    }

    pub fn derive(&mut self, p: &EqStageParams, on: bool, sr: f64, snap: bool) {
        self.s.iter_mut().for_each(|e| e.derive(p, on, sr, snap));
    }

    pub fn begin(&mut self, n: usize) {
        self.s.iter_mut().for_each(|e| e.begin_block(n));
    }

    pub fn clear(&mut self) {
        self.s.iter_mut().for_each(|e| e.bank.clear());
    }

    #[inline]
    pub fn pair(&mut self, j: usize, x: [f64; 2]) -> [f64; 2] {
        self.s[j].tick(x)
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
    pub eq: LoopEq,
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
            eq: LoopEq::new(1),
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
        self.eq.clear();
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
            let w = if k.wob_lines || tape > 0.0 { self.wob[c].tick_mix(k.wob_inc * (1.0 + tape), k.wob_rnd) * wob_depth } else { 0.0 };
            // ECHO's input allpasses delay by their lengths (8.4 ms): the line gives it back so TIME stays exact
            let comp = if self.mode == ECHO { (IN_DIFF_MS[0] + IN_DIFF_MS[1]) * ms } else { 0.0 };
            y[c] = self.l[c].read((self.cur[c] - comp + w + wob_depth).clamp(2.0, self.l[c].cap()));
        }
        let damp_a = frz_a(k.damp_a * (1.0 - 0.6 * tape), frz);
        let hp_a = k.hp(frz);
        let g = frz_g(k.fb, frz, k.frz_tg);
        let mut f = [0.0; 2];
        for c in 0..2 {
            let mut v = self.hp[c].hp(self.damp[c].lp(y[c], damp_a), hp_a);
            if self.mode == SMEAR {
                let gd = 0.72 * k.diff;
                for (i, a) in self.smear[c].iter_mut().enumerate() {
                    let wd = if k.wob_diff { self.wob[c].tick_mix(0.0, k.wob_rnd) * k.wob * 0.3 } else { 0.0 };
                    v = a.tick(v, SMEAR_MS[i] * ms * (0.6 + 0.8 * k.size) + wd, gd);
                }
            }
            f[c] = v * g;
        }
        let f = self.eq.pair(0, f);
        let f = [k.shape(f[0]), k.shape(f[1])];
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
/// Pass 5 (spec 22.4): CHAMBER (a mid-size live room: dense, even early reflections, smooth build) and TILE (a small
/// hard-walled room, a bathroom: short lines, little absorption, a flutter echo between parallel walls).
pub const CHAMBER: u8 = 5;
pub const TILE: u8 = 6;

/// Line lengths (ms) at SIZE 1x, mutually prime-ish, and each kind's size range (rows: ROOM, HALL, CLOUD, TANK, CHAMBER,
/// TILE; SHIMMER uses HALL's, see `row`).
const FDN_MS: [[f64; 8]; 6] = [
    [7.1, 11.3, 13.7, 17.9, 19.3, 23.1, 27.7, 31.3],
    [29.7, 37.1, 41.1, 43.7, 53.3, 61.9, 71.3, 79.7],
    [61.3, 73.1, 89.9, 101.3, 127.1, 149.3, 167.9, 199.1],
    [29.7, 37.1, 41.1, 43.7, 0.0, 0.0, 0.0, 0.0],
    [17.3, 19.9, 23.3, 26.9, 29.3, 33.1, 37.9, 41.3],
    [4.3, 5.9, 6.7, 7.9, 9.1, 10.7, 12.1, 13.9],
];
const FDN_SIZE: [(f64, f64); 6] = [(0.4, 1.6), (0.5, 2.0), (0.6, 2.5), (0.3, 2.0), (0.5, 1.8), (0.5, 2.2)];

/// What SIZE means in ms, for the display: the mean delay-line length of an FDN kind (`cores::ROOM` ..), the plate's first
/// tank delay, at SIZE 0..1.
pub fn fdn_size_ms(kind: u8, size: f64) -> f64 {
    let ki = row(kind);
    let (lo, hi) = FDN_SIZE[ki];
    let s = lo * (hi / lo).powf(size.clamp(0.0, 1.0));
    let l: Vec<f64> = FDN_MS[ki].iter().copied().filter(|v| *v > 0.0).collect();
    s * l.iter().sum::<f64>() / l.len() as f64
}

pub fn plate_size_ms(size: f64) -> f64 {
    4453.0 / P_SR * 1000.0 * (0.5 * 3f64.powf(size.clamp(0.0, 1.0))).min(1.55)
}

/// A kind's row in the tables.
fn row(kind: u8) -> usize {
    match kind {
        SHIMMER => HALL as usize,
        CHAMBER => 4,
        TILE => 5,
        k => k as usize,
    }
}
const FDN_AP_MS: [f64; 4] = [1.3, 2.9, 4.3, 6.1];
/// ROOM's early reflections (ms, gain) per side.
const ER: [[(f64, f64); 6]; 2] = [
    [(4.3, 0.84), (9.7, -0.63), (15.1, 0.51), (21.7, -0.41), (28.9, 0.3), (37.3, -0.22)],
    [(5.9, 0.8), (11.9, -0.66), (17.3, 0.48), (24.1, -0.38), (31.7, 0.28), (40.1, -0.2)],
];
/// CHAMBER's early reflections: denser and more even than ROOM's (a live room with diffusing walls).
const ER_CHAMBER: [[(f64, f64); 6]; 2] = [
    [(3.1, 0.62), (5.3, -0.58), (8.9, 0.55), (12.7, -0.5), (17.9, 0.46), (23.3, -0.42)],
    [(3.7, 0.6), (6.1, -0.57), (10.1, 0.54), (14.3, -0.49), (19.1, 0.45), (25.7, -0.41)],
];
/// TILE's flutter echo, ms at SIZE 0.5 (the round trip between two parallel walls), per side.
const FLUTTER_MS: [f64; 2] = [9.7, 10.9];

/// The feedback delay network behind ROOM, HALL, CLOUD, TANK and SHIMMER: 8 lines (TANK: SatFilt's 4), Householder mix, a
/// damping low-pass and a fixed low cut in each line, the loop shaper on every line, 4 input allpasses per side.
/// Character cells: ROOM c1 = EARLY (reflections level); CLOUD c1 = SPREAD (extra wobble), c2 = BLOOM (diffusion inside the
/// loop); SHIMMER c1 = PITCH (-24..+24 st, snapped by the UI), c2 = SHIFT MIX (share of the feedback shifted).
pub struct Fdn {
    pub eq: LoopEq,
    pub kind: u8,
    /// output taps from two orthogonal Hadamard rows over all lines (decorrelated L / R; the D4 modules), else the pass-1
    /// taps (even lines left, odd right)
    pub hadamard: bool,
    n: usize,
    lines: Vec<Line>,
    len: [f64; 8],
    /// each line's loop gain for its length (FEEDBACK / decay), set with the lengths
    gain: [f64; 8],
    damp: [OnePole; 8],
    hp: [OnePole; 8],
    wob: [WobRamp; 8],
    /// samples until the line wobbles are re-aimed
    wn: u32,
    inap: [[Ap; 4]; 2],
    bloom: Vec<Ap>,
    shift: [Shifter; 2],
    er: [Line; 2],
    /// TILE: the flutter echo, a comb per side
    flut: [Line; 2],
    flut_lp: [OnePole; 2],
}

impl Fdn {
    pub fn new(sr: f64) -> Self {
        let max = (0.2 * 2.5 * sr) as usize + (0.02 * sr) as usize;
        let ap = |ms: f64| Ap::new((ms * 0.001 * sr * 2.0) as usize + 16);
        Self {
            eq: LoopEq::new(4),
            kind: HALL,
            hadamard: false,
            n: 8,
            lines: (0..8).map(|_| Line::new(max)).collect(),
            len: [0.0; 8],
            gain: [0.0; 8],
            damp: [OnePole::default(); 8],
            hp: [OnePole::default(); 8],
            wob: core::array::from_fn(|i| WobRamp::new(100 + i as u64)),
            wn: 0,
            inap: [FDN_AP_MS.map(ap), [1.7, 3.3, 4.9, 6.7].map(ap)],
            bloom: [3.7, 5.3, 7.1, 8.9, 4.1, 5.9, 7.7, 9.7].iter().map(|&m| ap(m)).collect(),
            shift: [Shifter::new(sr), Shifter::new(sr)],
            er: [Line::new((0.05 * sr) as usize), Line::new((0.05 * sr) as usize)],
            flut: [Line::new((0.04 * sr) as usize), Line::new((0.04 * sr) as usize)],
            flut_lp: [OnePole::default(); 2],
        }
    }

    pub fn clear(&mut self) {
        self.eq.clear();
        self.lines.iter_mut().for_each(|l| l.clear());
        self.damp.iter_mut().for_each(|d| d.reset());
        self.hp.iter_mut().for_each(|d| d.reset());
        self.inap.iter_mut().flatten().for_each(|a| a.line.clear());
        self.bloom.iter_mut().for_each(|a| a.line.clear());
        self.shift.iter_mut().for_each(|s| s.clear());
        self.er.iter_mut().for_each(|l| l.clear());
        self.flut.iter_mut().for_each(|l| l.clear());
        self.flut_lp.iter_mut().for_each(|f| f.reset());
    }

    /// The line lengths for this kind and SIZE (call per block).
    pub fn set(&mut self, k: &Knobs) {
        let ki = row(self.kind);
        self.n = if self.kind == TANK { 4 } else { 8 };
        let (lo, hi) = FDN_SIZE[ki];
        let s = lo * (hi / lo).powf(k.size);
        for i in 0..self.n {
            self.len[i] = (FDN_MS[ki][i] * 0.001 * k.sr * s).min(self.lines[i].cap() - k.wob * 2.0 - 4.0);
            self.gain[i] = loop_gain(k, self.len[i]);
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
                let wd = if k.wob_diff { self.wob[i + 4 * c].value() * k.wob * 0.25 } else { 0.0 };
                let base = if c == 0 { FDN_AP_MS[i] } else { [1.7, 3.3, 4.9, 6.7][i] };
                u[c] = self.inap[c][i].tick(u[c], base * ms + wd + 4.0, gd);
            }
        }
        // read the lines
        let depth = k.wob * if self.kind == CLOUD { 1.0 + 3.0 * k.c[0] } else { 1.0 };
        let mut r = [0.0; 8];
        if k.wob_lines {
            if self.wn == 0 {
                for i in 0..n {
                    self.wob[i].aim(k.wob_inc * (0.8 + 0.06 * i as f64), k.wob_rnd);
                }
                self.wn = WOB_STEP;
            }
            self.wn -= 1;
        }
        for i in 0..n {
            let w = if k.wob_lines { self.wob[i].next() * depth } else { 0.0 };
            r[i] = self.lines[i].read(self.len[i] + w + depth + 2.0);
        }
        // outputs: even lines left, odd lines right, alternating signs
        let sc = if n == 8 { 0.5 } else { 0.7 };
        let mut out = [0.0; 2];
        if self.hadamard {
            // Sylvester rows 1 and 2: orthogonal to each other and to the all-ones row the Householder mix favours
            let sc = sc * std::f64::consts::FRAC_1_SQRT_2;
            for i in 0..n {
                let a = if i % 2 == 0 { 1.0 } else { -1.0 };
                let b = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
                out[0] += a * r[i] * sc;
                out[1] += b * r[i] * sc;
            }
        } else {
            for i in 0..n {
                let s = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
                out[i % 2] += s * r[i] * sc;
            }
        }
        if (self.kind == ROOM || self.kind == CHAMBER) && k.c[0] > 0.0 {
            let tab = if self.kind == CHAMBER { &ER_CHAMBER } else { &ER };
            for c in 0..2 {
                self.er[c].push(x[c]);
                let mut e = 0.0;
                for (t, g) in tab[c] {
                    e += self.er[c].read(t * ms * (0.5 + k.size)) * g;
                }
                out[c] += e * k.c[0] * 0.7;
            }
        }
        if self.kind == TILE {
            // the flutter: a comb per side on the input, bright (hard walls), FLUTTER = its feedback and level; TILE also
            // keeps a fixed set of strong early reflections (ROOM's pattern, short)
            let fl = k.c[0].clamp(0.0, 1.0);
            let fa = coef(9000.0, k.sr);
            for c in 0..2 {
                self.er[c].push(x[c]);
                let mut e = 0.0;
                for (t, g) in ER[c] {
                    e += self.er[c].read(t * ms * (0.25 + 0.5 * k.size)) * g;
                }
                out[c] += e * 0.6;
                if fl > 0.0 {
                    let d = (FLUTTER_MS[c] * ms * (0.5 + k.size)).min(self.flut[c].cap() - 4.0);
                    let z = self.flut[c].read(d);
                    let v = self.flut_lp[c].lp(z, fa);
                    self.flut[c].push(x[c] * (1.0 - frz) + v * (0.55 + 0.4 * fl));
                    out[c] += z * fl * 0.8;
                }
            }
        }
        // damping, decay, Householder mix
        let a = frz_a(k.damp_a, frz);
        let hp_a = k.hp(frz);
        let mut f = [0.0; 8];
        let mut sum = 0.0;
        for i in 0..n {
            let g = frz_g(self.gain[i], frz, k.frz_tg);
            f[i] = self.hp[i].hp(self.damp[i].lp(r[i], a), hp_a) * g;
        }
        for j in 0..n / 2 {
            let e = self.eq.pair(j, [f[2 * j], f[2 * j + 1]]);
            f[2 * j] = e[0];
            f[2 * j + 1] = e[1];
        }
        for v in f.iter().take(n) {
            sum += v;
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
            let v = k.shape(f[i]);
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
    pub eq: LoopEq,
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
    /// per knob change: the half-loop gain and the input band coefficient
    g: f64,
    bw_a: f64,
}

impl Plate {
    pub fn new(sr: f64) -> Self {
        let n = |v: f64| (v * sr / P_SR * 1.6) as usize + 64;
        Self {
            eq: LoopEq::new(1),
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
            g: 0.0,
            bw_a: 1.0,
        }
    }

    pub fn clear(&mut self) {
        self.eq.clear();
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
        self.g = if k.fb >= 1.0 { k.fb } else { 10f64.powf(-3.0 * (4453.0 + 3720.0) * self.s / (k.rt * k.sr)) };
        self.bw_a = coef(1000.0 * 18f64.powf(1.0 - k.c[0]), k.sr);
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        const MAP: [f64; 2] = [672.0, 908.0];
        const D1: [f64; 2] = [4453.0, 4217.0];
        const AP2: [f64; 2] = [1800.0, 2656.0];
        const D2: [f64; 2] = [3720.0, 3163.0];
        let s = self.s;
        let r = k.sr / P_SR;
        let mut v = self.bw.lp(0.5 * (x[0] + x[1]) * (1.0 - frz), self.bw_a);
        for (i, a) in self.inap.iter_mut().enumerate() {
            v = a.tick(v, P_IN[i].0 * r, P_IN[i].1 * k.diff);
        }
        // decay per half (each half is about two of the four delays long)
        let g = frz_g(self.g, frz, k.frz_tg);
        let a = frz_a(k.damp_a, frz);
        let wn = (k.wob / (0.003 * k.sr)).min(1.0);
        let ex = 16.0 * s * (1.0 + 2.0 * wn);
        let (dd1, dd2) = (0.7 * k.diff, 0.5 * k.diff);
        let inputs = [v + self.last[1], v + self.last[0]];
        let mut dv = [0.0; 2];
        for h in 0..2 {
            let m = self.wob[h].tick_mix((1.0 / k.sr).max(k.wob_inc) * (1.0 + 0.3 * h as f64), k.wob_rnd) * ex;
            let t = self.map[h].tick(inputs[h], MAP[h] * s + m + ex + 2.0, -dd1);
            let d = self.d1[h].read(D1[h] * s);
            self.d1[h].push(t);
            dv[h] = self.damp[h].lp(d, a) * g;
        }
        let dv = self.eq.pair(0, dv);
        for h in 0..2 {
            let t2 = self.ap2[h].tick(dv[h], AP2[h] * s, dd2);
            let e = self.d2[h].read(D2[h] * s);
            self.d2[h].push(t2);
            self.last[h] = k.shape(e * g);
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
    pub eq: LoopEq,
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
            eq: LoopEq::new(1),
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
        self.eq.clear();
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
        let g = frz_g(k.fb, frz, k.frz_tg);
        let a = frz_a(k.damp_a, frz);
        let hp_a = k.hp(frz);
        let norm = 1.0 / (dens * size / k.sr).max(1.0).sqrt();
        let cap = self.buf[0].cap();
        let mut out = [0.0; 2];
        let mut fb = [0.0; 2];
        for c in 0..2 {
            fb[c] = self.hp[c].hp(self.damp[c].lp(self.last[c], a), hp_a) * g;
        }
        let fb = self.eq.pair(0, fb);
        for c in 0..2 {
            // frozen: the buffer stops taking writes and the grains keep scrubbing what it holds
            if frz < 0.999 {
                self.buf[c].push(x[c] * (1.0 - frz) + k.shape(fb[c]));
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
    pub eq: LoopEq,
    comb: [[Line; METAL_N]; 2],
    damp: [[OnePole; METAL_N]; 2],
    ap: [[Ap; 2]; 2],
    wob: [Wob; 2],
}

impl Metal {
    pub fn new(sr: f64) -> Self {
        let max = (sr / 40.0) as usize + 64;
        Self {
            eq: LoopEq::new(1),
            comb: core::array::from_fn(|_| core::array::from_fn(|_| Line::new(max))),
            damp: [[OnePole::default(); METAL_N]; 2],
            ap: core::array::from_fn(|_| [Ap::new((0.012 * sr) as usize), Ap::new((0.012 * sr) as usize)]),
            wob: [Wob::new(301), Wob::new(302)],
        }
    }

    pub fn clear(&mut self) {
        self.eq.clear();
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
            let w = if k.wob_lines { 1.0 + self.wob[c].tick_mix(k.wob_inc, k.wob_rnd) * (k.wob / (0.003 * k.sr)).min(1.0) * 0.01 } else { 1.0 };
            let mut y = 0.0;
            for i in 0..METAL_N {
                let ratio = HARM[i] + (BELL[i] - HARM[i]) * k.c[0];
                let d = (k.sr / (f0 * ratio * det * w)).max(2.0).min(self.comb[c][i].cap());
                let z = self.comb[c][i].read(d);
                let g = frz_g(loop_gain(k, d), frz, k.frz_tg);
                let v = x[c] * (1.0 - frz) + k.shape(self.damp[c][i].lp(z, a) * g);
                self.comb[c][i].push(v);
                y += z * (1.0 - 0.7 * g.min(1.0)) / (1.0 + i as f64 * 0.35);
            }
            let gd = 0.6 * k.diff;
            for (j, ap) in self.ap[c].iter_mut().enumerate() {
                y = ap.tick(y, [4.3, 7.7][j] * 0.001 * k.sr, gd);
            }
            out[c] = y * 0.8;
        }
        // METAL's IN-LOOP EQ sits on its output (an EQ per comb would cost more than the algo)
        self.eq.pair(0, out)
    }
}

// ------------------------------------------------------------------------------------------------ SPRING

const SPRING_AP: usize = 48;

/// Spring tank: a long chain of first-order allpasses (dispersion: low frequencies arrive late, the chirp) in a feedback loop
/// with a delay of the spring's length and a ~5 kHz band limit; the sides differ in length. c1 = CHIRP (allpass amount),
/// c2 = TENSION (shorter, tighter spring as it rises).
pub struct Spring {
    pub eq: LoopEq,
    ap: [[Ap1; SPRING_AP]; 2],
    d: [Line; 2],
    lp: [OnePole; 2],
    lp2: [OnePole; 2],
    damp: [OnePole; 2],
    hp: [OnePole; 2],
    wob: [Wob; 2],
    /// per knob change: the spring's length, the dispersion's band coefficient, each side's loop gain
    len_s: f64,
    bl: f64,
    g: [f64; 2],
}

impl Spring {
    pub fn new(sr: f64) -> Self {
        Self {
            eq: LoopEq::new(1),
            ap: [[Ap1::default(); SPRING_AP]; 2],
            d: [Line::new((0.12 * sr) as usize), Line::new((0.12 * sr) as usize)],
            lp: [OnePole::default(); 2],
            lp2: [OnePole::default(); 2],
            damp: [OnePole::default(); 2],
            hp: [OnePole::default(); 2],
            wob: [Wob::new(401), Wob::new(402)],
            len_s: 0.085,
            bl: 1.0,
            g: [0.0; 2],
        }
    }

    /// The per-knob terms (call when the knobs change).
    pub fn set(&mut self, k: &Knobs) {
        self.len_s = 0.085 * 0.3f64.powf(k.c[1]);
        // c3 = TENSION: the dispersion's top, 2 kHz (slack) .. 12.5 kHz (taut); 0.5 = pass 1's fixed 5 kHz
        self.bl = coef(2000.0 * 6.25f64.powf(k.c[2].clamp(0.0, 1.0)), k.sr);
        for c in 0..2 {
            self.g[c] = loop_gain(k, self.len_s * k.sr * if c == 1 { 1.13 } else { 1.0 });
        }
    }

    pub fn clear(&mut self) {
        self.eq.clear();
        self.ap = [[Ap1::default(); SPRING_AP]; 2];
        self.d.iter_mut().for_each(|l| l.clear());
        for v in [&mut self.lp, &mut self.lp2, &mut self.damp, &mut self.hp] {
            v.iter_mut().for_each(|d| d.reset());
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        let am = -(0.3 + 0.55 * k.c[0]);
        let len_s = self.len_s;
        let a = frz_a(k.damp_a, frz);
        let hp_a = k.hp(frz);
        let bl = self.bl;
        let mut out = [0.0; 2];
        let mut fb = [0.0; 2];
        for c in 0..2 {
            let d = len_s * k.sr * if c == 1 { 1.13 } else { 1.0 };
            let w = if k.wob_lines { self.wob[c].tick_mix(k.wob_inc, k.wob_rnd) * k.wob } else { 0.0 };
            let z = self.d[c].read((d + w + k.wob + 2.0).min(self.d[c].cap()));
            let g = frz_g(self.g[c], frz, k.frz_tg);
            fb[c] = self.hp[c].hp(self.damp[c].lp(z, a), hp_a) * g;
        }
        let fb = self.eq.pair(0, fb);
        for c in 0..2 {
            let mut v = x[c] * (1.0 - frz) + k.shape(fb[c]);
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
