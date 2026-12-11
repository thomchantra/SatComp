//! Render a WAV through the chain at a preset's settings, and time it (the A / B tool for sound-changing perf work).
//! `cargo run --release -p satverb-dsp --example presetrender -- PRESET.satverb IN.wav OUT.wav [BPM]`
//! Prints the render's % of one core (512-sample blocks, best of 3 passes over the first 30 s) and writes the full render.

use satverb_dsp::chain::Chain;
use satverb_dsp::preset::load_file;
use satverb_dsp::spec::{to_dsp, Values};
use satverb_dsp::wav::{read_wav, write_wav};
use std::path::Path;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: presetrender PRESET.satverb IN.wav OUT.wav [BPM]");
        std::process::exit(2);
    }
    let pr = load_file(Path::new(&a[1])).expect("preset");
    let bpm: f64 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(120.0);
    let mut v = Values::default();
    for (slot, x) in pr.writes() {
        v.set(slot, x);
    }
    let mut p = to_dsp(&v);
    p.set_curves(&pr.strip_curves());
    let (l, r, sr) = read_wav(&a[2]);
    let m = l.len().min(r.len());
    let (l, r): (Vec<f32>, Vec<f32>) = (l[..m].iter().map(|&x| x as f32).collect(), r[..m].iter().map(|&x| x as f32).collect());

    let run = |l: &mut [f32], r: &mut [f32]| {
        let mut c = Chain::new(sr);
        c.set_tempo(bpm);
        c.set(&p);
        let t = Instant::now();
        for (bl, br) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            c.process(bl, br);
        }
        t.elapsed().as_secs_f64()
    };

    let n = l.len().min((30.0 * sr) as usize);
    let best = (0..3)
        .map(|_| {
            let (mut tl, mut tr) = (l[..n].to_vec(), r[..n].to_vec());
            run(&mut tl, &mut tr)
        })
        .fold(f64::MAX, f64::min);
    println!("{}: {:.3} % of one core ({} s at {} Hz)", pr.name, 100.0 * best / (n as f64 / sr), n as f64 / sr, sr);

    let (mut ol, mut or) = (l.clone(), r.clone());
    run(&mut ol, &mut or);
    write_wav(Path::new(&a[3]), &ol, &or, sr);
}
