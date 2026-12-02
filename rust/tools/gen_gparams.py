#!/usr/bin/env python3
"""Generates satgate-dsp/src/spec.rs (SatGate parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_gparams.py

Design: docs/internal/SatGate_spec.md (draft 2). Parameter ids are permanent once released. Slot numbers are the UI's addressing
scheme: the sat module and the A / B scenes keep SatDiff's slot numbers (shape 1, drive 2, bias 3, os 7, sat_mix 25, out_gain 22,
bypass 26, ab 42, shape_b 44, drive_b 51, bias_b 52, asym 62, asym_b 63, morph_depth 40, morph_speed 41) so the shared sat UI
code addresses the same cells. The plug-in side (satgate-plugin/src/params.rs) is added with the editor (build step 4).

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
add(40, "morph_depth", "Morph Depth", "f", -100, 100, 0, 1, " %")  # bipolar push from MORPH by the envelope
add(41, "morph_speed", "Morph Speed", "f", 0, 100, 50, 1, " %")
# GATE (GTE tab)
add(16, "lookahead", "Lookahead", "f", 0, 10, 0, 0.1, " ms")
add(17, "attack", "Attack", "f", 0.01, 100, 0.5, 0.01, " ms")
add(18, "hold", "Hold", "f", 0, 1000, 20, 1, " ms")
add(19, "release", "Release", "f", 1, 2000, 100, 1, " ms")
add(20, "reduction", "Reduction", "f", -80, 0, -80, 0.1, " dB")  # the closed-gate floor; -80 = -inf
add(21, "hyst", "Hysteresis", "f", 0, 12, 3, 0.1, " dB")
add(28, "punch", "Punch", "f", -12, 12, 0, 0.1, " dB")
add(29, "sustain", "Sustain", "f", -12, 12, 0, 0.1, " dB")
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
    "        sat_mix: self.sat_mix.value() as f64, os: self.os.value(),",
    "        sat_mode: self.sat_mode.value(), morph: self.morph.value() as f64, morph_depth: self.morph_depth.value() as f64, morph_speed: self.morph_speed.value() as f64,",
    "        lookahead: self.lookahead.value() as f64, attack: self.attack.value() as f64, hold: self.hold.value() as f64, release: self.release.value() as f64,",
    "        reduction: self.reduction.value() as f64, hyst: self.hyst.value() as f64, punch: self.punch.value() as f64, sustain: self.sustain.value() as f64,",
    "        invert: self.invert.value(),",
    "        env_mode: self.env_mode.value(), env_curve: curves[2], env_cycle: self.env_cycle.value(), env_len: self.env_len.value() as f64, env_div: self.env_div.value(),",
    "        env_smooth: self.env_smooth.value() as f64, env_offset: self.env_offset.value() as f64,",
    "        out_mode: self.out_mode.value(), out_note: self.out_note.value(), out_ch: self.out_ch.value(),",
    "        mix: self.mix.value() as f64, out_gain: self.out_gain.value() as f64, bypass: self.bypass.value(),",
    "    }",
]

specgen.write_spec("satgate-dsp/src/spec.rs", "gen_gparams.py", P, ["use crate::GateParams;", "use satcomp_dsp::shapers::Curve;"], "GateParams",
                   "curves: [Curve; 3]", MAP,
                   choices={"source": "&crate::params::SOURCES", "stage": "&crate::params::STAGES", "ab": '&["A", "B"]',
                            "shape": "&satcomp_dsp::shapers::SHAPER_NAMES", "shape_b": "&satcomp_dsp::shapers::SHAPER_NAMES",
                            "os": '&["x1", "x2", "x4", "x8"]', "sat_mode": "&crate::params::SAT_MODES",
                            "env_mode": "&crate::params::ENV_MODES", "env_cycle": "&crate::params::ENV_CYCLES",
                            "out_mode": "&crate::params::OUT_MODES", "env_div": "&crate::params::DIV_NAMES"})
print(len(P), "params")
