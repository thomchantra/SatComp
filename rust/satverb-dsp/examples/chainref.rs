//! D4 chain: CPU per configuration and saw-chord renders of a few chains (spec 19.10 / 19.11).
//! `cargo run --release -p satverb-dsp --example chainref -- [IN.wav] [OUT_DIR] [START_S] [LEN_S]`
//! Without IN.wav it only times the chains (10 s of noise each, 512-sample blocks, % of one core at 48 kHz).

use satverb_dsp::blocks::Rng;
use satverb_dsp::chain::{GTE, Chain, ChainParams, DLY, RVB, TXT};
use satverb_dsp::delay::{DelayParams, DUAL};
use satverb_dsp::reverb::{ReverbParams, CLOUD, VAST};
use satverb_dsp::strip::{StripParams, LOOP, PRE};
use satverb_dsp::texture::{ShimmerParams, TextureParams, VaporParams, RESONATOR, SHIMMER, VAPORIZE};
use satverb_dsp::wav::{read_wav, write_wav};
use std::time::Instant;

fn chains() -> Vec<(&'static str, ChainParams)> {
    let off = ChainParams {
        delay: DelayParams { on: false, ..DelayParams::default() },
        reverb: ReverbParams { on: false, ..ReverbParams::default() },
        texture: TextureParams { on: false, ..TextureParams::default() },
        mix: 1.0,
        ..ChainParams::default()
    };
    let vast = ReverbParams { on: true, algo: VAST, diffusion: 0.95, feedback: 0.7, size: 0.8, ..ReverbParams::default() };
    let hot = StripParams { on: true, shape: 0, drive: 0.5, stage: PRE, ..StripParams::default() };
    vec![
        ("init", ChainParams::default()),
        ("dly_echo", ChainParams { delay: DelayParams { on: true, mix: 1.0, ..DelayParams::default() }, ..off }),
        ("dly_dual_sat", ChainParams { delay: DelayParams { on: true, mode: DUAL, mix: 1.0, sat: hot, ..DelayParams::default() }, ..off }),
        ("rvb_cloud", ChainParams { reverb: ReverbParams { on: true, algo: CLOUD, ..ReverbParams::default() }, ..off }),
        ("rvb_vast", ChainParams { reverb: vast, ..off }),
        ("rvb_vast_loopsat_os2", ChainParams { reverb: ReverbParams { sat: StripParams { stage: LOOP, ..hot }, ..vast }, os: 1, ..off }),
        ("txt_vaporize", ChainParams { texture: TextureParams { on: true, algo: VAPORIZE, mix: 1.0, ..TextureParams::default() }, ..off }),
        ("txt_shimmer", ChainParams { texture: TextureParams { on: true, algo: SHIMMER, mix: 1.0, ..TextureParams::default() }, ..off }),
        ("txt_resonator", ChainParams { texture: TextureParams { on: true, algo: RESONATOR, mix: 1.0, ..TextureParams::default() }, ..off }),
        (
            "vaporize_into_vast",
            ChainParams {
                order: [TXT, RVB, DLY, GTE],
                texture: TextureParams { on: true, algo: VAPORIZE, mix: 0.7, vapor: VaporParams { sem_rand: 0.5, rev: 0.3, ..VaporParams::default() }, ..TextureParams::default() },
                reverb: vast,
                ..off
            },
        ),
        (
            "shimmer_into_vast",
            ChainParams {
                order: [TXT, RVB, DLY, GTE],
                texture: TextureParams { on: true, algo: SHIMMER, mix: 0.6, shimmer: ShimmerParams { feedback: 0.8, ..ShimmerParams::default() }, ..TextureParams::default() },
                reverb: vast,
                ..off
            },
        ),
        (
            "dual_into_vast_into_shimmer",
            ChainParams {
                order: [DLY, RVB, TXT, GTE],
                delay: DelayParams { on: true, mode: DUAL, mix: 0.5, ..DelayParams::default() },
                reverb: vast,
                texture: TextureParams { on: true, algo: SHIMMER, mix: 0.4, ..TextureParams::default() },
                ..off
            },
        ),
        (
            "all_three_heavy",
            ChainParams {
                delay: DelayParams { on: true, sat: hot, ..DelayParams::default() },
                reverb: ReverbParams { sat: StripParams { stage: LOOP, ..hot }, ..vast },
                texture: TextureParams { on: true, algo: VAPORIZE, vapor: VaporParams { density: 1.0, length: 0.8, fx: 1, ..VaporParams::default() }, ..TextureParams::default() },
                os: 2,
                ..off
            },
        ),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sr = 48000.0;
    println!("{:<28} {:>9} {:>8}", "chain", "us/512", "% core");
    let mut r = Rng::new(1);
    let noise: Vec<f32> = (0..(10.0 * sr) as usize).map(|_| (r.next() * 0.3) as f32).collect();
    for (name, p) in chains() {
        let mut c = Chain::new(sr);
        c.set(&p);
        let (mut l, mut rr) = (noise.clone(), noise.clone());
        let t0 = Instant::now();
        for (a, b) in l.chunks_mut(512).zip(rr.chunks_mut(512)) {
            c.process(a, b);
        }
        let dt = t0.elapsed().as_secs_f64();
        println!("{:<28} {:>9.1} {:>8.2}", name, dt * 1e6 / (l.len() as f64 / 512.0), dt / 10.0 * 100.0);
    }
    let Some(input) = args.first() else { return };
    let out = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "target/chainref".into()));
    let start: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let len: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(45.0);
    let (inl, inr, isr) = read_wav(input);
    let a0 = ((start * isr) as usize).min(inl.len());
    let a1 = (a0 + (len * isr) as usize).min(inl.len());
    std::fs::create_dir_all(&out).unwrap();
    for (name, p) in chains() {
        let mut c = Chain::new(isr);
        c.set(&ChainParams { mix: 1.0, ..p });
        let mut l: Vec<f32> = inl[a0..a1].iter().map(|v| *v as f32).collect();
        let mut rr: Vec<f32> = inr[a0..a1].iter().map(|v| *v as f32).collect();
        for (a, b) in l.chunks_mut(512).zip(rr.chunks_mut(512)) {
            c.process(a, b);
        }
        write_wav(&out.join(format!("{name}.wav")), &l, &rr, isr);
    }
    println!("wrote {}", out.display());
}
