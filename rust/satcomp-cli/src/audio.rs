//! Audio files, mono or stereo. In: WAV (PCM 8 / 16 / 24 / 32-bit, float 32 / 64, plain or extensible header) through the
//! reader here (exact, and the same scaling as the hosts' test tool), FLAC / MP3 / AAC (.m4a / .mp4 / ADTS .aac) through
//! Symphonia with gapless trimming. Out: WAV (16 / 24-bit PCM, 32-bit float) or FLAC (16 / 24-bit), one quantiser for both.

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
    if bits == Bits::F32 {
        let mut clipped = 0;
        for f in 0..frames {
            for c in ch {
                clipped += (c[f].abs() > 1.0) as usize;
                o.extend_from_slice(&c[f].to_le_bytes());
            }
        }
        return (o, clipped);
    }
    let (q, clipped) = quantize(ch, bits, dither);
    for v in q {
        o.extend_from_slice(&v.to_le_bytes()[..bps]);
    }
    (o, clipped)
}

/// Interleaved integer samples at 16 or 24 bits (16-bit optionally TPDF-dithered) and the number of samples past full
/// scale. WAV and FLAC both write these, so the two formats carry the same samples.
pub fn quantize(ch: &[Vec<f32>], bits: Bits, dither: bool) -> (Vec<i32>, usize) {
    let frames = ch.first().map(|c| c.len()).unwrap_or(0);
    let mut out = Vec::with_capacity(frames * ch.len());
    let mut clipped = 0;
    let mut tp = Tpdf(0x9E37_79B9_7F4A_7C15);
    for f in 0..frames {
        for c in ch {
            let x = c[f];
            clipped += (x.abs() > 1.0) as usize;
            out.push(match bits {
                Bits::I16 => {
                    let d = if dither { tp.next() } else { 0.0 };
                    (x * 32768.0 + d).round().clamp(-32768.0, 32767.0) as i32
                }
                _ => (x * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32,
            });
        }
    }
    (out, clipped)
}

/// FLAC bytes for `ch` at 16 or 24 bits.
pub fn write_flac(ch: &[Vec<f32>], sr: u32, bits: Bits, dither: bool) -> Result<(Vec<u8>, usize), String> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let depth = match bits {
        Bits::I16 => 16,
        Bits::I24 => 24,
        Bits::F32 => return Err("FLAC holds integer samples: --bits 16 or 24".into()),
    };
    let (q, clipped) = quantize(ch, bits, dither);
    let mut cfg = flacenc::config::Encoder::default();
    cfg.multithread = false; // one thread: the same bytes every run, whatever the machine
    let cfg = cfg.into_verified().map_err(|e| format!("FLAC encoder setup: {e:?}"))?;
    // the frames are driven here rather than by encode_with_fixed_block_size, which zero-pads the last frame to a full
    // block (decoders that play whole frames then add up to a block of silence): the last frame holds what is left
    use flacenc::source::{Context, Fill, FrameBuf};
    let fail = |e: &dyn std::fmt::Debug| format!("FLAC encoding failed: {e:?}");
    let (n_ch, bs) = (ch.len(), cfg.block_size);
    // stream info first (the MD5 of every sample and the true length), then the frames
    let mut ctx = Context::new(depth, n_ch, bs);
    for chunk in q.chunks(bs * n_ch) {
        ctx.fill_interleaved(chunk).map_err(|e| fail(&e))?;
    }
    let mut info = flacenc::component::Stream::new(sr as usize, n_ch, depth).map_err(|e| fail(&e))?.stream_info().clone();
    info.set_md5_digest(&ctx.md5_digest());
    info.set_total_samples(q.len() / n_ch.max(1));
    let mut stream = flacenc::component::Stream::with_stream_info(info);
    let mut fb = FrameBuf::with_size(n_ch, bs).map_err(|e| fail(&e))?;
    for (k, chunk) in q.chunks(bs * n_ch).enumerate() {
        let len = chunk.len() / n_ch;
        if len != fb.size() {
            fb.resize(len);
        }
        fb.fill_interleaved(chunk).map_err(|e| fail(&e))?;
        let frame = flacenc::encode_fixed_size_frame(&cfg, &fb, k, stream.stream_info()).map_err(|e| fail(&e))?;
        stream.add_frame(frame);
    }
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| format!("FLAC encoding failed: {e:?}"))?;
    let mut out = sink.as_slice().to_vec();
    // STREAMINFO's minimum block size excludes the last block (FLAC spec); flacenc counts the short last frame in it, which
    // strict decoders (Symphonia) reject. Bytes 8..10: after "fLaC" and the 4-byte metadata block header.
    let frames = q.len() / n_ch.max(1);
    if frames > bs && out.len() > 10 && &out[0..4] == b"fLaC" {
        out[8..10].copy_from_slice(&(bs as u16).to_be_bytes());
    }
    Ok((out, clipped))
}

