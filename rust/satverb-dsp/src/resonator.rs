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
//!
//! Pass 4 (spec 21.5): TRACK. MIDI: the last note played sets the lowest mode, TUNE becomes a transpose (TUNE 48 = none,
//! +-24 st), a 30 ms glide between notes, the last note held after release. AUDIO: a monophonic pitch detector (YIN on a
//! decimated copy of the input) does the same from what comes in, updating only when it is confident and holding otherwise.
//! Until a first note arrives the bank stays at TUNE.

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
    /// TRACK_OFF, TRACK_MIDI, TRACK_AUDIO
    pub track: u8,
    /// DAMP 0..1 (pass 5): the material's high-frequency loss, by absolute frequency (BRIGHT works by mode number), and
    /// GLIDE (ms) between tracked notes (was a fixed 30 ms)
    pub damp: f64,
    pub glide_ms: f64,
    /// WIDTH 0..1 (the side level; 1 = as rung), AUTOPAN depth 0..1 and rate (Hz)
    pub width: f64,
    pub pan_depth: f64,
    pub pan_rate: f64,
    /// the MOD department (spec 24): MODE (modfx: VIBRATO, WANDER, STRIKE; the post modes silence the vibrato) and DEPTH
    pub mode: u8,
    pub macro_depth: f64,
}

impl Default for ResoParams {
    fn default() -> Self {
        Self { tune: 48.0, inharm: 0.0, decay: 0.7, detune: 0.35, bright: 0.5, mod_depth: 0.0, mod_rate: 5.0, tame: 0.25, track: TRACK_OFF, damp: 0.0, glide_ms: 30.0, width: 1.0, pan_depth: 0.0, pan_rate: 0.5, mode: crate::modfx::VIBRATO, macro_depth: 0.5 }
    }
}

pub const TRACK_OFF: u8 = 0;
pub const TRACK_MIDI: u8 = 1;
pub const TRACK_AUDIO: u8 = 2;
pub const TRACK_NAMES: [&str; 3] = ["OFF", "MIDI", "AUDIO"];
/// While tracking, TUNE is a transpose around this note.
pub const TRACK_CENTER: f64 = 48.0;
/// How often the bank is retuned during a glide (samples).
const RETUNE_EVERY: u32 = 32;

/// The transpose TUNE stands for while tracking, semitones.
pub fn track_transpose(tune: f64) -> f64 {
    (tune - TRACK_CENTER).clamp(-24.0, 24.0)
}

/// A monophonic pitch detector (YIN, de Cheveigne & Kawahara 2002) on a decimated copy of the input: a 25 ms window every
/// 25 ms, 50 Hz .. 1.5 kHz. `freq` is the last confident reading (None until one).
pub struct Yin {
    dec: usize,
    n_acc: usize,
    acc: f64,
    lp: f64,
    lp_c: f64,
    fs: f64,
    w: usize,
    tau_min: usize,
    tau_max: usize,
    ring: Vec<f32>,
    pos: usize,
    filled: usize,
    since: usize,
    x: Vec<f32>,
    d: Vec<f32>,
    pub freq: Option<f64>,
}

impl Yin {
    pub fn new(sr: f64) -> Self {
        let dec = (sr / 11025.0).round().max(1.0) as usize;
        let fs = sr / dec as f64;
        let w = (0.025 * fs).round() as usize;
        let tau_max = (fs / 50.0).ceil() as usize;
        let n = w + tau_max + 2;
        Self {
            dec,
            n_acc: 0,
            acc: 0.0,
            lp: 0.0,
            lp_c: 1.0 - (-TAU * 2500.0 / sr).exp(),
            fs,
            w,
            tau_min: (fs / 1500.0).floor().max(2.0) as usize,
            tau_max,
            ring: vec![0.0; n],
            pos: 0,
            filled: 0,
            since: 0,
            x: vec![0.0; n],
            d: vec![0.0; tau_max + 2],
            freq: None,
        }
    }

    pub fn clear(&mut self) {
        self.ring.iter_mut().for_each(|v| *v = 0.0);
        (self.acc, self.n_acc, self.lp, self.filled, self.since) = (0.0, 0, 0.0, 0, 0);
        self.freq = None;
    }

