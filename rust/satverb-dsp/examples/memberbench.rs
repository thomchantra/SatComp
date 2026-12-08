//! H3 perf audit (spec 23.4): every member alone in slot 1 at its defaults, then the stress variants.
//! `cargo run --release -p satverb-dsp --example memberbench -- [FILTER]`
//! Input: 8 s of a saw chord gated on / off every 0.5 s (attacks for WATERDROP / TRACK, tails between), 512-sample
//! blocks, best of 3 runs, % of one core at 48 kHz. FILTER = only configs whose name contains it.
//! MB_LOOP=<name> loops that one config for ~20 s (for `sample <pid>`).

use satverb_dsp::chain::*;
use satverb_dsp::delay::{DUAL, PING, SPRING};
use satverb_dsp::strip::{StripParams, LOOP, POST, PRE};
use std::time::Instant;

const SR: f64 = 48000.0;
const SECS: f64 = 8.0;

fn solo(m: u8, f: impl FnOnce(&mut ChainParams)) -> ChainParams {
    let mut p = ChainParams { slots: [m, NONE, NONE], mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    match engine(m) {
        ENG_DLY => (p.delay.on, p.delay.mix) = (true, 1.0),
        ENG_RVB => (p.reverbs[reverb_algo(m) as usize].on, p.reverbs[reverb_algo(m) as usize].mix) = (true, 1.0),
        _ => (p.textures[texture_algo(m) as usize].on, p.textures[texture_algo(m) as usize].mix) = (true, 1.0),
    }
    f(&mut p);
    p
}

const NAMES: [&str; MEMBERS] = [
    "DELAY", "ROOM", "PLATE", "HALL", "CLOUD", "TANK", "VAST", "VAPORIZE", "SHIMMER", "RESONATOR", "CHAMBER", "TILE",
    "BOUNCE", "GRAIN_DELAY", "RAIN", "WATERDROP",
];

fn configs() -> Vec<(String, ChainParams)> {
    let hot = |stage| StripParams { on: true, shape: 0, drive: 0.5, stage, ..StripParams::default() };
    let mut v: Vec<(String, ChainParams)> = vec![("empty".into(), solo(M_DLY, |p| p.delay.on = false))];
    for m in 0..MEMBERS as u8 {
        v.push((NAMES[m as usize].into(), solo(m, |_| {})));
    }
    for (n, mode) in [("DELAY_ping", PING), ("DELAY_dual", DUAL), ("DELAY_spring", SPRING)] {
        v.push((n.into(), solo(M_DLY, |p| p.delay.mode = mode)));
    }
    // sat strips: PRE, LOOP, and the OS factor on top
    for m in [M_DLY, M_CLOUD, M_VAST, M_SHM, M_RSO] {
        for (tag, stage) in [("pre", PRE), ("post", POST), ("loop", LOOP)] {
            if stage == LOOP && engine(m) == ENG_DLY {
                continue;
            }
            for os in [0, 1, 2] {
                let name = format!("{}_{}_os{}", NAMES[m as usize], tag, 1 << os);
                v.push((name, solo(m, |p| {
                    *p.strip_mut(m) = hot(stage);
                    p.os = os;
                })));
            }
        }
    }
    // SHIMMER knobs that may change its cost
    for (n, f) in [
        ("SHIMMER_fb80", Box::new(|p: &mut ChainParams| p.textures[1].shimmer.feedback = 0.8) as Box<dyn Fn(&mut ChainParams)>),
        ("SHIMMER_dual", Box::new(|p: &mut ChainParams| p.textures[1].shimmer.mode = 1)),
        ("SHIMMER_dualrev", Box::new(|p: &mut ChainParams| p.textures[1].shimmer.mode = 3)),
        ("SHIMMER_smooth0", Box::new(|p: &mut ChainParams| p.textures[1].shimmer.smooth = 0.0)),
    ] {
        v.push((n.into(), solo(M_SHM, |p| f(p))));
    }
    // VAPORIZE density / length
    v.push(("VAPORIZE_dense".into(), solo(M_VAP, |p| (p.textures[0].vapor.density, p.textures[0].vapor.length) = (1.0, 0.8))));
    v.push(("VAPORIZE_dense_fx".into(), solo(M_VAP, |p| {
        (p.textures[0].vapor.density, p.textures[0].vapor.length, p.textures[0].vapor.fx) = (1.0, 0.8, 1)
    })));
    v.push(("RESONATOR_track_audio".into(), solo(M_RSO, |p| p.textures[2].reso.track = satverb_dsp::resonator::TRACK_AUDIO)));
    // the gate on its own (DRY key) and full stacks
    v.push(("gate_dry_only".into(), solo(M_DLY, |p| (p.delay.on, p.gate_on) = (false, true))));
    let three = |a: u8, b: u8, c: u8| {
        let mut p = solo(a, |_| {});
        let q = solo(b, |_| {});
        let r = solo(c, |_| {});
        p.slots = [a, b, c];
        for (m, src) in [(b, &q), (c, &r)] {
            match engine(m) {
                ENG_DLY => p.delay = src.delay,
                ENG_RVB => p.reverbs[reverb_algo(m) as usize] = src.reverbs[reverb_algo(m) as usize],
                _ => p.textures[texture_algo(m) as usize] = src.textures[texture_algo(m) as usize],
            }
        }
        p
    };
    v.push(("stack_dly_cloud_vap".into(), three(M_DLY, M_CLOUD, M_VAP)));
    v.push(("stack_dly_vast_shm".into(), three(M_DLY, M_VAST, M_SHM)));
    v.push(("stack_vap_shm_vast".into(), three(M_VAP, M_SHM, M_VAST)));
    v.push(("stack_shm_vast_rso".into(), three(M_SHM, M_VAST, M_RSO)));
    let mut worst = three(M_VAP, M_SHM, M_VAST);
    worst.textures[0].vapor.density = 1.0;
    worst.textures[0].vapor.length = 0.8;
    worst.textures[0].vapor.fx = 1;
    *worst.strip_mut(M_SHM) = hot(LOOP);
    *worst.strip_mut(M_VAST) = hot(LOOP);
    worst.os = 2;
    worst.gate_on = true;
    v.push(("stack_worst_os4".into(), worst));
    v
}

fn input() -> (Vec<f32>, Vec<f32>) {
    let n = (SECS * SR) as usize;
    let freqs = [110.0, 164.81, 220.0, 277.18, 329.63];
    let mut ph = [0.0f64; 5];
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    for i in 0..n {
        let t = i as f64 / SR;
        let on = (t * 2.0) as usize % 2 == 0;
        let mut s = 0.0;
        for (k, f) in freqs.iter().enumerate() {
            ph[k] = (ph[k] + f / SR).fract();
            s += 2.0 * ph[k] - 1.0;
        }
        let s = if on { s * 0.08 } else { 0.0 };
        l[i] = s as f32;
        r[i] = (s * 0.9) as f32;
    }
    (l, r)
}

fn run(name: &str, p: &ChainParams, l0: &[f32], r0: &[f32]) -> f64 {
    let mut c = Chain::new(SR);
    c.set(p);
    let (mut l, mut r) = (l0.to_vec(), r0.to_vec());
    let t0 = Instant::now();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        c.process(a, b);
    }
    let dt = t0.elapsed().as_secs_f64();
    std::hint::black_box(&l);
    if let Ok(dir) = std::env::var("MB_DUMP") {
        let bytes: Vec<u8> = l.iter().chain(r.iter()).flat_map(|v| v.to_le_bytes()).collect();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/{name}.raw"), &bytes).ok();
    }
    dt
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let (l, r) = input();
    let blocks = l.len() as f64 / 512.0;
    if let Ok(name) = std::env::var("MB_LOOP") {
        let (_, p) = configs().into_iter().find(|(n, _)| *n == name).expect("no such config");
        let t0 = Instant::now();
        while t0.elapsed().as_secs_f64() < 20.0 {
            run(&name, &p, &l, &r);
        }
        return;
    }
    println!("{:<28} {:>9} {:>8}", "config", "us/512", "% core");
    for (name, p) in configs() {
        if !name.contains(&filter) {
            continue;
        }
        let dt = (0..3).map(|_| run(&name, &p, &l, &r)).fold(f64::MAX, f64::min);
        println!("{:<28} {:>9.1} {:>8.2}", name, dt * 1e6 / blocks, dt / SECS * 100.0);
    }
}
