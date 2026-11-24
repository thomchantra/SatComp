//! Saturation-stage audit for SatEQ: `cargo run --release -p sateq-dsp --example satstage [wav_out_dir]`.
//! Prints markdown tables comparing OFF / PRE / POST / DELTA for one band, and optionally writes a synthetic drum + bass
//! loop through each arrangement as 32-bit float WAVs.

use sateq_dsp::analysis::*;
use sateq_dsp::band::*;
use satcomp_dsp::shapers::SHAPER_NAMES;
use std::f64::consts::PI;

const SR: f64 = 48000.0;
const N: usize = 1 << 16;
const WARM: usize = 1 << 14;

fn run(st: Stage, x: &[f64], mut cfg: BandCfg) -> Vec<f64> {
    cfg.stage = st;
    render(cfg, SR, x)
}

fn tones(fs: &[(f64, f64)]) -> Vec<f64> {
    let mut x = vec![0.0; N + WARM];
    for &(f, db) in fs {
        x = add(&x, &sine(bin_freq(f, N, SR), db, N + WARM, SR));
    }
    x
}

fn bin(f: f64) -> f64 {
    bin_freq(f, N, SR)
}

fn row(label: &str, v: &[f64]) {
    print!("| {label} |");
    for x in v {
        print!(" {x:6.1} |");
    }
    println!();
}

fn header(first: &str, cols: &[&str]) {
    print!("| {first} |");
    for c in cols {
        print!(" {c} |");
    }
    println!();
    print!("|---|");
    for _ in cols {
        print!("---:|");
    }
    println!();
}

/// 1. A band at 100 Hz boosting a two-tone signal: where does the distortion land?
fn scenario_two_tone(shape: i32, gain: f64) {
    let (f1, f2) = (bin(100.0), bin(1000.0));
    let x = tones(&[(f1, -18.0), (f2, -18.0)]);
    println!("\n### Two tones 100 Hz + 1 kHz at -18 dBFS, bell 100 Hz {gain:+} dB Q1, {} drive 20 %, x4\n", SHAPER_NAMES[shape as usize]);
    println!("dBFS. 100 / 1k are the carriers. 2f1, 3f1 sit inside the band; 2f2, 3f2 are the 1 kHz tone's harmonics; IMD = 1k +- 100 Hz.\n");
    header("stage", &["100", "1k", "2f1", "3f1", "2f2", "3f2", "900", "1100", "800", "1200"]);
    for st in STAGES {
        let s = Spec::new(&run(st, &x, BandCfg { kind: 4, freq: 100.0, gain, q: 1.0, shape, ..BandCfg::default() }), N, SR);
        let v: Vec<f64> = [f1, f2, 2.0 * f1, 3.0 * f1, 2.0 * f2, 3.0 * f2, f2 - f1, f2 + f1, f2 - 2.0 * f1, f2 + 2.0 * f1].iter().map(|f| s.db_at(*f)).collect();
        row(st.name(), &v);
    }
}

/// 2. Does the distortion follow the band gain? 3rd harmonic of a 100 Hz tone, dBc, for several gains.
fn scenario_gain_tracking(shape: i32) {
    let f1 = bin(100.0);
    let x = tones(&[(f1, -18.0)]);
    println!("\n### Gain tracking: 100 Hz at -18 dBFS, bell 100 Hz Q1, {} drive 20 %. 3f1 level in dBc vs the fundamental\n", SHAPER_NAMES[shape as usize]);
    let gains = [-12.0, -6.0, 0.0, 6.0, 12.0];
    header("stage", &["-12 dB", "-6 dB", "0 dB", "+6 dB", "+12 dB"]);
    for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH] {
        let v: Vec<f64> = gains
            .iter()
            .map(|g| {
                let s = Spec::new(&run(st, &x, BandCfg { kind: 4, freq: 100.0, gain: *g, q: 1.0, shape, ..BandCfg::default() }), N, SR);
                s.db_at(3.0 * f1) - s.db_at(f1)
            })
            .collect();
        row(st.name(), &v);
    }
}

/// 3. A cut with a loud neighbour: is the carve filled back in by harmonics?
fn scenario_cut_refill(shape: i32) {
    let (f1, f2, f3) = (bin(100.0), bin(200.0), bin(1000.0));
    let x = tones(&[(f1, -12.0), (f2, -12.0), (f3, -24.0)]);
    println!("\n### Cut refill: 100 Hz + 200 Hz at -12, 1 kHz at -24 dBFS; bell 200 Hz -12 dB Q1.4, {} drive 20 %\n", SHAPER_NAMES[shape as usize]);
    println!("200 Hz output level and what the cut achieved (vs the unsaturated band: 0 = same cut depth, + = refilled).\n");
    header("stage", &["200 Hz dBFS", "vs OFF", "100 Hz", "300 Hz"]);
    let cfg = BandCfg { kind: 4, freq: 200.0, gain: -12.0, q: 1.4, shape, ..BandCfg::default() };
    let off = Spec::new(&run(Stage::Off, &x, cfg), N, SR).db_at(f2);
    for st in STAGES {
        let s = Spec::new(&run(st, &x, cfg), N, SR);
        row(st.name(), &[s.db_at(f2), s.db_at(f2) - off, s.db_at(f1), s.db_at(3.0 * f1)]);
    }
}

