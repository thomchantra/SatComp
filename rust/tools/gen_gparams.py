#!/usr/bin/env python3
"""Generates satgate-plugin/src/params.rs and satgate-dsp/src/spec.rs (SatGate parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_gparams.py

Design: docs/internal/SatGate_spec.md (draft 3). Parameter ids are permanent once released. Slot numbers are the UI's addressing
scheme: the sat module and the A / B scenes keep SatDiff's slot numbers (shape 1, drive 2, bias 3, os 7, sat_mix 25, out_gain 22,
bypass 26, ab 42, shape_b 44, drive_b 51, bias_b 52, asym 62, asym_b 63, morph_depth 40, morph_speed 41) so the shared sat UI
code addresses the same cells. Run tools/gen_shadow.py after it (the editor's pending-write snapshot).

Every range is linear (the editor writes linearly normalised values and does its own log travel, see gen_lparams.py's RELEASE).
"""
P = []  # (slot, id, display name, kind, min, max, default, step, unit)
def add(n, i, name, kind, mn, mx, df, step=None, unit=""):
    P.append((n, i, name, kind, mn, mx, df, step, unit))

# INPUT / DETECTOR
add(8, "source", "Source", "int", 0, 2, 0)                     # SC INT, SC EXT, MIDI
add(9, "cue", "Cue", "bool", 0, 1, 0)                          # key listen (the filtered key to the output)
add(10, "thresh", "Threshold", "f", -80, 0, -40, 0.1, " dB")
add(11, "rms_ms", "RMS Size", "f", 0, 50, 0, 0.1, " ms")       # 0 = peak
add(12, "sc_hp", "Key HPF", "f", 20, 2000, 20, 1, " Hz")       # 20 = off
add(13, "sc_lp", "Key LPF", "f", 200, 20000, 20000, 1, " Hz")  # 20000 = off
add(14, "midi_note", "MIDI Note", "int", -1, 127, -1)          # -1 = ANY
add(15, "midi_ch", "MIDI Channel", "int", 0, 16, 0)            # 0 = ANY
# SATURATE (SatDiff's scene ids; STAGE and SAT MIX global)
add(23, "sat_on", "Saturate", "bool", 0, 1, 1)                 # the SAT button: the whole sat stage on / off (draft 3)
add(31, "stage", "Stage", "int", 0, 1, 0)                      # PRE-GTE, POST-GTE
add(42, "ab", "Scene A/B", "int", 0, 1, 0)                     # the scene being edited (view only)
add(1, "shape", "Shape", "int", 0, 16, 0)
add(2, "drive", "Drive", "f", 0, 100, 0, 0.1, " %")
add(3, "bias", "Bias", "f", -100, 100, 0, 0.1, " %")
add(62, "asym", "Asym", "f", 0, 100, 100, 1, " %")
add(44, "shape_b", "Shape B", "int", 0, 16, 0)
add(51, "drive_b", "Drive B", "f", 0, 100, 0, 0.1, " %")
add(52, "bias_b", "Bias B", "f", -100, 100, 0, 0.1, " %")
add(63, "asym_b", "Asym B", "f", 0, 100, 100, 1, " %")
add(25, "sat_mix", "Sat Mix", "f", 0, 100, 100, 1, " %")       # 0 = no saturation
add(7, "os", "Oversampling", "int", 0, 3, 1)                   # x1 x2 x4 x8 (the header dropdown)
add(32, "sat_mode", "Saturate Mode", "int", 0, 2, 0)           # GATE, LEVEL, PHASE
add(33, "morph", "Morph A>B", "f", 0, 100, 0, 1, " %")         # the resting blend
add(40, "morph_depth", "Morph Depth", "f", 0, 100, 0, 1, " %")  # the push from MORPH by the envelope (unipolar: FLIP turns it round)
add(41, "morph_speed", "Morph Speed", "f", 0, 100, 50, 1, " %")
add(24, "morph_flip", "Morph Flip", "bool", 0, 1, 0)           # polarity B>A: the scenes swap roles in the blend (draft 3)
add(27, "morph_drift", "Morph Drift", "f", -100, 100, 0, 1, " %")  # the morph against the hit as heard: + later, - earlier (draft 3)
# GATE (GTE tab)
add(16, "lookahead", "Lookahead", "f", 0, 10, 0, 0.1, " ms")
add(17, "attack", "Attack", "f", 0.01, 100, 0.5, 0.01, " ms")
add(18, "hold", "Hold", "f", 0, 1000, 20, 1, " ms")
add(19, "release", "Release", "f", 1, 2000, 100, 1, " ms")
add(20, "reduction", "Reduction", "f", -80, 0, -80, 0.1, " dB")  # the closed-gate floor; -80 = -inf
add(21, "hyst", "Hysteresis", "f", 0, 12, 3, 0.1, " dB")
add(28, "vel_gate", "Velocity > Gate", "f", 0, 100, 0, 1, " %")  # SOURCE MIDI: how far velocity sets the open level (draft 3)
add(29, "vel_sat", "Velocity > Sat", "f", 0, 100, 0, 1, " %")    # SOURCE MIDI: how far velocity scales the morph push
add(30, "invert", "Invert Gate", "bool", 0, 1, 0)
# ENVELOPE (ENV tab; DSP in build step 5)
add(34, "env_mode", "Envelope Mode", "int", 0, 2, 0)           # OFF, ONE-SHOT, CYCLE
add(35, "env_cycle", "Envelope Cycle", "int", 0, 1, 0)         # FREE, SYNC
add(36, "env_len", "Env Length", "f", 1, 4000, 250, 1, " ms")  # FREE
add(37, "env_div", "Env Division", "int", 0, 19, 9)            # SYNC: SatFilt's division table (9 = 1/4)
add(38, "env_smooth", "Env Smooth", "f", 0, 100, 0, 1, " %")
add(39, "env_offset", "Env Offset", "f", -10, 200, 0, 0.1, " ms")
# MIDI OUT (output column; MAP tab ids come with the finishing pass)
add(43, "out_mode", "Output Mode", "int", 0, 2, 0)             # AUDIO, MIDI, BOTH
add(45, "out_note", "Out Note", "int", 0, 127, 60)
add(46, "out_ch", "Out Channel", "int", 1, 16, 1)
# OUTPUT
add(47, "mix", "Mix", "f", 0, 100, 100, 1, " %")
add(22, "out_gain", "Out Gain", "f", -24, 12, 0, 0.1, " dB")
add(26, "bypass", "Bypass", "bool", 0, 1, 0)

