//! D4 chain: CPU per configuration and saw-chord renders of a few chains (spec 19.10 / 19.11).
//! `cargo run --release -p satverb-dsp --example chainref -- [IN.wav] [OUT_DIR] [START_S] [LEN_S]`
//! Without IN.wav it only times the chains (10 s of noise each, 512-sample blocks, % of one core at 48 kHz).

use satverb_dsp::blocks::Rng;
use satverb_dsp::chain::{Chain, ChainParams, M_CLOUD, M_DLY, M_PLATE, M_RSO, M_SHM, M_TANK, M_VAP, M_VAST};
use satverb_dsp::delay::{DelayParams, DUAL};
use satverb_dsp::reverb::{CLOUD, PLATE, TANK, VAST};
use satverb_dsp::strip::{StripParams, LOOP, PRE};
use satverb_dsp::texture::{RESONATOR, SHIMMER, VAPORIZE};
use satverb_dsp::wav::{read_wav, write_wav};
use std::time::Instant;

/// Every member off, all wet, the slots given; then `f` turns on and sets what the chain plays.
fn cfg(slots: [u8; 3], f: impl FnOnce(&mut ChainParams)) -> ChainParams {
    let mut p = ChainParams { slots, mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    f(&mut p);
    p
}

fn chains() -> Vec<(&'static str, ChainParams)> {
    let hot = StripParams { on: true, shape: 0, drive: 0.5, stage: PRE, ..StripParams::default() };
    let std3 = [M_DLY, M_CLOUD, M_VAP];
    let vast = |p: &mut ChainParams| {
        let r = &mut p.reverbs[VAST as usize];
        (r.on, r.diffusion, r.feedback, r.size) = (true, 0.95, 0.7, 0.8);
    };
    vec![
        ("init", ChainParams::default()),
        ("dly_echo", cfg(std3, |p| (p.delay.on, p.delay.mix) = (true, 1.0))),
        ("dly_dual_sat", cfg(std3, |p| p.delay = DelayParams { on: true, mode: DUAL, mix: 1.0, sat: hot, ..DelayParams::default() })),
        ("rvb_cloud", cfg(std3, |p| p.reverbs[CLOUD as usize].on = true)),
        ("rvb_vast", cfg([M_DLY, M_VAST, M_VAP], vast)),
        ("rvb_vast_loopsat_os2", cfg([M_DLY, M_VAST, M_VAP], |p| {
            vast(p);
            p.reverbs[VAST as usize].sat = StripParams { stage: LOOP, ..hot };
            p.os = 1;
        })),
        ("txt_vaporize", cfg(std3, |p| (p.textures[VAPORIZE as usize].on, p.textures[VAPORIZE as usize].mix) = (true, 1.0))),
        ("txt_shimmer", cfg([M_DLY, M_CLOUD, M_SHM], |p| (p.textures[SHIMMER as usize].on, p.textures[SHIMMER as usize].mix) = (true, 1.0))),
        ("txt_resonator", cfg([M_DLY, M_CLOUD, M_RSO], |p| (p.textures[RESONATOR as usize].on, p.textures[RESONATOR as usize].mix) = (true, 1.0))),
        ("rso_track_audio", cfg([M_DLY, M_CLOUD, M_RSO], |p| {
            let t = &mut p.textures[RESONATOR as usize];
            (t.on, t.mix, t.reso.track) = (true, 1.0, satverb_dsp::resonator::TRACK_AUDIO);
        })),
        ("vaporize_into_vast", cfg([M_VAP, M_VAST, M_DLY], |p| {
            vast(p);
            let t = &mut p.textures[VAPORIZE as usize];
            (t.on, t.mix, t.vapor.sem_rand, t.vapor.rev) = (true, 0.7, 0.5, 0.3);
        })),
        ("shimmer_into_vast", cfg([M_SHM, M_VAST, M_DLY], |p| {
            vast(p);
            let t = &mut p.textures[SHIMMER as usize];
            (t.on, t.mix, t.shimmer.feedback) = (true, 0.6, 0.8);
        })),
        ("dual_into_vast_into_shimmer", cfg([M_DLY, M_VAST, M_SHM], |p| {
            vast(p);
            p.delay = DelayParams { on: true, mode: DUAL, mix: 0.5, ..DelayParams::default() };
            (p.textures[SHIMMER as usize].on, p.textures[SHIMMER as usize].mix) = (true, 0.4);
        })),
        ("all_three_heavy", cfg([M_DLY, M_VAST, M_VAP], |p| {
            vast(p);
            p.delay = DelayParams { on: true, sat: hot, ..DelayParams::default() };
            p.reverbs[VAST as usize].sat = StripParams { stage: LOOP, ..hot };
            let t = &mut p.textures[VAPORIZE as usize];
            (t.on, t.vapor.density, t.vapor.length, t.vapor.fx) = (true, 1.0, 0.8, 1);
            p.os = 2;
        })),
        ("tank_plate_cloud", cfg([M_TANK, M_PLATE, M_CLOUD], |p| {
            for a in [TANK, PLATE, CLOUD] {
                (p.reverbs[a as usize].on, p.reverbs[a as usize].mix) = (true, 0.5);
            }
        })),
        ("vap_shm_vast", cfg([M_VAP, M_SHM, M_VAST], |p| {
            vast(p);
            (p.textures[VAPORIZE as usize].on, p.textures[SHIMMER as usize].on) = (true, true);
        })),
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