/// 4. Level: RMS change of band-limited noise against the unsaturated band.
fn scenario_level(shape: i32) {
    let mut n = noise(N + WARM, 7);
    // gentle pink-ish tilt: one-pole low-pass blended in
    let mut z = 0.0;
    for v in n.iter_mut() {
        z += (*v - z) * 0.08;
        *v = (0.35 * *v + 1.2 * z) * 0.5;
    }
    println!("\n### Level: pink-ish noise (RMS {:.1} dBFS), {} drive 20 %. Output RMS change vs OFF, dB\n", rms_db(&n[WARM..]), SHAPER_NAMES[shape as usize]);
    header("band", &["PRE", "POST", "DELTA", "DELTA-H"]);
    for (name, gain) in [("bell 100 Hz -9", -9.0), ("bell 100 Hz 0", 0.0), ("bell 100 Hz +9", 9.0), ("bell 100 Hz +15", 15.0)] {
        let cfg = BandCfg { kind: 4, freq: 100.0, gain, q: 1.0, shape, ..BandCfg::default() };
        let off = rms_db(&run(Stage::Off, &n, cfg)[WARM..]);
        let v: Vec<f64> = [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH].iter().map(|st| rms_db(&run(*st, &n, cfg)[WARM..]) - off).collect();
        row(name, &v);
    }
}

/// 5. Types without a gain: what does DELTA do there? Tones at 100 Hz and 1 kHz, harmonics of both.
fn scenario_gainless(shape: i32) {
    let (f1, f2) = (bin(100.0), bin(1000.0));
    let x = tones(&[(f1, -18.0), (f2, -18.0)]);
    println!("\n### Gainless types in DELTA vs POST: 100 Hz + 1 kHz at -18 dBFS, {} drive 20 %. dBFS\n", SHAPER_NAMES[shape as usize]);
    header("band / stage", &["100", "1k", "2f1", "3f1", "2f2", "3f2"]);
    let types = [("HPF 100", 0u8, 100.0), ("LPF 1k", 1, 1000.0), ("bandpass 1k Q2", 6, 1000.0), ("notch 1k Q2", 7, 1000.0)];
    for (name, kind, f) in types {
        let q = if kind >= 6 { 2.0 } else { 0.707 };
        for st in [Stage::Off, Stage::Post, Stage::Delta, Stage::DeltaH] {
            let s = Spec::new(&run(st, &x, BandCfg { kind, freq: f, gain: 0.0, q, shape, ..BandCfg::default() }), N, SR);
            let v: Vec<f64> = [f1, f2, 2.0 * f1, 3.0 * f1, 2.0 * f2, 3.0 * f2].iter().map(|f| s.db_at(*f)).collect();
            row(&format!("{name} {}", st.name()), &v);
        }
    }
}

// --- synthetic loop for listening -------------------------------------------------------------------------------------

fn loop_signal() -> Vec<f64> {
    let len = (SR * 4.0) as usize;
    let mut x = vec![0.0; len];
    let noise = noise(len, 3);
    let beat = (SR * 0.5) as usize;
    for b in 0..8 {
        let t0 = b * beat;
        // kick on 1 and 3 of each bar, snare on 2 and 4, hat on every beat
        if b % 2 == 0 {
            let mut ph = 0.0;
            for k in 0..(SR * 0.35) as usize {
                let t = k as f64 / SR;
                ph += 2.0 * PI * (45.0 + 110.0 * (-t * 28.0).exp()) / SR;
                if t0 + k < len {
                    x[t0 + k] += 0.8 * ph.sin() * (-t * 9.0).exp();
                }
            }
        } else {
            for k in 0..(SR * 0.2) as usize {
                let t = k as f64 / SR;
                if t0 + k < len {
                    x[t0 + k] += 0.45 * noise[t0 + k] * (-t * 22.0).exp() + 0.3 * (2.0 * PI * 190.0 * t).sin() * (-t * 30.0).exp();
                }
            }
        }
        for k in 0..(SR * 0.04) as usize {
            let t = k as f64 / SR;
            let i = t0 + beat / 2 + k;
            if i < len {
                x[i] += 0.12 * noise[i] * (-t * 120.0).exp();
            }
        }
    }
    // a sustained bass line (A1 .. E1), enough harmonics to be audible through the saturators
    let notes = [55.0, 55.0, 65.4, 82.4];
    for (i, f) in notes.iter().enumerate() {
        for k in 0..(SR * 1.0) as usize {
            let t = k as f64 / SR;
            let env = (1.0 - (-t * 80.0).exp()) * (-t * 1.5).exp();
            let idx = i * (SR as usize) + k;
            if idx < len {
                x[idx] += 0.35 * env * ((2.0 * PI * f * t).sin() + 0.4 * (4.0 * PI * f * t).sin() + 0.15 * (6.0 * PI * f * t).sin());
            }
        }
    }
    x
}