import specgen

MAP = [
    "    GateParams {",
    "        source: self.source.value(), cue: self.cue.value(), thresh: self.thresh.value() as f64, rms_ms: self.rms_ms.value() as f64,",
    "        sc_hp: self.sc_hp.value() as f64, sc_lp: self.sc_lp.value() as f64, midi_note: self.midi_note.value(), midi_ch: self.midi_ch.value(),",
    "        stage: self.stage.value(), ab: self.ab.value(),",
    "        shape: self.shape.value(), curve: curves[0], drive: self.drive.value() as f64, bias: self.bias.value() as f64, asym: self.asym.value() as f64,",
    "        shape_b: self.shape_b.value(), curve_b: curves[1], drive_b: self.drive_b.value() as f64, bias_b: self.bias_b.value() as f64, asym_b: self.asym_b.value() as f64,",
    "        sat_on: self.sat_on.value(), sat_mix: self.sat_mix.value() as f64, os: self.os.value(),",
    "        sat_mode: self.sat_mode.value(), morph: self.morph.value() as f64, morph_depth: self.morph_depth.value() as f64, morph_speed: self.morph_speed.value() as f64,",
    "        morph_flip: self.morph_flip.value(), morph_drift: self.morph_drift.value() as f64,",
    "        lookahead: self.lookahead.value() as f64, attack: self.attack.value() as f64, hold: self.hold.value() as f64, release: self.release.value() as f64,",
    "        reduction: self.reduction.value() as f64, hyst: self.hyst.value() as f64, vel_gate: self.vel_gate.value() as f64, vel_sat: self.vel_sat.value() as f64,",
    "        invert: self.invert.value(),",
    "        env_mode: self.env_mode.value(), env_curve: curves[2], env_cycle: self.env_cycle.value(), env_len: self.env_len.value() as f64, env_div: self.env_div.value(),",
    "        env_smooth: self.env_smooth.value() as f64, env_offset: self.env_offset.value() as f64,",
    "        out_mode: self.out_mode.value(), out_note: self.out_note.value(), out_ch: self.out_ch.value(),",
    "        mix: self.mix.value() as f64, out_gain: self.out_gain.value() as f64, bypass: self.bypass.value(),",
    "    }",
]

