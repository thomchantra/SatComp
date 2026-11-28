//! The filter LFO: one oscillator per channel, one destination (the cutoff, in octaves). FREE runs at a rate in Hz from its own
//! phase; SYNC runs at a note division and, while the host transport plays, takes its phase from the host beat position (so a
//! render is deterministic and the sweep sits on the beat), free-running at the tempo-derived rate when the transport is stopped.
//! The noise shape is stepped random: a new value each cycle, from a hash of the cycle index (so SYNC noise repeats on loop).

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
/// Shape enum (append-only). 0..5 frozen; 6..8 appended for draft 4 (section 18.6), not played yet (the engine clamps to 0..5).
pub const SHAPE_NAMES: [&str; 9] = ["SINE", "TRI", "SQUARE", "SAW UP", "SAW DOWN", "NOISE", "CUSTOM", "SMOOTH", "DRIFT"];
/// Modulator cycle (`lfo_sync` / `mN_cycle`): 0 / 1 are the old FREE | SYNC switch.
pub const CYCLE_NAMES: [&str; 4] = ["FREE", "SYNC", "PINGPONG", "ENVELOPE"];
/// Modulator source (`mN_src`).
pub const SRC_NAMES: [&str; 4] = ["LFO", "MIDI", "SC INT", "SC EXT"];
/// Modulator target (`mN_dest`); 0 = CUTOFF, the old LFO's only target.
pub const DEST_NAMES: [&str; 9] = ["CUTOFF", "RES", "GAIN", "SHAPE", "DRIVE", "BIAS", "SAT MIX", "COLOR AMOUNT", "COLOR MIX"];
/// Depth direction (`mN_dir`): NEG subtracts, UNI is centred (+-, the old LFO), POS adds.
pub const DIR_NAMES: [&str; 3] = ["NEG", "UNI", "POS"];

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
}

impl Default for LfoParams {
    fn default() -> Self {
        Self { on: false, sync: false, shape: 0, hz: 1.0, div: 9, depth_oct: 1.0, width_deg: 0.0, phase_deg: 0.0 }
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
}

#[inline]
fn hash01(cycle: i64, ch: u64) -> f64 {
    let mut z = (cycle as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ch.wrapping_mul(0xd6e8_feb8_6659_fd93);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// One oscillator value in -1..1 for the (unwrapped) phase in cycles.
pub fn shape_value(shape: i32, phase: f64, ch: u64) -> f64 {
    let cyc = phase.floor();
    let f = phase - cyc;
    match shape {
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
        Self { free: 0.0, beats: 0.0, locked: false, sr, tempo: 120.0 }
    }

    pub fn reset(&mut self) {
        self.free = 0.0;
        self.locked = false;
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
        let base = if p.sync && self.locked { self.beats / bpc } else { self.free };
        let b = base + p.phase_deg / 360.0;
        let w = p.width_deg / 360.0;
        let decor = (p.width_deg > 0.0) as u64;
        [shape_value(p.shape, b, 0), shape_value(p.shape, b + w, decor)]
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
    fn width_offsets_the_right_channel() {
        let mut l = Lfo::new(48000.0);
        let p = LfoParams { on: true, hz: 1.0, shape: 0, width_deg: 180.0, ..Default::default() };
        let v = l.step(&p, 4800);
        assert!((v[0] + v[1]).abs() < 1e-9, "{v:?}");
    }
}