    /// One input sample; true when this sample finished an analysis.
    #[inline]
    pub fn push(&mut self, x: f64) -> bool {
        self.lp += (x - self.lp) * self.lp_c;
        self.acc += self.lp;
        self.n_acc += 1;
        if self.n_acc < self.dec {
            return false;
        }
        let v = (self.acc / self.dec as f64) as f32;
        (self.acc, self.n_acc) = (0.0, 0);
        self.ring[self.pos] = v;
        self.pos = (self.pos + 1) % self.ring.len();
        self.filled = (self.filled + 1).min(self.ring.len());
        self.since += 1;
        if self.since >= self.w && self.filled == self.ring.len() {
            self.since = 0;
            self.analyse();
            return true;
        }
        false
    }

    fn analyse(&mut self) {
        let n = self.ring.len();
        for i in 0..n {
            self.x[i] = self.ring[(self.pos + i) % n];
        }
        let (w, x) = (self.w, &self.x);
        // too quiet to trust (under about -50 dBFS RMS): hold
        let e: f32 = x[..w].iter().map(|v| v * v).sum::<f32>() / w as f32;
        if e < 1e-5 {
            return;
        }
        // the difference function and its cumulative mean normalisation
        let mut sum = 0.0f32;
        self.d[0] = 1.0;
        for tau in 1..=self.tau_max {
            let mut acc = 0.0f32;
            for j in 0..w {
                let t = x[j] - x[j + tau];
                acc += t * t;
            }
            sum += acc;
            self.d[tau] = if sum > 0.0 { acc * tau as f32 / sum } else { 1.0 };
        }
        // the first dip under the threshold, then down to its floor
        let thr = 0.15f32;
        let mut tau = self.tau_min;
        while tau < self.tau_max && self.d[tau] >= thr {
            tau += 1;
        }
        if tau >= self.tau_max {
            return; // no confident period: hold
        }
        while tau + 1 < self.tau_max && self.d[tau + 1] < self.d[tau] {
            tau += 1;
        }
        // parabolic interpolation around the floor
        let (a, b, c) = (self.d[tau - 1] as f64, self.d[tau] as f64, self.d[tau + 1] as f64);
        let den = a - 2.0 * b + c;
        let t = if den.abs() > 1e-12 { tau as f64 + 0.5 * (a - c) / den } else { tau as f64 };
        let f = self.fs / t;
        if (40.0..2000.0).contains(&f) {
            self.freq = Some(f);
        }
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
    /// the autopan's phase
    pan_ph: f64,
    vinc: f64,
    vamp: f64,
    /// what the mode frequencies are built from (kept for retuning while tracking)
    p: ResoParams,
    t60: f64,
    /// TRACK: the note wanted and the note the bank sits on (NaN = none yet), the glide coefficient per retune, a counter
    note_tgt: f64,
    note_cur: f64,
    glide_c: f64,
    retune_n: u32,
    yin: Box<Yin>,
    /// WANDER / STRIKE: per mode a pitch offset (ratio - 1), a decay factor and a gain, folded into `retune`
    det_off: [f64; MODES],
    t_mul: [f64; MODES],
    g_off: [f64; MODES],
    /// WANDER: a slow random drift per mode (pitch, decay) and its counter; STRIKE: the onset followers, hold-off, dice
    wan: Vec<[crate::blocks::Wob; 2]>,
    mod_n: u32,
    env_f: f64,
    env_s: f64,
    hold: u32,
    rng: crate::blocks::Rng,
    /// the vibrato's side offset (cycles): DEPTH x half a cycle
    voff: f64,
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
            pan_ph: 0.0,
            vinc: 0.0,
            vamp: 0.0,
            p: ResoParams::default(),
            t60: 1.0,
            note_tgt: f64::NAN,
            note_cur: f64::NAN,
            glide_c: 1.0 - (-(RETUNE_EVERY as f64) / (0.03 * sr)).exp(),
            retune_n: 0,
            yin: Box::new(Yin::new(sr)),
            det_off: [0.0; MODES],
            t_mul: [1.0; MODES],
            g_off: [1.0; MODES],
            wan: (0..MODES).map(|i| [crate::blocks::Wob::new(700 + 2 * i as u64), crate::blocks::Wob::new(701 + 2 * i as u64)]).collect(),
            mod_n: 0,
            env_f: 0.0,
            env_s: 0.0,
            hold: 0,
            rng: crate::blocks::Rng::new(77),
            voff: 0.25,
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
        self.yin.clear();
    }

