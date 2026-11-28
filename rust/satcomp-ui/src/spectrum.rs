//! FFT spectrum analyser for the viewports: 4096-point Hann window over the newest tap samples, smoothed in dB (fast attack,
//! slower release), then resampled to log-spaced screen columns with the usual +4.5 dB/oct tilt so pink noise reads flat.

use crate::fft::fft;

pub struct Spectrum {
    win: Vec<f32>,
    /// smoothed magnitude per bin in dB (2049 bins)
    pub db: Vec<f32>,
    t: f64,
    /// averaging speed (see the `SPEED_*` constants)
    pub speed: u8,
    /// what `columns` reads: `db` eased toward its latest analysis every frame, so the slow views glide instead of stepping
    shown: Vec<f32>,
    tick: f64,
}

/// Master view: very slow, power-averaged, smoothed across a third of an octave (for judging the balance of a whole mix).
pub const SPEED_RMS: u8 = 0;
/// Slower refresh and fall than the default.
pub const SPEED_SLOW: u8 = 1;
/// The default.
pub const SPEED_MED: u8 = 2;
/// Quick fall, follows transients instead of averaging them.
pub const SPEED_FAST: u8 = 3;

impl Default for Spectrum {
    fn default() -> Self {
        Self::new()
    }
}

impl Spectrum {
    pub const N: usize = 4096;

    pub fn new() -> Self {
        let win = (0..Self::N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / Self::N as f32).cos()).collect();
        Self { win, db: vec![-140.0; Self::N / 2 + 1], t: 0.0, speed: SPEED_MED, shown: vec![-140.0; Self::N / 2 + 1], tick: 0.0 }
    }

    /// Re-base the update clock (the egui clock restarts when the editor window is reopened).
    pub fn rebase(&mut self, now: f64) {
        self.t = now;
        self.tick = now;
    }

    /// (minimum seconds between analyses, rise, fall) of the smoothing, per analysis, for the current speed.
    fn timing(&self) -> (f64, f32, f32) {
        match self.speed {
            SPEED_RMS => (0.1, 0.06, 0.03),
            SPEED_SLOW => (0.06, 0.3, 0.05),
            SPEED_FAST => (0.03, 0.6, 0.5),
            _ => (0.03, 0.6, 0.12),
        }
    }

    /// Analyse at most every 30 ms (slower views less often). `head` = write position of the tap ring, `get(i)` reads sample `i` of it.
    pub fn update(&mut self, now: f64, head: usize, get: impl Fn(usize) -> f32) {
        self.analyse(now, head, get);
        // glide: the slow views analyse a few times a second, the picture follows every frame
        let tau = match self.speed {
            SPEED_RMS => 0.07,
            SPEED_SLOW => 0.04,
            _ => 0.0,
        };
        let dt = (now - self.tick).clamp(0.0, 0.25);
        self.tick = now;
        let a = if tau > 0.0 { 1.0 - (-dt / tau).exp() as f32 } else { 1.0 };
        for (s, d) in self.shown.iter_mut().zip(&self.db) {
            *s += (*d - *s) * a;
        }
    }

    fn analyse(&mut self, now: f64, head: usize, get: impl Fn(usize) -> f32) {
        let (period, rise, fall) = self.timing();
        if now - self.t < period {
            return;
        }
        self.t = now;
        let mut re = vec![0.0f32; Self::N];
        let mut im = vec![0.0f32; Self::N];
        let ix = head.wrapping_sub(Self::N);
        for i in 0..Self::N {
            re[i] = get(ix.wrapping_add(i)) * self.win[i];
        }
        fft(&mut re, &mut im);
        for k in 0..=Self::N / 2 {
            let db = 8.6858896 * ((re[k] * re[k] + im[k] * im[k]).sqrt() * 0.0009765625 + 0.0000001).ln();
            let sp = &mut self.db[k];
            *sp += (db - *sp) * if db > *sp { rise } else { fall };
        }
    }

    /// Level in dB (tilt-compensated) for `n` log-spaced columns from 20 Hz to 20 kHz. The RMS speed averages the power over a
    /// third of an octave around each column, so the picture is a smooth tonal balance instead of single partials.
    pub fn columns(&self, n: usize, sample_rate: f32) -> Vec<f32> {
        let c = self.columns_raw(n, sample_rate);
        if self.speed != SPEED_RMS || n < 8 {
            return c;
        }
        // 1/3 octave = n / 29.9 columns wide; a prefix sum of the power makes the box average cheap
        let half = ((n as f32 / 29.9) * 0.5).round().max(1.0) as usize;
        let mut pre = Vec::with_capacity(n + 1);
        pre.push(0.0f64);
        for v in &c {
            pre.push(pre[pre.len() - 1] + 10f64.powf(*v as f64 * 0.1));
        }
        (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
                (10.0 * ((pre[b] - pre[a]) / (b - a) as f64).max(1e-14).log10()) as f32
            })
            .collect()
    }

    fn columns_raw(&self, n: usize, sample_rate: f32) -> Vec<f32> {
        let bw = sample_rate / Self::N as f32;
        let top = (Self::N / 2) as f32;
        (0..n)
            .map(|i| {
                let flo = 20.0 * (i as f32 / n as f32 * 6.9077553).exp();
                let fhi = 20.0 * ((i + 1) as f32 / n as f32 * 6.9077553).exp();
                let bl = (flo / bw).min(top - 2.0);
                let bh = (fhi / bw).min(top - 1.0);
                let mut v;
                if bh - bl < 1.0 {
                    let k = bl.floor() as usize;
                    let fr = bl - k as f32;
                    v = self.shown[k] + (self.shown[k + 1] - self.shown[k]) * fr;
                } else {
                    v = -140.0;
                    let (mut k, kk) = (bl.floor() as usize, bh.floor() as usize);
                    let mut cnt = 0;
                    while k <= kk && cnt < 512 {
                        v = v.max(self.shown[k]);
                        k += 1;
                        cnt += 1;
                    }
                }
                v + 6.4921 * ((flo * fhi).sqrt() / 1000.0).ln()
            })
            .collect()
    }
}

