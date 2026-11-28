//! Cost of the scene routing: time per 512-sample block (44.1 kHz, stereo, one thread) for A alone, A>B and A||B, with the same
//! family in both scenes. `cargo run --release --example scenebench -p satfilt-dsp`. A quick look, not the release audit.

use satfilt_dsp::filter::{Family, Resp, Stage};
use satfilt_dsp::{Engine, EngineParams, FilterParams, ROUTE_A, ROUTE_AB, ROUTE_PAR};
use std::time::Instant;

fn main() {
    let fams = [("LADDER", Family::Ladder), ("SVF", Family::Svf), ("DUAL", Family::Dual), ("COMB", Family::Comb), ("TANK", Family::Tank), ("FORMANT", Family::Formant), ("CRUSH", Family::Crush)];
    println!("| family (both scenes) | os | A alone us/block | A>B | A\\|\\|B | A>B cost vs A |");
    println!("|---|---|---|---|---|---|");
    let x: Vec<f32> = (0..512).map(|i| ((i as f32) * 0.07).sin() * 0.3 + ((i as f32) * 0.9).sin() * 0.1).collect();
    for (name, fam) in fams {
        for os in [0, 1, 3] {
            let mut f = FilterParams::new(fam, Resp::Lp, 1200.0, 0.5).stage(Stage::Loop).drive(6.0);
            f.os = os;
            let mut t = [0.0f64; 3];
            for (k, route) in [ROUTE_A, ROUTE_AB, ROUTE_PAR].into_iter().enumerate() {
                let mut p = EngineParams::single(f);
                p.route = route;
                p.mods[0][0].on = true;
                p.mods[1][0].on = true;
                let mut e = Engine::new(44100.0, p);
                let (mut l, mut r) = (x.clone(), x.clone());
                for _ in 0..200 {
                    l.copy_from_slice(&x);
                    r.copy_from_slice(&x);
                    e.process(&mut l, &mut r);
                }
                let mut v = Vec::new();
                for _ in 0..600 {
                    l.copy_from_slice(&x);
                    r.copy_from_slice(&x);
                    let t0 = Instant::now();
                    e.process(&mut l, &mut r);
                    v.push(t0.elapsed().as_secs_f64() * 1e6);
                }
                v.sort_by(|a, b| a.total_cmp(b));
                t[k] = v[v.len() / 2];
            }
            println!("| {name} | {}x | {:.0} ({:.2} %) | {:.0} ({:.2} %) | {:.0} ({:.2} %) | {:.2}x |", 1 << os, t[0], t[0] / 116.1, t[1], t[1] / 116.1, t[2], t[2] / 116.1, t[1] / t[0]);
        }
    }
    // draft 4 stage 2: what the EQ and the saturation additions add (A>B, both scenes, POST stage so sat out runs on the shaper)
    println!();
    println!("| draft 4 additions (A>B, POST) | os | us/block | vs plain |");
    println!("|---|---|---|---|");
    for (name, fam) in [("LADDER", Family::Ladder), ("SVF", Family::Svf)] {
        for os in [0, 1] {
            let run = |cfg: u8| {
                let mut f = FilterParams::new(fam, Resp::Lp, 1200.0, 0.5).stage(Stage::Post).drive(6.0);
                f.os = os;
                f.sat_drive_db = 12.0;
                if cfg & 2 != 0 {
                    (f.sat_hp, f.sat_lp, f.sat_mix, f.rot) = (120.0, 9000.0, 0.7, 45.0);
                }
                if cfg & 4 != 0 {
                    f.shape = 1;
                    f.curve.tile = 1;
                }
                let mut p = EngineParams::single(f);
                p.route = ROUTE_AB;
                if cfg & 1 != 0 {
                    p.eq_en = [true, true];
                    for st in 0..2 {
                        p.eq[st].bands[1].gain = 4.0;
                        p.eq[st].bands[2].gain = -3.0;
                        p.eq[st].tilt = 2.0;
                    }
                }
                bench(&p, &x)
            };
            let base = run(0);
            for (label, cfg) in [("plain", 0u8), ("+ EQ pre and post", 1), ("+ sat out, mix, phase", 2), ("+ both", 3), ("+ wrap (forces x4)", 4)] {
                let t = if cfg == 0 { base } else { run(cfg) };
                println!("| {name} {label} | {}x | {:.0} ({:.2} %) | {:+.0} % |", 1 << os, t, t / 116.1, (t / base - 1.0) * 100.0);
            }
        }
    }

    // draft 4 stage 3: the colour FX per type, both scenes (A>B, LADDER 1x LOOP), PRE-FILT, HP / LP set (filter-all mode)
    println!();
    println!("| colour FX in both scenes (A>B, LADDER 1x) | us/block | vs off |");
    println!("|---|---|---|");
    let base = {
        let mut p = EngineParams::single(FilterParams::new(Family::Ladder, Resp::Lp, 1200.0, 0.5).stage(Stage::Loop).drive(6.0));
        p.route = ROUTE_AB;
        p
    };
    let t0 = bench(&base, &x);
    println!("| off | {:.0} ({:.2} %) | +0 % |", t0, t0 / 116.1);
    for (name, ty, stages) in [("DIFFUSOR 20 %", 0, 20), ("DIFFUSOR 100 % (100 stages)", 0, 100), ("PHASER", 1, 100), ("FLANGER", 2, 0), ("RINGMOD", 3, 0), ("FREQ SHIFT", 4, 0)] {
        let mut p = base;
        for sc in 0..2 {
            p.fx[sc] = satfilt_dsp::DiffParams { fx_on: true, fx_type: ty, fx_stages: satdiff_stages(stages), fx_hp: 100.0, fx_lp: 9000.0, fx_mix: 70.0, fx_depth: 60.0, ..Default::default() };
        }
        let t = bench(&p, &x);
        println!("| {name} | {:.0} ({:.2} %) | {:+.0} % |", t, t / 116.1, (t / t0 - 1.0) * 100.0);
    }
    bench_mods(&x);
}

