#!/usr/bin/env python3
"""Generates satfilt-plugin/src/params.rs and satfilt-dsp/src/spec.rs (SatFilt parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_fparams.py

Ids FROZEN 2026-11-25 (spec draft 3, section 17). Order is the UI slot number: append only, never reorder or rename. Family / stage / lfo_shape enum orders are frozen too. UI slot numbers are the table order below, from 1.
"""
import os
import specgen

# (id, name, kind, min, max, default, step, unit, range) range: "lin" | "skew" (cutoff)
P = [
    # global
    ("os", "Oversampling", "int", 0, 3, 0, None, "", "lin"),
    ("out_gain", "Out Gain", "f", -24.0, 12.0, 0.0, 0.1, " dB", "lin"),
    ("mix", "Mix", "f", 0.0, 100.0, 100.0, 1.0, " %", "lin"),
    ("bypass", "Bypass", "bool", 0, 1, 0, None, "", "lin"),
    ("limit_on", "Limit", "bool", 0, 1, 1, None, "", "lin"),  # zero-latency safety limiter (forked from SatLim); on by default
    # filter
    ("family", "Family", "int", 0, 12, 0, None, "", "lin"),  # 0 LADDER 1 SVF 2 WARP 3 K35 | 4 DUAL 5 TRIPLE 6 ALLPASS 7 COMB 8 RINGMOD 9 FSHIFT 10 CRUSH 11 FORMANT 12 TANK
    ("mode_cls", "Mode Class", "int", 0, 3, 0, None, "", "lin"),  # per family: classic 0 LP-BP-HP, 1 NOTCH / PEAK
    ("mode", "Mode", "f", 0.0, 100.0, 0.0, 1.0, " %", "lin"),  # per family: classic 0 LP .. 50 BP .. 100 HP; stepped families snap
    ("slope", "Slope", "int", 0, 5, 3, None, "", "lin"),  # 6 12 18 24 36 48 dB/oct
    ("cutoff", "Cutoff", "f", 20.0, 20000.0, 1000.0, 1.0, " Hz", "lin"),  # linear: the kit maps plain <-> normalized linearly (the log taper is the widget's)
    ("res", "Resonance", "f", 0.0, 100.0, 30.0, 1.0, " %", "lin"),
    ("gain", "Gain", "f", -24.0, 36.0, 0.0, 0.1, " dB", "lin"),  # filter gain: staging gain ahead of the saturator + filter, 0 dB = unity (the filter passband matches the dry input)
    ("p1", "Family 1", "f", 0.0, 100.0, 50.0, 1.0, " %", "lin"),  # relabelled per family (SPREAD, STAGES, DAMP, BITS, ...)
    ("p2", "Family 2", "f", 0.0, 100.0, 50.0, 1.0, " %", "lin"),
    ("p3", "Family 3", "f", 0.0, 100.0, 50.0, 1.0, " %", "lin"),
    ("fbtap", "FB Tap", "int", 0, 5, 0, None, "", "lin"),  # ladder: -4 -3 -2 +2 +3 +4
    # saturation
    ("sat_on", "Saturate", "bool", 0, 1, 1, None, "", "lin"),
    ("stage", "Stage", "int", 0, 5, 2, None, "", "lin"),  # PRE POST LOOP DELTA DELTA-H RESID
    ("shape", "Shaper", "int", 0, 16, 1, None, "", "lin"),  # 0..13 factory, 14 = the drawn curve, 15 / 16 ratio 2:1 / 4:1
    ("sat_drive", "Sat Drive", "f", 0.0, 100.0, 0.0, 0.1, " %", "lin"),  # shaper intensity only (decoupled from gain); the family's drive: 100 % = 36 dB (was 0..36 dB before 0.5.4 shipped; presets v1 convert on load)
    ("sat_asym", "Sat Asym", "f", 0.0, 100.0, 100.0, 1.0, " %", "lin"),  # the family's ASYM (0.5.4: was a reserved -100..100 placeholder)
    ("bias", "Bias", "f", -100.0, 100.0, 0.0, 1.0, " %", "lin"),
    # LFO = modulator slot 1 of scene A (spec draft 4, section 18.6: ids kept, names, lfo_sync and lfo_shape widened 2026-11-28)
    ("lfo_on", "Mod 1 On", "bool", 0, 1, 0, None, "", "lin"),
    ("lfo_sync", "Mod 1 Cycle", "int", 0, 2, 0, None, "", "lin"),  # FREE SYNC ENVELOPE (was the FREE | SYNC switch: 0 / 1 keep their meaning; PINGPONG moved to mN_pp 2026-11-28)
    ("lfo_shape", "Mod 1 Shape", "int", 0, 8, 0, None, "", "lin"),  # sine tri square saw-up saw-down random-step | appended: custom, random smooth, random drift
    ("lfo_hz", "Mod 1 Rate", "f", 0.05, 20.0, 1.0, 0.01, " Hz", "lin"),
    ("lfo_div", "Mod 1 Division", "int", 0, 19, 9, None, "", "lin"),  # 1/32 .. 8 bars with triplet + dotted: one value per entry of satfilt_dsp::lfo::DIV_NAMES (was 0..20, one dead top value)
    ("lfo_depth", "Mod 1 Depth", "f", 0.0, 100.0, 25.0, 1.0, " %", "lin"),  # cutoff: 100 % = +-4 octaves; other targets: 100 % = their full range
    ("lfo_width", "Mod 1 Width", "f", 0.0, 100.0, 0.0, 1.0, " %", "lin"),  # L / R phase offset, 100 % = 180 deg
    ("lfo_phase", "Mod 1 Phase", "f", 0.0, 360.0, 0.0, 1.0, " deg", "lin"),  # start phase
    ("p4", "Family 4", "f", 0.0, 100.0, 0.0, 1.0, " %", "lin"),  # appended 2026-11-25: TANK output low-pass
    # scenes (appended 2026-11-26, pass 4): the routing and each scene's filter wet, then scene B = a copy of the scene block above
    ("route", "Scene Route", "int", 0, 3, 0, None, "", "lin"),  # 0 A only, 1 A>B series, 2 B>A series, 3 A||B parallel
    ("a_wet", "A Wet", "f", 0.0, 100.0, 100.0, 1.0, " %", "lin"),  # dry / wet around scene A's filter
    ("b_wet", "B Wet", "f", 0.0, 100.0, 100.0, 1.0, " %", "lin"),
]
# scene B: the same parameters as scene A (everything between "family" and "lfo_phase" except mode_cls, then p4), ids prefixed b_
_ids = [p[0] for p in P]
_scene = _ids[_ids.index("family"):_ids.index("lfo_phase") + 1]
_scene = [i for i in _scene if i != "mode_cls"] + ["p4"]
BMAP = {}  # A slot -> B slot
for _i in _scene:
    _a = next(p for p in P if p[0] == _i)
    P.append(("b_" + _i, "B " + _a[1], _a[2], _a[3], _a[4], _a[5], _a[6], _a[7], _a[8]))
    BMAP[_ids.index(_i) + 1] = len(P)

