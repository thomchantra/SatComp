//! The filter LFO: one oscillator per channel, one destination (the cutoff, in octaves). FREE runs at a rate in Hz from its own
//! phase; SYNC runs at a note division and, while the host transport plays, takes its phase from the host beat position (so a
//! render is deterministic and the sweep sits on the beat), free-running at the tempo-derived rate when the transport is stopped.
//! The noise shape is stepped random: a new value each cycle, from a hash of the cycle index (so SYNC noise repeats on loop).

use satcomp_dsp::shapers::Curve;
use std::f64::consts::TAU;

/// Beats (quarter notes) per cycle for each division id (`lfo_div`): triplet, straight and dotted values up to 8 bars (4/4).
pub const DIV_BEATS: [f64; 20] = [
    1.0 / 12.0, // 1/32T
    0.125,      // 1/32
    1.0 / 6.0,  // 1/16T
    0.25,       // 1/16
    0.375,      // 1/16D
    1.0 / 3.0,  // 1/8T
    0.5,        // 1/8
    0.75,       // 1/8D
    2.0 / 3.0,  // 1/4T
    1.0,        // 1/4
    1.5,        // 1/4D
    4.0 / 3.0,  // 1/2T
    2.0,        // 1/2
    3.0,        // 1/2D
    8.0 / 3.0,  // 1T
    4.0,        // 1 bar
    6.0,        // 1D
    8.0,        // 2 bars
    16.0,       // 4 bars
    32.0,       // 8 bars
];
pub const DIV_NAMES: [&str; 20] = ["1/32T", "1/32", "1/16T", "1/16", "1/16D", "1/8T", "1/8", "1/8D", "1/4T", "1/4", "1/4D", "1/2T", "1/2", "1/2D", "1T", "1 BAR", "1D", "2 BARS", "4 BARS", "8 BARS"];
/// Shape enum (append-only). 0..5 frozen; 6..8 appended for draft 4 (section 18.6): 6 CUSTOM (the drawn curve, stage 6: plays
/// as a sine until then), 7 random SMOOTH, 8 random DRIFT.
pub const SHAPE_NAMES: [&str; 9] = ["SINE", "TRI", "SQUARE", "SAW UP", "SAW DOWN", "NOISE", "CUSTOM", "SMOOTH", "DRIFT"];
/// Modulator cycle (`lfo_sync` / `mN_cycle`): 0 / 1 are the old FREE | SYNC switch. PINGPONG is its own switch per slot
/// (`mN_pp`, owner 2026-11-28), so it works with every cycle.
pub const CYCLE_NAMES: [&str; 3] = ["FREE", "SYNC", "ENVELOPE"];
/// Modulator source (`mN_src`).
pub const SRC_NAMES: [&str; 4] = ["LFO", "MIDI", "SC INT", "SC EXT"];
/// Modulator target (`mN_dest`); 0 = CUTOFF, the old LFO's only target.
pub const DEST_NAMES: [&str; 9] = ["CUTOFF", "RES", "GAIN", "SHAPE", "DRIVE", "BIAS", "SAT MIX", "COLOR AMOUNT", "COLOR MIX"];
/// Depth direction (`mN_dir`): NEG subtracts, UNI is centred (+-, the old LFO), POS adds.
pub const DIR_NAMES: [&str; 3] = ["NEG", "UNI", "POS"];

pub const CYC_FREE: u8 = 0;
pub const CYC_SYNC: u8 = 1;
pub const CYC_ENVELOPE: u8 = 2;
pub const SRC_LFO: u8 = 0;
pub const SRC_MIDI: u8 = 1;
pub const SRC_SC_INT: u8 = 2;
pub const SRC_SC_EXT: u8 = 3;
pub const DIR_NEG: u8 = 0;
pub const DIR_UNI: u8 = 1;
pub const DIR_POS: u8 = 2;
/// Modulation targets (`mN_dest`), see `DEST_NAMES`.
pub const DEST_CUTOFF: usize = 0;
pub const DEST_RES: usize = 1;
pub const DEST_GAIN: usize = 2;
pub const DEST_SHAPE: usize = 3;
pub const DEST_DRIVE: usize = 4;
pub const DEST_BIAS: usize = 5;
pub const DEST_SAT_MIX: usize = 6;
pub const DEST_COLOR_AMOUNT: usize = 7;
pub const DEST_COLOR_MIX: usize = 8;
pub const NDEST: usize = 9;
/// Modulator slots per scene.
pub const NMOD: usize = 4;

