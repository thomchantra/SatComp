#!/usr/bin/env python3
"""Generates satgate-plugin/src/params.rs and satgate-dsp/src/spec.rs (SatGate parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_gparams.py

Design: docs/internal/SatGate_spec.md (draft 4, section 14). Parameter ids are permanent once released (nothing released yet:
draft 4 retired the A / B scenes, SAT MIX, SAT MODE and the morph ids). Slot numbers are the UI's addressing scheme; a retired
slot is not reused. Run tools/gen_shadow.py after it (the editor's pending-write snapshot).

Every range is linear (the editor writes linearly normalised values and does its own log travel, see gen_lparams.py's RELEASE).
"""
P = []  # (slot, id, display name, kind, min, max, default, step, unit)
def add(n, i, name, kind, mn, mx, df, step=None, unit=""):
    P.append((n, i, name, kind, mn, mx, df, step, unit))

# INPUT / DETECTOR
add(48, "in_gain", "In Gain", "f", -24, 24, 0, 0.1, " dB")
add(8, "source", "Source", "int", 0, 3, 0)                     # DRY, EXT, MIDI, ARP
add(49, "arp_retrig", "Arp Retrig", "bool", 0, 1, 0)           # ARP: a MIDI note (past NOTE / CH) restarts the cycle
add(9, "cue", "Cue", "bool", 0, 1, 0)                          # key listen (the filtered key to the output)
add(10, "thresh", "Threshold", "f", -80, 0, -40, 0.1, " dB")
add(11, "rms_ms", "RMS Size", "f", 0, 50, 0, 0.1, " ms")       # 0 = peak
add(12, "sc_hp", "Key HPF", "f", 20, 2000, 20, 1, " Hz")       # 20 = off
add(13, "sc_lp", "Key LPF", "f", 200, 20000, 20000, 1, " Hz")  # 20000 = off
add(14, "midi_note", "MIDI Note", "int", -1, 127, -1)          # -1 = ANY
add(15, "midi_ch", "MIDI Channel", "int", 0, 16, 0)            # 0 = ANY
# SATURATE (draft 4: one shaper + the MODE push)
add(23, "sat_on", "Saturate", "bool", 0, 1, 1)                 # the SAT button: the whole sat stage on / off
add(31, "stage", "Stage", "int", 0, 1, 0)                      # PRE-GTE, POST-GTE
add(1, "shape", "Shape", "int", 0, 16, 0)                      # the family shapes (Custom is not offered)
add(2, "drive", "Drive", "f", 0, 100, 0, 0.1, " %")
add(59, "mode", "Sat Mode", "int", 0, 7, 0)                    # params::MODES: what DEPTH pushes A towards
add(60, "depth", "Depth", "f", 0, 100, 0, 1, " %")
add(7, "os", "Oversampling", "int", 0, 2, 0)                   # x1 x2 x4 (the header dropdown), x1 = none
add(61, "comp", "Comp", "f", 0, 100, 0, 1, " %")               # the one-knob compressor (0 = off)
add(64, "comp_speed", "Comp Speed", "f", 0, 100, 50, 1, " %")  # 50 = OneComp as is; slower = glue, faster = flatten
# GATE
add(50, "gate_op", "Gate Operation", "int", 0, 1, 0)           # GATE, ENVELOPE
add(16, "lookahead", "Lookahead", "f", 0, 10, 0, 0.1, " ms")
add(17, "attack", "Attack", "f", 0.01, 100, 0.5, 0.01, " ms")
add(18, "hold", "Hold", "f", 0, 1000, 20, 1, " ms")
add(19, "release", "Release", "f", 1, 2000, 100, 1, " ms")
add(20, "reduction", "Reduction", "f", -80, 0, -80, 0.1, " dB")  # the closed-gate floor; -80 = -inf
add(21, "hyst", "Hysteresis", "f", 0, 12, 3, 0.1, " dB")
add(28, "vol_gate", "Vol > Gate", "f", 0, 100, 0, 1, " %")     # the open level follows the volume / velocity
add(29, "vol_sat", "Vol > Sat", "f", 0, 100, 0, 1, " %")       # the push follows the volume / velocity
add(58, "vol_speed", "Vol Speed", "f", 0, 100, 50, 1, " %")    # the volume follower's speed (audio sources)
add(30, "invert", "Invert Gate", "bool", 0, 1, 0)
# ENVELOPE + ARP (SatVerb's gate page)
add(34, "env_mode", "Envelope Mode", "int", 0, 3, 0)           # ONE-SHOT, RETRIG, LOOP, CYCLE
add(53, "sync", "Sync", "int", 0, 1, 1)                        # FREE, SYNC (RATE and LENGTH)
add(54, "rate_hz", "Rate", "f", 0.1, 30, 4, 0.01, " Hz")       # ARP / LOOP / CYCLE clock, FREE
add(55, "rate_div", "Rate Division", "int", 0, 19, 3)          # SYNC (3 = 1/16)
add(56, "duty", "Duty", "f", 5, 95, 50, 1, " %")               # ARP's open share; warps the envelope's time
add(57, "smooth", "Smooth", "f", 0, 100, 0, 1, " %")           # ARP's edges; slews the envelope
add(36, "env_len", "Env Length", "f", 10, 4000, 250, 1, " ms")  # FREE
add(37, "env_div", "Env Division", "int", 0, 19, 9)            # SYNC (9 = 1/4)
add(39, "env_offset", "Env Delay", "f", -10, 500, 0, 0.1, " ms")  # the start delay from the hit as heard (- = into L.AHEAD)
add(65, "len_ms", "Env Length in ms", "bool", 0, 1, 0)         # SYNC: LENGTH in ms (env_len) instead of a division
# MIDI OUT (output column + the MIDI MAP page, spec 4.5 / 7.2)
add(43, "out_mode", "Output Mode", "int", 0, 2, 0)             # AUDIO, MIDI (audio passes through), BOTH
add(45, "out_note", "Out Note", "int", 0, 127, 60)
add(46, "out_ch", "Out Channel", "int", 1, 16, 1)
add(66, "map_mode", "Map Mode", "int", 0, 1, 0)                # FIXED, MAPPED
add(67, "map_target", "Map Target", "int", 0, 3, 0)            # VEL, CC, AT, PB
add(68, "map_cc", "Map CC", "int", 0, 127, 1)
add(69, "map_vel", "Out Velocity", "int", 1, 127, 100)         # FIXED's velocity
add(70, "map_in_lo", "Map In Low", "f", -60, 0, -40, 0.1, " dB")
add(71, "map_in_hi", "Map In High", "f", -60, 0, 0, 0.1, " dB")
add(72, "map_out_lo", "Map Out Low", "f", 0, 100, 0, 0.1, " %")
add(73, "map_out_hi", "Map Out High", "f", 0, 100, 100, 0.1, " %")
add(74, "map_curve", "Map Curve", "f", -100, 100, 0, 1, " %")
add(75, "map_smooth", "Map Smooth", "f", 0, 500, 20, 1, " ms")  # CC / AT / PB
add(76, "note_len", "Note Length", "f", 0, 2000, 0, 1, " ms")  # 0 = GATE: the note ends when the gate closes
# OUTPUT
add(47, "mix", "Mix", "f", 0, 100, 100, 1, " %")
add(22, "out_gain", "Out Gain", "f", -24, 12, 0, 0.1, " dB")
add(77, "mute", "Mute", "bool", 0, 1, 0)                       # silences the audio out (MIDI out keeps going); BYPASS wins
add(26, "bypass", "Bypass", "bool", 0, 1, 0)

