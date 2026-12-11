//! SatGate parameter set (plain f64 values; the plug-in shell maps its nih-plug parameters onto this through `spec::to_dsp`).
//! Design: docs/internal/SatGate_spec.md, section 14 (draft 4).

use satcomp_dsp::shapers::{Curve, SHAPER_COUNT};
use satcomp_dsp::SatParams;

pub const SOURCES: [&str; 4] = ["DRY", "EXT", "MIDI", "ARP"];
pub const STAGES: [&str; 2] = ["PRE-GTE", "POST-GTE"];
/// What DEPTH pushes the resting shaper towards (spec 14.3); the menu draws a divider before `MODES_EXOTIC`.
pub const MODES: [&str; 8] = ["MORPH", "DRIVE", "CLIP", "FOLD", "PHASE", "BIAS", "CRUSH", "RECT"];
pub const MODES_EXOTIC: usize = 4;
pub const GATE_OPS: [&str; 2] = ["GATE", "ENVELOPE"];
pub const ENV_MODES: [&str; 4] = ["ONE-SHOT", "RETRIG", "LOOP", "CYCLE"];
pub const SYNC_MODES: [&str; 2] = ["FREE", "SYNC"];
pub const OUT_MODES: [&str; 3] = ["AUDIO", "MIDI", "BOTH"];
pub const MAP_MODES: [&str; 2] = ["FIXED", "MAPPED"];
pub const MAP_TARGETS: [&str; 4] = ["VEL", "CC", "AT", "PB"];

/// `source` values.
pub const SRC_DRY: i32 = 0;
pub const SRC_EXT: i32 = 1;
pub const SRC_MIDI: i32 = 2;
pub const SRC_ARP: i32 = 3;
/// `stage` values.
pub const STAGE_PRE: i32 = 0;
pub const STAGE_POST: i32 = 1;
/// `mode` values.
pub const MODE_MORPH: i32 = 0;
pub const MODE_DRIVE: i32 = 1;
pub const MODE_CLIP: i32 = 2;
pub const MODE_FOLD: i32 = 3;
pub const MODE_PHASE: i32 = 4;
pub const MODE_BIAS: i32 = 5;
pub const MODE_CRUSH: i32 = 6;
pub const MODE_RECT: i32 = 7;
/// `gate_op` values.
pub const OP_GATE: i32 = 0;
pub const OP_ENV: i32 = 1;
/// `env_mode` values: ONE-SHOT plays once per trigger; RETRIG loops while the gate is open, restarting on each trigger; LOOP
/// loops on the RATE clock while the gate is open; CYCLE loops on the RATE clock whatever the gate does.
pub const ENV_ONESHOT: i32 = 0;
pub const ENV_RETRIG: i32 = 1;
pub const ENV_LOOP: i32 = 2;
pub const ENV_CYCLE: i32 = 3;
/// `out_mode` values.
pub const OUT_AUDIO: i32 = 0;
pub const OUT_MIDI: i32 = 1;
pub const OUT_BOTH: i32 = 2;
/// `map_mode` / `map_target` values.
pub const MAP_FIXED: i32 = 0;
pub const MAP_MAPPED: i32 = 1;
pub const TGT_VEL: i32 = 0;
pub const TGT_CC: i32 = 1;
pub const TGT_AT: i32 = 2;
pub const TGT_PB: i32 = 3;

/// REDUCTION at or below this is -inf (a fully closed gate).
pub const REDUCTION_INF_DB: f64 = -80.0;

/// The family shapes the SHAPE menu offers, in menu order (the built-in curves; Custom is not offered in SatGate).
pub const SHAPES: [i32; SHAPER_COUNT - 1] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16];

/// A stored shape index as SatGate plays it: Custom (no curve to draw here) plays as Tube.
pub fn shape_of(s: i32) -> i32 {
    let s = s.clamp(0, SHAPER_COUNT as i32 - 1);
    if s == satcomp_dsp::shapers::CUSTOM {
        0
    } else {
        s
    }
}

