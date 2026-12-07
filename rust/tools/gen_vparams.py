#!/usr/bin/env python3
"""Generates satverb-plugin/src/params.rs and satverb-dsp/src/spec.rs (SatVerb parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_vparams.py

Design: docs/internal/SatVerb_spec.md sections 19 + 20 (pass 2: DELAY / REVERB / TEXTURE in series, a sat strip each, GATE page,
output column; pass 3: GATE as a routing slot, the modules' new cells, OUT per module, the strips' BIAS / ASYM / TILE). The ids were
started afresh for pass 2 (0.1a, nothing released); pass 3 adds to them (ORDER's first six values are pass 2's). They are permanent
once released. Slot numbers are the UI's addressing, in blocks: global 1..9 (+ the family's os 7, out_gain 22, bypass 26, mix 47),
freeze 10..16, gate 20..32, DELAY 40..58 + 130..136, REVERB 60..75 + 140..146, TEXTURE 80..86 + 150, VAPORIZE 90..108 + 151,
SHIMMER 110..117 + 152..154, RESONATOR 120..124 + 155..157, the strips' extended view 160..168. The drawn curves (a strip's
Custom shape) are persisted beside the parameters, not parameters themselves.
Run tools/gen_shadow.py after it.

Every range is linear (the editor writes linearly normalised values and does its own log travel). Percent parameters map to
0..1 in the DSP by / 100.
"""
P = []  # (slot, id, display name, kind, min, max, default, step, unit)
def add(n, i, name, kind, mn, mx, df, step=None, unit=""):
    P.append((n, i, name, kind, mn, mx, df, step, unit))

def pct(n, i, name, df, mx=100, mn=0):
    add(n, i, name, "f", mn, mx, df, 0.1, " %")

def strip(base, pre, name, stages, ext):
    add(base, f"{pre}_sat_on", f"{name} Sat", "bool", 0, 1, 0)
    add(base + 1, f"{pre}_sat_shape", f"{name} Sat Shape", "int", 0, 16, 0)          # params::STRIP_SHAPES (menu index, 16 = Custom)
    pct(base + 2, f"{pre}_sat_drive", f"{name} Sat Drive", 30)
    add(base + 3, f"{pre}_sat_stage", f"{name} Sat Stage", "int", 0, stages - 1, 0)  # PRE, POST (, LOOP, WEAR)
    pct(ext, f"{pre}_sat_bias", f"{name} Sat Bias", 0, 100, -100)
    pct(ext + 1, f"{pre}_sat_asym", f"{name} Sat Asym", 100)
    add(ext + 2, f"{pre}_sat_tile", f"{name} Sat Tile", "int", 0, 2, 0)             # FLAT, MIRROR, REPEAT

