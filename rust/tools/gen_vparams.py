#!/usr/bin/env python3
"""Generates satverb-plugin/src/params.rs and satverb-dsp/src/spec.rs (SatVerb parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_vparams.py

Design: docs/internal/SatVerb_spec.md section 19 (pass 2: DELAY / REVERB / TEXTURE in series, a sat strip each, GATE page,
output column). The ids were started afresh for pass 2 (0.1a, nothing released). They are permanent once released. Slot numbers
are the UI's addressing, in blocks: global 1..9 (+ the family's os 7, out_gain 22, bypass 26, mix 47), freeze 10..16,
gate 20..32, DELAY 40..58, REVERB 60..75, TEXTURE 80..86, VAPORIZE 90..108, SHIMMER 110..117, RESONATOR 120..124.
Run tools/gen_shadow.py after it.

Every range is linear (the editor writes linearly normalised values and does its own log travel). Percent parameters map to
0..1 in the DSP by / 100.
"""
P = []  # (slot, id, display name, kind, min, max, default, step, unit)
def add(n, i, name, kind, mn, mx, df, step=None, unit=""):
    P.append((n, i, name, kind, mn, mx, df, step, unit))

def pct(n, i, name, df, mx=100, mn=0):
    add(n, i, name, "f", mn, mx, df, 0.1, " %")

def strip(base, pre, name, stages):
    add(base, f"{pre}_sat_on", f"{name} Sat", "bool", 0, 1, 0)
    add(base + 1, f"{pre}_sat_shape", f"{name} Sat Shape", "int", 0, 15, 0)          # params::STRIP_SHAPES (menu index)
    pct(base + 2, f"{pre}_sat_drive", f"{name} Sat Drive", 30)
    add(base + 3, f"{pre}_sat_stage", f"{name} Sat Stage", "int", 0, stages - 1, 0)  # PRE, POST (, LOOP, WEAR)

