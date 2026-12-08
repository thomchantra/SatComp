//! Measured RT60 per reverb member (Schroeder backward integration of an impulse response, -5 .. -35 dB fit x 2), at its
//! defaults and across FEEDBACK / SIZE. `cargo run --release -p satverb-dsp --example rtprobe -- [MEMBER]`

use satverb_dsp::chain::*;
use satverb_dsp::reverb::ALGO_NAMES;

const SR: f64 = 48000.0;

fn rt60(y: &[[f64; 2]]) -> f64 {
    let e: Vec<f64> = y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).collect();
    let mut acc = 0.0;
    let mut sch = vec![0.0; e.len()];
    for i in (0..e.len()).rev() {
        acc += e[i];
        sch[i] = acc;
    }
    let tot = sch[0].max(1e-30);
    let db = |i: usize| 10.0 * (sch[i] / tot).max(1e-30).log10();
    let t5 = (0..e.len()).find(|&i| db(i) < -5.0);
    let t35 = (0..e.len()).find(|&i| db(i) < -35.0);
    match (t5, t35) {
        (Some(a), Some(b)) => 2.0 * (b - a) as f64 / SR,
        _ => f64::INFINITY,
    }
}

fn member_of(algo: usize) -> u8 {
    [M_ROOM, M_PLATE, M_HALL, M_CLOUD, M_TANK, M_VAST, M_CHAMBER, M_TILE][algo]
}

fn ir(algo: usize, f: impl Fn(&mut satverb_dsp::reverb::ReverbParams)) -> f64 {
    let mut p = ChainParams { slots: [member_of(algo), M_DLY, M_VAP], mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.textures.iter_mut().for_each(|t| t.on = false);
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    let r = &mut p.reverbs[algo];
    (r.on, r.mix, r.pre_ms) = (true, 1.0, 0.0);
    f(r);
    let mut c = Chain::new(SR);
    c.set(&p);
    let n = (40.0 * SR) as usize;
    let mut y = Vec::with_capacity(n);
    for i in 0..n {
        let x = if i == 0 { 1.0 } else { 0.0 };
        y.push(c.tick([x, x]));
    }
    rt60(&y)
}

fn main() {
    let only = std::env::args().nth(1);
    for (a, name) in ALGO_NAMES.iter().enumerate() {
        if only.as_deref().is_some_and(|o| !name.eq_ignore_ascii_case(o)) {
            continue;
        }
        let d = ir(a, |_| {});
        let fbs: Vec<String> = [0.3, 0.5, 0.7, 0.85, 0.95].iter().map(|&fb| format!("{:5.2}", ir(a, |r| r.feedback = fb))).collect();
        let sz: Vec<String> = [0.0, 0.5, 1.0].iter().map(|&s| format!("{:5.2}", ir(a, |r| r.size = s))).collect();
        let flat: Vec<String> = [0.7, 0.95].iter().map(|&fb| format!("{:5.2}", ir(a, |r| (r.feedback, r.band.bw) = (fb, 1.0)))).collect();
        let edges = satverb_dsp::reverb::ReverbParams::member(a as u8).band.edges();
        println!("{:8} band edges {:?} | band open, FB .7/.95: {}", name, edges, flat.join(" "));
        println!("{:8} default {:5.2} s | FB .3/.5/.7/.85/.95: {} | SIZE 0/.5/1: {}", name, d, fbs.join(" "), sz.join(" "));
    }
}