import specgen

MAP = [
    "    GateParams {",
    "        in_gain: v.in_gain as f64, source: v.source, arp_retrig: v.arp_retrig, cue: v.cue, thresh: v.thresh as f64, rms_ms: v.rms_ms as f64,",
    "        sc_hp: v.sc_hp as f64, sc_lp: v.sc_lp as f64, midi_note: v.midi_note, midi_ch: v.midi_ch,",
    "        sat_on: v.sat_on, stage: v.stage, shape: v.shape, drive: v.drive as f64, mode: v.mode, depth: v.depth as f64, os: v.os,",
    "        comp: v.comp as f64, comp_speed: v.comp_speed as f64,",
    "        gate_op: v.gate_op, lookahead: v.lookahead as f64, attack: v.attack as f64, hold: v.hold as f64, release: v.release as f64,",
    "        reduction: v.reduction as f64, hyst: v.hyst as f64, vol_gate: v.vol_gate as f64, vol_sat: v.vol_sat as f64, vol_speed: v.vol_speed as f64,",
    "        invert: v.invert,",
    "        env_mode: v.env_mode, env_curve, sync: v.sync, rate_hz: v.rate_hz as f64, rate_div: v.rate_div, duty: v.duty as f64,",
    "        smooth: v.smooth as f64, env_len: v.env_len as f64, env_div: v.env_div, env_offset: v.env_offset as f64, len_ms: v.len_ms,",
    "        out_mode: v.out_mode, out_note: v.out_note, out_ch: v.out_ch, map_mode: v.map_mode, map_target: v.map_target, map_cc: v.map_cc,",
    "        map_vel: v.map_vel, map_in_lo: v.map_in_lo as f64, map_in_hi: v.map_in_hi as f64, map_out_lo: v.map_out_lo as f64,",
    "        map_out_hi: v.map_out_hi as f64, map_curve: v.map_curve as f64, map_smooth: v.map_smooth as f64, note_len: v.note_len as f64,",
    "        mix: v.mix as f64, out_gain: v.out_gain as f64, mute: v.mute, bypass: v.bypass,",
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
o.append('    /// Display on view (0 the gate page, 1 MIDI MAP); UI-only, never changes the sound.\n    #[persist = "hub-tab"]\n    pub hub_tab: Arc<AtomicI32>,')
o.append('    /// ENV editor snap grid (divisions of LENGTH, 0 = off); UI-only, saved with the project.\n    #[persist = "env-grid"]\n    pub env_grid: Arc<AtomicI32>,')
o.append('    /// Name of the last loaded/saved preset (display only).\n    #[persist = "preset-name"]\n    pub preset_name: Arc<parking_lot::Mutex<String>>,')
o.append('    /// The drawn envelope (x = 0..LENGTH, y = closed..open) and its handles.\n    #[persist = "env-curve"]\n    pub env_curve: Pts,\n    #[persist = "env-curve-ext"]\n    pub env_curve_ext: Ext,')
o.append('    /// The ENV SHAPE the drawn envelope belongs to (`satgate_dsp::env_shapes`, 6 = CUSTOM) and the other shapes\' edits.\n    #[persist = "env-shape"]\n    pub env_shape: Arc<AtomicI32>,\n    #[persist = "env-bank"]\n    pub env_bank: Arc<parking_lot::Mutex<Vec<satgate_dsp::env_shapes::EnvEdit>>>,')
for n, i, name, k, mn, mx, df, st, u in P:
    o.append(f'    #[id = "{i}"]\n    pub {i}: {"IntParam" if k=="int" else "BoolParam" if k=="bool" else "FloatParam"},')
o.append("}\n")
o.append("impl Default for SatGateParams {\n    /// A new instance starts from the shared defaults file (the host then restores a saved project's own look over this).\n    fn default() -> Self {\n        Self::from_defaults(satcomp_ui::appearance::load_defaults_for(\"satgate\"))\n    }\n}\n")
o.append("impl SatGateParams {\n    pub fn from_defaults(d: Option<satcomp_ui::appearance::Defaults>) -> Self {\n        Self {")
o.append("            editor_state: {\n                let (w, h) = satcomp_ui::appearance::start_size((600.0, 388.0), 1.0);\n                EguiState::from_size(w, h)\n            },")
o.append("            palette_v2: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.pal_index()).unwrap_or(-1))),")
o.append("            light: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.light).unwrap_or(false))),")
o.append("            font: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.face_index()).unwrap_or(0))),")
o.append("            fft_solid: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.fill_solid).unwrap_or(true))),")
o.append("            scope: Arc::new(AtomicI32::new((5 << 4) | (8 << 8))),")
o.append("            hub_tab: Arc::new(AtomicI32::new(0)),")
o.append("            env_grid: Arc::new(AtomicI32::new(8)),")
o.append("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
o.append("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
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
    /// Sanitised copy of the drawn envelope; the UI holds the lock only for a point edit.
    pub fn env(&self) -> Curve {
        Curve::from_parts(&self.env_curve.lock(), &self.env_curve_ext.lock())
    }

    /// Store the drawn envelope (points and handles).
    pub fn store_env(&self, c: &Curve) {
        *self.env_curve.lock() = c.pts().to_vec();
        *self.env_curve_ext.lock() = c.ext();
    }

    /// Snapshot for the DSP engine (UI side: may wait briefly for the curve lock).
    pub fn to_dsp(&self) -> GateParams {
        self.to_dsp_with(self.env())
    }

    /// Audio-thread snapshot: never blocks on the curve lock. While the UI holds it the previous curve is reused.
    pub fn to_dsp_rt(&self, last: &mut Curve) -> GateParams {
        if let (Some(g), Some(x)) = (self.env_curve.try_lock(), self.env_curve_ext.try_lock()) {
            *last = Curve::from_parts(&g, &x);
        }
        self.to_dsp_with(*last)
    }
""")
o.extend(specgen.plugin_values_fn(P, "satgate_dsp"))
o.append("    fn to_dsp_with(&self, env_curve: Curve) -> GateParams {\n        satgate_dsp::spec::to_dsp(&self.values(), env_curve)\n    }\n")
o.append("    /// Parameter by slot number (UI addressing).\n    pub fn ptr(&self, n: usize) -> Option<ParamPtr> {\n        Some(match n {")
for n, i, *_ in P:
    o.append(f"            {n} => self.{i}.as_ptr(),")
o.append("            _ => return None,\n        })\n    }\n}")
import os
os.makedirs("satgate-plugin/src", exist_ok=True)
open("satgate-plugin/src/params.rs", "w").write("\n".join(o) + "\n")

specgen.write_spec("satgate-dsp/src/spec.rs", "gen_gparams.py", P, ["use crate::GateParams;", "use satcomp_dsp::shapers::Curve;"], "GateParams",
                   "env_curve: Curve", MAP,
                   choices={"source": "&crate::params::SOURCES", "stage": "&crate::params::STAGES",
                            "shape": "&satcomp_dsp::shapers::SHAPER_NAMES", "mode": "&crate::params::MODES",
                            "os": '&["x1", "x2", "x4"]', "gate_op": "&crate::params::GATE_OPS",
                            "env_mode": "&crate::params::ENV_MODES", "sync": "&crate::params::SYNC_MODES",
                            "out_mode": "&crate::params::OUT_MODES", "map_mode": "&crate::params::MAP_MODES", "map_target": "&crate::params::MAP_TARGETS", "env_div": "&crate::params::DIV_NAMES",
                            "rate_div": "&crate::params::DIV_NAMES"})
print(len(P), "params")
