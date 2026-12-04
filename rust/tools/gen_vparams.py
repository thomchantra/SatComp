#!/usr/bin/env python3
"""Generates satverb-plugin/src/params.rs and satverb-dsp/src/spec.rs (SatVerb parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_vparams.py

Design: docs/internal/SatVerb_spec.md (draft 2, sections 13-17). Parameter ids are permanent once released. Slot numbers are the UI's
addressing: the sat module and the A / B scenes keep SatGate's (= SatDiff's) slots (shape 1, drive 2, bias 3, os 7, out_gain 22,
sat_on 23, sat_mix 25, bypass 26, stage 31, sat_mode 32, morph 33, morph_depth 40, morph_speed 41, ab 42, shape_b 44, mix 47,
drive_b 51, bias_b 52, asym 62, asym_b 63) so the shared sat UI code addresses the same cells. Run tools/gen_shadow.py after it.

Every range is linear (the editor writes linearly normalised values and does its own log travel).
"""
P = []  # (slot, id, display name, kind, min, max, default, step, unit)
def add(n, i, name, kind, mn, mx, df, step=None, unit=""):
    P.append((n, i, name, kind, mn, mx, df, step, unit))

# VRB (the algo and its space)
add(4, "algo", "Algo", "int", 0, 11, 5)                          # satverb_dsp::ALGOS, append only (5 = VRB:HALL)
add(5, "time_sync", "Time Sync", "int", 0, 1, 0)                 # FREE, SYNC
add(6, "time", "Time", "f", 1, 2000, 380, 1, " ms")
add(8, "time_div", "Time Division", "int", 0, 19, 9)             # SatFilt's division table (9 = 1/4)
add(9, "pre_dly", "Pre-Delay", "f", 0, 500, 12, 0.1, " ms")
add(10, "size", "Size", "f", 0, 100, 60, 0.1, " %")
add(11, "diffusion", "Diffusion", "f", 0, 100, 80, 0.1, " %")
add(12, "feedback", "Feedback", "f", 0, 120, 70, 0.1, " %")      # verbs: the decay time; past 100 = growth held by the loop shaper
add(13, "damp", "Damp", "f", 0, 100, 40, 0.1, " %")
add(14, "width", "Width", "f", 0, 100, 100, 0.1, " %")
add(15, "hp", "Wet HPF", "f", 20, 2000, 20, 1, " Hz")            # 20 = off
add(16, "lp", "Wet LPF", "f", 200, 20000, 20000, 1, " Hz")       # 20000 = off
# MOD (wobble + the algo's character cells, named per algo by ALGOS[i].cells)
add(17, "char1", "Character 1", "f", 0, 100, 50, 0.1, " %")
add(18, "char2", "Character 2", "f", 0, 100, 50, 0.1, " %")
add(19, "char3", "Character 3", "f", 0, 100, 30, 0.1, " %")
add(20, "wobble", "Wobble", "f", 0, 100, 30, 0.1, " %")
add(21, "wob_rate", "Wobble Rate", "f", 0.05, 10, 0.5, 0.01, " Hz")
add(24, "wob_shape", "Wobble Shape", "int", 0, 1, 0)             # RND, SINE
add(27, "wob_target", "Wobble Target", "int", 0, 2, 0)           # LINES, DIFF, BOTH
# FREEZE (output column)
add(28, "freeze", "Freeze", "bool", 0, 1, 0)
add(29, "frz_mode", "Freeze Mode", "int", 0, 2, 0)               # TAIL, LOOP, L>VRB
add(30, "frz_sync", "Freeze Sync", "int", 0, 1, 1)               # FREE, SYNC (the LOOP window)
add(34, "frz_ms", "Freeze Window", "f", 10, 4000, 500, 1, " ms")
add(35, "frz_div", "Freeze Division", "int", 0, 19, 9)
add(36, "frz_filter", "Freeze Filter", "f", 0, 100, 0, 0.1, " %")
add(37, "frz_decay", "Freeze Decay", "f", 0, 100, 100, 0.1, " %")
# GTE (gate / duck on the wet)
add(38, "gate_on", "Gate", "bool", 0, 1, 0)
add(39, "gate_mode", "Gate Mode", "int", 0, 1, 0)                # GATE, DUCK
add(43, "gate_src", "Gate Source", "int", 0, 2, 0)               # DRY, EXT, MIDI
add(45, "gate_thresh", "Gate Threshold", "f", -80, 0, -30, 0.1, " dB")
add(46, "gate_hyst", "Gate Hysteresis", "f", 0, 12, 3, 0.1, " dB")
add(48, "gate_attack", "Gate Attack", "f", 0.1, 100, 1, 0.1, " ms")
add(49, "gate_hold", "Gate Hold", "f", 0, 1000, 120, 1, " ms")
add(50, "gate_release", "Gate Release", "f", 1, 2000, 80, 1, " ms")
add(53, "gate_range", "Gate Range", "f", -90, 0, -90, 0.1, " dB")  # -90 = -inf
# SATURATE (SatGate's scene ids; STAGE and SAT MIX global)
add(23, "sat_on", "Saturate", "bool", 0, 1, 0)
add(31, "stage", "Stage", "int", 0, 2, 1)                        # PRE, LOOP, POST
add(42, "ab", "Scene A/B", "int", 0, 1, 0)                       # the scene being edited (view only)
add(1, "shape", "Shape", "int", 0, 16, 1)
add(2, "drive", "Drive", "f", 0, 100, 30, 0.1, " %")
add(3, "bias", "Bias", "f", -100, 100, 0, 0.1, " %")
add(62, "asym", "Asym", "f", 0, 100, 100, 1, " %")
add(44, "shape_b", "Shape B", "int", 0, 16, 1)
add(51, "drive_b", "Drive B", "f", 0, 100, 70, 0.1, " %")
add(52, "bias_b", "Bias B", "f", -100, 100, 0, 0.1, " %")
add(63, "asym_b", "Asym B", "f", 0, 100, 100, 1, " %")
add(25, "sat_mix", "Sat Mix", "f", 0, 100, 100, 1, " %")
add(7, "os", "Oversampling", "int", 0, 3, 0)                     # x1 x2 x4 x8 (PRE / POST; the LOOP stage runs x1)
add(32, "sat_mode", "Saturate Mode", "int", 0, 2, 0)             # what the morph follows: TAIL, DRY, DUCK
add(33, "morph", "Morph A>B", "f", 0, 100, 0, 1, " %")
add(40, "morph_depth", "Morph Depth", "f", 0, 100, 0, 1, " %")
add(41, "morph_speed", "Morph Speed", "f", 0, 100, 50, 1, " %")
# EQ (PRE + IN-LOOP, SatComp's three bands + tilt each)
add(54, "eq_on", "EQ", "bool", 0, 1, 0)
for st, (stn, base) in enumerate([("Pre", 70), ("Loop", 85)]):
    sp = stn.lower()
    for b in range(3):
        n = base + b * 4
        df = [80, 200, 6000][b]
        add(n, f"{sp}_b{b+1}_type", f"{stn} B{b+1} Type", "int", 0, 2, 0)
        add(n + 1, f"{sp}_b{b+1}_freq", f"{stn} B{b+1} Freq", "f", 20, 20000, df, 1, " Hz")
        add(n + 2, f"{sp}_b{b+1}_gain", f"{stn} B{b+1} Gain", "f", -18, 18, 0, 0.1, " dB")
        add(n + 3, f"{sp}_b{b+1}_q", f"{stn} B{b+1} Q", "f", 0.1, 10, 0.5, 0.01)
    add(base + 12, f"{sp}_tilt", f"{stn} Tilt", "f", -12, 12, 0, 0.1, " dB")
    add(base + 13, f"{sp}_pivot", f"{stn} Pivot", "f", 20, 20000, 600, 1, " Hz")
    add(base + 14, f"{sp}_out_gain", f"{stn} Out Gain", "f", -12, 12, 0, 0.1, " dB")