    /// A MIDI note (TRACK MIDI): a note-on sets the note the bank glides to (the first one jumps); releases are ignored, so
    /// the last note holds.
    pub fn note(&mut self, on: bool, note: u8) {
        if !on || self.p.track != TRACK_MIDI {
            return;
        }
        self.note_tgt = note as f64;
        if self.note_cur.is_nan() {
            self.note_cur = self.note_tgt;
            self.retune();
        }
    }

    /// The note the lowest mode sits on now (TUNE, or the tracked note + the transpose).
    pub fn root(&self) -> f64 {
        if self.p.track == TRACK_OFF || self.note_cur.is_nan() {
            self.p.tune.clamp(24.0, 96.0)
        } else {
            (self.note_cur + track_transpose(self.p.tune)).clamp(12.0, 108.0)
        }
    }

    /// The mode frequencies from the current root (TUNE or the tracked note).
    fn retune(&mut self) {
        let f0 = 440.0 * 2f64.powf((self.root() - 69.0) / 12.0);
        let br = self.p.bright.clamp(0.0, 1.0);
        let dt = 0.006 * self.p.detune.clamp(0.0, 1.0);
        let damp = self.p.damp.clamp(0.0, 1.0);
        for i in 0..MODES {
            let f = f0 * ratio(i, self.p.inharm);
            self.on[i] = f < self.sr * 0.45;
            // upper modes ring shorter and softer the darker it is
            let k = i as f64 / (MODES - 1) as f64;
            // DAMP: the loss grows with frequency (up to 1/25 of the ring at 8 kHz)
            let t = self.t60 / (1.0 + 4.0 * k * (1.0 - br)) / (1.0 + 3.0 * damp * damp * (f / 1000.0));
            self.amp[i] = 1.0 / (1.0 + 6.0 * k * (1.0 - br) * (1.0 - br)) / (1.0 + i as f64 * 0.15);
            let d = dt * (1.0 + 0.3 * k);
            let (f, t) = (f * (1.0 + self.det_off[i]), t * self.t_mul[i]);
            self.amp[i] *= self.g_off[i];
            self.r[i][0].set(f * (1.0 + d), t, self.sr);
            self.r[i][1].set(f * (1.0 - d), t, self.sr);
        }
    }

    pub fn set(&mut self, p: &ResoParams) {
        if p.track != self.p.track {
            // a new TRACK source starts from TUNE until its first note
            self.note_tgt = f64::NAN;
            self.note_cur = f64::NAN;
            self.yin.freq = None;
        }
        self.p = *p;
        // GLIDE 0 = a jump (one retune step)
        self.glide_c = if p.glide_ms <= 0.5 { 1.0 } else { 1.0 - (-(RETUNE_EVERY as f64) / (p.glide_ms * 0.001 * self.sr)).exp() };
        self.t60 = 0.2 * 100f64.powf(p.decay.clamp(0.0, 1.0));
        // TAME 0 = off; up to 1 the limit falls from -6 to -24 dBFS per tamed mode
        self.tame = p.tame.clamp(0.0, 1.0);
        self.thr = 10f64.powf(-(6.0 + 18.0 * self.tame) / 20.0);
        // vibrato: a sine swing whose pitch deviation is MOD x 50 cents at any rate (dev = 2 pi f A / sr)
        let rate = p.mod_rate.clamp(0.05, 20.0);
        let dev = (2f64.powf(0.5 * p.mod_depth.clamp(0.0, 1.0) / 12.0) - 1.0).max(0.0);
        self.vinc = rate / self.sr;
        self.vamp = if p.mode == crate::modfx::VIBRATO { (dev * self.sr / (TAU * rate)).min(VIB_MAX_S * self.sr) } else { 0.0 };
        self.voff = 0.5 * p.macro_depth.clamp(0.0, 1.0);
        if p.mode != crate::modfx::WANDER && p.mode != crate::modfx::STRIKE {
            self.det_off = [0.0; MODES];
            self.t_mul = [1.0; MODES];
            self.g_off = [1.0; MODES];
        }
        self.retune();
    }