# GLOBAL
add(1, "order", "Routing", "int", 0, 5, 0)                       # params::ORDER_NAMES
add(2, "clear", "Clear", "bool", 0, 1, 0)                        # momentary: a rising edge wipes every tail
add(7, "os", "Oversampling", "int", 0, 2, 0)                     # x1 x2 x4, every sat stage
pct(47, "mix", "Mix", 35)
add(22, "out_gain", "Out Gain", "f", -24, 12, 0, 0.1, " dB")
add(26, "bypass", "Bypass", "bool", 0, 1, 0)
# FREEZE (output column)
add(10, "freeze", "Freeze", "bool", 0, 1, 0)
add(11, "frz_mode", "Freeze Mode", "int", 0, 2, 0)               # TAIL, LOOP, L>VRB
add(12, "frz_sync", "Freeze Sync", "int", 0, 1, 1)               # FREE, SYNC (the LOOP window)
add(13, "frz_ms", "Freeze Window", "f", 10, 4000, 500, 1, " ms")
add(14, "frz_div", "Freeze Division", "int", 0, 19, 9)           # SatFilt's division table (9 = 1/4)
pct(15, "frz_filter", "Freeze Filter", 0)
pct(16, "frz_decay", "Freeze Decay", 100)
# GATE page (gate / duck on the wet)
add(20, "gate_on", "Gate", "bool", 0, 1, 0)
add(21, "gate_mode", "Gate Mode", "int", 0, 1, 0)                # GATE, DUCK
add(23, "gate_src", "Gate Source", "int", 0, 2, 0)               # DRY, EXT, MIDI
add(24, "gate_thresh", "Gate Threshold", "f", -80, 0, -30, 0.1, " dB")
add(25, "gate_hyst", "Gate Hysteresis", "f", 0, 12, 3, 0.1, " dB")
add(27, "gate_attack", "Gate Attack", "f", 0.1, 100, 1, 0.1, " ms")
add(28, "gate_hold", "Gate Hold", "f", 0, 1000, 120, 1, " ms")
add(29, "gate_release", "Gate Release", "f", 1, 2000, 80, 1, " ms")
add(30, "gate_range", "Gate Range", "f", -90, 0, -90, 0.1, " dB")  # -90 = -inf
add(31, "gate_note", "Gate Note", "int", -1, 127, -1)            # MIDI: -1 = any note
add(32, "gate_ch", "Gate Channel", "int", 0, 16, 0)              # MIDI: 0 = any channel
# DELAY
add(40, "dly_on", "Delay", "bool", 0, 1, 0)
add(41, "dly_mode", "Delay Mode", "int", 0, 3, 0)                # ECHO, PING, DUAL, SPRING
add(42, "dly_sync", "Delay Sync", "int", 0, 1, 1)                # FREE, SYNC
add(43, "dly_time", "Delay Rate", "f", 1, 2000, 380, 1, " ms")   # RATE L in DUAL; SPRING: its length (20..110 ms)
add(44, "dly_div", "Delay Division", "int", 0, 19, 7)
add(45, "dly_time_r", "Delay Rate R", "f", 1, 2000, 570, 1, " ms")
add(46, "dly_div_r", "Delay Division R", "int", 0, 19, 9)
pct(48, "dly_fb", "Delay Feedback", 40, 110)                     # past 100 = growth held by the ceiling
pct(49, "dly_xtalk", "Delay Crosstalk", 30)
pct(50, "dly_width", "Delay Width", 100)
add(51, "dly_freq", "Delay Freq", "f", 20, 20000, 1800, 1, " Hz")
pct(52, "dly_bw", "Delay BW", 78)
pct(53, "dly_mix", "Delay Mix", 40)
pct(54, "dly_duck", "Delay Duck", 0)
strip(55, "dly", "Delay", 2)
# REVERB
add(60, "rvb_on", "Reverb", "bool", 0, 1, 1)
add(61, "rvb_algo", "Reverb Algo", "int", 0, 5, 3)               # ROOM, PLATE, HALL, CLOUD, TANK, VAST
add(62, "rvb_pre", "Reverb Pre-Delay", "f", 0, 500, 12, 0.1, " ms")
pct(63, "rvb_size", "Reverb Size", 60)
pct(64, "rvb_fb", "Reverb Feedback", 70, 120)
pct(65, "rvb_diff", "Reverb Diffusion", 80)
pct(66, "rvb_width", "Reverb Width", 100)
pct(67, "rvb_mod", "Reverb Mod", 30)
add(68, "rvb_mod_rate", "Reverb Mod Rate", "f", 0.05, 10, 0.5, 0.01, " Hz")
add(69, "rvb_freq", "Reverb Freq", "f", 20, 20000, 800, 1, " Hz")
pct(70, "rvb_bw", "Reverb BW", 89)
pct(71, "rvb_mix", "Reverb Mix", 100)
strip(72, "rvb", "Reverb", 4)
# TEXTURE
add(80, "txt_on", "Texture", "bool", 0, 1, 0)
add(81, "txt_algo", "Texture Algo", "int", 0, 2, 0)              # VAPORIZE, SHIMMER, RESONATOR
pct(82, "txt_mix", "Texture Mix", 50)
strip(83, "txt", "Texture", 4)                                   # SHIMMER: PRE / POST / LOOP / WEAR; RESONATOR: PRE / POST
# VAPORIZE (every RAND is a range; RAND RATE is the shared sample-and-hold clock, 100 = a fresh draw per grain)
add(90, "vap_shape", "Grain Shape", "int", 0, 7, 0)              # HANN ..
pct(91, "vap_density", "Grain Density", 70)                      # 1 .. 100 grains/s
pct(92, "vap_detune", "Grain Detune", 15)                        # 0 .. 50 cents
pct(93, "vap_rev", "Grain Reverse", 0)
pct(94, "vap_length", "Grain Length", 60)                        # 10 .. 1000 ms
pct(95, "vap_len_rand", "Grain Length Rand", 20)
add(96, "vap_sem", "Grain Semitones", "f", -24, 24, 0, 1, " st")
pct(97, "vap_sem_rand", "Grain Semitones Rand", 0)               # 0 .. 24 whole semitones
pct(98, "vap_pos", "Grain Position", 55)                         # 5 .. 2000 ms back
pct(99, "vap_pos_rand", "Grain Position Rand", 30)
pct(100, "vap_pan", "Grain Pan", 0, 100, -100)
pct(101, "vap_pan_rand", "Grain Pan Rand", 100)
pct(102, "vap_gain", "Grain Gain", 100)
pct(103, "vap_gain_rand", "Grain Gain Rand", 20)
add(104, "vap_rate", "Grain Rand Rate", "f", 0.1, 100, 100, 0.01, " Hz")
add(105, "vap_fx", "Grain FX", "int", 0, 4, 0)                   # OFF, LPF, BPF, HPF, SAT
add(106, "vap_fx_shape", "Grain FX Shape", "int", 0, 15, 0)
pct(107, "vap_fx_drive", "Grain FX Drive", 50)
pct(108, "vap_fx_rand", "Grain FX Rand", 0)
# SHIMMER
add(110, "shm_shift", "Shimmer Shift", "f", -24, 24, 12, 0.1, " st")
add(111, "shm_mode", "Shimmer Mode", "int", 0, 3, 0)             # SINGLE, DUAL, SINGLE REV, DUAL REV
pct(112, "shm_fb", "Shimmer Feedback", 60, 110)
pct(113, "shm_diff", "Shimmer Diffusion", 90)
pct(114, "shm_size", "Shimmer Size", 30)
pct(115, "shm_smooth", "Shimmer Smooth", 50)
add(116, "shm_freq", "Shimmer Freq", "f", 20, 20000, 320, 1, " Hz")
pct(117, "shm_bw", "Shimmer BW", 97)
# RESONATOR
add(120, "rso_tune", "Resonator Tune", "f", 24, 96, 48, 0.1, " st")  # the lowest mode as a MIDI note
pct(121, "rso_inharm", "Resonator Inharm", 0)                    # bowl .. bell .. cymbal
pct(122, "rso_decay", "Resonator Decay", 70)                     # 0.2 .. 20 s
pct(123, "rso_detune", "Resonator Detune", 35)
pct(124, "rso_bright", "Resonator Bright", 50)