fn write_wav(path: &str, l: &[f64]) {
    let n = l.len() * 8;
    let mut o = Vec::with_capacity(44 + n);
    o.extend(b"RIFF");
    o.extend(((36 + n) as u32).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(3u16.to_le_bytes());
    o.extend(2u16.to_le_bytes());
    o.extend((SR as u32).to_le_bytes());
    o.extend((SR as u32 * 8).to_le_bytes());
    o.extend(8u16.to_le_bytes());
    o.extend(32u16.to_le_bytes());
    o.extend(b"data");
    o.extend((n as u32).to_le_bytes());
    for v in l {
        o.extend((*v as f32).to_le_bytes());
        o.extend((*v as f32).to_le_bytes());
    }
    std::fs::write(path, o).unwrap();
}

fn main() {
    println!("# SatEQ saturation-stage audit\n");
    println!("One band, SatComp saturator (small-signal gain compensated), 48 kHz, os x4. PRE = sat > filter, POST = filter > sat, DELTA = band contribution shaped and added back.");
    for shape in [1, 0] {
        scenario_two_tone(shape, 9.0);
    }
    scenario_gain_tracking(1);
    scenario_gain_tracking(0);
    scenario_cut_refill(1);
    scenario_cut_refill(0);
    scenario_level(1);
    scenario_gainless(1);

    bench();

    if let Some(dir) = std::env::args().nth(1) {
        std::fs::create_dir_all(&dir).unwrap();
        let x = loop_signal();
        // a low shelf and a bell as two listening cases; every render is RMS-matched to the OFF render (the comparison is about
        // character, not level), then all four share one gain so the loudest peak stays under -0.5 dBFS
        for (name, cfg) in [
            ("lowshelf120_p9", BandCfg { kind: 2, freq: 120.0, gain: 9.0, q: 0.7, shape: 0, drive: 35.0, ..BandCfg::default() }),
            ("bell3k_p8", BandCfg { kind: 4, freq: 3000.0, gain: 8.0, q: 1.0, shape: 0, drive: 35.0, ..BandCfg::default() }),
        ] {
            let off = rms_db(&run(Stage::Off, &x, cfg));
            let mut outs: Vec<Vec<f64>> = STAGES
                .iter()
                .map(|st| {
                    let y = run(*st, &x, cfg);
                    let g = db_amp(off - rms_db(&y));
                    y.iter().map(|v| v * g).collect()
                })
                .collect();
            let pk = outs.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
            let g = (0.94 / pk).min(1.0);
            for (st, y) in STAGES.iter().zip(outs.iter_mut()) {
                y.iter_mut().for_each(|v| *v *= g);
                write_wav(&format!("{dir}/{name}_{}.wav", st.name().to_lowercase()), y);
            }
        }
        println!("\nWAVs written to {dir}");
    }
}

/// CPU: 14 bands (7 per set x 2 sets), every saturator on, per oversampling setting. Mono-linked stereo, one thread.
fn bench() {
    println!("\n### CPU: 14 bands with saturation on (bell, Tube, drive 30 %), stereo, 48 kHz, single core. % of one core (lower is better)\n");
    header("stage", &["x1", "x2", "x4"]);
    let x = noise(48000 * 10, 11);
    for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH] {
        let mut v = Vec::new();
        for os in 0..3 {
            let mut bands: Vec<Band> = (0..14)
                .map(|i| Band::new(SR, BandCfg { kind: 4, freq: 80.0 * 1.5f64.powi(i % 7), gain: 4.0, q: 1.0, stage: st, shape: 0, drive: 30.0, os, ..BandCfg::default() }))
                .collect();
            let t = std::time::Instant::now();
            let mut acc = 0.0;
            for blk in x.chunks(512) {
                bands.iter_mut().for_each(|b| b.begin_block(blk.len()));
                for &s in blk {
                    let mut y = [s * 0.2, s * 0.2];
                    for b in bands.iter_mut() {
                        y = b.tick(y, y);
                    }
                    acc += y[0];
                }
            }
            std::hint::black_box(acc);
            v.push(t.elapsed().as_secs_f64() / 10.0 * 100.0);
        }
        row(st.name(), &v);
    }
}