# ---- draft 4 (2026-11-28, SatFilt_spec.md section 18): EQ, saturation additions, colour FX, modulators. Reserved in one go
# (stage 1), inert until their stage lands. Append only.
# global: SatComp's two EQ stages (same ids, ranges and decode helpers as satcomp-dsp)
for _stn in ("Pre", "Post"):
    _sp = _stn.lower()
    for _b in range(3):
        _df = [80.0, 200.0, 6000.0][_b]
        P.append((f"{_sp}_b{_b+1}_type", f"EQ {_stn} B{_b+1} Type", "int", 0, 2, 0, None, "", "lin"))
        P.append((f"{_sp}_b{_b+1}_freq", f"EQ {_stn} B{_b+1} Freq", "f", 20.0, 20000.0, _df, 1.0, " Hz", "lin"))
        P.append((f"{_sp}_b{_b+1}_gain", f"EQ {_stn} B{_b+1} Gain", "f", -18.0, 18.0, 0.0, 0.1, " dB", "lin"))
        P.append((f"{_sp}_b{_b+1}_q", f"EQ {_stn} B{_b+1} Q", "f", 0.1, 10.0, 0.5, 0.01, "", "lin"))
    P.append((f"{_sp}_tilt", f"EQ {_stn} Tilt", "f", -12.0, 12.0, 0.0, 0.1, " dB", "lin"))
    P.append((f"{_sp}_pivot", f"EQ {_stn} Pivot", "f", 20.0, 20000.0, 600.0, 1.0, " Hz", "lin"))
    P.append((f"{_sp}_out_gain", f"EQ {_stn} Out Gain", "f", -12.0, 12.0, 0.0, 0.1, " dB", "lin"))
