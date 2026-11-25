//! Engine CPU: `cargo run --release -p sateq-dsp --example enginebench`. All 14 bands on, per saturation stage and
//! oversampling setting, 512-sample blocks, % of one core at 48 kHz.

use sateq_dsp::analysis::noise;
use sateq_dsp::band::Stage;
use sateq_dsp::{default_band, Engine, EqParams, NB};

fn main() {
    let x = noise(48000 * 10, 5);
    println!("| config | x1 | x2 | x4 |\n|---|---:|---:|---:|");
    // (label, saturators on the bells, stage, dynamics on every bell / shelf, tilt on both sets)
    for (name, sat, stage, dynm, tilt) in [
        ("EQ only (no saturators)", false, Stage::Pre, false, false),
        ("EQ + dynamics", false, Stage::Pre, true, false),
        ("EQ + tilt", false, Stage::Pre, false, true),
        ("PRE", true, Stage::Pre, false, false),
        ("POST", true, Stage::Post, false, false),
        ("DELTA", true, Stage::Delta, false, false),
        ("DELTA-H", true, Stage::DeltaH, false, false),
        ("DELTA-H + dynamics", true, Stage::DeltaH, true, false),
    ] {
        print!("| {name} |");
        for os in 0..3 {
            let mut p = EqParams { os, mid_side: false, ..EqParams::default() };
            if tilt {
                p.tilt = [3.0, -3.0];
            }
            for s in 0..2 {
                for b in 0..NB {
                    let mut c = default_band(b);
                    c.on = true;
                    c.gain = if b % 2 == 0 { 4.0 } else { -3.0 };
                    c.sat_on = sat && c.kind == 4;
                    c.stage = stage;
                    c.shape = 0;
                    c.drive = 30.0;
                    c.dyn_on = dynm && c.kind >= 2;
                    c.thres = -30.0;
                    c.ratio = 3.0;
                    p.sets[s][b] = c;
                }
            }
            let mut e = Engine::new(48000.0);
            e.set_params(&p);
            let mut l: Vec<f32> = x.iter().map(|v| (*v * 0.2) as f32).collect();
            let mut r = l.clone();
            let t = std::time::Instant::now();
            for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                e.set_params(&p);
                e.process(a, b);
            }
            print!(" {:5.1} |", t.elapsed().as_secs_f64() / 10.0 * 100.0);
        }
        println!();
    }
    println!("\n(sat on the 10 bell bands of 14; HPF / LPF bands have no saturator; dynamics on every bell and shelf)");
}
