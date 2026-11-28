//! Offline analysis helpers for the audit and its tests: a radix-2 FFT, a Hann-windowed amplitude spectrum read in
//! sine-amplitude units, test signal generators and RMS.

use std::f64::consts::PI;

/// In-place iterative radix-2 FFT. `re.len()` must be a power of two.
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Amplitude spectrum of the last `n` samples of `x` (Hann window), in sine-amplitude units: a sine of amplitude A on a
/// bin centre reads A.
pub struct Spec {
    amp: Vec<f64>,
    sr: f64,
    n: usize,
}

impl Spec {
    pub fn new(x: &[f64], n: usize, sr: f64) -> Self {
        let x = &x[x.len() - n..];
        let mut re: Vec<f64> = x.iter().enumerate().map(|(k, v)| v * (0.5 - 0.5 * (2.0 * PI * k as f64 / n as f64).cos())).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        let sw = n as f64 * 0.5;
        let amp = (0..n / 2).map(|k| 2.0 * (re[k] * re[k] + im[k] * im[k]).sqrt() / sw).collect();
        Self { amp, sr, n }
    }

    /// Level in dBFS of the strongest bin within +-2 bins of `f`.
    pub fn db_at(&self, f: f64) -> f64 {
        let c = (f * self.n as f64 / self.sr).round() as i64;
        let m = (c - 2..=c + 2).filter(|k| *k >= 0 && (*k as usize) < self.amp.len()).map(|k| self.amp[k as usize]).fold(0.0, f64::max);
        20.0 * (m + 1e-12).log10()
    }
}

/// `f` moved onto the nearest bin centre of an `n`-point analysis at `sr` (coherent sines, no leakage).
pub fn bin_freq(f: f64, n: usize, sr: f64) -> f64 {
    (f * n as f64 / sr).round() * sr / n as f64
}

pub fn db_amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

pub fn sine(f: f64, db: f64, len: usize, sr: f64) -> Vec<f64> {
    let a = db_amp(db);
    (0..len).map(|k| a * (2.0 * PI * f * k as f64 / sr).sin()).collect()
}

pub fn add(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

/// Deterministic white noise in [-1, 1] (LCG), for level tests.
pub fn noise(len: usize, seed: u64) -> Vec<f64> {
    let mut s = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (0..len)
        .map(|_| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
        })
        .collect()
}

pub fn rms_db(x: &[f64]) -> f64 {
    10.0 * ((x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64) + 1e-20).log10()
}
