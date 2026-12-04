//! Listen + measure every algo: `cargo run --release -p satverb-dsp --example verbbench [IN.wav] [OUT_DIR]`.
//! Writes, per algo, NN_CAT-NAME_ir.wav (the impulse response, all wet) and NN_CAT-NAME_mix.wav (the input through the
//! algo's defaults, MIX 35 %), as 32-bit float WAVs in OUT_DIR (default target/verbbench). Without IN.wav it synthesises a
//! short loop (kick, snare, hats, a chord stab). Prints the CPU per 512-sample block, RT60 (from the IR, T30 doubled) and the
//! wet RMS against noise (to level the algos against each other).

use satverb_dsp::blocks::Rng;
use satverb_dsp::{algo_label, Engine, VerbParams, ALGOS};
use std::f64::consts::TAU;
use std::time::Instant;

fn read_wav(path: &str) -> (Vec<f64>, Vec<f64>, f64) {
    let b = std::fs::read(path).expect("read the wav");
    let ch = u16::from_le_bytes([b[22], b[23]]) as usize;
    let sr = u32::from_le_bytes(b[24..28].try_into().unwrap()) as f64;
    let fmt = u16::from_le_bytes([b[20], b[21]]);
    let bits = u16::from_le_bytes([b[34], b[35]]);
    let mut i = 12;
    while i + 8 <= b.len() {
        let sz = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        if &b[i..i + 4] == b"data" {
            let d = &b[i + 8..(i + 8 + sz).min(b.len())];
            let s: Vec<f64> = match (fmt, bits) {
                (3, 32) => d.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect(),
                (_, 24) => d.chunks_exact(3).map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f64 / 8388608.0).collect(),
                _ => d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0).collect(),
            };
            let l = s.iter().step_by(ch).cloned().collect();
            let r = s.iter().skip(ch - 1).step_by(ch).cloned().collect();
            return (l, r, sr);
        }
        i += 8 + sz + (sz & 1);
    }
    panic!("no data chunk");
}

fn write_wav(path: &std::path::Path, l: &[f64], r: &[f64], sr: f64) {
    let n = l.len();
    let mut b = Vec::with_capacity(44 + n * 8);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + n * 8) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&(sr as u32).to_le_bytes());
    b.extend_from_slice(&((sr as u32) * 8).to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&((n * 8) as u32).to_le_bytes());
    for i in 0..n {
        b.extend_from_slice(&(l[i] as f32).to_le_bytes());
        b.extend_from_slice(&(r[i] as f32).to_le_bytes());
    }
    std::fs::write(path, b).expect("write the wav");
}

/// Two bars at 120 BPM: kick on the beats, snare on 2 and 4, eighth hats, a chord stab at the start of bar 2.
fn demo(sr: f64) -> (Vec<f64>, Vec<f64>) {
    let beat = (0.5 * sr) as usize;
    let n = beat * 8;
    let mut l = vec![0.0; n];
    let mut rng = Rng::new(9);
    for b in 0..8 {
        let s = b * beat;
        for i in 0..(0.3 * sr) as usize {
            let t = i as f64 / sr;
            let f = 50.0 + 120.0 * (-t * 30.0).exp();
            l[s + i] += 0.8 * (TAU * f * t).sin() * (-t * 9.0).exp();
        }
        if b % 2 == 1 {
            for i in 0..(0.2 * sr) as usize {
                let t = i as f64 / sr;
                l[s + i] += 0.5 * rng.next() * (-t * 22.0).exp() + 0.3 * (TAU * 190.0 * t).sin() * (-t * 30.0).exp();
            }
        }
        for h in 0..2 {
            let s2 = s + h * beat / 2;
            for i in 0..(0.04 * sr) as usize {
                l[s2 + i] += 0.15 * rng.next() * (-(i as f64 / sr) * 120.0).exp();
            }
        }
    }
    for f in [261.6, 329.6, 392.0, 493.9] {
        for i in 0..(0.35 * sr) as usize {
            let t = i as f64 / sr;
            let s = 4 * beat + i;
            l[s] += 0.12 * ((TAU * f * t).sin() + 0.3 * (TAU * 2.0 * f * t).sin()) * (-t * 6.0).exp();
        }
    }
    let r = l.clone();
    (l, r)
}