/// Decode any supported file: WAV by the reader here, everything else by Symphonia (`ext` is a hint, the content decides).
pub fn read_any(b: Vec<u8>, ext: &str) -> Result<Audio, String> {
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        return read_wav(&b);
    }
    decode(b, ext)
}

/// MP4 boxes: (type, body) of each box in `b`.
fn boxes(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut v = Vec::new();
    let mut i = 0;
    while i + 8 <= b.len() {
        let size = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64;
        let ty = [b[i + 4], b[i + 5], b[i + 6], b[i + 7]];
        let (head, size) = match size {
            1 if i + 16 <= b.len() => (16, u64::from_be_bytes(b[i + 8..i + 16].try_into().unwrap())),
            0 => (8, (b.len() - i) as u64),
            n => (8, n),
        };
        if size < head as u64 || i as u64 + size > b.len() as u64 {
            break;
        }
        v.push((ty, &b[i + head..i + size as usize]));
        i += size as usize;
    }
    v
}

fn child<'a>(b: &'a [u8], ty: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).into_iter().find(|(t, _)| t == ty).map(|(_, body)| body)
}

/// The audio track's edit list as (samples to skip at the start, samples to keep), from an MP4 file: AAC encoders write
/// their priming delay and the true length there, which Symphonia 0.5 parses but does not apply.
fn mp4_edit(b: &[u8]) -> Option<(usize, usize)> {
    let be32 = |x: &[u8], i: usize| u32::from_be_bytes([x[i], x[i + 1], x[i + 2], x[i + 3]]) as u64;
    let be64 = |x: &[u8], i: usize| u64::from_be_bytes(x[i..i + 8].try_into().unwrap());
    let moov = child(b, b"moov")?;
    let mvhd = child(moov, b"mvhd")?;
    let movie_scale = if mvhd[0] == 1 { be32(mvhd, 20) } else { be32(mvhd, 12) };
    for (ty, trak) in boxes(moov) {
        if &ty != b"trak" {
            continue;
        }
        let mdia = child(trak, b"mdia")?;
        let is_audio = child(mdia, b"hdlr").map(|h| h.len() >= 12 && &h[8..12] == b"soun").unwrap_or(false);
        if !is_audio {
            continue;
        }
        let mdhd = child(mdia, b"mdhd")?;
        let media_scale = if mdhd[0] == 1 { be32(mdhd, 20) } else { be32(mdhd, 12) };
        let elst = child(child(trak, b"edts")?, b"elst")?;
        let (ver, count) = (elst[0], be32(elst, 4));
        if count == 0 || movie_scale == 0 || media_scale == 0 {
            return None;
        }
        // the first entry with a media time (an empty edit, media time -1, only delays playback: skipped here)
        let mut i = 8;
        for _ in 0..count {
            let (dur, mt) = if ver == 1 {
                (be64(elst, i), be64(elst, i + 8) as i64)
            } else {
                (be32(elst, i), be32(elst, i + 4) as u32 as i32 as i64)
            };
            i += if ver == 1 { 20 } else { 12 };
            if mt >= 0 {
                let keep = (dur as u128 * media_scale as u128 / movie_scale as u128) as usize;
                return Some((mt as usize, keep));
            }
        }
        return None;
    }
    None
}

/// Apple's gapless tag (`iTunSMPB`: " 00000000 <delay> <padding> <sample count> ..." in hex), written by its AAC encoders
/// instead of an edit list: (samples to skip, samples to keep).
fn itunsmpb(b: &[u8]) -> Option<(usize, usize)> {
    let at = b.windows(8).position(|w| w == b"iTunSMPB")?;
    let rest = &b[at..(at + 400).min(b.len())];
    let d = rest.windows(4).position(|w| w == b"data")? + 12; // "data", type, locale
    let text: String = rest[d..].iter().take_while(|c| c.is_ascii_hexdigit() || **c == b' ').map(|&c| c as char).collect();
    let f: Vec<u64> = text.split_whitespace().filter_map(|h| u64::from_str_radix(h, 16).ok()).collect();
    (f.len() >= 4 && f[3] > 0).then(|| (f[1] as usize, f[3] as usize))
}

