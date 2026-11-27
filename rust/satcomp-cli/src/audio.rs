//! Audio files: WAV in (PCM 8 / 16 / 24 / 32-bit, float 32 / 64, plain or extensible header) and out (16 / 24-bit PCM,
//! 32-bit float), mono or stereo. FLAC / MP3 / AAC come with the decoding step (docs/CLI.md, build order 4).

/// Decoded audio: one or two channels of 32-bit float samples.
#[derive(Debug)]
pub struct Audio {
    pub sr: u32,
    pub ch: Vec<Vec<f32>>,
    /// bits per sample of the source and whether it was float (picks the default output depth)
    pub bits: u16,
    pub float: bool,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.ch.first().map(|c| c.len()).unwrap_or(0)
    }
}

fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Parse a WAV file's bytes.
pub fn read_wav(b: &[u8]) -> Result<Audio, String> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a WAV file (no RIFF / WAVE header)".into());
    }
    let mut i = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None; // format tag, channels, rate, bits
    let mut data: Option<&[u8]> = None;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32le(b, i + 4) as usize;
        let body = &b[i + 8..(i + 8 + len).min(b.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                let mut tag = u16le(body, 0);
                if tag == 0xFFFE && body.len() >= 26 {
                    tag = u16le(body, 24); // WAVE_FORMAT_EXTENSIBLE: the sub-format GUID starts with the plain tag
                }
                fmt = Some((tag, u16le(body, 2), u32le(body, 4), u16le(body, 14)));
            }
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
    let (tag, chans, sr, bits) = fmt.ok_or("WAV file without a format chunk")?;
    let data = data.ok_or("WAV file without a data chunk")?;
    if chans == 0 || chans > 2 {
        return Err(format!(
            "{chans} channels: only mono and stereo are supported"
        ));
    }
    let float = match (tag, bits) {
        (1, 8 | 16 | 24 | 32) => false,
        (3, 32 | 64) => true,
        _ => {
            return Err(format!(
                "unsupported WAV encoding (format {tag}, {bits} bits)"
            ))
        }
    };
    let bps = bits as usize / 8;
    let frames = data.len() / (bps * chans as usize);
    let mut ch = vec![Vec::with_capacity(frames); chans as usize];
    for f in 0..frames {
        for (c, out) in ch.iter_mut().enumerate() {
            let o = (f * chans as usize + c) * bps;
            let s = &data[o..o + bps];
            let v = match (float, bits) {
                (false, 8) => (s[0] as f32 - 128.0) / 128.0,
                (false, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                (false, 24) => {
                    (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0
                }
                (false, _) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
                (true, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (true, _) => {
                    f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32
                }
            };
            out.push(v);
        }
    }
    Ok(Audio {
        sr,
        ch,
        bits,
        float,
    })
}

/// Output sample format.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bits {
    I16,
    I24,
    F32,
}

impl Bits {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "16" => Some(Self::I16),
            "24" => Some(Self::I24),
            "32f" | "32" => Some(Self::F32),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::I16 => "16",
            Self::I24 => "24",
            Self::F32 => "32f",
        }
    }
    /// The depth an output takes from its source when none is asked for (32-bit and 64-bit sources write float).
    pub fn of_source(a: &Audio) -> Self {
        match (a.float, a.bits) {
            (false, 8 | 16) => Self::I16,
            (false, 24) => Self::I24,
            _ => Self::F32,
        }
    }
}

/// Deterministic TPDF dither (same input, same bytes): a fixed-seed generator per run.
struct Tpdf(u64);
impl Tpdf {
    fn uni(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    /// triangular noise in -1..1 LSB
    fn next(&mut self) -> f32 {
        self.uni() - self.uni()
    }
}

/// WAV bytes for `ch` (one or two channels). Returns the bytes and the number of samples clipped at full scale.
pub fn write_wav(ch: &[Vec<f32>], sr: u32, bits: Bits, dither: bool) -> (Vec<u8>, usize) {
    let n_ch = ch.len();
    let frames = ch.first().map(|c| c.len()).unwrap_or(0);
    let (tag, bps): (u16, usize) = match bits {
        Bits::I16 => (1, 2),
        Bits::I24 => (1, 3),
        Bits::F32 => (3, 4),
    };
    let data_len = frames * n_ch * bps;
    let mut o = Vec::with_capacity(44 + data_len);
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    o.extend_from_slice(&tag.to_le_bytes());
    o.extend_from_slice(&(n_ch as u16).to_le_bytes());
    o.extend_from_slice(&sr.to_le_bytes());
    o.extend_from_slice(&((sr as usize * n_ch * bps) as u32).to_le_bytes());
    o.extend_from_slice(&((n_ch * bps) as u16).to_le_bytes());
    o.extend_from_slice(&((bps * 8) as u16).to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&(data_len as u32).to_le_bytes());
    let mut clipped = 0;
    let mut tp = Tpdf(0x9E37_79B9_7F4A_7C15);
    for f in 0..frames {
        for c in ch {
            let x = c[f];
            if x.abs() > 1.0 {
                clipped += 1;
            }
            match bits {
                Bits::F32 => o.extend_from_slice(&x.to_le_bytes()),
                Bits::I16 => {
                    let d = if dither { tp.next() } else { 0.0 };
                    let v = (x * 32768.0 + d).round().clamp(-32768.0, 32767.0) as i16;
                    o.extend_from_slice(&v.to_le_bytes());
                }
                Bits::I24 => {
                    let v = (x * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                    o.extend_from_slice(&v.to_le_bytes()[..3]);
                }
            }
        }
    }
    (o, clipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_depth_round_trips() {
        let sig: Vec<f32> = (0..64).map(|i| ((i as f32) * 0.37).sin() * 0.9).collect();
        for bits in [Bits::I16, Bits::I24, Bits::F32] {
            let (b, clipped) = write_wav(
                &[sig.clone(), sig.iter().map(|v| -v).collect()],
                48000,
                bits,
                false,
            );
            assert_eq!(clipped, 0);
            let a = read_wav(&b).unwrap();
            assert_eq!((a.sr, a.ch.len(), a.frames()), (48000, 2, 64));
            assert_eq!(Bits::of_source(&a), bits);
            let tol = match bits {
                Bits::I16 => 1.0 / 32768.0,
                Bits::I24 => 1.0 / 8_388_608.0,
                Bits::F32 => 0.0,
            };
            for (x, y) in sig.iter().zip(&a.ch[0]) {
                assert!((x - y).abs() <= tol, "{bits:?}: {x} vs {y}");
            }
        }
    }

    #[test]
    fn dither_is_deterministic_and_small_and_clipping_is_counted() {
        let sig = vec![0.25f32; 1000];
        let (a, _) = write_wav(&[sig.clone()], 44100, Bits::I16, true);
        let (b, _) = write_wav(&[sig.clone()], 44100, Bits::I16, true);
        assert_eq!(a, b, "same input, same bytes");
        let back = read_wav(&a).unwrap();
        assert!(back.ch[0].iter().all(|v| (v - 0.25).abs() <= 2.0 / 32768.0));
        let (_, clipped) = write_wav(&[vec![1.5, -0.5, -1.2]], 44100, Bits::F32, false);
        assert_eq!(clipped, 2);
    }

    #[test]
    fn rejects_what_it_cannot_read() {
        assert!(read_wav(b"nope").is_err());
        let (mut b, _) = write_wav(&[vec![0.0; 4], vec![0.0; 4]], 44100, Bits::I16, false);
        b[22] = 6; // six channels
        assert!(read_wav(&b).unwrap_err().contains("only mono and stereo"));
    }
}