fn rt60(ir: &[(f64, f64)], sr: f64) -> f64 {
    let e: Vec<f64> = ir.iter().map(|(a, b)| a * a + b * b).collect();
    let mut edc = vec![0.0; e.len()];
    let mut acc = 0.0;
    for i in (0..e.len()).rev() {
        acc += e[i];
        edc[i] = acc;
    }
    let total = edc[0].max(1e-30);
    let db = |i: usize| 10.0 * (edc[i] / total).max(1e-30).log10();
    let t5 = (0..e.len()).find(|&i| db(i) < -5.0);
    let t35 = (0..e.len()).find(|&i| db(i) < -35.0);
    match (t5, t35) {
        (Some(a), Some(b)) => 2.0 * (b - a) as f64 / sr,
        _ => f64::NAN,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (inl, inr, sr) = match args.first().filter(|a| a.ends_with(".wav")) {
        Some(p) => read_wav(p),
        None => {
            let (l, r) = demo(48000.0);
            (l, r, 48000.0)
        }
    };
    let out = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "target/verbbench".into()));
    std::fs::create_dir_all(&out).unwrap();
    println!("{:<12} {:>9} {:>7} {:>8} {:>9}", "algo", "us/512", "% RT", "RT60 s", "wet dB");
    for a in 0..ALGOS.len() {
        let name = format!("{:02}_{}", a, algo_label(a).replace(':', "-"));
        let base = VerbParams { algo: a, c: ALGOS[a].defaults, ..VerbParams::default() };
        // impulse response, all wet
        let mut e = Engine::new(sr);
        e.set(&VerbParams { mix: 1.0, ..base });
        let ir: Vec<(f64, f64)> = (0..(8.0 * sr) as usize)
            .map(|i| {
                let x = if i == 0 { 1.0 } else { 0.0 };
                let y = e.tick([x, x]);
                (y[0], y[1])
            })
            .collect();
        let (irl, irr): (Vec<f64>, Vec<f64>) = ir.iter().cloned().unzip();
        write_wav(&out.join(format!("{name}_ir.wav")), &irl, &irr, sr);
        // wet level against noise
        let mut e = Engine::new(sr);
        e.set(&VerbParams { mix: 1.0, ..base });
        let mut rng = Rng::new(5);
        let (mut ein, mut eout) = (0.0, 0.0);
        for i in 0..(4.0 * sr) as usize {
            let x = rng.next() * 0.25;
            let y = e.tick([x, x]);
            if i > (1.0 * sr) as usize {
                ein += 2.0 * x * x;
                eout += y[0] * y[0] + y[1] * y[1];
            }
        }
        // the demo through the defaults, with a tail, timed
        let mut e = Engine::new(sr);
        e.set(&base);
        let tail = (4.0 * sr) as usize;
        let mut l: Vec<f32> = inl.iter().map(|v| *v as f32).chain(std::iter::repeat(0.0).take(tail)).collect();
        let mut r: Vec<f32> = inr.iter().map(|v| *v as f32).chain(std::iter::repeat(0.0).take(tail)).collect();
        let t0 = Instant::now();
        for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            e.process(cl, cr);
        }
        let dt = t0.elapsed().as_secs_f64();
        let blocks = (l.len() as f64 / 512.0).ceil();
        let us = dt * 1e6 / blocks;
        let pct = dt / (l.len() as f64 / sr) * 100.0;
        let lw: Vec<f64> = l.iter().map(|v| *v as f64).collect();
        let rw: Vec<f64> = r.iter().map(|v| *v as f64).collect();
        write_wav(&out.join(format!("{name}_mix.wav")), &lw, &rw, sr);
        println!("{:<12} {:>9.1} {:>7.2} {:>8.2} {:>9.1}", algo_label(a), us, pct, rt60(&ir, sr), 10.0 * (eout / ein).log10());
    }
    // the whole D2 chain on (EQ both stages, the sat at each stage with x2 OS and the morph, the gate) on the heaviest algos
    for (st, label) in [(0u8, "PRE"), (1, "LOOP"), (2, "POST")] {
        for a in [satverb_dsp::ROOM, satverb_dsp::SHIMMER, satverb_dsp::METAL] {
            let mut p = VerbParams { algo: a, c: ALGOS[a].defaults, eq_on: true, sat_on: true, sat_stage: st, morph_depth: 0.6, gate_on: true, ..VerbParams::default() };
            p.eq_pre.bands[1].gain = 3.0;
            p.eq_loop.bands[2].gain = -4.0;
            p.sat_a.os = 1;
            p.sat_b.os = 1;
            let mut e = Engine::new(sr);
            e.set(&p);
            let mut l: Vec<f32> = inl.iter().map(|v| *v as f32).collect();
            let mut r: Vec<f32> = inr.iter().map(|v| *v as f32).collect();
            let t0 = Instant::now();
            for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                e.process(cl, cr);
            }
            let dt = t0.elapsed().as_secs_f64();
            println!("full chain, sat {label:<4} {:<10} {:>7.1} us/512 {:>6.2} % RT", algo_label(a), dt * 1e6 / (l.len() as f64 / 512.0), dt / (l.len() as f64 / sr) * 100.0);
        }
    }
    println!("wrote {}", out.display());
}