import specgen

def p100(i):
    return f"self.{i}.value() as f64 / 100.0"

def strip_expr(pre):
    return f"crate::params::strip(self.{pre}_sat_on.value(), self.{pre}_sat_shape.value(), self.{pre}_sat_drive.value(), self.{pre}_sat_stage.value())"

MAP = [
    "    ChainParams {",
    "        order: crate::params::order_of(self.order.value()),",
    "        delay: DelayParams {",
    "            on: self.dly_on.value(), mode: self.dly_mode.value() as u8, sync: self.dly_sync.value() == 1,",
    "            time_ms: self.dly_time.value() as f64, div: self.dly_div.value() as usize, time_r_ms: self.dly_time_r.value() as f64, div_r: self.dly_div_r.value() as usize,",
    f"            feedback: {p100('dly_fb')}, xtalk: {p100('dly_xtalk')}, width: {p100('dly_width')},",
    "            band: crate::params::band(self.dly_freq.value(), self.dly_bw.value()),",
    f"            mix: {p100('dly_mix')}, duck: {p100('dly_duck')}, sat: {strip_expr('dly')},",
    "        },",
    "        reverb: ReverbParams {",
    "            on: self.rvb_on.value(), algo: self.rvb_algo.value() as u8, pre_ms: self.rvb_pre.value() as f64,",
    f"            size: {p100('rvb_size')}, feedback: {p100('rvb_fb')}, diffusion: {p100('rvb_diff')}, width: {p100('rvb_width')},",
    f"            mod_depth: {p100('rvb_mod')}, mod_rate: self.rvb_mod_rate.value() as f64,",
    "            band: crate::params::band(self.rvb_freq.value(), self.rvb_bw.value()),",
    f"            mix: {p100('rvb_mix')}, sat: {strip_expr('rvb')},",
    "        },",
    "        texture: TextureParams {",
    "            on: self.txt_on.value(), algo: self.txt_algo.value() as u8,",
    "            vapor: VaporParams {",
    f"                shape: self.vap_shape.value() as u8, density: {p100('vap_density')}, detune: {p100('vap_detune')}, rev: {p100('vap_rev')},",
    f"                length: {p100('vap_length')}, length_rand: {p100('vap_len_rand')}, sem: self.vap_sem.value() as f64, sem_rand: {p100('vap_sem_rand')},",
    f"                pos: {p100('vap_pos')}, pos_rand: {p100('vap_pos_rand')}, pan: {p100('vap_pan')}, pan_rand: {p100('vap_pan_rand')},",
    f"                gain: {p100('vap_gain')}, gain_rand: {p100('vap_gain_rand')}, rand_rate: self.vap_rate.value() as f64,",
    "                fx: self.vap_fx.value() as u8, fx_shape: crate::params::strip_shape(self.vap_fx_shape.value()),",
    f"                fx_drive: {p100('vap_fx_drive')}, fx_rand: {p100('vap_fx_rand')},",
    "            },",
    "            shimmer: ShimmerParams {",
    f"                shift: self.shm_shift.value() as f64, mode: self.shm_mode.value() as u8, feedback: {p100('shm_fb')},",
    f"                diffusion: {p100('shm_diff')}, size: {p100('shm_size')}, smooth: {p100('shm_smooth')},",
    "                band: crate::params::band(self.shm_freq.value(), self.shm_bw.value()),",
    "            },",
    "            reso: ResoParams {",
    f"                tune: self.rso_tune.value() as f64, inharm: {p100('rso_inharm')}, decay: {p100('rso_decay')},",
    f"                detune: {p100('rso_detune')}, bright: {p100('rso_bright')},",
    "            },",
    f"            mix: {p100('txt_mix')}, sat: {strip_expr('txt')},",
    "        },",
    "        os: self.os.value(),",
    "        freeze: self.freeze.value(), frz_mode: self.frz_mode.value() as u8, frz_sync: self.frz_sync.value() == 1,",
    f"        frz_window_ms: self.frz_ms.value() as f64, frz_div: self.frz_div.value() as usize, frz_filter: {p100('frz_filter')}, frz_decay: {p100('frz_decay')},",
    "        gate_on: self.gate_on.value(), gate_mode: self.gate_mode.value() as u8, gate_src: self.gate_src.value() as u8,",
    "        gate_thresh_db: self.gate_thresh.value() as f64, gate_hyst_db: self.gate_hyst.value() as f64, gate_attack_ms: self.gate_attack.value() as f64,",
    "        gate_hold_ms: self.gate_hold.value() as f64, gate_release_ms: self.gate_release.value() as f64, gate_range_db: self.gate_range.value() as f64,",
    "        gate_note: self.gate_note.value(), gate_channel: self.gate_ch.value() as u8,",
    f"        mix: {p100('mix')}, out_db: self.out_gain.value() as f64,",
    "    }",
]

