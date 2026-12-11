#!/usr/bin/env python3
"""Generates satverb-plugin/src/params.rs and satverb-dsp/src/spec.rs (SatVerb parameters; see tools/specgen.py). Run from rust/: python3 tools/gen_vparams.py

Design: docs/internal/SatVerb_spec.md sections 19, 20 and 21 (pass 2: the chain, a sat strip per module, GATE page, output
column; pass 3: GATE in the routing, the modules' new cells, OUT per module, the strips' BIAS / ASYM / TILE; pass 4: every effect
is a member with its own parameters: DELAY, the six reverbs, VAPORIZE, SHIMMER, RESONATOR; three slots hold members and GATE POS
places the gate). The ids are permanent once released (0.1a: nothing released yet; pass 4 retired order, rvb_* and txt_*).
Slot numbers are the UI's addressing, in blocks: global 1..9 (routing 3..6, os 7, out_gain 22, bypass 26, mix 47), freeze 10..16,
gate 20..32 + 35..39 + 59..61 + 139 + 148 + 149 + 158 + 163..168, DELAY 40..58 + 130..138 + 140 + its strip's extended view 160..162, VAPORIZE 90..108 + 151 + 400..402, SHIMMER 110..117 +
152..154 + 410..419, RESONATOR 120..124 + 155..157 + 420..430, the reverbs 200 + 30 * algo (ROOM 200 .. VAST 350, 23 each at
most). Pass 5 (spec 22): CHAMBER / TILE banks at 500 / 530 (rvb_base), RAIN / WATERDROP / BOUNCE / GRAIN DELAY take
texture-style banks at 440 / 450 / 460 / 470 (txt_base) and their cells at 600 / 620 / 640 / 660; RESONATOR DAMP / GLIDE
431 / 432; IN GAIN 33, MUTE 34. The drawn curves (a strip's Custom shape) are persisted beside the parameters, one per member, not parameters themselves.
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
add(3, "slot_1", "Slot 1", "int", 0, 15, 0)                      # params::MEMBERS (chain::M_*)
add(4, "slot_2", "Slot 2", "int", 0, 15, 4)
add(5, "slot_3", "Slot 3", "int", 0, 15, 7)
add(6, "gate_pos", "Gate Position", "int", 0, 3, 3)               # params::GATE_POS_NAMES (3 = after slot 3)
add(2, "clear", "Clear", "bool", 0, 1, 0)                        # momentary: a rising edge wipes every tail
add(7, "os", "Oversampling", "int", 0, 2, 0)                     # x1 x2 x4, every sat stage
pct(47, "mix", "Mix", 100)
add(22, "out_gain", "Out Gain", "f", -24, 12, 0, 0.1, " dB")
add(26, "bypass", "Bypass", "bool", 0, 1, 0)
add(33, "in_gain", "In Gain", "f", -24, 24, 0, 0.1, " dB")
add(34, "mute", "Mute", "bool", 0, 1, 0)
add(9, "out_flt_mode", "Out Filter Mode", "int", 0, 2, 0)                # HPF / LPF act on: MIX (final blend), WET (what the chain adds), SIDE
pct(8, "comp", "Comp", 0)                                         # OUT COMP: one knob on the wet (low = leveling, high = punch)                          # the input out of everything, the tails ring on
# FREEZE (output column)
add(10, "freeze", "Freeze", "bool", 0, 1, 0)
add(11, "frz_mode", "Freeze Mode", "int", 0, 2, 1)               # TAIL, LOOP, L>VRB (default LOOP)
add(12, "frz_sync", "Freeze Sync", "int", 0, 1, 1)               # FREE, SYNC (the LOOP window)
add(13, "frz_ms", "Freeze Window", "f", 10, 4000, 500, 1, " ms")
add(14, "frz_div", "Freeze Division", "int", 0, 19, 7)           # SatFilt's division table (7 = 1/8D, the default; 9 = 1/4)
pct(15, "frz_filter", "Freeze Filter", 20)
pct(16, "frz_decay", "Freeze Decay", 70)
# OUT stage (pass 7): filters on the wet before MIX
add(17, "out_hp", "Out HP", "f", 20, 2000, 20, 1, " Hz")         # 20 = off
add(18, "out_lp", "Out LP", "f", 200, 20000, 20000, 1, " Hz")    # 20000 = off
add(19, "mono_sub", "Mono Sub", "f", 20, 500, 20, 1, " Hz")      # side high-pass; 20 = off
# GATE page (gate / duck on the wet)
add(20, "gate_on", "Gate", "bool", 0, 1, 0)
add(21, "gate_mode", "Gate Mode", "int", 0, 1, 0)                # GATE, DUCK
add(23, "gate_src", "Gate Source", "int", 0, 3, 0)               # DRY, EXT, MIDI, ARP
add(24, "gate_thresh", "Gate Threshold", "f", -80, 0, -30, 0.1, " dB")
add(25, "gate_hyst", "Gate Hysteresis", "f", 0, 12, 3, 0.1, " dB")
add(27, "gate_attack", "Gate Attack", "f", 0.1, 100, 1, 0.1, " ms")
add(28, "gate_hold", "Gate Hold", "f", 0, 1000, 120, 1, " ms")
add(29, "gate_release", "Gate Release", "f", 1, 2000, 80, 1, " ms")
add(30, "gate_range", "Gate Range", "f", -90, 0, -90, 0.1, " dB")  # -90 = -inf
add(31, "gate_note", "Gate Note", "int", -1, 127, -1)            # MIDI: -1 = any note
add(32, "gate_ch", "Gate Channel", "int", 0, 16, 0)              # MIDI: 0 = any channel (also RESONATOR TRACK's, spec 23.2a)
# GATE pass (spec 23.2): the key detector and filters (DRY / EXT), the internal square gate (SOURCE ARP)
add(35, "gate_rms", "Gate RMS", "f", 0, 100, 5, 0.1, " ms")       # 0 = peak
add(36, "gate_sc_hp", "Gate Key HP", "f", 20, 20000, 20, 1, " Hz")  # 20 = off
add(37, "gate_sc_lp", "Gate Key LP", "f", 20, 20000, 20000, 1, " Hz")  # 20000 = off
add(38, "gate_arp_sync", "Gate Arp Sync", "int", 0, 1, 1)         # FREE, SYNC
add(39, "gate_arp_hz", "Gate Arp Rate", "f", 0.1, 30, 4, 0.01, " Hz")
add(59, "gate_arp_div", "Gate Arp Division", "int", 0, 19, 3)     # 3 = 1/16
pct(60, "gate_duty", "Gate Duty", 50, 95, 5)                      # the share of each period open (the square's PWM)
pct(61, "gate_smooth", "Gate Smooth", 0)                         # tapers the edges; 0 = a hard square (0.5 ms anti-click)
# GATE page pass 7: CUE (listen to the key after its filters), the module's MIX + GAIN like the other modules'
add(139, "gate_cue", "Gate Cue", "bool", 0, 1, 0)
pct(148, "gate_mix", "Gate Mix", 100)
add(149, "gate_gain", "Gate Gain", "f", -24, 12, 0, 0.1, " dB")
# ENVELOPE operation: the drawn envelope (the drawing itself is saved state beside the parameters). RATE = the ARP cells (38, 39, 59),
# DUTY warps its time, SMOOTH slews it
add(163, "gate_op", "Gate Operation", "int", 0, 1, 0)             # GATE, ENVELOPE
add(164, "env_mode", "Env Mode", "int", 0, 3, 0)                  # ONE-SHOT, RETRIG, LOOP, CYCLE
add(165, "env_len", "Env Length", "f", 10, 4000, 250, 1, " ms")
add(166, "env_len_div", "Env Length Division", "int", 0, 19, 9)  # SYNC: the length as a division (9 = 1/4)
add(168, "gate_arp_retrig", "Gate Arp Retrig", "bool", 0, 1, 0)       # ARP: a MIDI note restarts the cycle
add(167, "env_offset", "Env Offset", "f", 0, 500, 0, 1, " ms")    # a start delay
add(158, "env_len_ms", "Env Length in ms", "bool", 0, 1, 0)       # SYNC: LENGTH in ms (env_len) instead of a division (SatGate's LEN / MS)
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
# the MOD department (spec 24): MODE = an index into the family's menu (modfx::LOOP_MODES / RSO_MODES / TXT_MODES), DEPTH = its macro
add(137, "dly_mod_mode", "Delay Mod Mode", "int", 0, 5, 0)
pct(138, "dly_depth", "Delay Depth", 100)
add(140, "dly_punch", "Delay Punch", "bool", 0, 1, 0)                # PUNCH: satcomp_dsp::punch on the repeats, auto make-up
# REVERB members (ROOM .. VAST = reverb::ALGO_NAMES order); each its own bank at 200 + 30 * algo. Defaults per member
# (reverb::ReverbParams::member mirrors them): what the old per-algo factory presets set.
REVERBS = [("room", "Room"), ("plate", "Plate"), ("hall", "Hall"), ("cloud", "Cloud"), ("tank", "Tank"), ("vast", "Vast"),
           ("chamber", "Chamber"), ("tile", "Tile")]
RDEF = [dict(size=30, fb=30), dict(pre=30, size=50, fb=55), dict(pre=20, size=85, fb=85), dict(),
        dict(fb=85), dict(size=80, diff=95, mod=45),
        dict(pre=8, size=50, fb=60, diff=90, mod=20, freq=900, bw=85), dict(pre=2, size=35, fb=50, diff=55, mod=10, freq=2500, bw=92)]
def rvb_base(a):
    return 200 + 30 * a if a < 6 else 500 + 30 * (a - 6)
def txt_base(a):
    return 400 + 10 * a if a < 3 else 440 + 10 * (a - 3)
for a, (pre, name) in enumerate(REVERBS):
    b, d = rvb_base(a), dict(pre=12, size=60, fb=70, diff=80, mod=30, freq=800, bw=89) | RDEF[a]
    add(b, f"{pre}_on", name, "bool", 0, 1, 1)
    add(b + 1, f"{pre}_pre", f"{name} Pre-Delay", "f", 0, 500, d["pre"], 0.1, " ms")
    pct(b + 2, f"{pre}_size", f"{name} Size", d["size"])
    pct(b + 3, f"{pre}_fb", f"{name} Feedback", d["fb"], 120)
    pct(b + 4, f"{pre}_diff", f"{name} Diffusion", d["diff"])
    pct(b + 5, f"{pre}_width", f"{name} Width", 100)
    pct(b + 6, f"{pre}_mod", f"{name} Mod", d["mod"])
    add(b + 7, f"{pre}_mod_rate", f"{name} Mod Rate", "f", 0.05, 10, 0.5, 0.01, " Hz")
    add(b + 8, f"{pre}_freq", f"{name} Freq", "f", 20, 20000, d["freq"], 1, " Hz")
    pct(b + 9, f"{pre}_bw", f"{name} BW", d["bw"])
    pct(b + 10, f"{pre}_mix", f"{name} Mix", 35 if pre == "cloud" else 100)
    strip(b + 11, pre, name, 4, b + 18)                          # PRE / POST / LOOP / WEAR
    add(b + 15, f"{pre}_mod_shape", f"{name} Mod Shape", "int", 0, 1, 0)      # RND, SINE
    add(b + 16, f"{pre}_mod_target", f"{name} Mod Target", "int", 0, 2, 2)    # LINES, DIFF, BOTH
    add(b + 17, f"{pre}_out", f"{name} Out", "f", -24, 12, 0, 0.1, " dB")
    add(b + 23, f"{pre}_mod_mode", f"{name} Mod Mode", "int", 0, 5, 0)
    pct(b + 24, f"{pre}_depth", f"{name} Depth", 100)
    if pre == "room":
        pct(b + 21, "room_early", "Room Early", 50)
    if pre == "plate":
        pct(b + 21, "plate_bandwidth", "Plate Bandwidth", 70)
    if pre == "cloud":
        pct(b + 21, "cloud_spread", "Cloud Spread", 50)
        pct(b + 22, "cloud_bloom", "Cloud Bloom", 100)
    if pre == "chamber":
        pct(b + 21, "chamber_early", "Chamber Early", 60)
    if pre == "tile":
        pct(b + 21, "tile_flutter", "Tile Flutter", 40)
# VAPORIZE (every RAND is a range; RAND RATE is the shared sample-and-hold clock, 100 = a fresh draw per grain)
add(90, "vap_shape", "Grain Shape", "int", 0, 7, 0)              # HANN ..
pct(91, "vap_density", "Grain Density", 61)                      # 1 .. 200 grains/s
pct(92, "vap_detune", "Grain Detune", 8)                         # 0 .. 100 cents
pct(93, "vap_rev", "Grain Reverse", 0)
pct(94, "vap_length", "Grain Length", 52)                        # 10 .. 2000 ms
pct(95, "vap_len_rand", "Grain Length Rand", 20)
add(96, "vap_sem", "Grain Pitch", "f", -24, 24, 0, 1, " st")     # snapped to the SET
pct(97, "vap_sem_rand", "Grain Pitch Chance", 0)                 # how often a grain takes a chord tone of SET (grains::chord_pool)
add(109, "vap_oct", "Grain Octave", "int", 0, 3, 0)               # the octave stack on chord tones: OFF, -1, +1, BOTH
add(151, "vap_scale", "Grain Set", "int", 0, 10, 0)              # grains::SET_NAMES (OCT .. CHROM)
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
add(400, "vap_on", "Vaporize", "bool", 0, 1, 0)
pct(401, "vap_mix", "Vaporize Mix", 50)
add(402, "vap_out", "Vaporize Out", "f", -24, 12, 0, 0.1, " dB")
# SHIMMER
add(110, "shm_shift", "Shimmer Shift", "f", -24, 24, 12, 0.1, " st")
add(111, "shm_mode", "Shimmer Mode", "int", 0, 3, 0)             # SINGLE, DUAL, SINGLE REV, DUAL REV
pct(112, "shm_fb", "Shimmer Feedback", 60, 110)
pct(113, "shm_diff", "Shimmer Diffusion", 90)
pct(114, "shm_size", "Shimmer Size", 30)
pct(115, "shm_smooth", "Shimmer Smooth", 50)
add(116, "shm_freq", "Shimmer Freq", "f", 20, 20000, 320, 1, " Hz")
pct(117, "shm_bw", "Shimmer BW", 97)
add(152, "shm_scale", "Shimmer Set", "int", 0, 10, 0)
pct(153, "shm_mod", "Shimmer Mod", 15)
add(154, "shm_mod_rate", "Shimmer Mod Rate", "f", 0.05, 10, 0.4, 0.01, " Hz")
add(410, "shm_on", "Shimmer", "bool", 0, 1, 1)
pct(411, "shm_mix", "Shimmer Mix", 50)
add(412, "shm_out", "Shimmer Out", "f", -24, 12, 0, 0.1, " dB")
strip(413, "shm", "Shimmer", 4, 417)                             # PRE / POST / LOOP / WEAR
# RESONATOR
add(120, "rso_tune", "Resonator Tune", "f", 24, 96, 48, 0.1, " st")  # the lowest mode as a MIDI note
pct(121, "rso_inharm", "Resonator Inharm", 0)                    # bowl .. bell .. cymbal
pct(122, "rso_decay", "Resonator Decay", 70)                     # 0.2 .. 20 s
pct(123, "rso_detune", "Resonator Detune", 35)
pct(124, "rso_bright", "Resonator Bright", 50)
pct(155, "rso_mod", "Resonator Mod", 0)                          # vibrato, 0 .. 50 cents
add(156, "rso_mod_rate", "Resonator Mod Rate", "f", 0.05, 10, 5, 0.01, " Hz")
pct(169, "rso_width", "Resonator Width", 100)                       # side level, 100 = as rung
pct(170, "rso_pan", "Resonator Pan", 0)                           # autopan depth
add(171, "rso_pan_rate", "Resonator Pan Rate", "f", 0.05, 10, 0.5, 0.01, " Hz")
pct(157, "rso_tame", "Resonator Tame", 25)                       # limits the accent mode and its neighbour

add(420, "rso_on", "Resonator", "bool", 0, 1, 1)
pct(421, "rso_mix", "Resonator Mix", 50)
add(422, "rso_out", "Resonator Out", "f", -24, 12, 0, 0.1, " dB")
strip(423, "rso", "Resonator", 2, 427)                           # PRE / POST
add(430, "rso_track", "Resonator Track", "int", 0, 2, 0)         # OFF, MIDI, AUDIO (resonator::TRACK_NAMES)
pct(431, "rso_damp", "Resonator Damp", 0)                        # high-frequency loss by absolute frequency
add(432, "rso_glide", "Resonator Glide", "f", 0, 2000, 30, 1, " ms")  # between tracked notes
# Pass 5 texture-engine members: a bank each (on, mix, out, strip, bias / asym / tile) + their cells
NEWTX = [("rain", "Rain", 3, 50), ("drp", "Waterdrop", 4, 50), ("bnc", "Bounce", 5, 50), ("gdl", "Grain Delay", 6, 40)]
for pre, name, a, mix in NEWTX:
    b = txt_base(a)
    add(b, f"{pre}_on", name, "bool", 0, 1, 1)
    pct(b + 1, f"{pre}_mix", f"{name} Mix", mix)
    add(b + 2, f"{pre}_out", f"{name} Out", "f", -24, 12, 0, 0.1, " dB")
    strip(b + 3, pre, name, 2, b + 7)                            # PRE / POST
# RAIN
add(600, "rain_mode", "Rain Mode", "int", 0, 1, 0)               # FLOOR, GEN (rain::MODE_NAMES)
add(601, "rain_color", "Rain Color", "int", 0, 2, 1)             # WHITE, PINK, BROWN
add(602, "rain_level", "Rain Level", "f", -60, 0, -24, 0.1, " dB")
pct(603, "rain_resp", "Rain Response", 35)                       # 5 .. 2000 ms
pct(604, "rain_crackle", "Rain Crackle", 20)
pct(605, "rain_density", "Rain Density", 50)                     # 2 .. 400 droplets/s
pct(606, "rain_width", "Rain Width", 100)
pct(607, "rain_mod", "Rain Mod", 20)
add(608, "rain_mod_rate", "Rain Mod Rate", "f", 0.05, 10, 0.3, 0.01, " Hz")
add(609, "rain_freq", "Rain Freq", "f", 20, 20000, 2500, 1, " Hz")
pct(610, "rain_bw", "Rain BW", 85)
# WATERDROP
add(620, "drp_sens", "Waterdrop Sens", "f", -60, 0, -30, 0.1, " dB")
pct(621, "drp_size", "Waterdrop Size", 50)                       # large (low) .. small (high)
pct(622, "drp_size_rand", "Waterdrop Size Rand", 40)
pct(623, "drp_rise", "Waterdrop Rise", 50)
pct(624, "drp_decay", "Waterdrop Decay", 40)                     # 10 .. 400 ms
add(625, "drp_count", "Waterdrop Count", "int", 1, 12, 4)
pct(626, "drp_spread", "Waterdrop Spread", 35)                   # 0 .. 800 ms
pct(627, "drp_width", "Waterdrop Width", 80)
pct(628, "drp_cave", "Waterdrop Cave", 30)
pct(629, "drp_cave_size", "Waterdrop Cave Size", 50)
add(630, "drp_freq", "Waterdrop Freq", "f", 20, 20000, 2000, 1, " Hz")
pct(631, "drp_bw", "Waterdrop BW", 100)
pct(632, "drp_density", "Waterdrop Density", 55)                 # 0.5 .. 80 drops/s while the input sounds (0 = none)
pct(633, "drp_strike", "Waterdrop Strike", 30)                   # the attack burst's level (0 = none)
# BOUNCE
add(640, "bnc_sync", "Bounce Sync", "int", 0, 1, 0)              # FREE, SYNC
add(641, "bnc_drop", "Bounce Drop", "f", 5, 2000, 300, 1, " ms")
add(642, "bnc_div", "Bounce Division", "int", 0, 19, 7)
pct(643, "bnc_elastic", "Bounce Elasticity", 60)                 # ratio 0.3 .. 0.95
add(644, "bnc_hits", "Bounce Hits", "int", 2, 48, 24)
pct(645, "bnc_stiff", "Bounce Stiffness", 50)
pct(646, "bnc_spread", "Bounce Spread", 50)
pct(647, "bnc_jitter", "Bounce Jitter", 0)
add(648, "bnc_freq", "Bounce Freq", "f", 20, 20000, 2000, 1, " Hz")
pct(649, "bnc_bw", "Bounce BW", 100)
# GRAIN DELAY
add(660, "gdl_sync", "Grain Delay Sync", "int", 0, 1, 1)
add(661, "gdl_time", "Grain Delay Time", "f", 1, 2000, 375, 1, " ms")
add(662, "gdl_div", "Grain Delay Division", "int", 0, 19, 7)
pct(663, "gdl_size", "Grain Delay Size", 45)                     # 10 .. 500 ms
pct(664, "gdl_density", "Grain Delay Density", 55)               # 2 .. 100 grains/s
pct(665, "gdl_spray", "Grain Delay Spray", 15)
pct(666, "gdl_fb", "Grain Delay Feedback", 40, 110)
pct(667, "gdl_rev", "Grain Delay Reverse", 0)
pct(668, "gdl_spread", "Grain Delay Spread", 60)
add(669, "gdl_stack", "Grain Delay Stack", "int", 0, 1, 0)       # OFF, ON
add(670, "gdl_ratio", "Grain Delay Ratio", "int", 0, 8, 5)       # graindelay::RATIO_NAMES (5 = 3/2)
add(671, "gdl_freq", "Grain Delay Freq", "f", 20, 20000, 1500, 1, " Hz")
pct(672, "gdl_bw", "Grain Delay BW", 85)
# the textures' MOD department at 700 + 4 * algo: MODE, DEPTH, and MOD / RATE for the members without their own
TXMOD = [("vap", "Vaporize", 4), ("shm", "Shimmer", 5), ("rso", "Resonator", 6), ("rain", "Rain", 4), ("drp", "Waterdrop", 4),
         ("bnc", "Bounce", 4), ("gdl", "Grain Delay", 4)]
for t, (pre, name, mx) in enumerate(TXMOD):
    add(700 + 4 * t, f"{pre}_mod_mode", f"{name} Mod Mode", "int", 0, mx, 0)
    pct(701 + 4 * t, f"{pre}_depth", f"{name} Depth", 50 if pre == "rso" else 100)
    if pre in ("vap", "drp", "bnc", "gdl"):
        pct(702 + 4 * t, f"{pre}_mod", f"{name} Mod", 0)
        add(703 + 4 * t, f"{pre}_mod_rate", f"{name} Mod Rate", "f", 0.05, 10, 0.5, 0.01, " Hz")
import specgen

def p100(i):
    return f"self.{i}.value() as f64 / 100.0"

def strip_expr(pre):
    return (f"crate::params::strip(self.{pre}_sat_on.value(), self.{pre}_sat_shape.value(), self.{pre}_sat_drive.value(), self.{pre}_sat_stage.value(), "
            f"self.{pre}_sat_bias.value(), self.{pre}_sat_asym.value(), self.{pre}_sat_tile.value())")

CELLS = {"room": ["early"], "plate": ["bandwidth"], "cloud": ["spread", "bloom"], "chamber": ["early"], "tile": ["flutter"]}
REVERB_MAP = ["        reverbs: ["]
for a, (pre, name) in enumerate(REVERBS):
    cells = "".join(f" {c}: {p100(pre + '_' + c)}," for c in CELLS.get(pre, []))
    REVERB_MAP += [
        "            ReverbParams {",
        f"                on: self.{pre}_on.value(), algo: {a}, pre_ms: self.{pre}_pre.value() as f64,",
        f"                size: {p100(pre + '_size')}, feedback: {p100(pre + '_fb')}, diffusion: {p100(pre + '_diff')}, width: {p100(pre + '_width')},",
        f"                mod_depth: {p100(pre + '_mod')}, mod_rate: self.{pre}_mod_rate.value() as f64,",
        f"                band: crate::params::band(self.{pre}_freq.value(), self.{pre}_bw.value()),",
        f"                mix: {p100(pre + '_mix')}, sat: {strip_expr(pre)},",
        f"                mod_sine: self.{pre}_mod_shape.value() == 1, mod_target: self.{pre}_mod_target.value() as u8,{cells}",
        f"                out_db: self.{pre}_out.value() as f64,",
        f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_LOOP, self.{pre}_mod_mode.value() as f64), mod_macro: {p100(pre + '_depth')},",
        f"                ..ReverbParams::member({a})",
        "            },",
    ]
REVERB_MAP += ["        ],"]

MAP = [
    "    ChainParams {",
    "        slots: [self.slot_1.value() as u8, self.slot_2.value() as u8, self.slot_3.value() as u8],",
    "        gate_pos: self.gate_pos.value() as u8,",
    "        delay: DelayParams {",
    "            on: self.dly_on.value(), mode: self.dly_mode.value() as u8, sync: self.dly_sync.value() == 1,",
    "            time_ms: self.dly_time.value() as f64, div: self.dly_div.value() as usize, time_r_ms: self.dly_time_r.value() as f64, div_r: self.dly_div_r.value() as usize,",
    f"            feedback: {p100('dly_fb')}, xtalk: {p100('dly_xtalk')}, width: {p100('dly_width')},",
    "            band: crate::params::band(self.dly_freq.value(), self.dly_bw.value()),",
    f"            mix: {p100('dly_mix')}, duck: {p100('dly_duck')}, sat: {strip_expr('dly')},",
    f"            offset: {p100('dly_offset')}, tape: {p100('dly_tape')}, mod_depth: {p100('dly_mod')}, mod_rate: self.dly_mod_rate.value() as f64,",
    f"            tension: {p100('dly_tension')}, chirp: {p100('dly_chirp')}, out_db: self.dly_out.value() as f64,",
    f"            mod_mode: crate::modfx::mode_of(crate::modfx::FAM_LOOP, self.dly_mod_mode.value() as f64), mod_macro: {p100('dly_depth')},",
    "            punch: self.dly_punch.value(),",
    "        },",
] + REVERB_MAP + [
    "        textures: [",
    "            TextureParams {",
    f"                on: self.vap_on.value(), algo: 0, mix: {p100('vap_mix')}, out_db: self.vap_out.value() as f64,",
    "                vapor: VaporParams {",
    f"                    shape: self.vap_shape.value() as u8, density: {p100('vap_density')}, detune: {p100('vap_detune')}, rev: {p100('vap_rev')},",
    f"                    length: {p100('vap_length')}, length_rand: {p100('vap_len_rand')}, sem: self.vap_sem.value() as f64, sem_rand: {p100('vap_sem_rand')},",
    "                    scale: self.vap_scale.value() as u8, oct: self.vap_oct.value() as u8,",
    f"                    pos: {p100('vap_pos')}, pos_rand: {p100('vap_pos_rand')}, pan: {p100('vap_pan')}, pan_rand: {p100('vap_pan_rand')},",
    f"                    gain: {p100('vap_gain')}, gain_rand: {p100('vap_gain_rand')}, rand_rate: self.vap_rate.value() as f64,",
    "                    fx: self.vap_fx.value() as u8, fx_shape: crate::params::strip_shape(self.vap_fx_shape.value()),",
    f"                    fx_drive: {p100('vap_fx_drive')}, fx_rand: {p100('vap_fx_rand')},",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_TXT, self.vap_mod_mode.value() as f64), mod_macro: {p100('vap_depth')}, mod_depth: {p100('vap_mod')}, mod_rate: self.vap_mod_rate.value() as f64,",
    "                ..TextureParams::member(0)",
    "            },",
    "            TextureParams {",
    f"                on: self.shm_on.value(), algo: 1, mix: {p100('shm_mix')}, out_db: self.shm_out.value() as f64, sat: {strip_expr('shm')},",
    "                shimmer: ShimmerParams {",
    f"                    shift: self.shm_shift.value() as f64, scale: self.shm_scale.value() as u8, mode: self.shm_mode.value() as u8, feedback: {p100('shm_fb')},",
    f"                    mod_depth: {p100('shm_mod')}, mod_rate: self.shm_mod_rate.value() as f64,",
    f"                    diffusion: {p100('shm_diff')}, size: {p100('shm_size')}, smooth: {p100('shm_smooth')},",
    "                    band: crate::params::band(self.shm_freq.value(), self.shm_bw.value()),",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_LOOP, self.shm_mod_mode.value() as f64), mod_macro: {p100('shm_depth')},",
    "                ..TextureParams::member(1)",
    "            },",
    "            TextureParams {",
    f"                on: self.rso_on.value(), algo: 2, mix: {p100('rso_mix')}, out_db: self.rso_out.value() as f64, sat: {strip_expr('rso')},",
    "                reso: ResoParams {",
    f"                    tune: self.rso_tune.value() as f64, inharm: {p100('rso_inharm')}, decay: {p100('rso_decay')},",
    f"                    detune: {p100('rso_detune')}, bright: {p100('rso_bright')}, mod_depth: {p100('rso_mod')}, mod_rate: self.rso_mod_rate.value() as f64,",
    f"                    tame: {p100('rso_tame')}, track: self.rso_track.value() as u8,",
    f"                    damp: {p100('rso_damp')}, glide_ms: self.rso_glide.value() as f64,",
    f"                    width: {p100('rso_width')}, pan_depth: {p100('rso_pan')}, pan_rate: self.rso_pan_rate.value() as f64,",
    "                    ..ResoParams::default()",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_RSO, self.rso_mod_mode.value() as f64), mod_macro: {p100('rso_depth')},",
    "                ..TextureParams::member(2)",
    "            },",
    "            TextureParams {",
    f"                on: self.rain_on.value(), algo: 3, mix: {p100('rain_mix')}, out_db: self.rain_out.value() as f64, sat: {strip_expr('rain')},",
    "                rain: RainParams {",
    "                    mode: self.rain_mode.value() as u8, color: self.rain_color.value() as u8, level_db: self.rain_level.value() as f64,",
    f"                    response: {p100('rain_resp')}, crackle: {p100('rain_crackle')}, density: {p100('rain_density')}, width: {p100('rain_width')},",
    f"                    mod_depth: {p100('rain_mod')}, mod_rate: self.rain_mod_rate.value() as f64, band: crate::params::band(self.rain_freq.value(), self.rain_bw.value()),",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_TXT, self.rain_mod_mode.value() as f64), mod_macro: {p100('rain_depth')},",
    "                ..TextureParams::member(3)",
    "            },",
    "            TextureParams {",
    f"                on: self.drp_on.value(), algo: 4, mix: {p100('drp_mix')}, out_db: self.drp_out.value() as f64, sat: {strip_expr('drp')},",
    "                drops: DropParams {",
    f"                    sens_db: self.drp_sens.value() as f64, size: {p100('drp_size')}, size_rand: {p100('drp_size_rand')}, rise: {p100('drp_rise')},",
    f"                    decay: {p100('drp_decay')}, count: self.drp_count.value() as usize, spread: {p100('drp_spread')}, width: {p100('drp_width')},",
    f"                    cave: {p100('drp_cave')}, cave_size: {p100('drp_cave_size')}, band: crate::params::band(self.drp_freq.value(), self.drp_bw.value()),",
    f"                    density: {p100('drp_density')}, strike: {p100('drp_strike')},",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_TXT, self.drp_mod_mode.value() as f64), mod_macro: {p100('drp_depth')}, mod_depth: {p100('drp_mod')}, mod_rate: self.drp_mod_rate.value() as f64,",
    "                ..TextureParams::member(4)",
    "            },",
    "            TextureParams {",
    f"                on: self.bnc_on.value(), algo: 5, mix: {p100('bnc_mix')}, out_db: self.bnc_out.value() as f64, sat: {strip_expr('bnc')},",
    "                bounce: BounceParams {",
    "                    sync: self.bnc_sync.value() == 1, drop_ms: self.bnc_drop.value() as f64, div: self.bnc_div.value() as usize,",
    f"                    elastic: {p100('bnc_elastic')}, hits: self.bnc_hits.value() as usize, stiff: {p100('bnc_stiff')}, spread: {p100('bnc_spread')},",
    f"                    jitter: {p100('bnc_jitter')}, band: crate::params::band(self.bnc_freq.value(), self.bnc_bw.value()),",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_TXT, self.bnc_mod_mode.value() as f64), mod_macro: {p100('bnc_depth')}, mod_depth: {p100('bnc_mod')}, mod_rate: self.bnc_mod_rate.value() as f64,",
    "                ..TextureParams::member(5)",
    "            },",
    "            TextureParams {",
    f"                on: self.gdl_on.value(), algo: 6, mix: {p100('gdl_mix')}, out_db: self.gdl_out.value() as f64, sat: {strip_expr('gdl')},",
    "                gdly: GrainDelayParams {",
    "                    sync: self.gdl_sync.value() == 1, time_ms: self.gdl_time.value() as f64, div: self.gdl_div.value() as usize,",
    f"                    size: {p100('gdl_size')}, density: {p100('gdl_density')}, spray: {p100('gdl_spray')}, feedback: {p100('gdl_fb')},",
    f"                    reverse: {p100('gdl_rev')}, spread: {p100('gdl_spread')}, stack: self.gdl_stack.value() == 1, ratio: self.gdl_ratio.value() as u8,",
    "                    band: crate::params::band(self.gdl_freq.value(), self.gdl_bw.value()),",
    "                },",
    f"                mod_mode: crate::modfx::mode_of(crate::modfx::FAM_TXT, self.gdl_mod_mode.value() as f64), mod_macro: {p100('gdl_depth')}, mod_depth: {p100('gdl_mod')}, mod_rate: self.gdl_mod_rate.value() as f64,",
    "                ..TextureParams::member(6)",
    "            },",
    "        ],",
    "        os: self.os.value(),",
    "        freeze: self.freeze.value(), frz_mode: self.frz_mode.value() as u8, frz_sync: self.frz_sync.value() == 1,",
    f"        frz_window_ms: self.frz_ms.value() as f64, frz_div: self.frz_div.value() as usize, frz_filter: {p100('frz_filter')}, frz_decay: {p100('frz_decay')},",
    "        gate_on: self.gate_on.value(), gate_mode: self.gate_mode.value() as u8, gate_src: self.gate_src.value() as u8,",
    "        gate_thresh_db: self.gate_thresh.value() as f64, gate_hyst_db: self.gate_hyst.value() as f64, gate_attack_ms: self.gate_attack.value() as f64,",
    "        gate_hold_ms: self.gate_hold.value() as f64, gate_release_ms: self.gate_release.value() as f64, gate_range_db: self.gate_range.value() as f64,",
    "        gate_note: self.gate_note.value(), gate_channel: self.gate_ch.value() as u8,",
    "        gate_rms_ms: self.gate_rms.value() as f64, gate_sc_hp: self.gate_sc_hp.value() as f64, gate_sc_lp: self.gate_sc_lp.value() as f64,",
    "        gate_arp_sync: self.gate_arp_sync.value() == 1, gate_arp_hz: self.gate_arp_hz.value() as f64, gate_arp_div: self.gate_arp_div.value() as usize,",
    f"        gate_duty: {p100('gate_duty')}, gate_smooth: {p100('gate_smooth')},",
    f"        gate_cue: self.gate_cue.value(), gate_mix: {p100('gate_mix')}, gate_gain_db: self.gate_gain.value() as f64,",
    "        gate_op: self.gate_op.value() as u8, env_mode: self.env_mode.value() as u8, env_len_ms: self.env_len.value() as f64,",
    "        gate_arp_retrig: self.gate_arp_retrig.value(),",
    "        env_len_div: self.env_len_div.value() as usize, env_offset_ms: self.env_offset.value() as f64, env_curve: crate::chain::default_env_curve(),",
    "        env_len_in_ms: self.env_len_ms.value(),",
    f"        mix: {p100('mix')}, out_db: self.out_gain.value() as f64,",
    "        out_hp: self.out_hp.value() as f64, out_lp: self.out_lp.value() as f64, mono_sub: self.mono_sub.value() as f64,",
    f"        comp: {p100('comp')}, flt_mode: self.out_flt_mode.value() as u8,",
    "        in_db: self.in_gain.value() as f64, mute: self.mute.value(), solo: 0,",
    "    }",
]

def f(x):
    return repr(float(x))

o = []
o.append("// GENERATED by tools/gen_vparams.py. Do not edit by hand.\n")
o.append("use nih_plug::prelude::*;\nuse nih_plug_egui::EguiState;\nuse satcomp_dsp::shapers::Curve;\nuse satverb_dsp::chain::{ChainParams, MEMBERS};\nuse std::sync::atomic::{AtomicBool, AtomicI32};\nuse std::sync::Arc;\n")
o.append("/// The strips' drawn curves as persisted: (points, `Curve::ext`) per member (`chain::M_*`; VAPORIZE's stays plain).")
o.append("pub type StripCurves = Vec<(Vec<(f32, f32)>, Vec<f32>)>;\n")
o.append("/// The GATE page's drawn envelope as persisted: (shape, points, `Curve::ext`, the other shapes' edits).\npub type GateEnvState = (i32, Vec<(f32, f32)>, Vec<f32>, Vec<satgate_dsp::env_shapes::EnvEdit>);\n\n/// The default envelope: CUSTOM holding SatGate's default drawing.\npub fn default_gate_env() -> GateEnvState {\n    let c = satverb_dsp::chain::default_env_curve();\n    (satgate_dsp::env_shapes::ENV_CUSTOM, c.pts().to_vec(), c.ext(), Vec::new())\n}\n\n/// The drawn envelope of a persisted state.\npub fn env_curve_of(g: &GateEnvState) -> Curve {\n    Curve::from_parts(&g.1, &g.2)\n}\n")
o.append("/// One plain (straight) curve per member.")
o.append("pub fn plain_curves() -> StripCurves {\n    vec![(vec![(-1.0, -1.0), (1.0, 1.0)], Vec::new()); MEMBERS]\n}\n")
o.append("/// The persisted curves as the engine takes them (missing = plain).")
o.append("pub fn curves_of(c: &StripCurves) -> [Curve; MEMBERS] {\n    std::array::from_fn(|i| c.get(i).map(|(p, e)| Curve::from_parts(p, e)).unwrap_or_else(Curve::linear))\n}\n")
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
o.append('    /// SOLO per slot column (bit i = slot i); saved with the project, not with presets, not automatable (spec 22.3).\n    #[persist = "solo"]\n    pub solo: Arc<AtomicI32>,')
o.append('    /// Name of the last loaded/saved preset (display only).\n    #[persist = "preset-name"]\n    pub preset_name: Arc<parking_lot::Mutex<String>>,')
o.append('    /// The GATE page\'s drawn envelope + its shape and bank (saved with the project and presets, not parameters).\n    #[persist = "gate-env"]\n    pub gate_env: Arc<parking_lot::Mutex<crate::params::GateEnvState>>,')
o.append('    /// The envelope editor\'s GRID: steps in the low byte (0 = off), the mode above it (0 LOCK, 1 SNAP, 2 FREE); UI-only.\n    #[persist = "gate-grid"]\n    pub gate_grid: Arc<AtomicI32>,')
o.append('    /// The strips\' drawn curves (their Custom shape), one per member (`chain::M_*`), as (points, `Curve::ext`); saved with the project and\n    /// presets, not parameters.\n    #[persist = "strip-curves"]\n    pub strip_curves: Arc<parking_lot::Mutex<crate::params::StripCurves>>,')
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
o.append("            solo: Arc::new(AtomicI32::new(0)),")
o.append("            custom_theme: Arc::new(parking_lot::Mutex::new(d.as_ref().map(|d| d.theme.clone()).unwrap_or_default())),")
o.append("            preset_name: Arc::new(parking_lot::Mutex::new(String::new())),")
o.append("            strip_curves: Arc::new(parking_lot::Mutex::new(crate::params::plain_curves())),")
o.append("            gate_env: Arc::new(parking_lot::Mutex::new(crate::params::default_gate_env())),")
o.append("            gate_grid: Arc::new(AtomicI32::new(8)),")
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
        d.set_curves(&curves_of(&self.strip_curves.lock()));
        d.env_curve = env_curve_of(&self.gate_env.lock());
    }
""")
o.append("""    /// Audio-thread snapshot: the curves only if their lock is free this block (else `last`, the ones seen before).
    pub fn to_dsp_rt(&self, last: &mut [Curve; MEMBERS], last_env: &mut Curve) -> ChainParams {
        let mut d = self.to_dsp_with();
        if let Some(g) = self.strip_curves.try_lock() {
            *last = curves_of(&g);
        }
        if let Some(g) = self.gate_env.try_lock() {
            *last_env = env_curve_of(&g);
        }
        d.set_curves(last);
        d.env_curve = *last_env;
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

CHOICES = {"slot_1": "&crate::params::MEMBERS", "slot_2": "&crate::params::MEMBERS", "slot_3": "&crate::params::MEMBERS",
           "gate_pos": "&crate::params::GATE_POS_NAMES", "os": "&crate::params::OS_NAMES",
           "frz_mode": "&crate::params::FRZ_MODES", "frz_sync": "&crate::params::SYNC_MODES", "frz_div": "&crate::params::DIV_NAMES",
           "gate_mode": "&crate::params::GATE_MODES", "gate_arp_sync": "&crate::params::SYNC_MODES", "gate_arp_div": "&crate::params::DIV_NAMES", "gate_src": "&crate::params::GATE_SOURCES", "gate_ch": "&crate::params::MIDI_CHANNELS",
           "dly_mode": "&crate::params::DLY_MODES", "dly_sync": "&crate::params::SYNC_MODES",
           "dly_div": "&crate::params::DIV_NAMES", "dly_div_r": "&crate::params::DIV_NAMES", "vap_fx_shape": "&crate::params::GRAIN_FX_SHAPES",
           "vap_scale": "&crate::params::SETS", "vap_oct": "&crate::grains::OCT_NAMES", "shm_scale": "&crate::params::SETS", "dly_sat_stage": "&[\"PRE\", \"POST\"]",
           "rso_sat_stage": "&[\"PRE\", \"POST\"]", "shm_sat_stage": "&crate::params::STAGES",
           "vap_shape": "&crate::params::GRAIN_SHAPES", "vap_fx": "&crate::params::VAP_FX", "shm_mode": "&crate::params::SHIMMER_MODES", "rso_track": "&crate::params::TRACK_NAMES",
           "rain_mode": "&crate::params::RAIN_MODES", "rain_color": "&crate::params::RAIN_COLORS", "bnc_sync": "&crate::params::SYNC_MODES",
           "bnc_div": "&crate::params::DIV_NAMES", "gdl_sync": "&crate::params::SYNC_MODES", "gdl_div": "&crate::params::DIV_NAMES",
           "gdl_stack": "&[\"OFF\", \"ON\"]", "gdl_ratio": "&crate::params::GDL_RATIOS"}
for pre, *_ in NEWTX:
    CHOICES[f"{pre}_sat_stage"] = "&[\"PRE\", \"POST\"]"
for pre in ["dly", "shm", "rso"] + [r[0] for r in REVERBS] + [t[0] for t in NEWTX]:
    CHOICES[f"{pre}_sat_shape"] = "&crate::params::STRIP_SHAPES"
    CHOICES[f"{pre}_sat_tile"] = "&crate::params::TILE_NAMES"
for pre, _ in REVERBS:
    CHOICES[f"{pre}_sat_stage"] = "&crate::params::STAGES"
    CHOICES[f"{pre}_mod_shape"] = "&crate::params::MOD_SHAPES"
    CHOICES[f"{pre}_mod_target"] = "&crate::params::MOD_TARGETS"
specgen.write_spec("satverb-dsp/src/spec.rs", "gen_vparams.py", P,
                   ["use crate::chain::ChainParams;", "use crate::delay::DelayParams;", "use crate::resonator::ResoParams;", "use crate::reverb::ReverbParams;",
                    "use crate::texture::{ShimmerParams, TextureParams, VaporParams};", "use crate::rain::RainParams;", "use crate::drops::DropParams;",
                    "use crate::bounce::BounceParams;", "use crate::graindelay::GrainDelayParams;"], "ChainParams", "", MAP,
                   doc="SatVerb pass 5: sixteen members in three slots (spec 21, 22).",
                   choices=CHOICES)
slots = [p[0] for p in P]
assert len(slots) == len(set(slots)), "slot used twice"
ids = [p[1] for p in P]
assert len(ids) == len(set(ids)), "id used twice"
print(len(P), "params")