/// Draft 4 stage 4: the modulators' cost (A>B, LADDER 1x LOOP, all four slots of both scenes playing).
fn bench_mods(x: &[f32]) {
    use satfilt_dsp::lfo::*;
    println!();
    println!("| modulators, both scenes (A>B, LADDER 1x LOOP) | us/block | vs none |");
    println!("|---|---|---|");
    let mut base = EngineParams::single(FilterParams::new(Family::Ladder, Resp::Lp, 1200.0, 0.5).stage(Stage::Loop).drive(6.0));
    base.route = ROUTE_AB;
    base.f.sat_drive_db = 12.0;
    base.fb.sat_drive_db = 12.0;
    let t0 = bench(&base, x);
    println!("| none | {:.0} ({:.2} %) | +0 % |", t0, t0 / 116.1);
    for (name, dests) in [("4 x CUTOFF", [0usize, 0, 0, 0]), ("CUTOFF RES GAIN SHAPE", [0, 1, 2, 3]), ("DRIVE BIAS SAT MIX COLOR MIX", [4, 5, 6, 8])] {
        let mut p = base;
        for sc in 0..2 {
            for k in 0..4 {
                p.mods[sc][k] = ModParams { on: true, dest: dests[k] as u8, hz: 0.7 + k as f64, depth: 0.3, depth_oct: 1.2, shape: k as i32, ..ModParams::default() };
            }
            p.fx[sc] = satfilt_dsp::DiffParams { fx_on: true, fx_type: 3, ..Default::default() };
        }
        let t = bench(&p, x);
        println!("| {name} | {:.0} ({:.2} %) | {:+.0} % |", t, t / 116.1, (t / t0 - 1.0) * 100.0);
    }
}

/// SatDiff's stage count for a STAGES percentage (1..100).
fn satdiff_stages(pct: i32) -> i32 {
    (1.0 + pct.clamp(0, 100) as f64 * 0.01 * 99.0).round() as i32
}

/// Median time per 512-sample block (us) of a warmed-up engine.
fn bench(p: &EngineParams, x: &[f32]) -> f64 {
    let mut e = Engine::new(44100.0, *p);
    e.set_params(p);
    let (mut l, mut r) = (x.to_vec(), x.to_vec());
    for _ in 0..200 {
        l.copy_from_slice(x);
        r.copy_from_slice(x);
        e.process(&mut l, &mut r);
    }
    let mut v = Vec::new();
    for _ in 0..600 {
        l.copy_from_slice(x);
        r.copy_from_slice(x);
        let t0 = Instant::now();
        e.process(&mut l, &mut r);
        v.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}
