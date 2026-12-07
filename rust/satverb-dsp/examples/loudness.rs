//! Gain staging probe (spec 22.3): each member alone in slot 1 at its defaults, fully wet (module MIX 100 %, chain MIX
//! 100 %), fed a chord; prints the output against the input (RMS and peak, dB) while the chord plays and over its tail,
//! and the CPU per 512-sample block (the whole run, chord + tail; the other slot holds a switched-off member).
//! The members' wet trims (`reverb::GAIN`, `texture::GAIN`) are set from this.
//! `cargo run --release -p satverb-dsp --example loudness -- [CHORD.wav]` (default: wavtest/satverblab/CHORD_dry.wav, else
//! a synthesised saw chord)

use satverb_dsp::chain::{engine, reverb_algo, texture_algo, Chain, ChainParams, ENG_DLY, ENG_RVB, MEMBERS, MEMBER_NAMES, M_DLY, M_RSO};
use satverb_dsp::wav::read_wav;

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "../wavtest/satverblab/CHORD_dry.wav".into());
    let sr = 48000.0;
    let (l, r) = if std::path::Path::new(&arg).exists() {
        let (l, r, _) = read_wav(&arg);
        (l, r)
    } else {
        // four saws (a minor 7th chord), 3 s on, 3 s off
        let f = [220.0, 261.63, 329.63, 392.0];
        let n = (6.0 * sr) as usize;
        let v: Vec<f64> = (0..n)
            .map(|i| if i < (3.0 * sr) as usize { f.iter().map(|&h| ((i as f64 * h / sr).fract() * 2.0 - 1.0) * 0.12).sum() } else { 0.0 })
            .collect();
        (v.clone(), v)
    };
    let n = l.len();
    // where the chord sounds: frames with energy over -40 dB of the loudest
    let on_end = (0..n).rev().find(|&i| l[i].abs() > 1e-3).unwrap_or(n) + 1;
    let rms = |a: &[f64], b: &[f64]| ((a.iter().map(|v| v * v).sum::<f64>() + b.iter().map(|v| v * v).sum::<f64>()) / (2 * a.len().max(1)) as f64).sqrt();
    let pk = |a: &[f64]| a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let in_rms = rms(&l[..on_end], &r[..on_end]);
    println!("input: {} samples, chord to {:.2} s, RMS {:.1} dB, peak {:.1} dB", n, on_end as f64 / sr, db(in_rms), db(pk(&l)));
    println!("{:<12} {:>9} {:>9} {:>9} {:>11}", "member", "RMS on", "peak", "RMS tail", "us / block");
    for m in 0..MEMBERS as u8 {
        let mut p = ChainParams { slots: [m, if m == M_DLY { M_RSO } else { M_DLY }, 255], mix: 1.0, ..ChainParams::default() };
        p.delay.on = false;
        p.reverbs.iter_mut().for_each(|r| r.on = false);
        p.textures.iter_mut().for_each(|t| t.on = false);
        match engine(m) {
            ENG_DLY => (p.delay.on, p.delay.mix) = (true, 1.0),
            ENG_RVB => {
                let x = &mut p.reverbs[reverb_algo(m) as usize];
                (x.on, x.mix) = (true, 1.0);
            }
            _ => {
                let x = &mut p.textures[texture_algo(m) as usize];
                (x.on, x.mix) = (true, 1.0);
            }
        }
        let mut c = Chain::new(sr);
        c.set(&p);
        let tail = (4.0 * sr) as usize;
        let (mut yl, mut yr) = (Vec::with_capacity(n + tail), Vec::with_capacity(n + tail));
        let t0 = std::time::Instant::now();
        for i in 0..n + tail {
            if i % 512 == 0 {
                c.begin_block(512);
            }
            let x = if i < n { [l[i], r[i]] } else { [0.0; 2] };
            let y = c.tick(x);
            yl.push(y[0]);
            yr.push(y[1]);
        }
        let us = t0.elapsed().as_secs_f64() * 1e6 / ((n + tail) as f64 / 512.0);
        let on = rms(&yl[..on_end], &yr[..on_end]);
        let t = rms(&yl[on_end..on_end + tail], &yr[on_end..on_end + tail]);
        println!("{:<12} {:>+9.1} {:>+9.1} {:>+9.1} {:>11.1}", MEMBER_NAMES[m as usize], db(on) - db(in_rms), db(pk(&yl).max(pk(&yr))) - db(pk(&l)), db(t) - db(in_rms), us);
    }
}
