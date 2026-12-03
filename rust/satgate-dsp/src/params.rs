//! SatGate parameter set (plain f64 values; the plug-in shell maps its nih-plug parameters onto this through `spec::to_dsp`).
//! Design: docs/internal/SatGate_spec.md, section 4.

use satcomp_dsp::shapers::Curve;
use satcomp_dsp::SatParams;

pub const SOURCES: [&str; 3] = ["SC INT", "SC EXT", "MIDI"];
pub const STAGES: [&str; 2] = ["PRE-GTE", "POST-GTE"];
pub const SAT_MODES: [&str; 3] = ["GATE", "LEVEL", "PHASE"];
pub const ENV_MODES: [&str; 3] = ["OFF", "ONE-SHOT", "CYCLE"];
pub const ENV_CYCLES: [&str; 2] = ["FREE", "SYNC"];
pub const OUT_MODES: [&str; 3] = ["AUDIO", "MIDI", "BOTH"];

/// `source` values.
pub const SRC_INT: i32 = 0;
pub const SRC_EXT: i32 = 1;
pub const SRC_MIDI: i32 = 2;
/// `stage` values.
pub const STAGE_PRE: i32 = 0;
pub const STAGE_POST: i32 = 1;
/// `sat_mode` values.
pub const MODE_GATE: i32 = 0;
pub const MODE_LEVEL: i32 = 1;
pub const MODE_PHASE: i32 = 2;
/// `out_mode` values.
pub const OUT_AUDIO: i32 = 0;
pub const OUT_MIDI: i32 = 1;

/// REDUCTION at or below this is -inf (a fully closed gate).
pub const REDUCTION_INF_DB: f64 = -80.0;

/// `env_mode` values.
pub const ENV_OFF: i32 = 0;
pub const ENV_ONESHOT: i32 = 1;
pub const ENV_CYCLE: i32 = 2;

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
    /// 0 SC INT (the main input), 1 SC EXT (the sidechain bus), 2 MIDI (note triggers)
    pub source: i32,
    /// key listen: the filtered key replaces the output (audio sources only)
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
    /// 0 PRE-GTE (saturate, then gate), 1 POST-GTE (gate, then saturate)
    pub stage: i32,
    /// the scene being edited (view only, never changes the sound)
    pub ab: i32,
    pub shape: i32,
    pub curve: Curve,
    pub drive: f64,
    pub bias: f64,
    pub asym: f64,
    pub shape_b: i32,
    pub curve_b: Curve,
    pub drive_b: f64,
    pub bias_b: f64,
    pub asym_b: f64,
    /// the SAT button: false = the sat stage passes the signal through (at the same latency)
    pub sat_on: bool,
    /// 0..100 %, both scenes (0 = no saturation)
    pub sat_mix: f64,
    /// 0 x1, 1 x2, 2 x4, 3 x8
    pub os: i32,
    /// what moves the A / B blend: 0 GATE (the gate's opening), 1 LEVEL (the key level), 2 PHASE (reserved: the blend rests at MORPH)
    pub sat_mode: i32,
    /// 0..100 %: the resting blend (0 = scene A, 100 = B)
    pub morph: f64,
    /// 0..100 %: how far the envelope pushes the blend away from MORPH (towards B; with FLIP the scenes swap roles)
    pub morph_depth: f64,
    /// 0..100 %: how fast the blend follows its envelope (100 = fastest)
    pub morph_speed: f64,
    /// polarity B>A: the blend position p (MORPH + DEPTH x the envelope) is used as 1 - p
    pub morph_flip: bool,
    /// -100..100 %: the morph envelope against the hit as heard: + up to 200 ms later (curved), - up to L.AHEAD earlier
    pub morph_drift: f64,
    // GATE
    /// ms: the audio is delayed by this, the key is not, so the gate opens before the hit
    pub lookahead: f64,
    pub attack: f64,
    pub hold: f64,
    pub release: f64,
    /// dB: the closed-gate floor (`REDUCTION_INF_DB` or less = -inf)
    pub reduction: f64,
    /// dB: the gate closes at THRESHOLD - HYSTERESIS
    pub hyst: f64,
    /// 0..100 %, SOURCE MIDI only: the open level follows the note-on velocity this much (0 = velocity ignored)
    pub vel_gate: f64,
    /// 0..100 %, SOURCE MIDI only: the morph push (DEPTH x the envelope) follows the velocity this much
    pub vel_sat: f64,
    /// duck instead of gate: open and closed gains swap
    pub invert: bool,
    // ENVELOPE
    /// 0 OFF (the ATTACK / HOLD / RELEASE gate), 1 ONE-SHOT (the drawn envelope once per trigger), 2 CYCLE (it repeats while the
    /// gate is open)
    pub env_mode: i32,
    /// the drawn envelope: x -1..1 = 0..LENGTH, y -1..1 = closed..open
    pub env_curve: Curve,
    pub env_cycle: i32,
    pub env_len: f64,
    pub env_div: i32,
    pub env_smooth: f64,
    pub env_offset: f64,
    // MIDI OUT (build step 7)
    pub out_mode: i32,
    pub out_note: i32,
    pub out_ch: i32,
    // OUTPUT
    /// 0..100 %: the processed path against the dry input (latency-aligned)
    pub mix: f64,
    pub out_gain: f64,
    pub bypass: bool,
}

impl Default for GateParams {
    fn default() -> Self {
        crate::spec::to_dsp(&crate::spec::Values::default(), [Curve::linear(), Curve::linear(), default_env_curve()])
    }
}

impl GateParams {
    /// The A / B blend is in use (a resting blend off scene A, or an envelope push): scene B runs.
    pub fn blending(&self) -> bool {
        self.sat_on && (self.morph_flip || self.morph > 0.0 || (self.morph_depth != 0.0 && self.sat_mode != MODE_PHASE))
    }

    /// Scene A's saturator settings.
    pub fn sat(&self) -> SatParams {
        self.sat_for(self.shape, self.curve, self.drive, self.bias, self.asym)
    }

    /// Scene B's saturator settings.
    pub fn sat_b(&self) -> SatParams {
        self.sat_for(self.shape_b, self.curve_b, self.drive_b, self.bias_b, self.asym_b)
    }

    fn sat_for(&self, shape: i32, curve: Curve, drive: f64, bias: f64, asym: f64) -> SatParams {
        SatParams {
            shape,
            curve,
            drive,
            bias,
            hp: 20.0,
            lp: 20000.0,
            tone: 20000.0,
            os: self.os,
            mix: if self.sat_on { self.sat_mix } else { 0.0 },
            out_db: 0.0,
            asym: Some(asym.clamp(0.0, 100.0)),
            steep: false,
        }
    }
}