def f(x):
    return repr(float(x))

o = []
o.append("// GENERATED by tools/gen_vparams.py. Do not edit by hand.\n")
o.append("use nih_plug::prelude::*;\nuse nih_plug_egui::EguiState;\nuse satverb_dsp::chain::ChainParams;\nuse std::sync::atomic::{AtomicBool, AtomicI32};\nuse std::sync::Arc;\n")
o.append("/// The table lives in the shared parameter layer (satverb-dsp/src/spec.rs); the editor and presets address it from here.")
o.append("pub use satverb_dsp::spec::{SLOTS, TABLE};\n")
o.append("#[derive(Params)]\npub struct SatVerbParams {")
o.append('    #[persist = "editor-state"]\n    pub editor_state: Arc<EguiState>,')
o.append('    /// Colour scheme index in the palette table (-1 = not set yet); UI-only, saved with the project.\n    #[persist = "palette-v2"]\n    pub palette_v2: Arc<AtomicI32>,')
o.append('    /// Light mode (the inverted palette of the scheme); UI-only, saved with the project.\n    #[persist = "light-mode"]\n    pub light: Arc<AtomicBool>,')
o.append('    /// Viz fill: true = solid UI-colour bars, false = outline stroke; UI-only.\n    #[persist = "fft-solid"]\n    pub fft_solid: Arc<AtomicBool>,')
o.append('    /// UI font index (see `satcomp_ui::canvas::FONT_NAMES`); UI-only, saved with the project.\n    #[persist = "ui-font"]\n    pub font: Arc<AtomicI32>,')
o.append('    /// Active user colour theme (`name|` + 18 hex digits) so a project keeps its look on a machine without the themes file.\n    #[persist = "custom-theme"]\n    pub custom_theme: Arc<parking_lot::Mutex<String>>,')
o.append('    /// Packed GATE scope view settings; UI-only, saved with the project.\n    #[persist = "scope-v3"]\n    pub scope: Arc<AtomicI32>,')
o.append('    /// Page on view (0 the modules, 1 GATE); UI-only, never changes the sound.\n    #[persist = "hub-tab"]\n    pub hub_tab: Arc<AtomicI32>,')
o.append('    /// Name of the last loaded/saved preset (display only).\n    #[persist = "preset-name"]\n    pub preset_name: Arc<parking_lot::Mutex<String>>,')
for n, i, name, k, mn, mx, df, st, u in P:
    o.append(f'    #[id = "{i}"]\n    pub {i}: {"IntParam" if k=="int" else "BoolParam" if k=="bool" else "FloatParam"},')