P.append(("eq_pre_bypass", "EQ Pre Bypass", "bool", 0, 1, 0, None, "", "lin"))
P.append(("eq_post_bypass", "EQ Post Bypass", "bool", 0, 1, 0, None, "", "lin"))
P.append(("eq_module_bypass", "EQ Module Bypass", "bool", 0, 1, 1, None, "", "lin"))  # the EQ starts off (the tab's square)
# per scene (scene A here, the b_ twins follow)
SC4 = [
    # saturation: output filters at "sat out", mix, SatDiff's wrap, phase rotator
    ("sat_hp", "Sat HPF", "f", 20.0, 2000.0, 20.0, 1.0, " Hz", "lin"),
    ("sat_lp", "Sat LPF", "f", 200.0, 20000.0, 20000.0, 1.0, " Hz", "lin"),
    ("sat_mix", "Sat Mix", "f", 0.0, 100.0, 100.0, 1.0, " %", "lin"),
    ("tile", "Sat Wrap", "int", 0, 2, 0, None, "", "lin"),
    ("rot", "Sat Phase", "f", -180.0, 180.0, 0.0, 1.0, " deg", "lin"),
    # colour FX: SatDiff's ids, ranges and defaults
    ("fx_on", "Color On", "bool", 0, 1, 0, None, "", "lin"),
    ("fx_type", "Color Type", "int", 0, 4, 0, None, "", "lin"),  # DIFFUSOR PHASER FLANGER RINGMOD FREQ SHIFT
    ("fx_pos", "Color Pre/Post", "int", 0, 1, 0, None, "", "lin"),  # PRE-FILT POST-FILT
    ("fx_freq", "Color Freq", "f", 20.0, 20000.0, 1000.0, 1.0, " Hz", "lin"),
    ("fx_q", "Color Q", "f", 0.3, 8.0, 0.7, 0.01, "", "lin"),
    ("fx_stages", "Color Stages", "f", 0.0, 100.0, 20.0, 1.0, " %", "lin"),
    ("fx_spread", "Color Spread", "f", 0.0, 100.0, 50.0, 1.0, " %", "lin"),
    ("fx_mix", "Color Mix", "f", 0.0, 100.0, 100.0, 1.0, " %", "lin"),
    ("fx_rate", "Color Rate", "f", 0.02, 20.0, 0.5, 0.01, " Hz", "lin"),
    ("fx_depth", "Color Depth", "f", 0.0, 100.0, 50.0, 1.0, " %", "lin"),
    ("fx_fb", "Color Feedback", "f", -95.0, 95.0, 0.0, 1.0, " %", "lin"),
    ("fx_delay", "Color Delay", "f", 0.1, 10.0, 2.0, 0.01, " ms", "lin"),
    ("fx_shape", "Color Shape", "int", 0, 3, 0, None, "", "lin"),
    ("fx_shift", "Color Shift", "f", -1000.0, 1000.0, 0.0, 0.1, " Hz", "lin"),
    ("fx_hp", "Color HPF", "f", 20.0, 2000.0, 20.0, 1.0, " Hz", "lin"),
    ("fx_lp", "Color LPF", "f", 200.0, 20000.0, 20000.0, 1.0, " Hz", "lin"),
    # modulators: the MODULATE tab's square, then slot 1's new ids (its others are the lfo_* above), then slots 2..4
    ("mod_on", "Mod On", "bool", 0, 1, 1, None, "", "lin"),
]
def _slot_ids(n, full):
    m = f"m{n}"
    v = []
    if full:
        v += [(f"{m}_on", f"Mod {n} On", "bool", 0, 1, 0, None, "", "lin")]
    v += [(f"{m}_src", f"Mod {n} Source", "int", 0, 3, 0, None, "", "lin"),  # LFO MIDI SC-INT SC-EXT
          (f"{m}_dest", f"Mod {n} Target", "int", 0, 8, 0, None, "", "lin")]  # CUTOFF RES GAIN SHAPE DRIVE BIAS SAT-MIX COLOR-AMOUNT COLOR-MIX
    if full:
        v += [(f"{m}_cycle", f"Mod {n} Cycle", "int", 0, 2, 0, None, "", "lin"),
              (f"{m}_shape", f"Mod {n} Shape", "int", 0, 8, 0, None, "", "lin"),
              (f"{m}_hz", f"Mod {n} Rate", "f", 0.05, 20.0, 1.0, 0.01, " Hz", "lin"),
              (f"{m}_div", f"Mod {n} Division", "int", 0, 19, 9, None, "", "lin"),
              (f"{m}_depth", f"Mod {n} Depth", "f", 0.0, 100.0, 25.0, 1.0, " %", "lin")]
    v += [(f"{m}_dir", f"Mod {n} Direction", "int", 0, 2, 1, None, "", "lin")]  # NEG (subtracts) UNI (centred, +-) POS (adds)
    if full:
        v += [(f"{m}_phase", f"Mod {n} Phase", "f", 0.0, 360.0, 0.0, 1.0, " deg", "lin"),
              (f"{m}_width", f"Mod {n} Width", "f", 0.0, 100.0, 0.0, 1.0, " %", "lin")]
    v += [(f"{m}_round", f"Mod {n} Round", "f", 0.0, 100.0, 0.0, 1.0, " %", "lin"),
          (f"{m}_thres", f"Mod {n} Threshold", "f", -60.0, 0.0, -24.0, 0.1, " dB", "lin"),
          (f"{m}_ratio", f"Mod {n} Ratio", "f", 1.0, 20.0, 4.0, 0.1, "", "lin"),
          (f"{m}_atk", f"Mod {n} Attack", "f", 0.1, 100.0, 5.0, 0.1, " ms", "lin"),
          (f"{m}_rel", f"Mod {n} Release", "f", 5.0, 1000.0, 100.0, 1.0, " ms", "lin")]
    return v
SC4 += _slot_ids(1, False)
for _n in (2, 3, 4):
    SC4 += _slot_ids(_n, True)
P += SC4
for _a in SC4:
    _sa = next(i for i, p in enumerate(P) if p[0] == _a[0]) + 1
    P.append(("b_" + _a[0], "B " + _a[1], _a[2], _a[3], _a[4], _a[5], _a[6], _a[7], _a[8]))
    BMAP[_sa] = len(P)
# PINGPONG as its own switch per slot (owner, 2026-11-28; was a value of the cycle), appended with its b_ twins
SC5 = [(f"m{n}_pp", f"Mod {n} Pingpong", "bool", 0, 1, 0, None, "", "lin") for n in (1, 2, 3, 4)]
P += SC5
for _a in SC5:
    _sa = next(i for i, p in enumerate(P) if p[0] == _a[0]) + 1
    P.append(("b_" + _a[0], "B " + _a[1], _a[2], _a[3], _a[4], _a[5], _a[6], _a[7], _a[8]))
    BMAP[_sa] = len(P)
# scene B's slot-1 renames follow scene A's (the b_lfo_* names were built from the old names above)
P = [(p[0], "B " + next(q for q in P if q[0] == p[0][2:])[1], *p[2:]) if p[0].startswith("b_lfo_") else p for p in P]
SLOTS = len(P) + 1

def num(v, kind):
    return str(int(v)) if kind in ("int", "bool") else repr(float(v))

