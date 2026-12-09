//! VAST (spec 19.4): the huge family, after Valhalla's "diffuse delay lines" (ValhallaShimmerNotes.pdf). A ring of eight
//! segments, each three modulated Schroeder allpasses then a delay, damping at the segment's end. The input enters segment 0
//! (left) and segment 4 (right), the ring's end feeds back to its start with FEEDBACK as the loop gain, the outputs are the
//! segment ends (even ones left, odd ones right, alternating signs).
//!
//! DIFFUSION is the allpass coefficient, 0 .. 0.91: at 0 the ring is a multi-tap delay; around 0.5 .. 0.62 the cascade of 24
//! allpasses turns every attack into a bell-shaped swell (bloom / the "backwards" sound); 0.8 .. 0.91 decays for seconds
//! with FEEDBACK at 0; past 0.91 it only spreads the same energy thinner, so the range stops there. FEEDBACK then stretches it
//! towards minutes (the loop is 1 .. 6 s long), past 100 % held by the loop shaper.

use crate::blocks::{Ap, Line, OnePole, WobRamp, WOB_STEP};
use crate::cores::Knobs;
use crate::module::frz_g;

const SEGS: usize = 8;
const APS: usize = 3;
/// Allpass lengths per segment at SIZE 1x, ms (mutually prime-ish).
const AP_MS: [[f64; APS]; SEGS] = [
    [31.1, 43.7, 57.3],
    [37.9, 49.1, 61.7],
    [29.3, 41.9, 53.9],
    [35.3, 47.3, 59.9],
    [33.7, 45.1, 55.3],
    [39.1, 51.7, 63.1],
    [30.7, 44.3, 58.1],
    [36.1, 48.7, 60.3],
];
const DL_MS: [f64; SEGS] = [113.3, 131.9, 97.1, 149.3, 121.7, 139.1, 107.9, 157.3];
/// SIZE 0..1 scales the lengths across this range.
pub const SIZE: (f64, f64) = (0.4, 3.0);
/// SIZE in ms for the display: the mean of the long delays at SIZE 0..1.
pub fn size_ms(size: f64) -> f64 {
    let s = SIZE.0 * (SIZE.1 / SIZE.0).powf(size.clamp(0.0, 1.0));
    s * DL_MS.iter().sum::<f64>() / SEGS as f64
}
pub const DIFF_MAX: f64 = 0.91;
/// `half`'s output scale: its tail came out 2.4 dB over the full ring's at note-off (Mirage on the saw chord), matched here
pub const HALF_OUT: f64 = 0.38;

pub struct Vast {
    /// segments in the ring: 8 (VAST), 4 (SHIMMER's own, `half`)
    n: usize,
    /// the segments' allpass and delay lengths at SIZE 1x, ms
    ap_ms: [[f64; APS]; SEGS],
    dl_ms: [f64; SEGS],
    /// output scale (keeps the level with fewer segments summed)
    osc: f64,
    ap: Vec<[Ap; APS]>,
    dl: Vec<Line>,
    damp: [OnePole; SEGS],
    hp: [OnePole; SEGS],
    wob: Vec<[WobRamp; APS]>,
    ap_len: [[f64; APS]; SEGS],
    dl_len: [f64; SEGS],
    /// each allpass's wobble rate factor (fixed)
    wf: [[f64; APS]; SEGS],
    /// samples until the wobbles are re-aimed
    wn: u32,
    last: f64,
}

impl Vast {
    pub fn new(sr: f64) -> Self {
        Self::build(sr, SEGS, AP_MS, DL_MS)
    }

    /// SHIMMER's ring (pass 7, spec 23.4 E): four segments, each keeping VAST's three allpasses and a delay the length of
    /// two of VAST's, so the loop is as long (the same decay and shimmer climb per pass) with half the allpasses.
    pub fn half(sr: f64) -> Self {
        let mut ap = [[0.0; APS]; SEGS];
        let mut dl = [0.0; SEGS];
        for i in 0..SEGS / 2 {
            ap[i] = AP_MS[2 * i];
            dl[i] = DL_MS[2 * i] + DL_MS[2 * i + 1];
        }
        Self::build(sr, SEGS / 2, ap, dl)
    }

