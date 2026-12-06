//! Render a reference's dry WAV through every algo, all wet, for `tools/verblab.py` (SatVerb spec 19.11):
//! `cargo run --release -p satverb-dsp --example verbref -- IN.wav [OUT_DIR] [START_S] [LEN_S]`
//! Takes LEN_S seconds (default 40) from START_S (default 0) of IN.wav, writes NN_CAT-NAME_wet.wav (32-bit float) per algo to
//! OUT_DIR (default target/verbref). Reads 16 / 24 / 32-bit PCM and 32-bit float.

use satverb_dsp::{algo_label, Engine, VerbParams, ALGOS};

fn read_wav(path: &str) -> (Vec<f64>, Vec<f64>, f64) {
    let b = std::fs::read(path).expect("read the wav");
    let (mut ch, mut sr, mut fmt, mut bits) = (2usize, 48000.0, 1u16, 16u16);
    let mut i = 12;
    while i + 8 <= b.len() {
        let sz = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &b[i + 8..(i + 8 + sz).min(b.len())];
        if &b[i..i + 4] == b"fmt " {
            fmt = u16::from_le_bytes([body[0], body[1]]);
            ch = u16::from_le_bytes([body[2], body[3]]) as usize;
            sr = u32::from_le_bytes(body[4..8].try_into().unwrap()) as f64;
            bits = u16::from_le_bytes([body[14], body[15]]);
            if fmt == 0xFFFE && body.len() >= 26 {
                fmt = u16::from_le_bytes([body[24], body[25]]); // WAVE_FORMAT_EXTENSIBLE: the subformat's tag
            }
        } else if &b[i..i + 4] == b"data" {
            let s: Vec<f64> = match (fmt, bits) {
                (3, 32) => body.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect(),
                (_, 32) => body.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap()) as f64 / 2147483648.0).collect(),
                (_, 24) => body.chunks_exact(3).map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f64 / 8388608.0).collect(),
                _ => body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0).collect(),
            };
            let l = s.iter().step_by(ch).cloned().collect();
            let r = s.iter().skip(ch - 1).step_by(ch).cloned().collect();
            return (l, r, sr);
        }
        i += 8 + sz + (sz & 1);
    }
    panic!("no data chunk");
}

fn write_wav(path: &std::path::Path, l: &[f32], r: &[f32], sr: f64) {
    let n = l.len();
    let mut b = Vec::with_capacity(44 + n * 8);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + n * 8) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&(sr as u32).to_le_bytes());
    b.extend_from_slice(&((sr as u32) * 8).to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&((n * 8) as u32).to_le_bytes());
    for i in 0..n {
        b.extend_from_slice(&l[i].to_le_bytes());
        b.extend_from_slice(&r[i].to_le_bytes());
    }
    std::fs::write(path, b).expect("write the wav");
}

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