    /// WANDER / STRIKE per sample. WANDER: every RETUNE_EVERY samples each mode's pitch (MOD: up to +-3 %) and ring (DEPTH: up
    /// to +-70 %, with the level up to +-9 dB) move along their own slow random drift (RATE). STRIKE: an onset (a fast follower jumping over a slow one)
    /// re-rolls each mode's gain (DEPTH: up to +-12 dB) and pitch (MOD: up to +-1.5 %); RATE = how often it may re-roll.
    #[inline]
    fn modulate(&mut self, s: f64) {
        use crate::modfx::{STRIKE, WANDER};
        match self.p.mode {
            WANDER => {
                self.mod_n += 1;
                if self.mod_n >= RETUNE_EVERY {
                    self.mod_n = 0;
                    let inc = self.p.mod_rate.clamp(0.05, 20.0) * RETUNE_EVERY as f64 / self.sr;
                    let (amt, dep) = (self.p.mod_depth.clamp(0.0, 1.0), self.p.macro_depth.clamp(0.0, 1.0));
                    for i in 0..MODES {
                        let [a, b] = &mut self.wan[i];
                        self.det_off[i] = 0.03 * amt * a.tick(inc * (0.7 + 0.06 * i as f64), false);
                        let w = b.tick(inc * (0.5 + 0.05 * i as f64), false);
                        self.t_mul[i] = 1.0 + 0.7 * dep * w;
                        self.g_off[i] = 10f64.powf(9.0 * dep * w / 20.0);
                    }
                    self.retune();
                }
            }
            STRIKE => {
                let a = s.abs();
                self.env_f += (a - self.env_f) * if a > self.env_f { 0.3 } else { 0.002 };
                self.env_s += (a - self.env_s) * 0.0004;
                if self.hold > 0 {
                    self.hold -= 1;
                } else if self.env_f > 2.0 * self.env_s + 1e-4 {
                    self.hold = (self.sr / self.p.mod_rate.clamp(0.05, 20.0)) as u32;
                    let (amt, dep) = (self.p.mod_depth.clamp(0.0, 1.0), self.p.macro_depth.clamp(0.0, 1.0));
                    for i in 0..MODES {
                        self.g_off[i] = 10f64.powf(12.0 * dep * self.rng.next() / 20.0);
                        self.det_off[i] = 0.015 * amt * self.rng.next();
                    }
                    self.retune();
                }
            }
            _ => {}
        }
    }