def f(x):
    return repr(float(x))

# ---- the plug-in side: satgate-plugin/src/params.rs (SatDiff's layout, a third curve for the envelope)
o = []
o.append("// GENERATED by tools/gen_gparams.py. Do not edit by hand.\n")
o.append("use nih_plug::prelude::*;\nuse nih_plug_egui::EguiState;\nuse satcomp_dsp::shapers::Curve;\nuse satgate_dsp::GateParams;\nuse std::sync::atomic::{AtomicBool, AtomicI32};\nuse std::sync::Arc;\n")
o.append("/// The table lives in the shared parameter layer (satgate-dsp/src/spec.rs); the editor and presets address it from here.")
o.append("pub use satgate_dsp::spec::{SLOTS, TABLE};\n")
o.append("type Pts = Arc<parking_lot::Mutex<Vec<(f32, f32)>>>;\ntype Ext = Arc<parking_lot::Mutex<Vec<f32>>>;\n")
o.append("#[derive(Params)]\npub struct SatGateParams {")
o.append('    #[persist = "editor-state"]\n    pub editor_state: Arc<EguiState>,')
o.append('    /// Colour scheme index in the palette table (-1 = not set yet); UI-only, saved with the project.\n    #[persist = "palette-v2"]\n    pub palette_v2: Arc<AtomicI32>,')
o.append('    /// Light mode (the inverted palette of the scheme); UI-only, saved with the project.\n    #[persist = "light-mode"]\n    pub light: Arc<AtomicBool>,')
o.append('    /// Scope fill: true = solid UI-colour bars, false = outline stroke along the peaks; UI-only.\n    #[persist = "fft-solid"]\n    pub fft_solid: Arc<AtomicBool>,')
o.append('    /// UI font index (see `satcomp_ui::canvas::FONT_NAMES`); UI-only, saved with the project.\n    #[persist = "ui-font"]\n    pub font: Arc<AtomicI32>,')
o.append('    /// Active user colour theme (`name|` + 18 hex digits) so a project keeps its look on a machine without the themes file.\n    #[persist = "custom-theme"]\n    pub custom_theme: Arc<parking_lot::Mutex<String>>,')
o.append('    /// Packed scope view settings (see gui/ui/scope.rs); UI-only, saved with the project.\n    #[persist = "scope-v3"]\n    pub scope: Arc<AtomicI32>,')
o.append('    /// Hub tab on view (0 GTE, 1 ENV, 2 MAP); UI-only, never changes the sound.\n    #[persist = "hub-tab"]\n    pub hub_tab: Arc<AtomicI32>,')
o.append('    /// ENV editor snap grid (divisions of LENGTH, 0 = off); UI-only, saved with the project.\n    #[persist = "env-grid"]\n    pub env_grid: Arc<AtomicI32>,')
o.append('    /// Name of the last loaded/saved preset (display only).\n    #[persist = "preset-name"]\n    pub preset_name: Arc<parking_lot::Mutex<String>>,')
o.append('    /// Scene A\'s drawn waveshaper curve (points on [-1,1]^2, shaper 14 "Custom") and its handles (`Curve::ext`).\n    #[persist = "custom-curve"]\n    pub custom_curve: Pts,\n    #[persist = "custom-curve-ext"]\n    pub custom_curve_ext: Ext,')
o.append('    /// Scene B\'s.\n    #[persist = "custom-curve-b"]\n    pub custom_curve_b: Pts,\n    #[persist = "custom-curve-ext-b"]\n    pub custom_curve_ext_b: Ext,')
o.append('    /// The drawn envelope (x = 0..LENGTH, y = closed..open) and its handles.\n    #[persist = "env-curve"]\n    pub env_curve: Pts,\n    #[persist = "env-curve-ext"]\n    pub env_curve_ext: Ext,')
o.append('    /// The ENV SHAPE the drawn envelope belongs to (`satgate_dsp::env_shapes`, 6 = CUSTOM) and the other shapes\' edits.\n    #[persist = "env-shape"]\n    pub env_shape: Arc<AtomicI32>,\n    #[persist = "env-bank"]\n    pub env_bank: Arc<parking_lot::Mutex<Vec<satgate_dsp::env_shapes::EnvEdit>>>,')
for n, i, name, k, mn, mx, df, st, u in P:
    o.append(f'    #[id = "{i}"]\n    pub {i}: {"IntParam" if k=="int" else "BoolParam" if k=="bool" else "FloatParam"},')