fn decode(b: Vec<u8>, ext: &str) -> Result<Audio, String> {
    let edit = mp4_edit(&b).filter(|e| e.0 > 0).or_else(|| itunsmpb(&b));
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(b)), Default::default());
    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(ext);
    }
    // gapless: the encoder delay and padding of MP3 / AAC are trimmed, so a decoded file lines up with its source
    let fmt_opts = FormatOptions { enable_gapless: true, ..Default::default() };
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &fmt_opts, &MetadataOptions::default())
        .map_err(|_| "not a supported audio file (WAV, FLAC, MP3 or AAC)".to_string())?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("no audio track")?.clone();
    // MP4 may leave the channel count to the first decoded frame: 0 = not known yet
    let mut chans = track.codec_params.channels.map(|c| c.count()).unwrap_or(0);
    if chans > 2 {
        return Err(format!("{chans} channels: only mono and stereo are supported"));
    }
    let sr = track.codec_params.sample_rate.ok_or("unknown sample rate")?;
    let bits = track.codec_params.bits_per_sample.unwrap_or(0) as u16;
    let mut dec = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("no decoder for this file: {e}"))?;
    let mut ch: Vec<Vec<f32>> = vec![Vec::new(); chans];
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(format!("reading failed: {e}")),
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(Error::DecodeError(_)) => continue, // a damaged frame: skipped, as players do
            Err(e) => return Err(format!("decoding failed: {e}")),
        };
        let n = decoded.spec().channels.count();
        if chans == 0 {
            if n == 0 || n > 2 {
                return Err(format!("{n} channels: only mono and stereo are supported"));
            }
            chans = n;
            ch = vec![Vec::new(); n];
        } else if n != chans {
            return Err(format!("the channel count changes inside the file ({chans} -> {n})"));
        }
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec());
        buf.copy_interleaved_ref(decoded);
        for (i, v) in buf.samples().iter().enumerate() {
            ch[i % chans].push(*v);
        }
    }
    if ch.is_empty() || ch[0].is_empty() {
        return Err("no audio decoded".into());
    }
    // MP4: apply the edit list or Apple's tag (the AAC priming delay off the front, the padding off the end)
    if let Some((skip, keep)) = edit {
        for c in ch.iter_mut() {
            let s = skip.min(c.len());
            c.drain(..s);
            if keep > 0 {
                c.truncate(keep);
            }
        }
    }
    // lossless sources keep their depth for the output default; lossy ones (no depth) default to 24-bit
    let (bits, float) = if bits == 0 { (24, false) } else { (bits, false) };
    Ok(Audio { sr, ch, bits, float })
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
    fn flac_round_trips_to_the_same_samples_as_wav_with_its_true_length() {
        // an odd length: the last frame is short, not padded to a block
        let l: Vec<f32> = (0..10_007).map(|i| ((i as f32) * 0.011).sin() * 0.7).collect();
        let r: Vec<f32> = l.iter().map(|v| v * -0.5).collect();
        for bits in [Bits::I16, Bits::I24] {
            let (flac, _) = write_flac(&[l.clone(), r.clone()], 48000, bits, false).unwrap();
            let (wav, _) = write_wav(&[l.clone(), r.clone()], 48000, bits, false);
            let a = read_any(flac, "flac").unwrap();
            let w = read_wav(&wav).unwrap();
            assert_eq!((a.sr, a.frames(), a.bits), (48000, 10_007, if bits == Bits::I16 { 16 } else { 24 }));
            assert_eq!(a.ch, w.ch, "{bits:?}: FLAC and WAV carry the same samples");
        }
        assert!(write_flac(&[l], 48000, Bits::F32, false).is_err(), "FLAC is integer only");
    }

    #[test]
    fn apples_gapless_tag_gives_the_delay_and_the_length() {
        let mut b = b"....----....meanxxxxcom.apple.iTunes....nameiTunSMPB".to_vec();
        b.extend_from_slice(b"\x00\x00\x00\x84data\x00\x00\x00\x01\x00\x00\x00\x00 00000000 00000840 00000340 000000000001D880 00000000");
        assert_eq!(itunsmpb(&b), Some((0x840, 0x1D880)));
        assert_eq!(itunsmpb(b"no tag here"), None);
        assert_eq!(mp4_edit(b"not an mp4"), None);
    }

    #[test]
    fn rejects_what_it_cannot_read() {
        assert!(read_wav(b"nope").is_err());
        assert!(read_any(b"definitely not audio".to_vec(), "mp3").unwrap_err().contains("not a supported audio file"));
        let (mut b, _) = write_wav(&[vec![0.0; 4], vec![0.0; 4]], 44100, Bits::I16, false);
        b[22] = 6; // six channels
        assert!(read_wav(&b).unwrap_err().contains("only mono and stereo"));
    }
}