/// One modulator slot (draft 4, section 18.6). Sources: LFO (runs on its own), MIDI (note-ons trigger), SC INT / SC EXT (the
/// slot's detector on the scene's input / the aux input: in FREE its output is the modulation, otherwise its threshold
/// crossings trigger). A trigger restarts SYNC (at the division rate, no longer locked to the beat) and fires ENVELOPE (one shot);
/// FREE ignores triggers. ENVELOPE with the LFO source has no trigger and does not play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModParams {
    pub on: bool,
    pub src: u8,
    pub dest: u8,
    pub cycle: u8,
    /// PINGPONG: the shape runs forward, then backward (with ENVELOPE, from stage 5: out and back once per trigger)
    pub pingpong: bool,
    pub shape: i32,
    pub hz: f64,
    pub div: i32,
    /// 0..1 of the target's full range
    pub depth: f64,
    /// the same depth as octaves of cutoff (100 % = 4), computed as the old LFO did (depth % x 0.04): slot 1 on CUTOFF plays
    /// bit for bit what the old LFO played
    pub depth_oct: f64,
    pub dir: u8,
    pub width_deg: f64,
    pub phase_deg: f64,
    /// 0..1: slew on the output, a share of the cycle
    pub round: f64,
    pub thres_db: f64,
    pub ratio: f64,
    pub atk_ms: f64,
    pub rel_ms: f64,
    /// the drawn cycle (stage 6), when it plays for the slot's shape
    pub curve: Option<Curve>,
}

impl Default for ModParams {
    fn default() -> Self {
        Self { on: false, src: SRC_LFO, dest: DEST_CUTOFF as u8, cycle: CYC_FREE, pingpong: false, shape: 0, hz: 1.0, div: 9, depth: 0.25, depth_oct: 1.0, dir: DIR_UNI, width_deg: 0.0, phase_deg: 0.0, round: 0.0, thres_db: -24.0, ratio: 4.0, atk_ms: 5.0, rel_ms: 100.0, curve: None }
    }
}

impl ModParams {
    /// The oscillator's settings.
    pub fn lfo(&self) -> LfoParams {
        LfoParams { on: self.on, sync: self.cycle == CYC_SYNC, shape: self.shape, hz: self.hz, div: self.div, depth_oct: self.depth_oct, width_deg: self.width_deg, phase_deg: self.phase_deg, pingpong: self.pingpong, free_sync: self.triggered(), env: self.cycle == CYC_ENVELOPE, curve: self.curve }
    }

    /// Does this slot play (every source; ENVELOPE needs a trigger source)?
    pub fn plays(&self) -> bool {
        self.on && (self.src != SRC_LFO || self.cycle != CYC_ENVELOPE)
    }

    /// A trigger-driven source (MIDI or a detector).
    pub fn triggered(&self) -> bool {
        self.src != SRC_LFO
    }

    /// The detector's output is the modulation itself (a sidechain source in FREE: a follower).
    pub fn follows(&self) -> bool {
        matches!(self.src, SRC_SC_INT | SRC_SC_EXT) && self.cycle == CYC_FREE
    }

