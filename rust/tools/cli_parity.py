#!/usr/bin/env python3
"""CLI parity: the satcomp CLI against the CLAP builds, sample for sample (docs/CLI.md, "Parity with the plug-ins").

Run from rust/ after `cargo build --release -p satcomp-cli`, `cargo xtask bundle <plug-in> --release` for each plug-in and
`cargo build --release` in tools/plugbench:

    python3 tools/cli_parity.py                       the suite below (every plug-in at defaults and with heavy settings)
    python3 tools/cli_parity.py satlim ceiling=-1 os=3   one case: plain values, as `satcomp params` lists the ids

Each case renders the drum loop through the CLI (plain values, real units) and through `plugbench render` on the CLAP bundle
(the same values sent normalised, as a host sends them, flushed before activation like a project load), both at 512-sample
blocks in 32-bit float, and requires every sample to be bit-identical. Exit 1 on any difference.
"""
import json
import math
import os
import struct
import subprocess
import sys
import tempfile

R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLI = os.path.join(R, "target/release/satcomp")
PB = os.path.join(R, "tools/plugbench/target/release/plugbench")
WAV = os.environ.get("PARITY_WAV", os.path.join(R, "../wavtest/cw_amen09_175.wav"))

SUITE = [
    ["satcomp"], ["satxcomp"], ["satlim"], ["satdiff"], ["sateq"], ["satfilt"],
    ["satcomp", "thresh=-18", "ratio=4.5", "attack=12", "release=150", "drive=30", "os=2", "asym=60", "comp_mode=2", "lookahead=1.5"],
    ["satxcomp", "x1=150", "x2=1200", "lo_thresh=-20", "mh_drive=40", "os=1", "eq2_on=1", "eq2_gain=3.5", "lim_on=0"],
    ["satlim", "drive=25", "os=3", "threshold=-6", "ceiling=-1", "rel_auto=0", "release=37", "clip_type=2", "knee=-9", "lookahead=0"],
    ["satlim", "ceiling=-1.04", "drive=33.33", "release=81.6", "rel_auto=0"],  # off the step grid
    ["satdiff", "drive=55", "shape=4", "os=2", "fx_on=1", "fx_type=1", "fx_freq=800", "morph_depth=40", "ab=1", "drive_b=70"],
    ["sateq", "s1_b1_on=1", "s1_b1_gain=4.5", "s1_b4_on=1", "s1_b4_sat_on=1", "s1_b4_drive=60", "s1_b4_gain=-3", "s1_b2_on=1", "s1_b2_dyn_on=1", "s1_b2_thres=-24", "os=1", "s2_b7_on=1", "s2_b7_gain=2"],
    ["satfilt", "family=1", "cutoff=800", "res=55", "slope=2", "sat_on=1", "sat_drive=33.3", "os=2", "lfo_on=1", "lfo_hz=2.5", "lfo_depth=40", "route=1", "b_family=4", "b_cutoff=2400"],
    # draft 4 stage 2: EQ, sat out, SAT MIX, phase rotator, wrap
    ["satfilt", "eq_module_bypass=0", "pre_b2_gain=4.5", "pre_tilt=2", "post_b3_gain=-3", "stage=1", "sat_drive=33.3", "sat_hp=150", "sat_lp=8000", "sat_mix=70", "rot=45", "tile=1"],
    # draft 4 stage 3: colour FX per scene (diffusor before A's filter, ringmod after B's), HP / LP on every type
    ["satfilt", "fx_on=1", "fx_stages=40", "fx_hp=200", "fx_lp=7000", "fx_mix=80", "route=1", "b_fx_on=1", "b_fx_type=3", "b_fx_pos=1", "b_fx_freq=440", "b_fx_depth=70"],
    # draft 4 stage 4: modulators (slot 1 POS + ROUND on cutoff, slot 2 RES, slot 3 PINGPONG (its own switch) on DRIVE, slot 4 SMOOTH on COLOR MIX)
    ["satfilt", "lfo_on=1", "lfo_depth=30", "m1_dir=2", "m1_round=40", "m2_on=1", "m2_dest=1", "m2_depth=40", "m2_hz=3", "m2_shape=1",
     "m3_on=1", "m3_dest=4", "m3_depth=30", "m3_pp=1", "m3_shape=3", "sat_drive=16.7", "fx_on=1", "fx_type=1", "m4_on=1", "m4_dest=8", "m4_shape=7", "m4_depth=50"],
    # draft 4 stage 5: detectors on the scene's input (FREE = follower on RES, SYNC = retriggered saw on cutoff, ENVELOPE on DRIVE)
    # and SC EXT with no key (the aux bus fed silence, as a host feeds an unrouted sidechain)
    ["satfilt", "lfo_on=1", "m1_src=2", "lfo_depth=40", "m1_dir=2", "m1_thres=-24", "m2_on=1", "m2_src=2", "m2_dest=1", "m2_depth=50",
     "m2_thres=-30", "m2_ratio=8", "m3_on=1", "m3_src=2", "m3_cycle=2", "m3_dest=4", "m3_depth=40", "m3_shape=4", "m3_hz=4", "m3_thres=-18",
     "m4_on=1", "m4_src=3", "m4_dest=5", "m4_depth=60", "sat_drive=16.7"],
    ["satgate"],
    # SatVerb: DELAY (synced) > VAST > SHIMMER with OS, a sat strip, OUT COMP and the OUT filters
    ["satverb"],
    ["satverb", "dly_on=1", "dly_sync=1", "slot_2=6", "slot_3=8", "os=1", "dly_sat_on=1", "dly_sat_drive=40", "mix=60", "comp=40",
     "out_hp=120", "out_lp=9000", "mono_sub=150"],
    # GRAIN DELAY > RESONATOR > RAIN, the ARP gate before slot 2 (FREE: plugbench sends no transport, SYNC follows the beat)
    ["satverb", "slot_1=13", "slot_2=9", "slot_3=14", "gate_on=1", "gate_src=3", "gate_pos=1", "gate_arp_sync=0", "in_gain=3"],
    # BOUNCE > TILE > WATERDROP, DUCK on an unkeyed EXT key, OUT filter on the side
    ["satverb", "slot_1=12", "slot_2=11", "slot_3=15", "gate_on=1", "gate_src=1", "gate_mode=1", "out_flt_mode=2"],
]