/// ENV SYNC divisions (`env_div`), SatFilt's table (satfilt-dsp/src/lfo.rs): keep the two identical.
pub const DIV_NAMES: [&str; 20] = ["1/32T", "1/32", "1/16T", "1/16", "1/16D", "1/8T", "1/8", "1/8D", "1/4T", "1/4", "1/4D", "1/2T", "1/2", "1/2D", "1T", "1 BAR", "1D", "2 BARS", "4 BARS", "8 BARS"];
/// Length of each division in beats.
pub const DIV_BEATS: [f64; 20] = [
    1.0 / 12.0,
    0.125,
    1.0 / 6.0,
    0.25,
    0.375,
    1.0 / 3.0,
    0.5,
    0.75,
    2.0 / 3.0,
    1.0,
    1.5,
    4.0 / 3.0,
    2.0,
    3.0,
    8.0 / 3.0,
    4.0,
    6.0,
    8.0,
    16.0,
    32.0,
];

/// The drawn envelope a new instance starts with: a fast rise, then a decay that falls quickly at first (x -1..1 = the
/// envelope's LENGTH, y -1..1 = closed..open).
pub fn default_env_curve() -> Curve {
    Curve::from_points_bends(&DEFAULT_ENV_PTS, &DEFAULT_ENV_BENDS, true)
}

/// The default envelope's points and segment bends (the plug-in persists them in this form).
pub const DEFAULT_ENV_PTS: [(f32, f32); 3] = [(-1.0, -1.0), (-0.92, 1.0), (1.0, -1.0)];
pub const DEFAULT_ENV_BENDS: [f32; 2] = [0.0, -0.8];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GateParams {
    // INPUT / DETECTOR
    /// dB, before everything (the key too)
    pub in_gain: f64,
    /// 0 DRY (the input), 1 EXT (the sidechain bus), 2 MIDI (note triggers), 3 ARP (the internal square on the RATE clock)
    pub source: i32,
    /// ARP: a MIDI note (past NOTE / CH) restarts the cycle instead of the host's clock holding its phase
    pub arp_retrig: bool,
    /// key listen: the filtered key replaces the output (DRY / EXT)
    pub cue: bool,
    /// dB: the gate opens when the key goes over it
    pub thresh: f64,
    /// ms: the detector's RMS window; 0 = peak
    pub rms_ms: f64,
    /// key filters, Hz (20 / 20000 = off)
    pub sc_hp: f64,
    pub sc_lp: f64,
    /// MIDI trigger filter: -1 = any note, 0 = any channel (1..16 otherwise)
    pub midi_note: i32,
    pub midi_ch: i32,
    // SATURATE
    /// the SAT button: false = the sat stage passes the signal through (at the same latency)
    pub sat_on: bool,
    /// 0 PRE-GTE (saturate, then gate), 1 POST-GTE (gate, then saturate)
    pub stage: i32,
    /// the resting shaper A (a family shape) and its drive, 0..100 %
    pub shape: i32,
    pub drive: f64,
    /// what DEPTH pushes A towards (`MODE_*`)
    pub mode: i32,
    /// 0..100 %: the push at a full envelope
    pub depth: f64,
    /// 0 x1 (none), 1 x2, 2 x4
    pub os: i32,
    /// 0..100 %: the one-knob compressor after the gate and the sat (0 = off)
    pub comp: f64,
    /// 0..100 %: its timing (50 = as OneComp is; lower = glue, higher = flatten)
    pub comp_speed: f64,
    // GATE
    /// `OP_GATE` (ATTACK / HOLD / RELEASE) or `OP_ENV` (the drawn envelope, triggered by the gate)
    pub gate_op: i32,
    /// ms: the audio is delayed by this, the key is not, so the gate opens before the hit
    pub lookahead: f64,
    pub attack: f64,
    pub hold: f64,
    pub release: f64,
    /// dB: the closed-gate floor (`REDUCTION_INF_DB` or less = -inf)
    pub reduction: f64,
    /// dB: the gate closes at THRESHOLD - HYSTERESIS
    pub hyst: f64,
    /// 0..100 %: the open level follows v (the velocity, or the key volume) this much
    pub vol_gate: f64,
    /// 0..100 %: the push follows v this much
    pub vol_sat: f64,
    /// 0..100 %: the volume follower's speed (audio sources)
    pub vol_speed: f64,
    /// duck instead of gate: open and closed gains swap
    pub invert: bool,
    // ENVELOPE + ARP
    pub env_mode: i32,
    /// the drawn envelope: x -1..1 = 0..LENGTH, y -1..1 = closed..open
    pub env_curve: Curve,
    /// 0 FREE, 1 SYNC: RATE and LENGTH
    pub sync: i32,
    pub rate_hz: f64,
    pub rate_div: i32,
    /// 5..95 %: ARP's open share; the envelope's time warp
    pub duty: f64,
    /// 0..100 %: ARP's edge taper; the envelope's slew
    pub smooth: f64,
    pub env_len: f64,
    pub env_div: i32,
    /// ms: the envelope's start delay from the hit as heard (- = into the lookahead)
    pub env_offset: f64,
    /// SYNC: LENGTH in ms (env_len) instead of the division
    pub len_ms: bool,
    // MIDI OUT
    pub out_mode: i32,
    pub out_note: i32,
    pub out_ch: i32,
    /// FIXED (velocity = map_vel) or MAPPED (the detector level through the MAP curve)
    pub map_mode: i32,
    /// VEL (at note-on), CC / AT / PB (continuous while open)
    pub map_target: i32,
    pub map_cc: i32,
    pub map_vel: i32,
    /// the detector range, dB, and the output range, 0..100 % of the target's span
    pub map_in_lo: f64,
    pub map_in_hi: f64,
    pub map_out_lo: f64,
    pub map_out_hi: f64,
    /// -100..100 %: the curve's bend (0 = straight)
    pub map_curve: f64,
    pub map_smooth: f64,
    /// ms; 0 = the note ends when the gate closes
    pub note_len: f64,
    // OUTPUT
    /// 0..100 %: the processed path against the dry input (latency-aligned)
    pub mix: f64,
    pub out_gain: f64,
    /// silences the audio out (MIDI out keeps going: drums triggering a sampler on the same track); BYPASS wins
    pub mute: bool,
    pub bypass: bool,
}