# OUTPUT
add(47, "mix", "Mix", "f", 0, 100, 35, 0.1, " %")
add(22, "out_gain", "Out Gain", "f", -24, 12, 0, 0.1, " dB")
add(26, "bypass", "Bypass", "bool", 0, 1, 0)

import specgen

def stage_expr(sp):
    bs = ", ".join(f"(self.{sp}_b{b}_type.value(), self.{sp}_b{b}_freq.value(), self.{sp}_b{b}_gain.value(), self.{sp}_b{b}_q.value())" for b in (1, 2, 3))
    return f"crate::params::eq_stage([{bs}], self.{sp}_tilt.value(), self.{sp}_pivot.value(), self.{sp}_out_gain.value())"

MAP = [
    "    VerbParams {",
    "        algo: self.algo.value() as usize, time_ms: self.time.value() as f64, time_sync: self.time_sync.value() == 1, time_div: self.time_div.value() as usize,",
    "        size: self.size.value() as f64 / 100.0, feedback: self.feedback.value() as f64 / 100.0, diffusion: self.diffusion.value() as f64 / 100.0,",
    "        damp: self.damp.value() as f64 / 100.0, width: self.width.value() as f64 / 100.0, pre_ms: self.pre_dly.value() as f64,",
    "        c: [self.char1.value() as f64 / 100.0, self.char2.value() as f64 / 100.0, self.char3.value() as f64 / 100.0],",
    "        wobble: self.wobble.value() as f64 / 100.0, wob_rate: self.wob_rate.value() as f64, wob_shape: self.wob_shape.value() as u8, wob_target: self.wob_target.value() as u8,",
    "        freeze: self.freeze.value(), frz_mode: self.frz_mode.value() as u8, frz_window_ms: self.frz_ms.value() as f64, frz_sync: self.frz_sync.value() == 1,",
    "        frz_div: self.frz_div.value() as usize, frz_filter: self.frz_filter.value() as f64 / 100.0, frz_decay: self.frz_decay.value() as f64 / 100.0,",
    "        gate_on: self.gate_on.value(), gate_mode: self.gate_mode.value() as u8, gate_src: self.gate_src.value() as u8, gate_thresh_db: self.gate_thresh.value() as f64,",
    "        gate_hyst_db: self.gate_hyst.value() as f64, gate_attack_ms: self.gate_attack.value() as f64, gate_hold_ms: self.gate_hold.value() as f64,",
    "        gate_release_ms: self.gate_release.value() as f64, gate_range_db: self.gate_range.value() as f64,",
    f"        eq_on: self.eq_on.value(), eq_pre: {stage_expr('pre')},",
    f"        eq_loop: {stage_expr('loop')},",
    "        sat_on: self.sat_on.value(), sat_stage: self.stage.value() as u8,",
    "        sat_a: crate::params::scene(self.shape.value(), curves[0], self.drive.value() as f64, self.bias.value() as f64, self.asym.value() as f64, self.os.value()),",
    "        sat_b: crate::params::scene(self.shape_b.value(), curves[1], self.drive_b.value() as f64, self.bias_b.value() as f64, self.asym_b.value() as f64, self.os.value()),",
    "        sat_mix: self.sat_mix.value() as f64 / 100.0, morph: self.morph.value() as f64 / 100.0, morph_depth: self.morph_depth.value() as f64 / 100.0,",
    "        morph_speed: self.morph_speed.value() as f64 / 100.0, morph_mode: self.sat_mode.value() as u8,",
    "        hp_hz: crate::params::hp_of(self.hp.value()), lp_hz: crate::params::lp_of(self.lp.value()),",
    "        mix: self.mix.value() as f64 / 100.0, out_db: self.out_gain.value() as f64,",
    "    }",
]