# GLOBAL
add(1, "order", "Routing", "int", 0, 23, 0)                      # params::ORDER_NAMES (DLY / RVB / TXT / GTE)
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
strip(55, "dly", "Delay", 2, 160)
pct(130, "dly_offset", "Delay Offset", 0, 100, -100)             # ECHO / PING: + = the right side longer
pct(131, "dly_tape", "Delay Tape", 0)                            # echo modes: wow / flutter + darker repeats
pct(132, "dly_mod", "Delay Mod", 0)
add(133, "dly_mod_rate", "Delay Mod Rate", "f", 0.05, 10, 0.5, 0.01, " Hz")
pct(134, "dly_tension", "Delay Tension", 50)                     # SPRING
pct(135, "dly_chirp", "Delay Chirp", 60)                         # SPRING
add(136, "dly_out", "Delay Out", "f", -24, 12, 0, 0.1, " dB")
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
strip(72, "rvb", "Reverb", 4, 163)
add(140, "rvb_mod_shape", "Reverb Mod Shape", "int", 0, 1, 0)    # RND, SINE
add(141, "rvb_mod_target", "Reverb Mod Target", "int", 0, 2, 2)  # LINES, DIFF, BOTH
pct(142, "rvb_early", "Reverb Early", 50)                        # ROOM
pct(143, "rvb_bandwidth", "Reverb Bandwidth", 70)                # PLATE
pct(144, "rvb_spread", "Reverb Spread", 50)                      # CLOUD
pct(145, "rvb_bloom", "Reverb Bloom", 100)                       # CLOUD
add(146, "rvb_out", "Reverb Out", "f", -24, 12, 0, 0.1, " dB")
# TEXTURE
add(80, "txt_on", "Texture", "bool", 0, 1, 0)
add(81, "txt_algo", "Texture Algo", "int", 0, 2, 0)              # VAPORIZE, SHIMMER, RESONATOR
pct(82, "txt_mix", "Texture Mix", 50)
strip(83, "txt", "Texture", 4, 166)                              # SHIMMER: PRE / POST / LOOP / WEAR; RESONATOR: PRE / POST
add(150, "txt_out", "Texture Out", "f", -24, 12, 0, 0.1, " dB")
# VAPORIZE (every RAND is a range; RAND RATE is the shared sample-and-hold clock, 100 = a fresh draw per grain)
add(90, "vap_shape", "Grain Shape", "int", 0, 7, 0)              # HANN ..
pct(91, "vap_density", "Grain Density", 61)                      # 1 .. 200 grains/s
pct(92, "vap_detune", "Grain Detune", 8)                         # 0 .. 100 cents
pct(93, "vap_rev", "Grain Reverse", 0)
pct(94, "vap_length", "Grain Length", 52)                        # 10 .. 2000 ms
pct(95, "vap_len_rand", "Grain Length Rand", 20)
add(96, "vap_sem", "Grain Pitch", "f", -24, 24, 0, 1, " st")     # snapped to the SCALE
pct(97, "vap_sem_rand", "Grain Pitch Rand", 0)                   # 0 .. 24 st, landing on the SCALE
add(151, "vap_scale", "Grain Scale", "int", 0, 5, 0)             # OCT, 5TH, MAJ, MIN, PENT, CHROM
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
add(152, "shm_scale", "Shimmer Scale", "int", 0, 5, 0)
pct(153, "shm_mod", "Shimmer Mod", 15)
add(154, "shm_mod_rate", "Shimmer Mod Rate", "f", 0.05, 10, 0.4, 0.01, " Hz")
# RESONATOR
add(120, "rso_tune", "Resonator Tune", "f", 24, 96, 48, 0.1, " st")  # the lowest mode as a MIDI note
pct(121, "rso_inharm", "Resonator Inharm", 0)                    # bowl .. bell .. cymbal
pct(122, "rso_decay", "Resonator Decay", 70)                     # 0.2 .. 20 s
pct(123, "rso_detune", "Resonator Detune", 35)
pct(124, "rso_bright", "Resonator Bright", 50)
pct(155, "rso_mod", "Resonator Mod", 0)                          # vibrato, 0 .. 50 cents
add(156, "rso_mod_rate", "Resonator Mod Rate", "f", 0.05, 10, 5, 0.01, " Hz")
pct(157, "rso_tame", "Resonator Tame", 25)                       # limits the accent mode and its neighbour

import specgen

def p100(i):
    return f"self.{i}.value() as f64 / 100.0"

def strip_expr(pre):
    return (f"crate::params::strip(self.{pre}_sat_on.value(), self.{pre}_sat_shape.value(), self.{pre}_sat_drive.value(), self.{pre}_sat_stage.value(), "
            f"self.{pre}_sat_bias.value(), self.{pre}_sat_asym.value(), self.{pre}_sat_tile.value())")