out = []
w = out.append
w("// GENERATED by tools/gen_fparams.py. Do not edit by hand.\n")
w("use nih_plug::prelude::*;")
w("use nih_plug_egui::EguiState;")
w("use satcomp_dsp::shapers::Curve;\nuse satfilt_dsp::{Drawn, EngineParams, ModCurve};")
w("use std::sync::atomic::{AtomicBool, AtomicI32};")
w("use std::sync::Arc;\n")
w("/// The table, the slot constants and the slot -> engine mapping live in the shared parameter layer (satfilt-dsp/src/spec.rs).")
w("pub use satfilt_dsp::spec::*;\n")
w("#[derive(Params)]\npub struct SatFiltParams {")
w("    #[persist = \"editor-state\"]\n    pub editor_state: Arc<EguiState>,")
w("    #[persist = \"palette-v2\"]\n    pub palette_v2: Arc<AtomicI32>,")
w("    #[persist = \"light-mode\"]\n    pub light: Arc<AtomicBool>,")
w("    #[persist = \"fft-solid\"]\n    pub fft_solid: Arc<AtomicBool>,")
w("    /// Viewport: the side channel hatched behind the sum spectrum.\n    #[persist = \"spec-other\"]\n    pub spec_other: Arc<AtomicBool>,")
w("    /// Viewport: gain-difference shading between the output and the aligned input spectrum.\n    #[persist = \"spec-diff\"]\n    pub spec_diff: Arc<AtomicBool>,")
w("    #[persist = \"ui-font\"]\n    pub font: Arc<AtomicI32>,")
w("    /// A user colour theme in use (a copy in the project, so it survives a machine without the themes file).\n    #[persist = \"custom-theme\"]\n    pub custom_theme: Arc<parking_lot::Mutex<String>>,")
w("    /// The drawn waveshapes (shaper 14) of scene A and B: points on [-1, 1]^2, and the handles / LINEAR flag (`Curve::ext`).\n    #[persist = \"custom-curve\"]\n    pub custom_curve: Arc<parking_lot::Mutex<Vec<(f32, f32)>>>,")
w("    #[persist = \"custom-curve-ext\"]\n    pub custom_curve_ext: Arc<parking_lot::Mutex<Vec<f32>>>,")
w("    #[persist = \"custom-curve-b\"]\n    pub custom_curve_b: Arc<parking_lot::Mutex<Vec<(f32, f32)>>>,")
w("    #[persist = \"custom-curve-ext-b\"]\n    pub custom_curve_ext_b: Arc<parking_lot::Mutex<Vec<f32>>>,")
w("    /// The modulator slots' drawn cycles (stage 6): scene A slots 1..4 then scene B's, each (points, `Curve::ext`, base shape;\n    /// -1 = none). Empty = none drawn.\n    #[persist = \"mod-curves\"]\n    pub mod_curves: Arc<parking_lot::Mutex<Vec<(Vec<(f32, f32)>, Vec<f32>, i32)>>>,")
w("    /// Name of the loaded preset (empty = INIT).\n    #[persist = \"preset-name\"]\n    pub preset_name: Arc<parking_lot::Mutex<String>>,")
for (pid, nm, kind, *_r) in P:
    t = {"f": "FloatParam", "int": "IntParam", "bool": "BoolParam"}[kind]
    w(f"    #[id = \"{pid}\"]\n    pub {pid}: {t},")
