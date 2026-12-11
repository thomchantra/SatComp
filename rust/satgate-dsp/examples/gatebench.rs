//! SatGate engine timing: `cargo run --release -p satgate-dsp --example gatebench [IN.wav] [secs] [filter]`.
//! Median / p99 us per 512-sample block per configuration (factory presets + sat / comp / OS / ENV / MIDI-out variants), the
//! input looped for `secs` (default 10). Without IN.wav it synthesises a drum loop. MIDI-source configs get a note on every
//! 8th at 120 BPM. `filter` keeps the configs whose name contains it.
//! `XB_DUMP=dir gatebench ...` writes each config's output (f32 LE, interleaved) to dir/NN.f32 and `gatebench cmp dirA dirB`
//! compares two dumps (max abs / RMS difference), to prove an optimisation leaves the audio alone.

use satgate_dsp::params::*;
use satgate_dsp::preset::{factory, Preset};
use satgate_dsp::spec::{to_dsp, Values};
use satgate_dsp::{GateEngine, NoteEvent};
use std::time::Instant;

const BLOCK: usize = 512;
const SR: f64 = 48000.0;

fn read_wav(path: &str) -> (Vec<f32>, Vec<f32>) {
    let b = std::fs::read(path).expect("read the wav");
    let ch = u16::from_le_bytes([b[22], b[23]]) as usize;
    let fmt = u16::from_le_bytes([b[20], b[21]]);
    let bits = u16::from_le_bytes([b[34], b[35]]);
    let mut i = 12;
    while i + 8 <= b.len() {
        let sz = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        if &b[i..i + 4] == b"data" {
            let d = &b[i + 8..(i + 8 + sz).min(b.len())];
            let s: Vec<f32> = match (fmt, bits) {
                (3, 32) => d.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
                (_, 24) => d.chunks_exact(3).map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8388608.0).collect(),
                _ => d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect(),
            };
            let l = s.iter().step_by(ch).cloned().collect();
            let r = s.iter().skip(ch - 1).step_by(ch).cloned().collect();
            return (l, r);
        }
        i += 8 + sz + (sz & 1);
    }
    panic!("no data chunk");
}

/// Two bars at 120 BPM: a decaying sine kick on the beats, noise snare on 2 and 4, quiet noise hats on the 8ths.
fn demo() -> (Vec<f32>, Vec<f32>) {
    let n = (4.0 * SR) as usize;
    let beat = (0.5 * SR) as usize;
    let mut s = 1u64;
    let mut rnd = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 2.0
    };
    let mut l = vec![0.0f32; n];
    for i in 0..n {
        let b = i % beat;
        let t = b as f64 / SR;
        let mut x = 0.8 * (2.0 * std::f64::consts::PI * (50.0 + 80.0 * (-t * 30.0).exp()) * t).sin() * (-t * 12.0).exp();
        if (i / beat) % 2 == 1 {
            x += 0.4 * rnd() * (-t * 25.0).exp();
        }
        let h = i % (beat / 2);
        x += 0.08 * rnd() * (-(h as f64 / SR) * 120.0).exp();
        l[i] = x as f32;
    }
    (l.clone(), l)
}

fn params_of(p: &Preset) -> GateParams {
    let mut v = Values::default();
    for (slot, x) in p.writes() {
        v.set(slot, x);
    }
    to_dsp(&v, p.drawn())
}

fn configs() -> Vec<(String, GateParams)> {
    let mut c: Vec<(String, GateParams)> = Vec::new();
    for p in factory() {
        c.push((format!("preset {}", p.name), params_of(&p)));
    }
    let d = GateParams::default();
    c.push(("sat off".into(), GateParams { sat_on: false, ..d }));
    c.push(("drive 30 depth 0".into(), GateParams { drive: 30.0, ..d }));
    for (m, name) in MODES.iter().enumerate() {
        c.push((format!("drive 30 depth 60 {name}"), GateParams { drive: 30.0, depth: 60.0, mode: m as i32, ..d }));
    }
    for os in 1..3 {
        c.push((format!("drive 30 depth 60 MORPH x{}", 1 << os), GateParams { drive: 30.0, depth: 60.0, os, ..d }));
    }
    c.push(("comp 50".into(), GateParams { comp: 50.0, ..d }));
    c.push(("rms 10 + key filters".into(), GateParams { rms_ms: 10.0, sc_hp: 80.0, sc_lp: 3000.0, ..d }));
    c.push(("ENV one-shot".into(), GateParams { gate_op: OP_ENV, ..d }));
    c.push(("ENV cycle".into(), GateParams { gate_op: OP_ENV, env_mode: ENV_CYCLE, ..d }));
    c.push(("ARP".into(), GateParams { source: SRC_ARP, ..d }));
    c.push(("MIDI src".into(), GateParams { source: SRC_MIDI, ..d }));
    c.push(("out MIDI fixed".into(), GateParams { out_mode: OUT_MIDI, ..d }));
    c.push(("out BOTH mapped CC".into(), GateParams { out_mode: OUT_BOTH, map_mode: MAP_MAPPED, map_target: TGT_CC, ..d }));
    c.push(("mix 50 + out gain".into(), GateParams { mix: 50.0, out_gain: -3.0, ..d }));
    c.push(("vol>gate/sat 50".into(), GateParams { vol_gate: 50.0, vol_sat: 50.0, drive: 30.0, depth: 60.0, ..d }));
    c.push(("static, Drum_Cooker-ish".into(), GateParams { drive: 25.0, depth: 70.0, comp: 40.0, ..d }));
    c.push(("automate thresh, INIT".into(), d));
    c.push(("automate thresh, Drum_Cooker-ish".into(), GateParams { drive: 25.0, depth: 70.0, comp: 40.0, ..d }));
    // the gate closes fully between hits: the targets go idle and re-warm on every hit
    c.push(("sparse hits MORPH".into(), GateParams { thresh: -10.0, hold: 0.0, release: 20.0, drive: 30.0, depth: 60.0, ..d }));
    c.push(("sparse hits MORPH x4".into(), GateParams { thresh: -10.0, hold: 0.0, release: 20.0, drive: 30.0, depth: 60.0, os: 2, ..d }));
    c
}

