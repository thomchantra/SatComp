//! Render a reference's dry WAV through every algo, all wet, for `tools/verblab.py` (SatVerb spec 19.11):
//! `cargo run --release -p satverb-dsp --example verbref -- IN.wav [OUT_DIR] [START_S] [LEN_S]`
//! Takes LEN_S seconds (default 40) from START_S (default 0) of IN.wav, writes NN_CAT-NAME_wet.wav (32-bit float) per algo to
//! OUT_DIR (default target/verbref). Reads 16 / 24 / 32-bit PCM and 32-bit float.

use satverb_dsp::wav::{read_wav, write_wav};
use satverb_dsp::{algo_label, Engine, VerbParams, ALGOS};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let input = args.first().expect("usage: verbref IN.wav [OUT_DIR] [START_S] [LEN_S]");
    let out = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "target/verbref".into()));
    let start: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let len: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(40.0);
    let (inl, inr, sr) = read_wav(input);
    let a0 = ((start * sr) as usize).min(inl.len());
    let a1 = (a0 + (len * sr) as usize).min(inl.len());
    std::fs::create_dir_all(&out).unwrap();
    for a in 0..ALGOS.len() {
        let mut e = Engine::new(sr);
        e.set(&VerbParams { algo: a, c: ALGOS[a].defaults, mix: 1.0, ..VerbParams::default() });
        let mut l: Vec<f32> = inl[a0..a1].iter().map(|v| *v as f32).collect();
        let mut r: Vec<f32> = inr[a0..a1].iter().map(|v| *v as f32).collect();
        for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            e.process(cl, cr);
        }
        let name = format!("{:02}_{}_wet.wav", a, algo_label(a).replace(':', "-"));
        write_wav(&out.join(&name), &l, &r, sr);
        println!("wrote {}", out.join(&name).display());
    }
}