MAP = [
    "    ChainParams {",
    "        order: crate::params::order_of(self.order.value()),",
    "        delay: DelayParams {",
    "            on: self.dly_on.value(), mode: self.dly_mode.value() as u8, sync: self.dly_sync.value() == 1,",
    "            time_ms: self.dly_time.value() as f64, div: self.dly_div.value() as usize, time_r_ms: self.dly_time_r.value() as f64, div_r: self.dly_div_r.value() as usize,",
    f"            feedback: {p100('dly_fb')}, xtalk: {p100('dly_xtalk')}, width: {p100('dly_width')},",
    "            band: crate::params::band(self.dly_freq.value(), self.dly_bw.value()),",
    f"            mix: {p100('dly_mix')}, duck: {p100('dly_duck')}, sat: {strip_expr('dly')},",
    f"            offset: {p100('dly_offset')}, tape: {p100('dly_tape')}, mod_depth: {p100('dly_mod')}, mod_rate: self.dly_mod_rate.value() as f64,",
    f"            tension: {p100('dly_tension')}, chirp: {p100('dly_chirp')}, out_db: self.dly_out.value() as f64,",
    "        },",
    "        reverb: ReverbParams {",
    "            on: self.rvb_on.value(), algo: self.rvb_algo.value() as u8, pre_ms: self.rvb_pre.value() as f64,",
    f"            size: {p100('rvb_size')}, feedback: {p100('rvb_fb')}, diffusion: {p100('rvb_diff')}, width: {p100('rvb_width')},",
    f"            mod_depth: {p100('rvb_mod')}, mod_rate: self.rvb_mod_rate.value() as f64,",
    "            band: crate::params::band(self.rvb_freq.value(), self.rvb_bw.value()),",
    f"            mix: {p100('rvb_mix')}, sat: {strip_expr('rvb')},",
    "            mod_sine: self.rvb_mod_shape.value() == 1, mod_target: self.rvb_mod_target.value() as u8,",
    f"            early: {p100('rvb_early')}, bandwidth: {p100('rvb_bandwidth')}, spread: {p100('rvb_spread')}, bloom: {p100('rvb_bloom')},",
    "            out_db: self.rvb_out.value() as f64,",
    "        },",
    "        texture: TextureParams {",
    "            on: self.txt_on.value(), algo: self.txt_algo.value() as u8,",
    "            vapor: VaporParams {",
    f"                shape: self.vap_shape.value() as u8, density: {p100('vap_density')}, detune: {p100('vap_detune')}, rev: {p100('vap_rev')},",
    f"                length: {p100('vap_length')}, length_rand: {p100('vap_len_rand')}, sem: self.vap_sem.value() as f64, sem_rand: {p100('vap_sem_rand')},",
    "                scale: self.vap_scale.value() as u8,",
    f"                pos: {p100('vap_pos')}, pos_rand: {p100('vap_pos_rand')}, pan: {p100('vap_pan')}, pan_rand: {p100('vap_pan_rand')},",
    f"                gain: {p100('vap_gain')}, gain_rand: {p100('vap_gain_rand')}, rand_rate: self.vap_rate.value() as f64,",
    "                fx: self.vap_fx.value() as u8, fx_shape: crate::params::strip_shape(self.vap_fx_shape.value()),",
    f"                fx_drive: {p100('vap_fx_drive')}, fx_rand: {p100('vap_fx_rand')},",
    "            },",
    "            shimmer: ShimmerParams {",
    f"                shift: self.shm_shift.value() as f64, scale: self.shm_scale.value() as u8, mode: self.shm_mode.value() as u8, feedback: {p100('shm_fb')},",
    f"                mod_depth: {p100('shm_mod')}, mod_rate: self.shm_mod_rate.value() as f64,",
    f"                diffusion: {p100('shm_diff')}, size: {p100('shm_size')}, smooth: {p100('shm_smooth')},",
    "                band: crate::params::band(self.shm_freq.value(), self.shm_bw.value()),",
    "            },",
    "            reso: ResoParams {",
    f"                tune: self.rso_tune.value() as f64, inharm: {p100('rso_inharm')}, decay: {p100('rso_decay')},",
    f"                detune: {p100('rso_detune')}, bright: {p100('rso_bright')}, mod_depth: {p100('rso_mod')}, mod_rate: self.rso_mod_rate.value() as f64,",
    f"                tame: {p100('rso_tame')},",
    "            },",
    f"            mix: {p100('txt_mix')}, sat: {strip_expr('txt')}, out_db: self.txt_out.value() as f64,",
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
o.append("use nih_plug::prelude::*;\nuse nih_plug_egui::EguiState;\nuse satcomp_dsp::shapers::Curve;\nuse satverb_dsp::chain::ChainParams;\nuse std::sync::atomic::{AtomicBool, AtomicI32};\nuse std::sync::Arc;\n")
o.append("/// The strips' drawn curves as persisted: (points, `Curve::ext`) per strip, DLY / RVB / TXT.")
o.append("pub type StripCurves = Vec<(Vec<(f32, f32)>, Vec<f32>)>;\n")
o.append("/// Three plain (straight) curves.")
o.append("pub fn plain_curves() -> StripCurves {\n    vec![(vec![(-1.0, -1.0), (1.0, 1.0)], Vec::new()); 3]\n}\n")
o.append("/// The persisted curves as the engine takes them (missing = plain).")
o.append("pub fn curves_of(c: &StripCurves) -> [Curve; 3] {\n    std::array::from_fn(|i| c.get(i).map(|(p, e)| Curve::from_parts(p, e)).unwrap_or_else(Curve::linear))\n}\n")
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
o.append('    /// The strips\' drawn curves (their Custom shape) in DLY, RVB, TXT order, as (points, `Curve::ext`); saved with the project and\n    /// presets, not parameters.\n    #[persist = "strip-curves"]\n    pub strip_curves: Arc<parking_lot::Mutex<crate::params::StripCurves>>,')
for n, i, name, k, mn, mx, df, st, u in P:
    o.append(f'    #[id = "{i}"]\n    pub {i}: {"IntParam" if k=="int" else "BoolParam" if k=="bool" else "FloatParam"},')
o.append("}\n")
o.append("impl Default for SatVerbParams {\n    /// A new instance starts from the shared defaults file (the host then restores a saved project's own look over this).\n    fn default() -> Self {\n        Self::from_defaults(satcomp_ui::appearance::load_defaults_for(\"satverb\"))\n    }\n}\n")
o.append("impl SatVerbParams {\n    pub fn from_defaults(d: Option<satcomp_ui::appearance::Defaults>) -> Self {\n        Self {")
o.append("            editor_state: {\n                let (w, h) = satcomp_ui::appearance::start_size((crate::gui::EDITOR_W, crate::gui::EDITOR_H), 1.0);\n                EguiState::from_size(w, h)\n            },")
o.append("            palette_v2: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.pal_index()).unwrap_or(-1))),")
o.append("            light: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.light).unwrap_or(false))),")
o.append("            font: Arc::new(AtomicI32::new(d.as_ref().map(|d| d.face_index()).unwrap_or(0))),")
o.append("            fft_solid: Arc::new(AtomicBool::new(d.as_ref().map(|d| d.fill_solid).unwrap_or(true))),")
o.append("            scope: Arc::new(AtomicI32::new((5 << 4) | (8 << 8))),")
o.append("            hub_tab: Arc::new(AtomicI32::new(0)),")
o.append("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
o.append("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
o.append("            strip_curves: Arc::new(parking_lot::Mutex::new(crate::params::plain_curves())),")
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
    /// Snapshot for the DSP chain (the drawn curves locked and read).
    pub fn to_dsp(&self) -> ChainParams {
        let mut d = self.to_dsp_with();
        self.with_curves(&mut d);
        d
    }

    /// The drawn curves onto a snapshot.
    pub fn with_curves(&self, d: &mut ChainParams) {
        let c = curves_of(&self.strip_curves.lock());
        d.delay.sat.curve = c[0];
        d.reverb.sat.curve = c[1];
        d.texture.sat.curve = c[2];
    }
""")
o.append("""    /// Audio-thread snapshot: the curves only if their lock is free this block (else `last`, the ones seen before).
    pub fn to_dsp_rt(&self, last: &mut [Curve; 3]) -> ChainParams {
        let mut d = self.to_dsp_with();
        if let Some(g) = self.strip_curves.try_lock() {
            *last = curves_of(&g);
        }
        d.delay.sat.curve = last[0];
        d.reverb.sat.curve = last[1];
        d.texture.sat.curve = last[2];
        d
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
                            "txt_sat_shape": "&crate::params::STRIP_SHAPES", "vap_fx_shape": "&crate::params::GRAIN_FX_SHAPES",
                            "dly_sat_tile": "&crate::params::TILE_NAMES", "rvb_sat_tile": "&crate::params::TILE_NAMES", "txt_sat_tile": "&crate::params::TILE_NAMES",
                            "rvb_mod_shape": "&crate::params::MOD_SHAPES", "rvb_mod_target": "&crate::params::MOD_TARGETS",
                            "vap_scale": "&crate::params::SCALES", "shm_scale": "&crate::params::SCALES",
                            "dly_sat_stage": "&[\"PRE\", \"POST\"]", "rvb_sat_stage": "&crate::params::STAGES", "txt_sat_stage": "&crate::params::STAGES",
                            "vap_shape": "&crate::params::GRAIN_SHAPES", "vap_fx": "&crate::params::VAP_FX", "shm_mode": "&crate::params::SHIMMER_MODES"})
slots = [p[0] for p in P]
assert len(slots) == len(set(slots)), "slot used twice"
ids = [p[1] for p in P]
assert len(ids) == len(set(ids)), "id used twice"
print(len(P), "params")