    /// The output for an oscillator value `v` (-1..1) after the depth direction: UNI as is, POS 0..1 up, NEG 0..1 down.
    #[inline]
    pub fn directed(&self, v: f64) -> f64 {
        match self.dir {
            DIR_POS => (v + 1.0) * 0.5,
            DIR_NEG => -(v + 1.0) * 0.5,
            _ => v,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LfoParams {
    pub on: bool,
    pub sync: bool,
    /// 0 sine, 1 triangle, 2 square, 3 saw up, 4 saw down, 5 noise (stepped random)
    pub shape: i32,
    pub hz: f64,
    pub div: i32,
    /// octaves of cutoff, 0..4 (the parameter is 0..100 %, 100 % = 4 octaves)
    pub depth_oct: f64,
    /// R phase offset against L, degrees 0..180
    pub width_deg: f64,
    /// start phase, degrees 0..360
    pub phase_deg: f64,
    /// PINGPONG: the shape runs forward then backward (one cycle out, one back)
    pub pingpong: bool,
    /// SYNC at the division rate from its own phase, never locked to the beat (a trigger source restarts it)
    pub free_sync: bool,
    /// ENVELOPE: one shot per trigger, then it rests at its end
    pub env: bool,
    /// the drawn cycle in place of the shape's formula
    pub curve: Option<Curve>,
}

impl Default for LfoParams {
    fn default() -> Self {
        Self { on: false, sync: false, shape: 0, hz: 1.0, div: 9, depth_oct: 1.0, width_deg: 0.0, phase_deg: 0.0, pingpong: false, free_sync: false, env: false, curve: None }
    }
}

/// What the host says about time at the start of a block.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transport {
    pub playing: bool,
    pub tempo: Option<f64>,
    /// position in quarter notes at the start of the block
    pub beats: Option<f64>,
}

pub struct Lfo {
    /// free-running phase, in cycles
    free: f64,
    /// the position (quarter notes) the SYNC phase is taken from, advanced per chunk
    beats: f64,
    locked: bool,
    sr: f64,
    tempo: f64,
    /// the left channel's position in its cycle (0..1) at the last step, for the editor's playhead
    pub last_phase: f64,
    /// the left channel's position the shape was read at, in cycles (folded in PINGPONG): the random shapes' values are drawn
    /// from its cycle index, so the editor can show the very values that play
    pub last_pos: f64,
    /// ENVELOPE: cycles since the last trigger (starts at rest, past the end)
    env_t: f64,
}

#[inline]
fn hash01(cycle: i64, ch: u64) -> f64 {
    let mut z = (cycle as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ch.wrapping_mul(0xd6e8_feb8_6659_fd93);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// A modulator slot's drawn cycle (stage 6): the curve over one cycle (x -1..1 = phase 0..1, y = the output) and the shape it
/// belongs to: CUSTOM (6), or a stock shape (0..4) that was edited, which then plays the curve while that shape is picked.
/// `base` -1 = no drawn curve (every stock shape plays its exact formula).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModCurve {
    pub curve: Curve,
    pub base: i32,
}

impl Default for ModCurve {
    fn default() -> Self {
        Self { curve: template(0), base: -1 }
    }
}

impl ModCurve {
    /// Does it replace shape `shape`'s formula?
    pub fn plays_for(&self, shape: i32) -> bool {
        shape == 6 || (self.base == shape && (0..=4).contains(&shape))
    }
}

/// The editable form of a stock shape (the starting point of an edit; CUSTOM starts from the sine): sine through its five
/// turning points on the smooth curve, the others with straight segments.
pub fn template(shape: i32) -> Curve {
    match shape {
        1 => Curve::from_points_bends(&[(-1.0, -1.0), (0.0, 1.0), (1.0, -1.0)], &[], true),
        2 => Curve::from_points_bends(&[(-1.0, 1.0), (-0.01, 1.0), (0.01, -1.0), (1.0, -1.0)], &[], true),
        3 => Curve::from_points_bends(&[(-1.0, -1.0), (1.0, 1.0)], &[], true),
        4 => Curve::from_points_bends(&[(-1.0, 1.0), (1.0, -1.0)], &[], true),
        _ => Curve::from_points_bends(&[(-1.0, 0.0), (-0.5, 1.0), (0.0, 0.0), (0.5, -1.0), (1.0, 0.0)], &[], false),
    }
}

/// One oscillator value: the drawn curve when the slot has one for its shape, else the shape's formula.
#[inline]
fn value(p: &LfoParams, pos: f64, ch: u64) -> f64 {
    match &p.curve {
        Some(c) => c.eval(2.0 * (pos - pos.floor()) - 1.0),
        None => shape_value(p.shape, pos, ch),
    }
}

/// Smoothed value noise: the cycle hashes joined by a cosine ease (random SMOOTH).
#[inline]
fn smooth_noise(phase: f64, ch: u64) -> f64 {
    let cyc = phase.floor();
    let f = phase - cyc;
    let (a, b) = (hash01(cyc as i64, ch), hash01(cyc as i64 + 1, ch));
    let e = 0.5 - 0.5 * (f * std::f64::consts::PI).cos();
    (a + (b - a) * e) * 2.0 - 1.0
}

/// One oscillator value in -1..1 for the (unwrapped) phase in cycles.
pub fn shape_value(shape: i32, phase: f64, ch: u64) -> f64 {
    let cyc = phase.floor();
    let f = phase - cyc;
    match shape {
        6 => (f * TAU).sin(), // CUSTOM until the drawn curve lands (stage 6)
        7 => smooth_noise(phase, ch),
        // DRIFT: three octaves of smoothed noise (a slow wander with some movement in it), seeded like the others
        8 => (smooth_noise(phase * 0.25, ch ^ 0x51) * 0.57 + smooth_noise(phase * 0.5, ch ^ 0xa3) * 0.29 + smooth_noise(phase, ch ^ 0x3c) * 0.14) / 1.0,
        0 => (f * TAU).sin(),
        1 => 1.0 - 4.0 * (f - 0.5).abs(),
        2 => {
            if f < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        3 => 2.0 * f - 1.0,
        4 => 1.0 - 2.0 * f,
        _ => hash01(cyc as i64, ch) * 2.0 - 1.0,
    }
}

impl Lfo {
    pub fn new(sr: f64) -> Self {
        Self { free: 0.0, beats: 0.0, locked: false, sr, tempo: 120.0, last_phase: 0.0, last_pos: 0.0, env_t: 1.0e9 }
    }

    pub fn reset(&mut self) {
        self.free = 0.0;
        self.locked = false;
        self.env_t = 1.0e9;
    }

    /// A trigger: the cycle restarts from its start phase, an envelope fires.
    pub fn trigger(&mut self) {
        self.free = 0.0;
        self.env_t = 0.0;
    }

    /// Start of a block: the host's time. SYNC locks while the transport plays and a beat position is known.
    pub fn begin_block(&mut self, t: &Transport) {
        if let Some(bpm) = t.tempo {
            self.tempo = bpm.max(1.0);
        }
        match (t.playing, t.beats) {
            (true, Some(b)) => {
                self.beats = b;
                self.locked = true;
            }
            _ => self.locked = false,
        }
    }

    /// Advance by `n` samples and return the modulation (-1..1 each) for L and R at the end of the chunk.
    pub fn step(&mut self, p: &LfoParams, n: usize) -> [f64; 2] {
        let secs = n as f64 / self.sr;
        let bpc = DIV_BEATS[p.div.clamp(0, 19) as usize];
        // the free-running phase also follows the tempo-derived rate in SYNC, so a stopped transport keeps moving
        let hz = if p.sync { self.tempo / 60.0 / bpc } else { p.hz.max(0.001) };
        self.free = (self.free + hz * secs) % 1.0e6;
        self.beats += self.tempo / 60.0 * secs;
        if p.env {
            // one shot: out (and back with PINGPONG) once per trigger, then the rest value at the end
            let end = if p.pingpong { 2.0 } else { 1.0 };
            self.env_t = (self.env_t + hz * secs).min(1.0e9);
            let t = self.env_t.min(end - 1e-9);
            self.last_phase = t / end;
            let read = |off: f64| {
                let u = (t + off).clamp(0.0, end - 1e-9);
                if p.pingpong && u >= 1.0 {
                    (2.0 - u).min(1.0 - 1e-9)
                } else {
                    u
                }
            };
            let (o, w) = (p.phase_deg / 360.0, p.width_deg / 360.0);
            self.last_pos = read(o);
            return [value(p, read(o), 0), value(p, read(o + w), (w > 0.0) as u64)];
        }
        let base = if p.sync && self.locked && !p.free_sync { self.beats / bpc } else { self.free };
        let b = base + p.phase_deg / 360.0;
        let w = p.width_deg / 360.0;
        let decor = (p.width_deg > 0.0) as u64;
        if p.pingpong {
            // forward through one cycle, back through the next: the shape is read at the folded position (period two cycles)
            let fold = |ph: f64| {
                let t = ph.rem_euclid(2.0);
                ph.floor() - ph.floor().rem_euclid(2.0) + if t < 1.0 { t } else { 2.0 - t }.min(0.999_999_999)
            };
            self.last_phase = (b * 0.5).rem_euclid(1.0);
            self.last_pos = fold(b);
            return [value(p, fold(b), 0), value(p, fold(b + w), decor)];
        }
        self.last_phase = b.rem_euclid(1.0);
        self.last_pos = b;
        [value(p, b, 0), value(p, b + w, decor)]
    }

    /// Seconds per cycle of the output (SYNC: the division at the current tempo; PINGPONG: there and back).
    pub fn period(&self, p: &LfoParams) -> f64 {
        let one = if p.sync { DIV_BEATS[p.div.clamp(0, 19) as usize] * 60.0 / self.tempo } else { 1.0 / p.hz.max(0.001) };
        if p.pingpong {
            2.0 * one
        } else {
            one
        }
    }
}

/// A modulator slot's sidechain detector: a peak follower (attack / release) on the key, its threshold crossings (3 dB of
/// hysteresis, no retrigger sooner than the attack time, so a held loud note fires once) and its compressor-style gain reduction
/// (threshold, ratio), which in FREE is the modulation (0 = nothing over the threshold, 1 = all the way down).
#[derive(Clone, Copy, Debug)]
pub struct Det {
    env: f64,
    armed: bool,
    hold: u32,
    /// a threshold crossing since the owner last took it
    pub trig: bool,
    att: f64,
    rel: f64,
    thr: f64,
    thr_lo: f64,
    gap: u32,
    thres_db: f64,
    ratio: f64,
}

impl Default for Det {
    fn default() -> Self {
        Self { env: 0.0, armed: true, hold: 0, trig: false, att: 0.0, rel: 0.0, thr: 1.0, thr_lo: 0.7, gap: 1, thres_db: 0.0, ratio: 4.0 }
    }
}

impl Det {
    pub fn set(&mut self, p: &ModParams, sr: f64) {
        let a = (p.atk_ms.max(0.05) * 1e-3 * sr).max(1.0);
        self.att = (-1.0 / a).exp();
        self.rel = (-1.0 / (p.rel_ms.max(1.0) * 1e-3 * sr)).exp();
        self.thres_db = p.thres_db;
        self.thr = 10f64.powf(p.thres_db / 20.0);
        self.thr_lo = self.thr * 0.707_945_784;
        self.gap = a as u32;
        self.ratio = p.ratio.max(1.0);
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.armed = true;
        self.hold = 0;
        self.trig = false;
    }

    #[inline]
    pub fn tick(&mut self, key: f64) {
        let c = if key > self.env { self.att } else { self.rel };
        self.env = key + (self.env - key) * c;
        if self.hold > 0 {
            self.hold -= 1;
        }
        if self.armed && self.env > self.thr && self.hold == 0 {
            self.trig = true;
            self.armed = false;
            self.hold = self.gap;
        } else if !self.armed && self.env < self.thr_lo {
            self.armed = true;
        }
    }

    /// Gain reduction in dB (positive) for the current level.
    pub fn gr_db(&self) -> f64 {
        let lvl = 20.0 * (self.env + 1e-12).log10();
        (lvl - self.thres_db).max(0.0) * (1.0 - 1.0 / self.ratio)
    }

    /// The follower's output, -1..1 (0..1 of the way down, as the LFO's -1..1 so the depth direction works the same).
    pub fn follow(&self) -> f64 {
        let m = 1.0 - 10f64.powf(-self.gr_db() / 20.0);
        2.0 * m - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_table_matches_its_names() {
        assert_eq!(DIV_NAMES.len(), DIV_BEATS.len());
        assert_eq!(DIV_NAMES[9], "1/4");
        assert_eq!(DIV_BEATS[9], 1.0);
        assert_eq!(DIV_BEATS[12], 2.0);
        assert!((DIV_BEATS[13] - 3.0).abs() < 1e-12, "1/2D is 3 beats");
        assert!((DIV_BEATS[4] - 0.375).abs() < 1e-12, "1/16D");
        assert!((DIV_BEATS[8] - 2.0 / 3.0).abs() < 1e-12, "1/4T");
        assert_eq!(DIV_BEATS[15], 4.0, "1 bar");
    }

    #[test]
    fn free_rate_is_in_hz() {
        let mut l = Lfo::new(48000.0);
        let p = LfoParams { on: true, hz: 2.0, shape: 3, ..Default::default() };
        // saw up at 2 Hz: half a cycle after 0.25 s is the middle of the ramp
        let mut v = 0.0;
        for _ in 0..120 {
            v = l.step(&p, 100)[0];
        }
        assert!(v.abs() < 0.01, "{v}");
    }

    #[test]
    fn sync_locks_to_the_host_beat_position() {
        // 1/4 note: phase = beats; at beat 2.25 a saw up is at 0.25 cycles = -0.5
        let mut l = Lfo::new(48000.0);
        let p = LfoParams { on: true, sync: true, div: 9, shape: 3, ..Default::default() };
        l.begin_block(&Transport { playing: true, tempo: Some(120.0), beats: Some(2.0) });
        let v = l.step(&p, 12000)[0]; // 0.25 s at 120 bpm = 0.5 beat -> beats 2.5 -> 0.5 cycles -> 0.0
        assert!(v.abs() < 1e-9, "{v}");
        // a different tempo does not move the position-locked phase for the same beat position
        let mut l2 = Lfo::new(48000.0);
        l2.begin_block(&Transport { playing: true, tempo: Some(90.0), beats: Some(2.0) });
        let v2 = l2.step(&p, 0)[0];
        assert!((v2 - shape_value(3, 2.0, 0)).abs() < 1e-9);
    }

    #[test]
    fn stopped_transport_free_runs_at_the_tempo_rate() {
        let mut l = Lfo::new(48000.0);
        let p = LfoParams { on: true, sync: true, div: 9, shape: 3, ..Default::default() };
        l.begin_block(&Transport { playing: false, tempo: Some(120.0), beats: Some(0.0) });
        // 120 bpm, 1/4 = 2 Hz: after 0.25 s half a cycle
        let v = l.step(&p, 12000)[0];
        assert!(v.abs() < 1e-9, "{v}");
    }

    #[test]
    fn noise_steps_once_per_cycle_and_repeats() {
        let a: Vec<f64> = (0..8).map(|c| shape_value(5, c as f64 + 0.3, 0)).collect();
        let b: Vec<f64> = (0..8).map(|c| shape_value(5, c as f64 + 0.9, 0)).collect();
        assert_eq!(a, b, "constant inside a cycle");
        assert!(a.windows(2).any(|w| w[0] != w[1]));
        assert!(a.iter().all(|v| (-1.0..=1.0).contains(v)));
        // reproducible and decorrelated across channels
        assert_eq!(shape_value(5, 3.4, 0), shape_value(5, 3.4, 0));
        assert_ne!(shape_value(5, 3.4, 0), shape_value(5, 3.4, 1));
    }

    #[test]
    fn pingpong_runs_the_shape_there_and_back() {
        // saw up at 1 Hz in PINGPONG: up over the first second, down over the next (a triangle of period 2 s)
        let p = LfoParams { on: true, hz: 1.0, shape: 3, pingpong: true, ..Default::default() };
        let mut l = Lfo::new(1000.0);
        let v: Vec<f64> = (0..2000).map(|_| l.step(&p, 1)[0]).collect();
        assert!(v[250] < v[500] && v[500] < v[750], "rising first");
        assert!(v[1250] > v[1500] && v[1500] > v[1750], "falling back");
        assert!((v[500] - v[1499]).abs() < 0.01, "mirror image");
        assert!((l.period(&p) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn smooth_and_drift_are_continuous_bounded_and_repeatable() {
        for shape in [7, 8] {
            let v: Vec<f64> = (0..4000).map(|i| shape_value(shape, i as f64 * 0.002, 0)).collect();
            assert!(v.iter().all(|x| (-1.0..=1.0).contains(x)), "shape {shape}");
            let jump = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
            assert!(jump < 0.05, "shape {shape} jumps {jump}");
            assert_eq!(shape_value(shape, 3.7, 1), shape_value(shape, 3.7, 1));
            assert!(v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min) > 0.3, "it moves");
        }
    }

    /// The read position the editor gets reproduces the left channel's value exactly (the random shapes' window shows the very
    /// values that play), in FREE, SYNC and PINGPONG.
    #[test]
    fn the_read_position_reproduces_the_value() {
        for (sync, pingpong) in [(false, false), (true, false), (false, true)] {
            for shape in [5, 7, 8] {
                let mut l = Lfo::new(48000.0);
                l.begin_block(&Transport { playing: true, tempo: Some(128.0), beats: Some(3.3) });
                let p = LfoParams { on: true, sync, pingpong, shape, hz: 3.7, div: 6, phase_deg: 40.0, ..Default::default() };
                for _ in 0..200 {
                    let v = l.step(&p, 77)[0];
                    assert_eq!(v, shape_value(shape, l.last_pos, 0), "sync {sync} pingpong {pingpong} shape {shape}");
                }
            }
        }
    }

    #[test]
    fn envelope_fires_once_per_trigger_and_rests_at_its_end() {
        // saw down at 2 Hz: rests at its end (-1) until triggered, runs 1 -> -1 over 0.5 s, then rests again
        let p = LfoParams { on: true, hz: 2.0, shape: 4, env: true, ..Default::default() };
        let mut l = Lfo::new(1000.0);
        assert!((l.step(&p, 10)[0] + 1.0).abs() < 1e-6, "at rest before any trigger");
        l.trigger();
        let v: Vec<f64> = (0..800).map(|_| l.step(&p, 1)[0]).collect();
        assert!(v[0] > 0.98 && v[250].abs() < 0.02 && v[490] < -0.95 && (v[700] + 1.0).abs() < 1e-6, "{} {} {} {}", v[0], v[250], v[490], v[700]);
        // with PINGPONG it comes back: out and back over two periods, resting at the start value
        let q = LfoParams { pingpong: true, ..p };
        let mut l = Lfo::new(1000.0);
        l.trigger();
        let v: Vec<f64> = (0..1200).map(|_| l.step(&q, 1)[0]).collect();
        assert!(v[490] < -0.95 && v[990] > 0.95 && v[1150] > 0.95, "{} {} {}", v[490], v[990], v[1150]);
    }

    #[test]
    fn detector_triggers_once_per_hit_and_follows_the_level() {
        let p = ModParams { thres_db: -20.0, ratio: 4.0, atk_ms: 1.0, rel_ms: 50.0, ..Default::default() };
        let mut d = Det::default();
        d.set(&p, 48000.0);
        let mut trigs = 0;
        // two hits of 0.2 s at -6 dB with silence between, a held hit counts once
        for hit in 0..2 {
            for i in 0..19200 {
                d.tick(if i < 9600 { 0.5 } else { 0.0 });
                if d.trig {
                    d.trig = false;
                    trigs += 1;
                }
                if i == 4800 && hit == 0 {
                    assert!((d.gr_db() - 14.0 * 0.75).abs() < 0.2, "gr {}", d.gr_db());
                    assert!(d.follow() > 0.0, "a deep follower value");
                }
            }
        }
        assert_eq!(trigs, 2);
        assert!(d.follow() < -0.99, "back at rest in silence");
    }

    #[test]
    fn width_offsets_the_right_channel() {
        let mut l = Lfo::new(48000.0);
        let p = LfoParams { on: true, hz: 1.0, shape: 0, width_deg: 180.0, ..Default::default() };
        let v = l.step(&p, 4800);
        assert!((v[0] + v[1]).abs() < 1e-9, "{v:?}");
    }
}
