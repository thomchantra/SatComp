//! The damping band of the DELAY and REVERB modules (spec 19.5, Serum 2's HPF-BPF-LPF combo): one node, x = FREQ, y = BW.
//! BW at the top is flat (both edges off), at the bottom a narrow band-pass a quarter octave wide. Cut only: a high-pass and
//! a low-pass at the band's edges, each Butterworth (no corner peak), so it can sit in a feedback loop as damping. With the
//! band open the loop still keeps a high-pass at `FLOOR_HZ` against DC (low enough for the shimmer noise bed of 19.11).

use satcomp_dsp::biquad::{bq, hp, lp, Coef, IDENTITY};

/// The loop's DC guard when the band's low edge is off, Hz.
pub const FLOOR_HZ: f64 = 8.0;
/// BW at or above this is flat.
pub const BW_FLAT: f64 = 0.98;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// centre, 20..20000 Hz
    pub freq: f64,
    /// 0 = narrow band-pass .. 1 = flat
    pub bw: f64,
}

impl Default for Band {
    fn default() -> Self {
        Self { freq: 1500.0, bw: 0.9 }
    }
}

impl Band {
    /// The band's width in octaves (a quarter octave .. 10).
    pub fn octaves(&self) -> f64 {
        0.25 * 40f64.powf(self.bw.clamp(0.0, 1.0))
    }

    /// The edges (high-pass, low-pass) in Hz, 0 where an edge is off.
    pub fn edges(&self) -> (f64, f64) {
        if self.bw >= BW_FLAT {
            return (0.0, 0.0);
        }
        let f = self.freq.clamp(20.0, 20000.0);
        let h = 2f64.powf(0.5 * self.octaves());
        let lo = f / h;
        let hi = f * h;
        (if lo > 20.0 { lo } else { 0.0 }, if hi < 19500.0 { hi } else { 0.0 })
    }

    /// The magnitude response at `f` (dB) of the biquad pair, for the editor's graph.
    pub fn response_db(&self, f: f64) -> f64 {
        let (lo, hi) = self.edges();
        let mut g = 1.0;
        if lo > 0.0 {
            let r = f / lo;
            g *= r * r / (1.0 + r.powi(4)).sqrt();
        }
        if hi > 0.0 {
            let r = f / hi;
            g *= 1.0 / (1.0 + r.powi(4)).sqrt();
        }
        20.0 * g.max(1e-9).log10()
    }
}

/// The band as a stereo biquad pair (DELAY's loop, the wet paths).
pub struct BandFilter {
    hc: Coef,
    lc: Coef,
    hs: [[f64; 2]; 2],
    ls: [[f64; 2]; 2],
}

impl Default for BandFilter {
    fn default() -> Self {
        Self { hc: IDENTITY, lc: IDENTITY, hs: [[0.0; 2]; 2], ls: [[0.0; 2]; 2] }
    }
}

impl BandFilter {
    /// `floor`: keep the DC guard when the low edge is off (in a loop).
    pub fn set(&mut self, b: &Band, floor: bool, sr: f64) {
        let (lo, hi) = b.edges();
        let lo = if lo > 0.0 { lo } else if floor { FLOOR_HZ } else { 0.0 };
        self.hc = if lo > 0.0 { hp(lo, std::f64::consts::FRAC_1_SQRT_2, sr) } else { IDENTITY };
        self.lc = if hi > 0.0 { lp(hi.min(sr * 0.45), std::f64::consts::FRAC_1_SQRT_2, sr) } else { IDENTITY };
    }

    pub fn clear(&mut self) {
        self.hs = [[0.0; 2]; 2];
        self.ls = [[0.0; 2]; 2];
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut y = [0.0; 2];
        for c in 0..2 {
            y[c] = bq(&mut self.ls[c], &self.lc, bq(&mut self.hs[c], &self.hc, x[c]));
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_at_the_top_narrow_at_the_bottom() {
        assert_eq!(Band { freq: 1000.0, bw: 1.0 }.edges(), (0.0, 0.0));
        let (lo, hi) = Band { freq: 1000.0, bw: 0.0 }.edges();
        assert!((hi / lo - 2f64.powf(0.25)).abs() < 1e-9);
        let b = Band { freq: 1000.0, bw: 0.6 };
        assert!(b.response_db(1000.0) > -1.0 && b.response_db(40.0) < -20.0);
    }
}