    /// TRACK per sample: AUDIO feeds the detector; a glide in progress retunes the bank every `RETUNE_EVERY` samples.
    #[inline]
    fn track(&mut self, s: f64) {
        if self.p.track == TRACK_AUDIO && self.yin.push(s) {
            if let Some(f) = self.yin.freq {
                self.note_tgt = 69.0 + 12.0 * (f / 440.0).log2();
                if self.note_cur.is_nan() {
                    self.note_cur = self.note_tgt;
                    self.retune();
                }
            }
        }
        if self.note_cur.is_nan() || self.note_tgt.is_nan() || self.note_cur == self.note_tgt {
            return;
        }
        self.retune_n += 1;
        if self.retune_n >= RETUNE_EVERY {
            self.retune_n = 0;
            let d = self.note_tgt - self.note_cur;
            self.note_cur = if d.abs() < 0.005 { self.note_tgt } else { self.note_cur + d * self.glide_c };
            self.retune();
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let s = 0.5 * (x[0] + x[1]);
        if self.p.track != TRACK_OFF {
            self.track(s);
        }
        if self.p.mode == crate::modfx::WANDER || self.p.mode == crate::modfx::STRIKE {
            self.modulate(s);
        }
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
                let t = self.vamp * (1.0 + (TAU * (self.ph + self.voff * c as f64)).sin()) + 2.0;
                out[c] = self.vib[c].read(t);
            }
        }
        // WIDTH scales the side signal; the AUTOPAN sweeps an equal-power pan (depth = how far each way)
        if self.p.width != 1.0 {
            let (m, s) = (0.5 * (out[0] + out[1]), 0.5 * (out[0] - out[1]) * self.p.width.clamp(0.0, 1.0));
            out = [m + s, m - s];
        }
        if self.p.pan_depth > 0.0 {
            self.pan_ph += self.p.pan_rate.clamp(0.05, 10.0) / self.sr;
            if self.pan_ph >= 1.0 {
                self.pan_ph -= 1.0;
            }
            let th = (1.0 + self.p.pan_depth.clamp(0.0, 1.0) * (TAU * self.pan_ph).sin()) * std::f64::consts::FRAC_PI_4;
            out = [out[0] * th.cos() * std::f64::consts::SQRT_2, out[1] * th.sin() * std::f64::consts::SQRT_2];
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

    /// The strongest of `freqs` in `y` (a DFT bin each).
    fn loudest(y: &[f64], sr: f64, freqs: &[f64]) -> f64 {
        let g = |f: f64| {
            let w = TAU * f / sr;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in y.iter().enumerate() {
                re += v * (w * i as f64).cos();
                im += v * (w * i as f64).sin();
            }
            re * re + im * im
        };
        freqs.iter().copied().fold((0.0, 0.0), |b, f| if g(f) > b.1 { (f, g(f)) } else { b }).0
    }

    #[test]
    fn midi_track_moves_the_bank_to_the_note_plus_the_transpose_and_holds_it() {
        let sr = 48000.0;
        let mut r = Resonator::new(sr);
        r.set(&ResoParams { tune: 48.0 + 12.0, decay: 0.6, track: TRACK_MIDI, ..ResoParams::default() });
        assert_eq!(r.root(), 60.0, "TUNE until a first note");
        r.note(true, 45); // A2, +12 = A3
        r.note(false, 45);
        assert_eq!(r.root(), 57.0, "the first note jumps; the release holds it");
        let y: Vec<f64> = (0..24000).map(|i| r.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] })[0]).collect();
        assert_eq!(loudest(&y[2400..], sr, &[220.0, 246.9, 261.6, 196.0]), 220.0);
        // a second note glides there in about 30 ms
        r.note(true, 47);
        for _ in 0..(0.2 * sr) as usize {
            r.tick([0.0; 2]);
        }
        assert!((r.root() - 59.0).abs() < 0.01, "{}", r.root());
        // TRACK off: TUNE again, notes ignored
        r.set(&ResoParams { tune: 50.0, track: TRACK_OFF, ..ResoParams::default() });
        r.note(true, 70);
        assert_eq!(r.root(), 50.0);
    }

    #[test]
    fn the_detector_reads_a_sine_and_a_saw_and_holds_through_silence() {
        let sr = 48000.0;
        for (f, saw) in [(220.0, false), (110.0, true), (523.25, false)] {
            let mut y = Yin::new(sr);
            for i in 0..(0.2 * sr) as usize {
                let ph = (f * i as f64 / sr).fract();
                y.push(if saw { 0.5 * (2.0 * ph - 1.0) } else { 0.5 * (TAU * ph).sin() });
            }
            let got = y.freq.expect("a reading");
            assert!((got / f - 1.0).abs() < 0.01, "{f}: {got}");
            for _ in 0..(0.2 * sr) as usize {
                y.push(0.0);
            }
            assert!((y.freq.unwrap() / f - 1.0).abs() < 0.01, "held through silence");
        }
    }

    #[test]
    fn audio_track_follows_the_input_pitch() {
        let sr = 48000.0;
        let mut r = Resonator::new(sr);
        r.set(&ResoParams { tune: 48.0, decay: 0.4, track: TRACK_AUDIO, ..ResoParams::default() });
        for i in 0..(0.3 * sr) as usize {
            r.tick([0.3 * (TAU * 196.0 * i as f64 / sr).sin(); 2]);
        }
        assert!((r.root() - 55.0).abs() < 0.2, "G3 = 55: {}", r.root());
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
