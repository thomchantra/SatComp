//! Offline render through the SatLim engine (no plug-in host): latency-compensated 32-bit float out.
//!
//!   cargo run --release -p satlim-dsp --example limrender -- <in.wav> <out.wav> [key=value ...]
//!
//! keys: threshold ceiling clip_on lim_on clip_type knee clip_level release_auto os release lookahead(0/1) drive shape bias out_gain. Prints the engine's peak readouts.

use satlim_dsp::{LimEngine, LimParams};

fn read_wav(path: &str) -> (Vec<f32>, Vec<f32>, f64) {
    let b = std::fs::read(path).expect("wav");
    assert!(&b[0..4] == b"RIFF" && &b[8..12] == b"WAVE");
    let (mut p, mut ch, mut bits, mut sr, mut data) = (12, 2usize, 16usize, 44100u32, &b[0..0]);
    while p + 8 <= b.len() {
        let id = &b[p..p + 4];
        let sz = u32::from_le_bytes(b[p + 4..p + 8].try_into().unwrap()) as usize;
        let body = &b[p + 8..(p + 8 + sz).min(b.len())];
        if id == b"fmt " {
            ch = u16::from_le_bytes(body[2..4].try_into().unwrap()) as usize;
            sr = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes(body[14..16].try_into().unwrap()) as usize;
        } else if id == b"data" {
            data = body;
        }
        p += 8 + sz + (sz & 1);
    }
    let bps = bits / 8;
    let frames = data.len() / (bps * ch);
    let (mut l, mut r) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
    for i in 0..frames {
        let s = |c: usize| {
            let o = (i * ch + c.min(ch - 1)) * bps;
            match bits {
                16 => i16::from_le_bytes(data[o..o + 2].try_into().unwrap()) as f32 / 32768.0,
                24 => (i32::from_le_bytes([0, data[o], data[o + 1], data[o + 2]]) >> 8) as f32 / 8388608.0,
                _ => f32::from_le_bytes(data[o..o + 4].try_into().unwrap()),
            }
        };
        l.push(s(0));
        r.push(s(1));
    }
    (l, r, sr as f64)
}

fn write_wav(path: &str, l: &[f32], r: &[f32], sr: f64) {
    let n = l.len().min(r.len());
    let data_len = (n * 8) as u32;
    let mut b = Vec::with_capacity(44 + n * 8);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    for v in [16u32] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in [3u16, 2] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&(sr as u32).to_le_bytes());
    b.extend_from_slice(&(sr as u32 * 8).to_le_bytes());
    for v in [8u16, 32] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n {
        b.extend_from_slice(&l[i].to_le_bytes());
        b.extend_from_slice(&r[i].to_le_bytes());
    }
    std::fs::write(path, b).expect("write wav");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (l, r, sr) = read_wav(&a[1]);
    let mut p = LimParams::default();
    for kv in &a[3..] {
        let (k, v) = kv.split_once('=').expect("key=value");
        let f: f64 = v.parse().expect("number");
        match k {
            "threshold" => p.threshold = f,
            "ceiling" => p.ceiling = f,
            "clip_on" => p.clip_on = f != 0.0,
            "lim_on" => p.lim_on = f != 0.0,
            "clip_type" => p.clip_type = f as i32,
            "knee" => p.knee = f,
            "clip_level" => p.clip_level = f,
            "release_auto" => p.release_auto = f != 0.0,
            "os" => p.os = f as i32,
            "release" => p.release = f,
            "lookahead" => p.lookahead = f != 0.0,
            "drive" => p.drive = f,
            "shape" => p.shape = f as i32,
            "bias" => p.bias = f,
            "out_gain" => p.out_gain = f,
            _ => panic!("unknown key {k}"),
        }
    }
    let mut e = LimEngine::new(sr);
    e.set_params(&p);
    let lat = e.latency() as usize;
    let n = l.len();
    let total = n + lat;
    let (mut ol, mut or) = (Vec::with_capacity(total + 512), Vec::with_capacity(total + 512));
    let mut pos = 0;
    let (mut gr, mut cgr) = (0.0f64, 0.0f64);
    while pos < total {
        let mut bl: Vec<f32> = (0..512).map(|i| l.get(pos + i).copied().unwrap_or(0.0)).collect();
        let mut br: Vec<f32> = (0..512).map(|i| r.get(pos + i).copied().unwrap_or(0.0)).collect();
        e.process(&mut bl, &mut br);
        gr = gr.max(e.gr_pk);
        cgr = cgr.max(e.clip_gr_pk);
        e.gr_pk = 0.0;
        e.clip_gr_pk = 0.0;
        ol.extend_from_slice(&bl);
        or.extend_from_slice(&br);
        pos += 512;
    }
    write_wav(&a[2], &ol[lat..lat + n], &or[lat..lat + n], sr);
    eprintln!("SatLim -> {} (latency {lat}) | limiter GR peak {gr:.2} dB | clip peak {cgr:.2} dB | TP {:.2} dBTP", a[2], 20.0 * e.tpk.max(1e-9).log10());
}