def f(x):
    return repr(float(x))

o = []
o.append("// GENERATED by tools/gen_vparams.py. Do not edit by hand.\n")
o.append("use nih_plug::prelude::*;\nuse nih_plug_egui::EguiState;\nuse satcomp_dsp::shapers::Curve;\nuse satverb_dsp::VerbParams;\nuse std::sync::atomic::{AtomicBool, AtomicI32};\nuse std::sync::Arc;\n")
o.append("/// The table lives in the shared parameter layer (satverb-dsp/src/spec.rs); the editor and presets address it from here.")
o.append("pub use satverb_dsp::spec::{SLOTS, TABLE};\n")
o.append("type Pts = Arc<parking_lot::Mutex<Vec<(f32, f32)>>>;\ntype Ext = Arc<parking_lot::Mutex<Vec<f32>>>;\n")
o.append("#[derive(Params)]\npub struct SatVerbParams {")
o.append('    #[persist = "editor-state"]\n    pub editor_state: Arc<EguiState>,')
o.append('    /// Colour scheme index in the palette table (-1 = not set yet); UI-only, saved with the project.\n    #[persist = "palette-v2"]\n    pub palette_v2: Arc<AtomicI32>,')
o.append('    /// Light mode (the inverted palette of the scheme); UI-only, saved with the project.\n    #[persist = "light-mode"]\n    pub light: Arc<AtomicBool>,')
o.append('    /// Viz fill: true = solid UI-colour bars, false = outline stroke; UI-only.\n    #[persist = "fft-solid"]\n    pub fft_solid: Arc<AtomicBool>,')
o.append('    /// UI font index (see `satcomp_ui::canvas::FONT_NAMES`); UI-only, saved with the project.\n    #[persist = "ui-font"]\n    pub font: Arc<AtomicI32>,')
o.append('    /// Active user colour theme (`name|` + 18 hex digits) so a project keeps its look on a machine without the themes file.\n    #[persist = "custom-theme"]\n    pub custom_theme: Arc<parking_lot::Mutex<String>>,')
o.append('    /// Packed GTE scope view settings (see gui/ui/scope.rs); UI-only, saved with the project.\n    #[persist = "scope-v3"]\n    pub scope: Arc<AtomicI32>,')
o.append('    /// Hub tab on view (0 VRB, 1 MOD, 2 GTE, 3 the EQ page); UI-only, never changes the sound.\n    #[persist = "hub-tab"]\n    pub hub_tab: Arc<AtomicI32>,')
o.append('    /// EQ stage on view (0 PRE, 1 LOOP); UI-only.\n    #[persist = "eq-view"]\n    pub eq_view: Arc<AtomicI32>,')
o.append('    /// The tab the EQ page returns to when closed; UI-only.\n    #[persist = "eq-back"]\n    pub eq_back: Arc<AtomicI32>,')
o.append('    /// Name of the last loaded/saved preset (display only).\n    #[persist = "preset-name"]\n    pub preset_name: Arc<parking_lot::Mutex<String>>,')
o.append('    /// Scene A\'s drawn waveshaper curve (points on [-1,1]^2, shaper 14 "Custom") and its handles (`Curve::ext`).\n    #[persist = "custom-curve"]\n    pub custom_curve: Pts,\n    #[persist = "custom-curve-ext"]\n    pub custom_curve_ext: Ext,')
o.append('    /// Scene B\'s.\n    #[persist = "custom-curve-b"]\n    pub custom_curve_b: Pts,\n    #[persist = "custom-curve-ext-b"]\n    pub custom_curve_ext_b: Ext,')
for n, i, name, k, mn, mx, df, st, u in P:
    o.append(f'    #[id = "{i}"]\n    pub {i}: {"IntParam" if k=="int" else "BoolParam" if k=="bool" else "FloatParam"},')