o.append("}\n")
o.append("impl Default for SatGateParams {\n    /// A new instance starts from the shared defaults file (the host then restores a saved project's own look over this).\n    fn default() -> Self {\n        Self::from_defaults(satcomp_ui::appearance::load_defaults_for(\"satgate\"))\n    }\n}\n")
o.append("impl SatGateParams {\n    pub fn from_defaults(d: Option<satcomp_ui::appearance::Defaults>) -> Self {\n        Self {")
o.append("            editor_state: {\n                let (w, h) = satcomp_ui::appearance::start_size((600.0, 340.0), 1.0);\n                EguiState::from_size(w, h)\n            },")
o.append("            palette_v2: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.pal_index()).unwrap_or(-1))),")
o.append("            light: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.light).unwrap_or(false))),")
o.append("            font: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.face_index()).unwrap_or(0))),")
o.append("            fft_solid: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.fill_solid).unwrap_or(true))),")
o.append("            scope: Arc::new(AtomicI32::new((5 << 4) | (8 << 8))),")
o.append("            hub_tab: Arc::new(AtomicI32::new(0)),")
o.append("            env_grid: Arc::new(AtomicI32::new(8)),")
o.append("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
o.append("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
o.append("            custom_curve: Arc::new(parking_lot::Mutex::new(vec![(-1.0, -1.0), (1.0, 1.0)])),")
o.append("            custom_curve_ext: Arc::new(parking_lot::Mutex::new(Vec::new())),")
o.append("            custom_curve_b: Arc::new(parking_lot::Mutex::new(vec![(-1.0, -1.0), (1.0, 1.0)])),")
o.append("            custom_curve_ext_b: Arc::new(parking_lot::Mutex::new(Vec::new())),")
o.append("            env_curve: Arc::new(parking_lot::Mutex::new(satgate_dsp::params::default_env_curve().pts().to_vec())),")
o.append("            env_curve_ext: Arc::new(parking_lot::Mutex::new(satgate_dsp::params::default_env_curve().ext())),")
o.append("            env_shape: Arc::new(AtomicI32::new(satgate_dsp::env_shapes::ENV_CUSTOM)),")
o.append("            env_bank: Arc::new(parking_lot::Mutex::new(Vec::new())),")
for n, i, name, k, mn, mx, df, st, u in P:
    if k == "int":
        o.append(f'            {i}: IntParam::new("{name}", {int(df)}, IntRange::Linear {{ min: {int(mn)}, max: {int(mx)} }}),')
    elif k == "bool":
        o.append(f'            {i}: BoolParam::new("{name}", {"true" if df else "false"}),')
    else:
        s = f'            {i}: FloatParam::new("{name}", {f(df)}, FloatRange::Linear {{ min: {f(mn)}, max: {f(mx)} }})'
        if u: s += f'.with_unit("{u}")'
        if st: s += f'.with_step_size({f(st)})'
        o.append(s + ",")
o.append("        }\n    }\n}\n")
o.append("""impl SatGateParams {
    /// The persisted (points, handles) of curve `k`: 0 scene A, 1 scene B, 2 the envelope.
    fn cells(&self, k: usize) -> (&Pts, &Ext) {
        match k {
            1 => (&self.custom_curve_b, &self.custom_curve_ext_b),
            2 => (&self.env_curve, &self.env_curve_ext),
            _ => (&self.custom_curve, &self.custom_curve_ext),
        }
    }

    /// Sanitised copy of drawn curve `k` (0 scene A, 1 scene B, 2 the envelope); the UI holds the lock only for a point edit.
    pub fn curve_k(&self, k: usize) -> Curve {
        let (p, e) = self.cells(k);
        Curve::from_parts(&p.lock(), &e.lock())
    }

    /// Store drawn curve `k` (points and handles).
    pub fn store_curve_k(&self, k: usize, c: &Curve) {
        let (p, e) = self.cells(k);
        *p.lock() = c.pts().to_vec();
        *e.lock() = c.ext();
    }


    /// The drawn waveshaper curve of scene `ab` (0 = A, 1 = B).
    pub fn curve_of(&self, ab: i32) -> Curve {
        self.curve_k(if ab == 1 { 1 } else { 0 })
    }

    /// Store the drawn waveshaper curve of scene `ab`.
    pub fn store_curve(&self, ab: i32, c: &Curve) {
        self.store_curve_k(if ab == 1 { 1 } else { 0 }, c)
    }

    /// The three drawn curves.
    pub fn curves(&self) -> [Curve; 3] {
        [self.curve_k(0), self.curve_k(1), self.curve_k(2)]
    }

    /// Snapshot for the DSP engine (UI side: may wait briefly for the curve locks).
    pub fn to_dsp(&self) -> GateParams {
        self.to_dsp_with(self.curves())
    }
""")
o.append("""    /// Audio-thread snapshot: never blocks on a curve lock. While the UI holds one the previous curve is reused.
    pub fn to_dsp_rt(&self, last: &mut [Curve; 3]) -> GateParams {
        for (k, l) in last.iter_mut().enumerate() {
            let (p, e) = self.cells(k);
            if let (Some(g), Some(x)) = (p.try_lock(), e.try_lock()) {
                *l = Curve::from_parts(&g, &x);
            }
        }
        self.to_dsp_with(*last)
    }
""")
o.extend(specgen.plugin_values_fn(P, "satgate_dsp"))
o.append("    fn to_dsp_with(&self, curves: [Curve; 3]) -> GateParams {\n        satgate_dsp::spec::to_dsp(&self.values(), curves)\n    }\n")
o.append("    /// Parameter by slot number (UI addressing).\n    pub fn ptr(&self, n: usize) -> Option<ParamPtr> {\n        Some(match n {")
for n, i, *_ in P:
    o.append(f"            {n} => self.{i}.as_ptr(),")
o.append("            _ => return None,\n        })\n    }\n}")
import os
os.makedirs("satgate-plugin/src", exist_ok=True)
open("satgate-plugin/src/params.rs", "w").write("\n".join(o) + "\n")

specgen.write_spec("satgate-dsp/src/spec.rs", "gen_gparams.py", P, ["use crate::GateParams;", "use satcomp_dsp::shapers::Curve;"], "GateParams",
                   "curves: [Curve; 3]", MAP,
                   choices={"source": "&crate::params::SOURCES", "stage": "&crate::params::STAGES", "ab": '&["A", "B"]',
                            "shape": "&satcomp_dsp::shapers::SHAPER_NAMES", "shape_b": "&satcomp_dsp::shapers::SHAPER_NAMES",
                            "os": '&["x1", "x2", "x4", "x8"]', "sat_mode": "&crate::params::SAT_MODES",
                            "env_mode": "&crate::params::ENV_MODES", "env_cycle": "&crate::params::ENV_CYCLES",
                            "out_mode": "&crate::params::OUT_MODES", "env_div": "&crate::params::DIV_NAMES"})
print(len(P), "params")