/// Screen x for a frequency on the 20 Hz .. 20 kHz log axis.
pub fn freq_to_x(f: f32, x0: f32, w: f32) -> f32 {
    x0 + (f.max(20.0) / 20.0).ln() / 6.9077553 * w
}

/// Frequency for a screen x on the 20 Hz .. 20 kHz log axis.
pub fn x_to_freq(x: f32, x0: f32, w: f32) -> f32 {
    20.0 * (((x - x0) / w).clamp(0.0, 1.0) * 6.9077553).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_peaks_at_its_log_column() {
        let sr = 48000.0f32;
        let mut sp = Spectrum::new();
        let sig: Vec<f32> = (0..8192).map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr).sin()).collect();
        for k in 0..30 {
            sp.update(1.0 + k as f64 * 0.05, 8192, |i| sig[i % 8192]);
        }
        let cols = sp.columns(400, sr);
        let peak = cols.iter().cloned().enumerate().fold((0, -999.0f32), |a, (i, v)| if v > a.1 { (i, v) } else { a }).0;
        let expect = ((1000.0f32 / 20.0).ln() / 6.9077553 * 400.0) as i32;
        assert!((peak as i32 - expect).abs() <= 3, "{peak} vs {expect}");
    }

    #[test]
    fn the_rms_speed_smooths_a_partial_over_a_third_of_an_octave_and_falls_slower_than_fast() {
        let sr = 48000.0f32;
        let sig: Vec<f32> = (0..8192).map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr).sin()).collect();
        let run = |speed: u8| {
            let mut sp = Spectrum::new();
            sp.speed = speed;
            for k in 0..80 {
                sp.update(1.0 + k as f64 * 0.12, 8192, |i| sig[i % 8192]);
            }
            sp
        };
        let (med, rms) = (run(SPEED_MED).columns(400, sr), run(SPEED_RMS).columns(400, sr));
        let width = |c: &[f32]| {
            let pk = c.iter().cloned().fold(-999.0f32, f32::max);
            c.iter().filter(|&&v| v > pk - 6.0).count()
        };
        assert!(width(&rms) > width(&med), "{} vs {}", width(&rms), width(&med));
        // after the signal stops, FAST has fallen further than SLOW in the same time
        let drop = |speed: u8| {
            let mut sp = run(SPEED_MED);
            let before = sp.db[85];
            sp.speed = speed;
            for k in 0..10 {
                sp.update(20.0 + k as f64 * 0.12, 8192, |_| 0.0);
            }
            before - sp.db[85]
        };
        assert!(drop(SPEED_FAST) > drop(SPEED_SLOW));
    }

    #[test]
    fn axis_mapping_round_trips() {
        for f in [20.0, 100.0, 1000.0, 20000.0] {
            let x = freq_to_x(f, 10.0, 400.0);
            assert!((x_to_freq(x, 10.0, 400.0) - f).abs() / f < 1e-3);
        }
    }
}