o.append("}\n")
o.append("impl Default for SatVerbParams {\n    /// A new instance starts from the shared defaults file (the host then restores a saved project's own look over this).\n    fn default() -> Self {\n        Self::from_defaults(satcomp_ui::appearance::load_defaults_for(\"satverb\"))\n    }\n}\n")
o.append("impl SatVerbParams {\n    pub fn from_defaults(d: Option<satcomp_ui::appearance::Defaults>) -> Self {\n        Self {")
o.append("            editor_state: {\n                let (w, h) = satcomp_ui::appearance::start_size((810.0, 408.0), 1.0);\n                EguiState::from_size(w, h)\n            },")
o.append("            palette_v2: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.pal_index()).unwrap_or(-1))),")
o.append("            light: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.light).unwrap_or(false))),")
o.append("            font: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.face_index()).unwrap_or(0))),")
o.append("            fft_solid: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.fill_solid).unwrap_or(true))),")
o.append("            scope: Arc::new(AtomicI32::new((5 << 4) | (8 << 8))),")
o.append("            hub_tab: Arc::new(AtomicI32::new(0)),")
o.append("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
o.append("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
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
    /// Snapshot for the DSP chain.
    pub fn to_dsp(&self) -> ChainParams {
        self.to_dsp_with()
    }
""")
o.append("""    /// Audio-thread snapshot (the same reads: SatVerb has no drawn curves to lock).
    pub fn to_dsp_rt(&self) -> ChainParams {
        self.to_dsp_with()
    }
""")
o.extend(specgen.plugin_values_fn(P, "satverb_dsp"))
o.append("    fn to_dsp_with(&self) -> ChainParams {\n        satverb_dsp::spec::to_dsp(&self.values())\n    }\n")
o.append("    /// Parameter by slot number (UI addressing).\n    pub fn ptr(&self, n: usize) -> Option<ParamPtr> {\n        Some(match n {")
for n, i, *_ in P:
    o.append(f"            {n} => self.{i}.as_ptr(),")
o.append("            _ => return None,\n        })\n    }\n}")
import os
os.makedirs("satverb-plugin/src", exist_ok=True)
open("satverb-plugin/src/params.rs", "w").write("\n".join(o) + "\n")

specgen.write_spec("satverb-dsp/src/spec.rs", "gen_vparams.py", P,
                   ["use crate::chain::ChainParams;", "use crate::delay::DelayParams;", "use crate::resonator::ResoParams;", "use crate::reverb::ReverbParams;",
                    "use crate::texture::{ShimmerParams, TextureParams, VaporParams};"], "ChainParams", "", MAP,
                   doc="SatVerb pass 2: the three-module chain (spec 19).",
                   choices={"order": "&crate::params::ORDER_NAMES", "os": "&crate::params::OS_NAMES",
                            "frz_mode": "&crate::params::FRZ_MODES", "frz_sync": "&crate::params::SYNC_MODES", "frz_div": "&crate::params::DIV_NAMES",
                            "gate_mode": "&crate::params::GATE_MODES", "gate_src": "&crate::params::GATE_SOURCES", "gate_ch": "&crate::params::MIDI_CHANNELS",
                            "dly_mode": "&crate::params::DLY_MODES", "dly_sync": "&crate::params::SYNC_MODES",
                            "dly_div": "&crate::params::DIV_NAMES", "dly_div_r": "&crate::params::DIV_NAMES",
                            "rvb_algo": "&crate::params::RVB_ALGOS", "txt_algo": "&crate::params::TXT_ALGOS",
                            "dly_sat_shape": "&crate::params::STRIP_SHAPES", "rvb_sat_shape": "&crate::params::STRIP_SHAPES",
                            "txt_sat_shape": "&crate::params::STRIP_SHAPES", "vap_fx_shape": "&crate::params::STRIP_SHAPES",
                            "dly_sat_stage": "&[\"PRE\", \"POST\"]", "rvb_sat_stage": "&crate::params::STAGES", "txt_sat_stage": "&crate::params::STAGES",
                            "vap_shape": "&crate::params::GRAIN_SHAPES", "vap_fx": "&crate::params::VAP_FX", "shm_mode": "&crate::params::SHIMMER_MODES"})
slots = [p[0] for p in P]
assert len(slots) == len(set(slots)), "slot used twice"
ids = [p[1] for p in P]
assert len(ids) == len(set(ids)), "id used twice"
print(len(P), "params")