fn cmp(a: &str, b: &str) {
    let mut names: Vec<_> = std::fs::read_dir(a).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
    names.sort();
    for n in names {
        let x = std::fs::read(std::path::Path::new(a).join(&n)).unwrap();
        let y = match std::fs::read(std::path::Path::new(b).join(&n)) {
            Ok(y) => y,
            Err(_) => continue,
        };
        let f = |v: &[u8]| v.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect::<Vec<_>>();
        let (x, y) = (f(&x), f(&y));
        let (mut mx, mut ss) = (0.0f64, 0.0f64);
        for (p, q) in x.iter().zip(y.iter()) {
            let d = (p - q).abs();
            mx = mx.max(d);
            ss += d * d;
        }
        let rms = (ss / x.len().max(1) as f64).sqrt();
        let db = |v: f64| if v > 0.0 { format!("{:7.1} dB", 20.0 * v.log10()) } else { "  exact   ".into() };
        println!("{:>8}  max {}  rms {}{}", n.to_string_lossy(), db(mx), db(rms), if x.len() != y.len() { "  (length differs)" } else { "" });
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s.as_str()) == Some("cmp") {
        cmp(&a[2], &a[3]);
        return;
    }
    let (il, ir) = match a.get(1).filter(|s| s.ends_with(".wav")) {
        Some(p) => read_wav(p),
        None => demo(),
    };
    let secs: f64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let filter = a.get(3).cloned().unwrap_or_default();
    let dump = std::env::var("XB_DUMP").ok();
    if let Some(d) = &dump {
        std::fs::create_dir_all(d).unwrap();
    }
    let blocks = ((secs * SR) as usize / BLOCK).max(1);
    let beat8 = (0.25 * SR) as usize;
    {
        // warm-up (caches, clocks), so the first config reads like the rest
        let mut e = GateEngine::new(SR);
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        for b in 0..2000 {
            for i in 0..BLOCK {
                l[i] = il[(b * BLOCK + i) % il.len()];
                r[i] = ir[(b * BLOCK + i) % ir.len()];
            }
            e.process(&mut l, &mut r, None, &[]);
        }
    }
    println!("{:<34} {:>9} {:>9} {:>9} {:>8}", "config", "median us", "p99 us", "max us", "% core");
    for (ci, (name, p)) in configs().into_iter().enumerate() {
        if !name.contains(&filter) {
            continue;
        }
        let mut e = GateEngine::new(SR);
        // XB_REF: the MODE's targets never rest, the reference for what resting them changes
        e.targets_always = std::env::var("XB_REF").is_ok();
        e.set_params(&p);
        e.set_tempo(120.0);
        let mut times = Vec::with_capacity(blocks);
        let mut out = Vec::new();
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        let mut ev = Vec::with_capacity(8);
        let mut pos = 0usize;
        for b in 0..blocks {
            for i in 0..BLOCK {
                l[i] = il[(pos + i) % il.len()];
                r[i] = ir[(pos + i) % ir.len()];
            }
            ev.clear();
            let t0 = b * BLOCK;
            for i in 0..BLOCK {
                let s = t0 + i;
                if s % beat8 == 0 {
                    ev.push(NoteEvent::On { at: i, note: 60, ch: 1, vel: 100 });
                } else if s % beat8 == beat8 / 2 {
                    ev.push(NoteEvent::Off { at: i, note: 60, ch: 1 });
                }
            }
            let mut p = p;
            if name.starts_with("automate") {
                // a parameter moving every block (host automation): set_params re-derives the whole engine
                p.thresh = -40.0 + (b % 64) as f64 * 0.1;
            }
            e.set_params(&p);
            e.set_transport(true, Some(t0 as f64 / SR * 2.0));
            let t = Instant::now();
            e.process(&mut l, &mut r, None, &ev);
            times.push(t.elapsed().as_nanos() as f64 * 1e-3);
            std::hint::black_box(&e.midi.out);
            if dump.is_some() {
                for i in 0..BLOCK {
                    out.extend_from_slice(&l[i].to_le_bytes());
                    out.extend_from_slice(&r[i].to_le_bytes());
                }
            }
            pos += BLOCK;
        }
        if let Some(d) = &dump {
            std::fs::write(std::path::Path::new(d).join(format!("{ci:02}.f32")), &out).unwrap();
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = times[times.len() / 2];
        let p99 = times[(times.len() * 99 / 100).min(times.len() - 1)];
        let mx = times[times.len() - 1];
        let pct = med / (BLOCK as f64 / SR * 1e6) * 100.0;
        println!("{:02} {:<31} {:>9.2} {:>9.2} {:>9.1} {:>7.3}%", ci, name, med, p99, mx, pct);
    }
}
