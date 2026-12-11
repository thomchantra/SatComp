//! Render a reference's dry WAV through the D4 modules at named settings, all wet, for `tools/verblab.py` (spec 19.11):
//! `cargo run --release -p satverb-dsp --example modref -- IN.wav [OUT_DIR] [START_S] [LEN_S]`

use satverb_dsp::filter::Band;
use satverb_dsp::module::Ctx;
use satverb_dsp::reverb::{ReverbModule, ReverbParams, ALGO_NAMES, VAST};
use satverb_dsp::texture::{ShimmerParams, TextureModule, TextureParams, RESONATOR, SHIMMER, VAPORIZE};
use satverb_dsp::wav::{read_wav, write_wav};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let input = args.first().expect("usage: modref IN.wav [OUT_DIR] [START_S] [LEN_S]");
    let out = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "target/modref".into()));
    let start: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let len: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(40.0);
    let (inl, inr, sr) = read_wav(input);
    let a0 = ((start * sr) as usize).min(inl.len());
    let a1 = (a0 + (len * sr) as usize).min(inl.len());
    std::fs::create_dir_all(&out).unwrap();
    let ctx = Ctx::new(sr);
    let long = ReverbParams { feedback: 0.9, size: 0.8, diffusion: 0.85, mix: 1.0, band: Band { freq: 1000.0, bw: 0.93 }, ..ReverbParams::default() };
    let mut runs: Vec<(String, ReverbParams)> = (0..6u8).map(|a| (format!("rvb_{}_long", ALGO_NAMES[a as usize]), ReverbParams { algo: a, ..long })).collect();
    for (d, f) in [(0.55, 0.0), (0.6, 0.6), (0.95, 0.0), (0.95, 0.7), (0.95, 0.9)] {
        runs.push((format!("vast_d{:02}_f{:02}", (d * 100.0) as u32, (f * 100.0) as u32), ReverbParams { algo: VAST, diffusion: d, feedback: f, ..long }));
    }
    for (name, p) in runs {
        let mut m = ReverbModule::new(sr, p.algo);
        m.set(&p, &ctx, true);
        let mut l = Vec::with_capacity(a1 - a0);
        let mut r = Vec::with_capacity(a1 - a0);
        for i in a0..a1 {
            if (i - a0) % 512 == 0 {
                m.begin_block();
            }
            let y = m.tick([inl[i], inr[i]], 0.0);
            l.push(y[0] as f32);
            r.push(y[1] as f32);
        }
        write_wav(&out.join(format!("{name}.wav")), &l, &r, sr);
        println!("wrote {name}");
    }
    let tex = TextureParams { on: true, mix: 1.0, ..TextureParams::default() };
    let mut truns: Vec<(String, TextureParams)> = vec![
        ("txt_VAPORIZE".into(), TextureParams { algo: VAPORIZE, ..tex }),
        ("txt_RESONATOR".into(), TextureParams { algo: RESONATOR, ..tex }),
    ];
    for (fb, sm, mode) in [(0.0, 0.5, 0u8), (0.6, 0.5, 0), (0.85, 0.5, 0), (0.85, 0.0, 0), (0.85, 1.0, 2)] {
        let sh = ShimmerParams { feedback: fb, smooth: sm, mode, ..ShimmerParams::default() };
        truns.push((format!("txt_SHIMMER_f{:02}_s{:02}_m{mode}", (fb * 100.0) as u32, (sm * 100.0) as u32), TextureParams { algo: SHIMMER, shimmer: sh, ..tex }));
    }
    for (name, p) in truns {
        let mut m = TextureModule::new(sr, p.algo);
        m.set(&p, &ctx, true);
        let mut l = Vec::with_capacity(a1 - a0);
        let mut r = Vec::with_capacity(a1 - a0);
        for i in a0..a1 {
            if (i - a0) % 512 == 0 {
                m.begin_block();
            }
            let y = m.tick([inl[i], inr[i]], 0.0);
            l.push(y[0] as f32);
            r.push(y[1] as f32);
        }
        write_wav(&out.join(format!("{name}.wav")), &l, &r, sr);
        println!("wrote {name}");
    }
}
