//! Minimal WAV I/O for the examples and render tools: reads 16 / 24 / 32-bit PCM and 32-bit float (WAVE_FORMAT_EXTENSIBLE
//! too), writes stereo 32-bit float.

pub fn read_wav(path: &str) -> (Vec<f64>, Vec<f64>, f64) {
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

pub fn write_wav(path: &std::path::Path, l: &[f32], r: &[f32], sr: f64) {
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
