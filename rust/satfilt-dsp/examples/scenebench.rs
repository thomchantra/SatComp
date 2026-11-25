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
                p.lfo.on = true;
                p.lfo_b.on = true;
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
}