w("}\n")
w("impl Default for SatFiltParams {\n    fn default() -> Self {\n        Self::from_defaults(satcomp_ui::appearance::load_defaults_for(\"satfilt\"))\n    }\n}\n")
w("impl SatFiltParams {\n    pub fn from_defaults(d: Option<satcomp_ui::appearance::Defaults>) -> Self {\n        Self {")
w("            editor_state: {\n                let (w, h) = satcomp_ui::appearance::start_size((crate::gui::W, crate::gui::H), 1.25);\n                EguiState::from_size(w, h)\n            },")
w("            palette_v2: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.pal_index()).unwrap_or(0))),")
w("            light: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.light).unwrap_or(false))),")
w("            fft_solid: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.fill_solid).unwrap_or(false))),")
w("            spec_other: Arc::new(AtomicBool::new(true)),")
w("            spec_diff: Arc::new(AtomicBool::new(true)),")
w("            font: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.face_index()).unwrap_or(0))),")
w("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
w("            custom_curve: Arc::new(parking_lot::Mutex::new(vec![(-1.0, -1.0), (1.0, 1.0)])),")
w("            custom_curve_ext: Arc::new(parking_lot::Mutex::new(Vec::new())),")
w("            custom_curve_b: Arc::new(parking_lot::Mutex::new(vec![(-1.0, -1.0), (1.0, 1.0)])),")
w("            custom_curve_ext_b: Arc::new(parking_lot::Mutex::new(Vec::new())),")
w("            mod_curves: Arc::new(parking_lot::Mutex::new(Vec::new())),")
w("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
for (pid, nm, kind, mn, mx, df, step, unit, rg) in P:
    if kind == "bool":
        w(f"            {pid}: BoolParam::new(\"{nm}\", {'true' if df else 'false'}),")
    elif kind == "int":
        w(f"            {pid}: IntParam::new(\"{nm}\", {int(df)}, IntRange::Linear {{ min: {int(mn)}, max: {int(mx)} }}),")
    else:
        rng = f"FloatRange::Linear {{ min: {float(mn)!r}, max: {float(mx)!r} }}" if rg == "lin" else f"FloatRange::Skewed {{ min: {float(mn)!r}, max: {float(mx)!r}, factor: FloatRange::skew_factor(-2.0) }}"
        s = f"            {pid}: FloatParam::new(\"{nm}\", {float(df)!r}, {rng})"
        if unit:
            s += f".with_unit(\"{unit}\")"
        if step:
            s += f".with_step_size({step!r})"
        w(s + ",")
w("        }\n    }\n")
w("    pub fn ptr(&self, n: usize) -> Option<ParamPtr> {\n        Some(match n {")
for i, p in enumerate(P):
    w(f"            {i + 1} => self.{p[0]}.as_ptr(),")
w("            _ => return None,\n        })\n    }\n")
P2 = [(i + 1, pid, nm, kind, mn, mx, df, step, unit) for i, (pid, nm, kind, mn, mx, df, step, unit, rg) in enumerate(P)]
out.extend(specgen.plugin_values_fn(P2, "satfilt_dsp"))
w("""    /// The current plain value of slot `n`.
    pub fn value(&self, n: usize) -> f32 {
        match n {""")
for i, (pid, nm, kind, *_r) in enumerate(P):
    conv = {"f": f"self.{pid}.value()", "int": f"self.{pid}.value() as f32", "bool": f"self.{pid}.value() as i32 as f32"}[kind]
    w(f"            {i + 1} => {conv},")
w("""            _ => 0.0,
        }
    }

    /// Sanitised copy of scene `sc`'s drawn curve (the UI holds the lock only for a point edit).
    pub fn curve_snapshot(&self, sc: usize) -> Curve {
        let (p, e) = if sc == 1 { (&self.custom_curve_b, &self.custom_curve_ext_b) } else { (&self.custom_curve, &self.custom_curve_ext) };
        Curve::from_parts(&p.lock(), &e.lock())
    }

    /// Store scene `sc`'s drawn curve (points and handles).
    pub fn store_curve(&self, sc: usize, c: &Curve) {
        let (p, e) = if sc == 1 { (&self.custom_curve_b, &self.custom_curve_ext_b) } else { (&self.custom_curve, &self.custom_curve_ext) };
        *p.lock() = c.pts().to_vec();
        *e.lock() = c.ext();
    }

    /// The modulator cycles from their persisted form (missing entries = none drawn).
    pub fn mod_curves_from(v: &[(Vec<(f32, f32)>, Vec<f32>, i32)]) -> [[ModCurve; 4]; 2] {
        std::array::from_fn(|sc| std::array::from_fn(|k| match v.get(sc * 4 + k) {
            Some((p, e, b)) if *b >= 0 => ModCurve { curve: Curve::from_parts(p, e), base: (*b).min(6) },
            _ => ModCurve::default(),
        }))
    }

    /// The modulator cycles (UI side: waits for the lock).
    pub fn mod_curves_snapshot(&self) -> [[ModCurve; 4]; 2] {
        Self::mod_curves_from(&self.mod_curves.lock())
    }

    /// Store all eight modulator cycles.
    pub fn store_mod_curves(&self, m: &[[ModCurve; 4]; 2]) {
        let mut v = Vec::with_capacity(8);
        for sc in 0..2 {
            for k in 0..4 {
                let c = &m[sc][k];
                v.push((c.curve.pts().to_vec(), c.curve.ext(), c.base));
            }
        }
        *self.mod_curves.lock() = if m.iter().flatten().all(|c| c.base < 0) { Vec::new() } else { v };
    }

    /// Everything drawn (UI side).
    pub fn drawn(&self) -> Drawn {
        Drawn { shaper: [self.curve_snapshot(0), self.curve_snapshot(1)], mods: self.mod_curves_snapshot() }
    }

    /// Engine snapshot of the current parameter values (UI side: may wait briefly for the curve locks).
    pub fn to_dsp(&self) -> EngineParams {
        let d = self.drawn();
        let mut p = engine_params_with(|n| self.value(n), d.shaper);
        satfilt_dsp::apply_mod_curves(&mut p, &d.mods);
        p
    }

    /// Audio-thread snapshot: never blocks on a curve lock. While the UI holds one the previous curves are reused.
    pub fn to_dsp_rt(&self, last: &mut Drawn) -> EngineParams {
        if let (Some(p), Some(e)) = (self.custom_curve.try_lock(), self.custom_curve_ext.try_lock()) {
            last.shaper[0] = Curve::from_parts(&p, &e);
        }
        if let (Some(p), Some(e)) = (self.custom_curve_b.try_lock(), self.custom_curve_ext_b.try_lock()) {
            last.shaper[1] = Curve::from_parts(&p, &e);
        }
        if let Some(m) = self.mod_curves.try_lock() {
            last.mods = Self::mod_curves_from(&m);
        }
        let mut p = engine_params_with(|n| self.value(n), last.shaper);
        satfilt_dsp::apply_mod_curves(&mut p, &last.mods);
        p
    }
}
""")
TAIL = []
w = TAIL.append  # from here on: the slot -> engine mapping, written into satfilt-dsp/src/spec.rs
w("pub const SLOPES: [u32; 6] = [6, 12, 18, 24, 36, 48];")
w("pub const FB_TAPS: [i32; 6] = [-4, -3, -2, 2, 3, 4];\n")
w("""/// The family list: 0 LADDER 1 SVF 2 WARP 3 K35 | 4 DUAL 5 TRIPLE 6 ALLPASS 7 COMB 8 RINGMOD 9 FSHIFT 10 CRUSH 11 FORMANT 12 TANK (ids and order frozen).
pub fn family_of(v: i32) -> Family {
    match v {
        0 => Family::Ladder,
        2 => Family::Warp,
        3 => Family::K35,
        4 => Family::Dual,
        5 => Family::Triple,
        6 => Family::Allpass,
        7 => Family::Comb,
        8 => Family::RingMod,
        9 => Family::FShift,
        10 => Family::Crush,
        11 => Family::Formant,
        12 => Family::Tank,
        _ => Family::Svf,
    }
}

/// Mode (class + position) to the discrete response the cores have today; the continuous LP-BP-HP morph replaces this.
#[allow(dead_code)]
pub fn resp_of(cls: i32, mode: f32) -> Resp {
    if cls == 1 {
        Resp::Notch
    } else if mode < 25.0 {
        Resp::Lp
    } else if mode < 75.0 {
        Resp::Bp
    } else {
        Resp::Hp
    }
}

/// Highest slope index a family has: the ladder is four poles (24 dB), K35 is fixed (12 dB), the SVF cascades reach 48 dB.
/// The slope id keeps its full 0..5 range (frozen); a value above the family's maximum plays as the maximum.
pub fn max_slope(f: Family) -> usize {
    match f {
        Family::Ladder => 3,
        Family::K35 => 1,
        _ => 5,
    }
}

pub fn stage_of(v: i32) -> Stage {
    match v {
        0 => Stage::Pre,
        1 => Stage::Post,
        2 => Stage::Loop,
        3 => Stage::Delta,
        4 => Stage::DeltaH,
        _ => Stage::Resid,
    }
}

/// Scene B's slot for a scene A slot (the parameters that are not per scene, and mode_cls, map to themselves).
pub fn bslot(n: usize) -> usize {
    match n {
%BMAP%
        _ => n,
    }
}

/// Scene A's per-scene slots (scene B's twins are `bslot` of these).
pub const SCENE_SLOTS: &[usize] = &[%SCENE%];

/// The A slot a scene B slot twins (any other slot maps to itself).
pub fn aslot(n: usize) -> usize {
    match n {
%AMAP%
        _ => n,
    }
}

/// One scene's colour FX (SatDiff's parameter struct, only its `fx_*` fields set; the same mapping as SatDiff's).
fn scene_fx(get: &impl Fn(usize) -> f32, b: bool) -> DiffParams {
    let g = |n: usize| get(if b { bslot(n) } else { n });
    let i = |n: usize| (g(n) + 0.5).floor() as i32;
    DiffParams {
        fx_on: g(S_FX_ON) > 0.5,
        fx_type: i(S_FX_TYPE).clamp(0, 4),
        fx_pos: i(S_FX_POS).clamp(0, 1),
        fx_freq: g(S_FX_FREQ) as f64,
        fx_q: g(S_FX_Q) as f64,
        fx_stages: satdiff_dsp::diffuse::stages_from_pct(g(S_FX_STAGES) as f64),
        fx_spread: g(S_FX_SPREAD) as f64,
        fx_rate: g(S_FX_RATE) as f64,
        fx_depth: g(S_FX_DEPTH) as f64,
        fx_fb: g(S_FX_FB) as f64,
        fx_delay: g(S_FX_DELAY) as f64,
        fx_shape: i(S_FX_SHAPE).clamp(0, 3),
        fx_shift: g(S_FX_SHIFT) as f64,
        fx_hp: g(S_FX_HP) as f64,
        fx_lp: g(S_FX_LP) as f64,
        fx_mix: g(S_FX_MIX) as f64,
        ..DiffParams::default()
    }
}

/// Modulator slot fields, the column order of `MOD_IDS`.
pub const MF_ON: usize = 0;
pub const MF_SRC: usize = 1;
pub const MF_DEST: usize = 2;
pub const MF_CYCLE: usize = 3;
pub const MF_SHAPE: usize = 4;
pub const MF_HZ: usize = 5;
pub const MF_DIV: usize = 6;
pub const MF_DEPTH: usize = 7;
pub const MF_DIR: usize = 8;
pub const MF_PHASE: usize = 9;
pub const MF_WIDTH: usize = 10;
pub const MF_ROUND: usize = 11;
pub const MF_THRES: usize = 12;
pub const MF_RATIO: usize = 13;
pub const MF_ATK: usize = 14;
pub const MF_REL: usize = 15;
pub const MF_PP: usize = 16;
/// Scene A's slots of modulator 1..4 (fields in `MF_*` order; slot 1 is the old LFO's ids). Scene B: `bslot` of these.
pub const MOD_IDS: [[usize; 17]; 4] = [
    [S_LFO_ON, S_M1_SRC, S_M1_DEST, S_LFO_SYNC, S_LFO_SHAPE, S_LFO_HZ, S_LFO_DIV, S_LFO_DEPTH, S_M1_DIR, S_LFO_PHASE, S_LFO_WIDTH, S_M1_ROUND, S_M1_THRES, S_M1_RATIO, S_M1_ATK, S_M1_REL, S_M1_PP],
    [S_M2_ON, S_M2_SRC, S_M2_DEST, S_M2_CYCLE, S_M2_SHAPE, S_M2_HZ, S_M2_DIV, S_M2_DEPTH, S_M2_DIR, S_M2_PHASE, S_M2_WIDTH, S_M2_ROUND, S_M2_THRES, S_M2_RATIO, S_M2_ATK, S_M2_REL, S_M2_PP],
    [S_M3_ON, S_M3_SRC, S_M3_DEST, S_M3_CYCLE, S_M3_SHAPE, S_M3_HZ, S_M3_DIV, S_M3_DEPTH, S_M3_DIR, S_M3_PHASE, S_M3_WIDTH, S_M3_ROUND, S_M3_THRES, S_M3_RATIO, S_M3_ATK, S_M3_REL, S_M3_PP],
    [S_M4_ON, S_M4_SRC, S_M4_DEST, S_M4_CYCLE, S_M4_SHAPE, S_M4_HZ, S_M4_DIV, S_M4_DEPTH, S_M4_DIR, S_M4_PHASE, S_M4_WIDTH, S_M4_ROUND, S_M4_THRES, S_M4_RATIO, S_M4_ATK, S_M4_REL, S_M4_PP],
];

/// One scene's modulator slots and MODULATE switch.
fn scene_mods(get: &impl Fn(usize) -> f32, b: bool) -> ([ModParams; 4], bool) {
    let g = |n: usize| get(if b { bslot(n) } else { n });
    let i = |n: usize| (g(n) + 0.5).floor() as i32;
    let slot = |ids: &[usize; 17]| ModParams {
        on: g(ids[MF_ON]) > 0.5,
        src: i(ids[MF_SRC]).clamp(0, 3) as u8,
        dest: i(ids[MF_DEST]).clamp(0, 8) as u8,
        cycle: i(ids[MF_CYCLE]).clamp(0, 2) as u8,
        pingpong: g(ids[MF_PP]) > 0.5,
        shape: i(ids[MF_SHAPE]).clamp(0, 8),
        hz: g(ids[MF_HZ]) as f64,
        div: i(ids[MF_DIV]).clamp(0, 19),
        depth: g(ids[MF_DEPTH]) as f64 * 0.01,
        depth_oct: g(ids[MF_DEPTH]) as f64 * 0.04,
        dir: i(ids[MF_DIR]).clamp(0, 2) as u8,
        width_deg: g(ids[MF_WIDTH]) as f64 * 1.8,
        phase_deg: g(ids[MF_PHASE]) as f64,
        round: g(ids[MF_ROUND]) as f64 * 0.01,
        thres_db: g(ids[MF_THRES]) as f64,
        ratio: g(ids[MF_RATIO]) as f64,
        atk_ms: g(ids[MF_ATK]) as f64,
        rel_ms: g(ids[MF_REL]) as f64,
        curve: None, // the drawn cycles are not parameters: `apply_mod_curves` hands them over
    };
    (std::array::from_fn(|k| slot(&MOD_IDS[k])), g(S_MOD_ON) > 0.5)
}

/// One scene's filter from the slot values (`b`: read scene B's slots).
fn scene_params(get: &impl Fn(usize) -> f32, b: bool, curve: Curve) -> FilterParams {
    let g = |n: usize| get(if b { bslot(n) } else { n });
    let i = |n: usize| (g(n) + 0.5).floor() as i32;
    let family = family_of(i(S_FAMILY));
    let mut f = FilterParams::new(family, if i(S_MODE_CLS) == 1 { Resp::Notch } else { Resp::Lp }, g(S_CUTOFF) as f64, g(S_RES) as f64 * 0.01);
    f.mode = g(S_MODE) as f64 * 0.01;
    f.slope = SLOPES[(i(S_SLOPE)).clamp(0, max_slope(family) as i32) as usize];
    f.drive_db = g(S_GAIN) as f64;
    f.sat_drive_db = g(S_SAT_DRIVE) as f64 * 0.36; // percent, 100 % = 36 dB as the family's drives
    f.stage = if g(S_SAT_ON) > 0.5 { stage_of(i(S_STAGE)) } else { Stage::Off };
    f.shape = i(S_SHAPE).clamp(0, satcomp_dsp::shapers::LAST_SHAPER);
    f.curve = curve;
    f.bias = g(S_BIAS) as f64 * 0.01;
    f.asym = g(S_SAT_ASYM) as f64;
    f.os = ((get(S_OS) + 0.5).floor() as i32).clamp(0, 3); // the oversampling dropdown is global
    f.coupling = 0.0; // dropped (audit 2026-11-25)
    f.fbtap = FB_TAPS[(i(S_FBTAP)).clamp(0, 5) as usize];
    f.rescomp = 1.0; // baked at 100 % (audit 2026-11-25)
    f.p1 = g(S_P1) as f64 * 0.01;
    f.p2 = g(S_P2) as f64 * 0.01;
    f.p3 = g(S_P3) as f64 * 0.01;
    f.p4 = g(S_P4) as f64 * 0.01;
    f.qmax = 10.0; // SVF Q range capped (audit 2026-11-25)
    // draft 4 saturation additions: "sat out" filters and mix, the wrap mode (where it applies: the periodic shapers wrap
    // themselves), the phase rotator
    f.sat_hp = g(S_SAT_HP) as f64;
    f.sat_lp = g(S_SAT_LP) as f64;
    f.sat_mix = g(S_SAT_MIX) as f64 * 0.01;
    f.curve.tile = if satcomp_dsp::shapers::tile_applies(f.shape) { i(S_TILE).clamp(0, 2) as u8 } else { 0 };
    f.rot = g(S_ROT) as f64;
    f
}

/// The one mapping from slot values to the engine's parameters (the audio thread reads the parameters, the editor reads the
/// values it has just written, so both go through this).
#[allow(dead_code)]
pub fn engine_params(get: impl Fn(usize) -> f32) -> EngineParams {
    engine_params_with(get, [Curve::linear(); 2])
}

/// The same with the two scenes' drawn waveshapes.
pub fn engine_params_with(get: impl Fn(usize) -> f32, curves: [Curve; 2]) -> EngineParams {
    let f = scene_params(&get, false, curves[0]);
    let fb = scene_params(&get, true, curves[1]);
    let (ma, oa) = scene_mods(&get, false);
    let (mb, ob) = scene_mods(&get, true);
    let stage = |base: usize| {
        let mut st = EqStageParams::default();
        for b in 0..3 {
            let n = base + b * 4;
            st.bands[b] = EqBandParams { ty: get(n) as f64, freq: get(n + 1) as f64, gain: get(n + 2) as f64, q: get(n + 3) as f64 };
        }
        st.tilt = get(base + 12) as f64;
        st.pivot = get(base + 13) as f64;
        st.out_gain = get(base + 14) as f64;
        st
    };
    let module = get(S_EQ_MODULE_BYPASS) < 0.5;
    let eq_en = [module && get(S_EQ_PRE_BYPASS) < 0.5, module && get(S_EQ_POST_BYPASS) < 0.5];
    EngineParams { f, fb, mods: [ma, mb], mod_on: [oa, ob], eq: [stage(S_PRE_B1_TYPE), stage(S_POST_B1_TYPE)], eq_en, fx: [scene_fx(&get, false), scene_fx(&get, true)], route: ((get(S_ROUTE) + 0.5).floor() as i32).clamp(0, 3) as u8, wet_a: get(S_A_WET) as f64, wet_b: get(S_B_WET) as f64, out_gain_db: get(S_OUT_GAIN) as f64, mix: get(S_MIX) as f64, bypass: get(S_BYPASS) > 0.5, limit: get(S_LIMIT_ON) > 0.5 }
}""".replace("%BMAP%", "\n".join(f"        {a} => {b}," for a, b in BMAP.items())).replace("%AMAP%", "\n".join(f"        {b} => {a}," for a, b in BMAP.items())).replace("%SCENE%", ", ".join(str(a) for a in BMAP)))
path = os.path.join("satfilt-plugin", "src", "params.rs")
os.makedirs(os.path.dirname(path), exist_ok=True)
open(path, "w").write("\n".join(out) + "\n")
FAM = '&["LADDER", "SVF", "WARP", "K35", "DUAL", "TRIPLE", "ALLPASS", "COMB", "RINGMOD", "FSHIFT", "CRUSH", "FORMANT", "TANK"]'
BASE_CH = {"os": '&["x1", "x2", "x4", "x8"]', "family": FAM, "slope": '&["6 dB/oct", "12 dB/oct", "18 dB/oct", "24 dB/oct", "36 dB/oct", "48 dB/oct"]',
           "stage": '&["PRE", "POST", "LOOP", "DELTA", "DELTA-H", "RESID"]', "shape": "&satcomp_dsp::shapers::SHAPER_NAMES", "lfo_shape": "&crate::lfo::SHAPE_NAMES", "lfo_div": "&crate::lfo::DIV_NAMES",
           "lfo_sync": "&crate::lfo::CYCLE_NAMES", "tile": '&["OFF", "MIRROR", "REPEAT"]', "fx_type": '&["DIFFUSOR", "PHASER", "FLANGER", "RINGMOD", "FREQ SHIFT"]', "fx_pos": '&["PRE-FILT", "POST-FILT"]'}
for _n in (1, 2, 3, 4):
    BASE_CH.update({f"m{_n}_src": "&crate::lfo::SRC_NAMES", f"m{_n}_dest": "&crate::lfo::DEST_NAMES", f"m{_n}_dir": "&crate::lfo::DIR_NAMES"})
    if _n > 1:
        BASE_CH.update({f"m{_n}_cycle": "&crate::lfo::CYCLE_NAMES", f"m{_n}_shape": "&crate::lfo::SHAPE_NAMES", f"m{_n}_div": "&crate::lfo::DIV_NAMES"})
CH = {pid: BASE_CH[pid[2:] if pid.startswith("b_") else pid] for (pid, *_r) in P if (pid[2:] if pid.startswith("b_") else pid) in BASE_CH}
specgen.write_spec("satfilt-dsp/src/spec.rs", "gen_fparams.py", P2, ["use crate::filter::{Family, Resp, Stage};", "use crate::{DiffParams, Drawn, EngineParams, FilterParams, ModParams};", "use satcomp_dsp::params::{EqBandParams, EqStageParams};", "use satcomp_dsp::shapers::Curve;"], "EngineParams", "curves: Drawn",
                   ["    let mut p = engine_params_with(|n| v.get(n).unwrap_or(0.0), curves.shaper);", "    crate::apply_mod_curves(&mut p, &curves.mods);", "    p"], choices=CH)
consts = "\n".join(f"pub const S_{p[0].upper()}: usize = {i + 1};" for i, p in enumerate(P))
spec = open("satfilt-dsp/src/spec.rs").read()
open("satfilt-dsp/src/spec.rs", "w").write(spec + "\n/// Slot of every parameter by id (UI addressing).\n" + consts + "\n\n" + "\n".join(TAIL) + "\n")
print("wrote", path, len(P), "params")