impl Default for GateParams {
    fn default() -> Self {
        crate::spec::to_dsp(&crate::spec::Values::default(), default_env_curve())
    }
}

impl GateParams {
    /// The resting shaper A's saturator settings.
    pub fn sat(&self) -> SatParams {
        self.sat_for(shape_of(self.shape), self.drive, 0.0)
    }

    /// A saturator of the sat stage: `shape` at `drive` and `bias`, at this OS, on / off with SAT.
    pub fn sat_for(&self, shape: i32, drive: f64, bias: f64) -> SatParams {
        SatParams {
            shape,
            curve: Curve::linear(),
            drive: drive.clamp(0.0, 100.0),
            bias,
            hp: 20.0,
            lp: 20000.0,
            tone: 20000.0,
            os: self.os.clamp(0, 2),
            mix: if self.sat_on { 100.0 } else { 0.0 },
            out_db: 0.0,
            asym: Some(100.0),
            steep: false,
        }
    }

    /// The source gives a velocity (MIDI, ARP with RETRIG) rather than a volume.
    pub fn vel_source(&self) -> bool {
        self.source == SRC_MIDI || (self.source == SRC_ARP && self.arp_retrig)
    }
}

/// The MAP curve: `x` (0..1 along the input range) bent by `curve` (-100..100 %) to 0..1.
pub fn map_bend(x: f64, curve: f64) -> f64 {
    x.clamp(0.0, 1.0).powf(4f64.powf(-curve.clamp(-100.0, 100.0) * 0.01))
}

impl GateParams {
    /// The MAP: a detector level (dB) to 0..1 of the target's span, through the input range, the curve and the output range.
    pub fn map_db(&self, db: f64) -> f64 {
        let span = self.map_in_hi - self.map_in_lo;
        let x = if span.abs() < 1e-6 { if db >= self.map_in_hi { 1.0 } else { 0.0 } } else { (db - self.map_in_lo) / span };
        self.map_unit(x)
    }

    /// The MAP from a 0..1 input (a velocity source's velocity) through the curve and the output range.
    pub fn map_unit(&self, x: f64) -> f64 {
        let y = map_bend(x, self.map_curve);
        (self.map_out_lo + (self.map_out_hi - self.map_out_lo) * y).clamp(0.0, 100.0) * 0.01
    }
}