def floats(path):
    d = open(path, "rb").read()
    i = d.find(b"data")
    n = struct.unpack("<I", d[i + 4:i + 8])[0]
    return struct.unpack(f"<{n // 4}f", d[i + 8:i + 8 + n])


def case(plug, sets, tmp):
    spec = {p["id"]: p for p in json.loads(subprocess.check_output([CLI, "params", plug, "--json"]))["parameters"] if "min" in p}
    pb = []
    for kv in sets:
        k, v = kv.split("=")
        p = spec[k]
        pb.append(f'{p["name"]}={(float(v) - p["min"]) / (p["max"] - p["min"])!r}')
    a, b = os.path.join(tmp, "cli.wav"), os.path.join(tmp, "clap.wav")
    r1 = subprocess.run([CLI, "-i", WAV, "-fx", plug] + sets + ["-o", a, "--bits", "32f", "-y"], capture_output=True, text=True)
    r2 = subprocess.run([PB, "render", os.path.join(R, f"target/bundled/{plug}.clap"), WAV, b] + pb, capture_output=True, text=True)
    label = " ".join(sets) or "defaults"
    if r1.returncode or r2.returncode:
        print(f"FAIL  {plug} [{label}]: cli {r1.returncode} {r1.stderr.strip()} | clap {r2.returncode} {r2.stderr.strip()[-200:]}")
        return False
    x, y = floats(a), floats(b)
    if len(x) != len(y):
        print(f"FAIL  {plug} [{label}]: {len(x)} vs {len(y)} samples")
        return False
    same = sum(1 for p, q in zip(x, y) if struct.pack("<f", p) == struct.pack("<f", q))
    diff = max((abs(p - q) for p, q in zip(x, y)), default=0.0)
    ok = same == len(x)
    print(f"{'ok   ' if ok else 'FAIL '} {plug} [{label}]" + ("" if ok else f": {same}/{len(x)} equal, max diff {20 * math.log10(diff):.1f} dB"))
    return ok


def main():
    cases = [sys.argv[1:]] if len(sys.argv) > 1 else SUITE
    with tempfile.TemporaryDirectory() as tmp:
        bad = sum(0 if case(c[0], c[1:], tmp) else 1 for c in cases)
    print(f"\n{len(cases) - bad} / {len(cases)} bit-identical")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
