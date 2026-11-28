//! Measurements for the run summary: sample peak, RMS, true peak (ITU-R BS.1770-4 annex 2: oversampled to at least 192 kHz)
//! and integrated loudness (BS.1770-4: K-weighting, 400 ms blocks with 75 % overlap, absolute gate -70 LUFS, relative gate
//! -10 LU). Mono is one channel at weight 1, stereo two.

fn db(x: f64) -> f64 {
    if x > 0.0 {
        20.0 * x.log10()
    } else {
        f64::NEG_INFINITY
    }
}

/// Highest absolute sample, dBFS.
pub fn peak_dbfs(ch: &[&[f32]]) -> f64 {
    db(ch.iter().flat_map(|c| c.iter()).fold(0.0f32, |m, v| m.max(v.abs())) as f64)
}

/// RMS over every sample of every channel, dBFS.
pub fn rms_dbfs(ch: &[&[f32]]) -> f64 {
    let n: usize = ch.iter().map(|c| c.len()).sum();
    if n == 0 {
        return f64::NEG_INFINITY;
    }
    let s: f64 = ch.iter().flat_map(|c| c.iter()).map(|&v| v as f64 * v as f64).sum();
    db((s / n as f64).sqrt())
}

/// True peak, dBTP: the signal oversampled 4x (2x at 96 kHz and above 48 kHz, none from 192 kHz) by a windowed-sinc
/// interpolator, the highest absolute value of the original and interpolated samples.
pub fn true_peak_dbtp(ch: &[&[f32]], sr: u32) -> f64 {
    let up = if sr <= 48_000 {
        4
    } else if sr <= 96_000 {
        2
    } else {
        1
    };
    if up == 1 {
        return peak_dbfs(ch);
    }
    const PER_PHASE: usize = 24;
    let taps = up * PER_PHASE;
    let centre = (taps as f64 - 1.0) / 2.0;
    // low-pass at the original Nyquist, Blackman window; phase p's taps interpolate at fraction p / up
    let h: Vec<f64> = (0..taps)
        .map(|n| {
            let x = (n as f64 - centre) / up as f64;
            let sinc = if x.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
            let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / (taps - 1) as f64).cos() + 0.08 * (4.0 * std::f64::consts::PI * n as f64 / (taps - 1) as f64).cos();
            sinc * w
        })
        .collect();
    let mut peak = 0.0f64;
    for c in ch {
        for &v in c.iter() {
            peak = peak.max(v.abs() as f64);
        }
        for i in 0..c.len() + PER_PHASE {
            for p in 0..up {
                let mut acc = 0.0;
                for k in 0..PER_PHASE {
                    let idx = i as isize - k as isize;
                    if idx >= 0 && (idx as usize) < c.len() {
                        acc += c[idx as usize] as f64 * h[p + k * up];
                    }
                }
                peak = peak.max(acc.abs());
            }
        }
    }
    db(peak)
}

/// A biquad (direct form I) for the K-weighting.
struct Bq {
    b: [f64; 3],
    a: [f64; 3],
    x: [f64; 2],
    y: [f64; 2],
}

impl Bq {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[1] * self.y[0] - self.a[2] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The two K-weighting stages (high shelf, then high pass) for `sr`, from the analogue prototypes as libebur128 derives them.
fn k_weighting(sr: f64) -> [Bq; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (std::f64::consts::PI * f0 / sr).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Bq { b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0], a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], x: [0.0; 2], y: [0.0; 2] };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (std::f64::consts::PI * f0 / sr).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Bq { b: [1.0, -2.0, 1.0], a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], x: [0.0; 2], y: [0.0; 2] };
    [shelf, hp]
}

/// Integrated loudness, LUFS; None when nothing passes the gates (silence, or shorter than one 400 ms block).
pub fn lufs_integrated(ch: &[&[f32]], sr: u32) -> Option<f64> {
    let n = ch.first()?.len();
    let block = (0.4 * sr as f64).round() as usize;
    let hop = block / 4;
    if n < block || hop == 0 {
        return None;
    }
    // K-weighted squares per channel, summed into 100 ms steps
    let steps = n / hop;
    let mut step_ms = vec![0.0f64; steps];
    for c in ch {
        let mut f = k_weighting(sr as f64);
        for (i, &v) in c.iter().enumerate().take(steps * hop) {
            let s = f[0].run(v as f64);
            let y = f[1].run(s);
            step_ms[i / hop] += y * y;
        }
    }
    let loud = |ms: f64| -0.691 + 10.0 * ms.log10();
    // each block: four steps (75 % overlap), mean square per channel summed over channels (weights 1)
    let blocks: Vec<f64> = (0..=steps - 4).map(|b| step_ms[b..b + 4].iter().sum::<f64>() / block as f64).collect();
    let above_abs: Vec<f64> = blocks.iter().copied().filter(|&z| z > 0.0 && loud(z) > -70.0).collect();
    if above_abs.is_empty() {
        return None;
    }
    let rel = loud(above_abs.iter().sum::<f64>() / above_abs.len() as f64) - 10.0;
    let gated: Vec<f64> = above_abs.into_iter().filter(|&z| loud(z) > rel).collect();
    if gated.is_empty() {
        return None;
    }
    Some(loud(gated.iter().sum::<f64>() / gated.len() as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, amp: f64, sr: u32, secs: f64, phase: f64) -> Vec<f32> {
        (0..(sr as f64 * secs) as usize).map(|i| (amp * (2.0 * std::f64::consts::PI * f * i as f64 / sr as f64 + phase).sin()) as f32).collect()
    }

    /// EBU Tech 3341 test 1: a stereo 1 kHz sine at -23 dBFS reads -23.0 LUFS (+-0.1); at another rate too.
    #[test]
    fn a_minus_23_dbfs_stereo_sine_reads_minus_23_lufs() {
        for sr in [44100, 48000, 96000] {
            let s = sine(1000.0, 10f64.powf(-23.0 / 20.0), sr, 10.0, 0.0);
            let l = lufs_integrated(&[&s, &s], sr).unwrap();
            assert!((l - -23.0).abs() < 0.1, "{sr} Hz: {l}");
        }
        assert!(lufs_integrated(&[&vec![0.0; 48000]], 48000).is_none(), "silence passes no gate");
        assert!(lufs_integrated(&[&vec![0.1; 1000]], 48000).is_none(), "shorter than a block");
    }

    /// A sine at a quarter of the rate, sampled 45 degrees off its peaks: every sample is at 0.707 of the peak, the true
    /// peak is the full amplitude (+3 dB over the sample peak).
    #[test]
    fn the_true_peak_finds_what_falls_between_samples() {
        let s = sine(12000.0, 0.5, 48000, 1.0, std::f64::consts::FRAC_PI_4);
        let sp = peak_dbfs(&[&s]);
        let tp = true_peak_dbtp(&[&s], 48000);
        assert!((sp - db(0.5 * 0.7071)).abs() < 0.05, "sample peak {sp}");
        assert!((tp - db(0.5)).abs() < 0.15, "true peak {tp}");
        assert!(true_peak_dbtp(&[&s], 192000) == sp, "no oversampling from 192 kHz");
    }

    #[test]
    fn peak_and_rms_of_known_signals() {
        let s = sine(1000.0, 0.5, 48000, 1.0, 0.0);
        assert!((peak_dbfs(&[&s]) - db(0.5)).abs() < 0.01);
        assert!((rms_dbfs(&[&s]) - db(0.5 / 2f64.sqrt())).abs() < 0.01);
        assert_eq!(peak_dbfs(&[&[0.0f32; 4]]), f64::NEG_INFINITY);
    }
}