    fn build(sr: f64, n: usize, ap_ms: [[f64; APS]; SEGS], dl_ms: [f64; SEGS]) -> Self {
        let ms = sr * 0.001;
        let wmax = 0.004 * sr;
        Self {
            n,
            ap_ms,
            dl_ms,
            osc: if n == SEGS { 0.5 } else { HALF_OUT },
            ap: (0..n).map(|i| ap_ms[i].map(|m| Ap::new((m * ms * SIZE.1 + wmax * 2.0) as usize + 16))).collect(),
            dl: (0..n).map(|i| Line::new((dl_ms[i] * ms * SIZE.1) as usize + 16)).collect(),
            damp: [OnePole::default(); SEGS],
            hp: [OnePole::default(); SEGS],
            wob: (0..n).map(|i| core::array::from_fn(|j| WobRamp::new(500 + (i * APS + j) as u64))).collect(),
            ap_len: [[0.0; APS]; SEGS],
            dl_len: [0.0; SEGS],
            wf: core::array::from_fn(|i| core::array::from_fn(|j| 0.7 + 0.09 * (i * APS + j) as f64 % 0.6)),
            wn: 0,
            last: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.ap.iter_mut().flatten().for_each(|a| a.line.clear());
        self.dl.iter_mut().for_each(|l| l.clear());
        self.damp.iter_mut().for_each(|d| d.reset());
        self.hp.iter_mut().for_each(|d| d.reset());
        self.last = 0.0;
    }

    /// The lengths for SIZE (per block).
    pub fn set(&mut self, k: &Knobs) {
        let ms = k.sr * 0.001;
        let s = SIZE.0 * (SIZE.1 / SIZE.0).powf(k.size.clamp(0.0, 1.0));
        for i in 0..self.n {
            for j in 0..APS {
                self.ap_len[i][j] = self.ap_ms[i][j] * ms * s;
            }
            self.dl_len[i] = (self.dl_ms[i] * ms * s).min(self.dl[i].cap() - 4.0);
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], k: &Knobs, frz: f64) -> [f64; 2] {
        self.tick_fx(x, k, frz, |v| v)
    }

    /// `tick` with `fx` on the ring's return path, before the loop gain (SHIMMER's pitch shifter).
    #[inline]
    pub fn tick_fx<F: FnMut(f64) -> f64>(&mut self, x: [f64; 2], k: &Knobs, frz: f64, mut fx: F) -> [f64; 2] {
        let gd = DIFF_MAX * k.diff.clamp(0.0, 1.0);
        let a = k.damp_a + (1.0 - k.damp_a) * frz;
        let hp_a = k.hp(frz);
        let g = frz_g(k.fb.clamp(0.0, 1.2), frz, k.frz_tg);
        let inx = [x[0] * (1.0 - frz), x[1] * (1.0 - frz)];
        let mut v = k.shape(self.last * g) + inx[0];
        let mut out = [0.0; 2];
        let n = self.n;
        if self.wn == 0 {
            for i in 0..n {
                for j in 0..APS {
                    self.wob[i][j].aim(k.wob_inc * self.wf[i][j], k.wob_rnd);
                }
            }
            self.wn = WOB_STEP;
        }
        self.wn -= 1;
        for i in 0..n {
            if i == n / 2 {
                v += inx[1];
            }
            for j in 0..APS {
                let w = self.wob[i][j].next() * k.wob;
                v = self.ap[i][j].tick(v, self.ap_len[i][j] + w + k.wob + 2.0, gd);
            }
            let z = self.dl[i].read(self.dl_len[i]);
            self.dl[i].push(v);
            v = self.hp[i].hp(self.damp[i].lp(z, a), hp_a);
            let s = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
            out[i % 2] += s * v;
        }
        self.last = fx(v);
        [out[0] * self.osc, out[1] * self.osc]
    }
}