o.append("}\n")
o.append("impl Default for SatVerbParams {\n    /// A new instance starts from the shared defaults file (the host then restores a saved project's own look over this).\n    fn default() -> Self {\n        Self::from_defaults(satcomp_ui::appearance::load_defaults_for(\"satverb\"))\n    }\n}\n")
o.append("impl SatVerbParams {\n    pub fn from_defaults(d: Option<satcomp_ui::appearance::Defaults>) -> Self {\n        Self {")
o.append("            editor_state: {\n                let (w, h) = satcomp_ui::appearance::start_size((600.0, 340.0), 1.0);\n                EguiState::from_size(w, h)\n            },")
o.append("            palette_v2: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.pal_index()).unwrap_or(-1))),")
o.append("            light: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.light).unwrap_or(false))),")
o.append("            font: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.face_index()).unwrap_or(0))),")
o.append("            fft_solid: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.fill_solid).unwrap_or(true))),")
o.append("            scope: Arc::new(AtomicI32::new((5 << 4) | (8 << 8))),")
o.append("            hub_tab: Arc::new(AtomicI32::new(0)),")
o.append("            eq_view: Arc::new(AtomicI32::new(0)),")
o.append("            eq_back: Arc::new(AtomicI32::new(0)),")
o.append("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
o.append("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
o.append("            custom_curve: Arc::new(parking_lot::Mutex::new(vec![(-1.0, -1.0), (1.0, 1.0)])),")
o.append("            custom_curve_ext: Arc::new(parking_lot::Mutex::new(Vec::new())),")
o.append("            custom_curve_b: Arc::new(parking_lot::Mutex::new(vec![(-1.0, -1.0), (1.0, 1.0)])),")
o.append("            custom_curve_ext_b: Arc::new(parking_lot::Mutex::new(Vec::new())),")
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
o.append("""impl SatVerbParams {
    fn cells(&self, k: usize) -> (&Pts, &Ext) {
        match k {
            1 => (&self.custom_curve_b, &self.custom_curve_ext_b),
            _ => (&self.custom_curve, &self.custom_curve_ext),
        }
    }

    /// Sanitised copy of drawn curve `k` (0 scene A, 1 scene B); the UI holds the lock only for a point edit.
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

    /// The two drawn curves.
    pub fn curves(&self) -> [Curve; 2] {
        [self.curve_k(0), self.curve_k(1)]
    }

    /// Snapshot for the DSP engine (UI side: may wait briefly for the curve locks).
    pub fn to_dsp(&self) -> VerbParams {
        self.to_dsp_with(self.curves())
    }
""")
o.append("""    /// Audio-thread snapshot: never blocks on a curve lock. While the UI holds one the previous curve is reused.
    pub fn to_dsp_rt(&self, last: &mut [Curve; 2]) -> VerbParams {
        for (k, l) in last.iter_mut().enumerate() {
            let (p, e) = self.cells(k);
            if let (Some(g), Some(x)) = (p.try_lock(), e.try_lock()) {
                *l = Curve::from_parts(&g, &x);
            }
        }
        self.to_dsp_with(*last)
    }
""")
o.extend(specgen.plugin_values_fn(P, "satverb_dsp"))
o.append("    fn to_dsp_with(&self, curves: [Curve; 2]) -> VerbParams {\n        satverb_dsp::spec::to_dsp(&self.values(), curves)\n    }\n")
o.append("    /// Parameter by slot number (UI addressing).\n    pub fn ptr(&self, n: usize) -> Option<ParamPtr> {\n        Some(match n {")
for n, i, *_ in P:
    o.append(f"            {n} => self.{i}.as_ptr(),")
o.append("            _ => return None,\n        })\n    }\n}")
import os
os.makedirs("satverb-plugin/src", exist_ok=True)
open("satverb-plugin/src/params.rs", "w").write("\n".join(o) + "\n")

specgen.write_spec("satverb-dsp/src/spec.rs", "gen_vparams.py", P, ["use crate::VerbParams;", "use satcomp_dsp::shapers::Curve;"], "VerbParams",
                   "curves: [Curve; 2]", MAP,
                   choices={"algo": "&crate::params::ALGO_NAMES", "time_sync": "&crate::params::SYNC_MODES", "frz_sync": "&crate::params::SYNC_MODES",
                            "time_div": "&crate::params::DIV_NAMES", "frz_div": "&crate::params::DIV_NAMES",
                            "wob_shape": "&crate::params::WOB_SHAPES", "wob_target": "&crate::params::WOB_TARGETS",
                            "frz_mode": "&crate::params::FRZ_MODES", "gate_mode": "&crate::params::GATE_MODES", "gate_src": "&crate::params::GATE_SOURCES",
                            "stage": "&crate::params::STAGES", "ab": '&["A", "B"]', "sat_mode": "&crate::params::MORPH_MODES",
                            "shape": "&satcomp_dsp::shapers::SHAPER_NAMES", "shape_b": "&satcomp_dsp::shapers::SHAPER_NAMES",
                            "os": '&["x1", "x2", "x4", "x8"]'})
slots = [p[0] for p in P]
assert len(slots) == len(set(slots)), "slot used twice"
print(len(P), "params")
