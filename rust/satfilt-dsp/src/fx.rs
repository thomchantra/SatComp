//! The creative cores (families 4..12 of the frozen id table): DUAL / TRIPLE spread filters, ALLPASS (phaser bank), COMB,
//! RINGMOD, FSHIFT, CRUSH (sample and hold), FORMANT and TANK (a small feedback delay network). Mono, f64, one set of
//! `FilterParams` read through `set`; the cutoff is whatever is natural for the family (centre, delay, carrier, hold rate,
//! shift, damping) and `p1..p3` (0..1) are relabelled per family:
//!
//! ```text
//! DUAL     mode: pair, interpolated LL .. HH       p1 SPREAD (0..2 oct each side)
//! TRIPLE   mode: L/B/H, H/B/L, B/B/B               p1 SPREAD
//! ALLPASS  mode: stages 1..12                      p1 SPREAD (0..4 oct)            res = feedback
//! COMB     mode: + / - / both                      p1 DAMP                         res = feedback
//! RINGMOD  mode: ring .. AM                        p1 HPF  p2 LPF  (wet band)
//! FSHIFT   mode: down .. both .. up                p1 HPF  p2 LPF  (cutoff = shift in Hz)
//! CRUSH    mode: hold / hold- / glide              p1 BITS p2 JITTER               cutoff = bandwidth (hold rate 2x)
//! FORMANT  mode: vowel A E I O U                   p1 VOICE (bass .. soprano)      cutoff = shift  res = sharpness
//! TANK     mode: low cut                           p1 SIZE p2 DIFFUSION p3 WIDTH p4 LPF   cutoff = damping  res = decay
//! ```
//! The shaper is in the feedback of ALLPASS / COMB / TANK, on each tap of DUAL / TRIPLE and on each band of FORMANT when
//! `Shaper::on` (the LOOP stage); RINGMOD / FSHIFT / CRUSH have no loop (the filter runs LOOP as POST for them).

use crate::core::{Resp, Shaper, Svf};
use crate::filter::{Family, FilterParams};
use std::f64::consts::{PI, TAU};

/// TPT SVF section (state-variable, zero-delay): `tick` returns (hp, bp, lp).
#[derive(Clone, Copy, Default)]
struct Sec2 {
    s1: f64,
    s2: f64,
}

impl Sec2 {
    #[inline]
    fn tick(&mut self, x: f64, g: f64, r2: f64) -> (f64, f64, f64) {
        let hp = (x - (r2 + g) * self.s1 - self.s2) / (1.0 + r2 * g + g * g);
        let bp = g * hp + self.s1;
        let lp = g * bp + self.s2;
        self.s1 = 2.0 * bp - self.s1;
        self.s2 = 2.0 * lp - self.s2;
        (hp, bp, lp)
    }
}

#[inline]
fn warp(fc: f64, sr: f64) -> f64 {
    (PI * fc.clamp(5.0, sr * 0.45) / sr).tan()
}

#[derive(Clone, Copy, Default)]
struct OnePole {
    z: f64,
}

impl OnePole {
    #[inline]
    fn lp(&mut self, x: f64, a: f64) -> f64 {
        self.z += a * (x - self.z);
        self.z
    }
}

fn coef(fc: f64, sr: f64) -> f64 {
    1.0 - (-TAU * fc.clamp(1.0, sr * 0.45) / sr).exp()
}

/// First-order allpass of the Hilbert pair, in z^2: `y = a2 x + x[n-2] - a2 y[n-2]`.
#[derive(Clone, Copy, Default)]
struct Ap2 {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Ap2 {
    #[inline]
    fn tick(&mut self, x: f64, a2: f64) -> f64 {
        let y = a2 * x + self.x2 - a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

const HIL_A: [f64; 4] = [0.6923878, 0.9360654322959, 0.9882295226860, 0.9987488452737];
const HIL_B: [f64; 4] = [0.4021921162426, 0.8561710882420, 0.9722909545651, 0.9952884791278];

/// Vowel formants (Hz) and amplitudes (dB): A E I O U, three formants (adult male, public data).
const VOWELS: [([f64; 3], [f64; 3]); 5] = [
    ([800.0, 1150.0, 2800.0], [0.0, -6.0, -12.0]),
    ([350.0, 2000.0, 2800.0], [0.0, -10.0, -14.0]),
    ([270.0, 2140.0, 2950.0], [0.0, -12.0, -16.0]),
    ([450.0, 800.0, 2830.0], [0.0, -6.0, -14.0]),
    ([325.0, 700.0, 2700.0], [0.0, -10.0, -16.0]),
];
const VOICES: [f64; 4] = [0.85, 1.0, 1.15, 1.35];

const COMB_N: usize = 1 << 15;
const TANK_N: usize = 1 << 14;

pub struct Fx {
    sr: f64,
    fam: Family,
    // parameters as set
    fc: f64,
    res: f64,
    mode: f64,
    p: [f64; 3],
    p4: f64,
    ch: u8,
    slope: u32,
    qmax: f64,
    // DUAL / TRIPLE
    taps: [Svf; 3],
    tap_w: [f64; 3],
    tap_scale: f64,
    n_taps: usize,
    // ALLPASS
    ap: [Sec2; 12],
    ap_g: [f64; 12],
    ap_n: usize,
    ap_fb: f64,
    last: f64,
    // COMB
    buf: Vec<f64>,
    wi: usize,
    comb_d: f64,
    comb_fb: f64,
    damp: OnePole,
    damp_a: f64,
    // CRUSH
    phase: f64,
    interval: f64,
    held: f64,
    held_prev: f64,
    rng: u64,
    // RING / FSHIFT
    car: f64,
    hil_a: [Ap2; 4],
    hil_b: [Ap2; 4],
    hil_dly: f64,
    wet_hp: OnePole,
    wet_hp2: OnePole,
    wet_lp: OnePole,
    wet_lp2: OnePole,
    hp_a: f64,
    lp_a: f64,
    // FORMANT
    fm: [Sec2; 3],
    fm_g: [f64; 3],
    fm_amp: [f64; 3],
    fm_r2: f64,
    // TANK
    tb: Vec<f64>,
    tw: usize,
    t_len: [f64; 4],
    t_lp: [OnePole; 4],
    t_hp: [OnePole; 4],
    t_hpa: f64,
    t_olp: OnePole,
    t_olpa: f64,
    t_a: f64,
    t_fb: f64,
    t_dif: f64,
    t_ap: [(Vec<f64>, usize); 2],
}

impl Fx {
    pub fn new(sr: f64) -> Self {
        Self {
            sr,
            fam: Family::Dual,
            fc: 1000.0,
            res: 0.0,
            mode: 0.0,
            p: [0.5; 3],
            p4: 0.0,
            ch: 0,
            slope: 12,
            qmax: 10.0,
            taps: [Svf::new(), Svf::new(), Svf::new()],
            tap_w: [0.0; 3],
            tap_scale: 1.0,
            n_taps: 2,
            ap: [Sec2::default(); 12],
            ap_g: [0.1; 12],
            ap_n: 4,
            ap_fb: 0.0,
            last: 0.0,
            buf: Vec::new(),
            wi: 0,
            comb_d: 48.0,
            comb_fb: 0.0,
            damp: OnePole::default(),
            damp_a: 1.0,
            phase: 0.0,
            interval: 10.0,
            held: 0.0,
            held_prev: 0.0,
            rng: 0x1234_5678_9abc_def1,
            car: 0.0,
            hil_a: [Ap2::default(); 4],
            hil_b: [Ap2::default(); 4],
            hil_dly: 0.0,
            wet_hp: OnePole::default(),
            wet_hp2: OnePole::default(),
            wet_lp: OnePole::default(),
            wet_lp2: OnePole::default(),
            hp_a: 0.0,
            lp_a: 1.0,
            fm: [Sec2::default(); 3],
            fm_g: [0.1; 3],
            fm_amp: [1.0; 3],
            fm_r2: 0.3,
            tb: Vec::new(),
            tw: 0,
            t_len: [1000.0; 4],
            t_lp: [OnePole::default(); 4],
            t_hp: [OnePole::default(); 4],
            t_hpa: 0.0,
            t_olp: OnePole::default(),
            t_olpa: 1.0,
            t_a: 1.0,
            t_fb: 0.5,
            t_dif: 0.0,
            t_ap: [(Vec::new(), 0), (Vec::new(), 0)],
        }
    }

    pub fn reset(&mut self) {
        for t in self.taps.iter_mut() {
            t.reset();
        }
        self.ap = [Sec2::default(); 12];
        self.last = 0.0;
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.damp = OnePole::default();
        self.phase = 0.0;
        self.held = 0.0;
        self.held_prev = 0.0;
        self.hil_a = [Ap2::default(); 4];
        self.hil_b = [Ap2::default(); 4];
        self.hil_dly = 0.0;
        self.wet_hp = OnePole::default();
        self.wet_hp2 = OnePole::default();
        self.wet_lp = OnePole::default();
        self.wet_lp2 = OnePole::default();
        self.fm = [Sec2::default(); 3];
        self.tb.iter_mut().for_each(|v| *v = 0.0);
        self.t_lp = [OnePole::default(); 4];
        self.t_hp = [OnePole::default(); 4];
        self.t_olp = OnePole::default();
        for a in self.t_ap.iter_mut() {
            a.0.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    /// Band-limit of the shift / ring wet signal: p1 sets a high-pass 20 Hz .. 2 kHz, p2 a low-pass 20 kHz .. 200 Hz.
    fn band(&mut self) {
        self.hp_a = coef(20.0 * 100f64.powf(self.p[0]), self.sr);
        self.lp_a = coef(20000.0 * 0.01f64.powf(self.p[1]), self.sr);
    }

    pub fn set(&mut self, p: &FilterParams, sr: f64) {
        let first = self.fam != p.family || (self.sr - sr).abs() > 0.5;
        self.sr = sr;
        self.fam = p.family;
        self.fc = p.cutoff.clamp(20.0, sr * 0.45);
        self.res = p.res.clamp(0.0, 1.0);
        self.mode = if p.mode < 0.0 { 0.0 } else { p.mode.clamp(0.0, 1.0) };
        self.p = [p.p1.clamp(0.0, 1.0), p.p2.clamp(0.0, 1.0), p.p3.clamp(0.0, 1.0)];
        self.ch = p.ch;
        self.p4 = p.p4.clamp(0.0, 1.0);
        self.slope = p.slope;
        self.qmax = p.qmax;
        match p.family {
            Family::Dual | Family::Triple => self.set_spread(),
            Family::Allpass => self.set_allpass(),
            Family::Comb => self.set_comb(),
            Family::Crush => self.set_crush(),
            Family::RingMod | Family::FShift => self.band(),
            Family::Formant => self.set_formant(),
            Family::Tank => self.set_tank(first),
            _ => {}
        }
    }

    fn set_spread(&mut self) {
        let sp = (self.p[0] * 2.0).exp2();
        let (fa, fb) = (self.fc / sp, (self.fc * sp).min(self.sr * 0.45));
        // each tap's shape is a position 0 LP .. 0.5 BP .. 1 HP; MODE walks a polyline through the anchor combinations, so the
        // pair (or set) interpolates continuously instead of jumping
        let (shapes, w, n, fcs): ([f64; 3], f64, usize, [f64; 3]);
        if self.fam == Family::Dual {
            // LL LB LH BB BH HH (the lower tap first), anchor level scale
            const A: [([f64; 2], f64); 6] = [([0.0, 0.0], 0.5), ([0.0, 0.5], 1.0), ([0.0, 1.0], 1.0), ([0.5, 0.5], 0.5), ([0.5, 1.0], 1.0), ([1.0, 1.0], 0.5)];
            let t = self.mode * 5.0;
            let (i, f) = ((t as usize).min(4), t - (t as usize).min(4) as f64);
            let (p, q) = (&A[i], &A[i + 1]);
            shapes = [p.0[0] + (q.0[0] - p.0[0]) * f, p.0[1] + (q.0[1] - p.0[1]) * f, 0.0];
            w = p.1 + (q.1 - p.1) * f;
            n = 2;
            fcs = [fa, fb, fb];
        } else {
            // L/B/H, H/B/L, B/B/B
            const A: [([f64; 3], f64); 3] = [([0.0, 0.5, 1.0], 1.0), ([1.0, 0.5, 0.0], 0.5), ([0.5, 0.5, 0.5], 0.5)];
            let t = self.mode * 2.0;
            let (i, f) = ((t as usize).min(1), t - (t as usize).min(1) as f64);
            let (p, q) = (&A[i], &A[i + 1]);
            shapes = [p.0[0] + (q.0[0] - p.0[0]) * f, p.0[1] + (q.0[1] - p.0[1]) * f, p.0[2] + (q.0[2] - p.0[2]) * f];
            w = p.1 + (q.1 - p.1) * f;
            n = 3;
            fcs = [fa, self.fc, fb];
        }
        self.n_taps = n;
        for i in 0..n {
            let s = shapes[i];
            // the cascade structure follows the position (pure LP / HP keep odd pole counts, in between an even count)
            let structure = if s < 0.001 { Resp::Lp } else if s > 0.999 { Resp::Hp } else { Resp::Bp };
            self.taps[i].set(fcs[i], self.res, self.sr, self.slope, structure, self.qmax);
            self.taps[i].set_morph(Some(s));
        }
        self.tap_scale = w;
    }

    fn set_allpass(&mut self) {
        self.ap_n = 1 + (self.mode * 11.0).round() as usize;
        let n = self.ap_n;
        let spread = self.p[0] * 4.0;
        for i in 0..n {
            let pos = if n > 1 { i as f64 / (n - 1) as f64 - 0.5 } else { 0.0 };
            self.ap_g[i] = warp((self.fc * (spread * pos).exp2()).clamp(20.0, self.sr * 0.45), self.sr);
        }
        self.ap_fb = self.res * 0.9;
    }

    fn set_comb(&mut self) {
        if self.buf.is_empty() {
            self.buf = vec![0.0; COMB_N];
        }
        let m = self.mode;
        let mut d = self.sr / self.fc;
        // + / - / both (both: the + and - combs in series, i.e. a delay of twice the period)
        self.comb_fb = self.res * 0.97 * if m < 1.0 / 3.0 { 1.0 } else if m < 2.0 / 3.0 { -1.0 } else { 1.0 };
        if m >= 2.0 / 3.0 {
            d *= 2.0;
        }
        self.comb_d = d.clamp(2.0, (COMB_N - 4) as f64);
        self.damp_a = coef(20000.0 * 0.025f64.powf(self.p[0]), self.sr);
    }

    fn set_crush(&mut self) {
        // the cutoff is the bandwidth of the reduced rate: hold rate = 2 x cutoff (measured on Serum 2's SampHold)
        self.interval = (self.sr / (2.0 * self.fc)).max(1.0);
    }

    fn set_formant(&mut self) {
        let pos = self.mode * 4.0;
        let (i, f) = ((pos as usize).min(3), pos - (pos as usize).min(3) as f64);
        let (a, b) = (&VOWELS[i], &VOWELS[i + 1]);
        let shift = 2f64.powf((self.fc / 1000.0).log2() * 0.4);
        let voice = VOICES[((self.p[0] * 4.0) as usize).min(3)];
        let q = 4.0 + self.res * 16.0;
        self.fm_r2 = 1.0 / q;
        for k in 0..3 {
            let fr = (a.0[k].ln() * (1.0 - f) + b.0[k].ln() * f).exp() * shift * voice;
            let db = a.1[k] * (1.0 - f) + b.1[k] * f;
            self.fm_g[k] = warp(fr.clamp(40.0, self.sr * 0.45), self.sr);
            self.fm_amp[k] = 10f64.powf(db / 20.0);
        }
    }

    fn set_tank(&mut self, first: bool) {
        if self.tb.is_empty() || first {
            self.tb = vec![0.0; TANK_N * 4];
            self.tw = 0;
            self.t_ap = [(vec![0.0; 2048], 0), (vec![0.0; 2048], 0)];
        }
        const MS: [f64; 4] = [29.7, 37.1, 41.1, 43.7];
        let size = 0.3 + 1.7 * self.p[0];
        let width = 1.0 + self.p[2] * 0.12 * if self.ch == 0 { -1.0 } else { 1.0 };
        for k in 0..4 {
            self.t_len[k] = (MS[k] * 0.001 * self.sr * size * width).clamp(8.0, (TANK_N - 4) as f64);
        }
        self.t_a = coef(self.fc, self.sr);
        // MODE = low cut in the loop, 20 Hz .. 1 kHz (0 = off)
        self.t_hpa = if self.mode < 0.005 { 0.0 } else { coef(20.0 * 50f64.powf(self.mode), self.sr) };
        self.t_fb = 0.3 + self.res * 0.69;
        self.t_dif = self.p[1] * 0.7;
        // p4 = output low-pass, 20 kHz .. 200 Hz (0 = open)
        self.t_olpa = if self.p4 < 0.005 { 1.0 } else { coef(20000.0 * 0.01f64.powf(self.p4), self.sr) };
    }

    /// The shaper inside a feedback loop (ALLPASS, COMB, TANK): level-neutral, small-signal gain 1 whatever the drive, so the
    /// loop gain stays the feedback gain (< 1) and every tail decays; the drive only sets how hard the shaper bites. (With the
    /// drive as gain, feedback x drive passed 1 and a tail rang forever: TANK at RES 54 % and +3.7 dB held at -18 dB.)
    #[inline]
    fn fb_loop(sh: &Shaper, v: f64) -> f64 {
        if sh.on {
            sh.apply_mixed(v)
        } else {
            v
        }
    }

    #[inline]
    fn fb(sh: &Shaper, v: f64) -> f64 {
        if sh.on {
            sh.bleed_mixed(v)
        } else {
            v
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f64, sh: &Shaper) -> f64 {
        match self.fam {
            Family::Dual | Family::Triple => {
                let mut o = 0.0;
                for i in 0..self.n_taps {
                    o += self.taps[i].tick(x, sh);
                }
                o * self.tap_scale
            }
            Family::Allpass => {
                let mut v = x + self.ap_fb * Self::fb_loop(sh, self.last);
                for i in 0..self.ap_n {
                    let (hp, bp, lp) = self.ap[i].tick(v, self.ap_g[i], 1.414);
                    v = hp + lp - 1.414 * bp;
                }
                self.last = v;
                v / (1.0 + 0.8 * self.ap_fb)
            }
            Family::Comb => {
                let n = COMB_N;
                let rd = self.wi as f64 - self.comb_d;
                let rd = if rd < 0.0 { rd + n as f64 } else { rd };
                let i0 = rd.floor() as usize % n;
                let fr = rd - rd.floor();
                let d = self.buf[i0] * (1.0 - fr) + self.buf[(i0 + 1) % n] * fr;
                let f = self.damp.lp(d, self.damp_a);
                let y = x + self.comb_fb * Self::fb_loop(sh, f);
                self.buf[self.wi] = y;
                self.wi = (self.wi + 1) % n;
                y * (1.0 - 0.7 * self.comb_fb.abs())
            }
            Family::Crush => {
                self.phase += 1.0;
                if self.phase >= self.interval {
                    self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let r = (self.rng >> 33) as f64 / (1u64 << 31) as f64 - 0.5;
                    self.phase -= self.interval * (1.0 + self.p[1] * r);
                    self.held_prev = self.held;
                    let levels = 2f64.powf(15.0 - 14.0 * self.p[0]);
                    self.held = (x * levels).round() / levels;
                }
                // HOLD, HOLD- (the input minus the held signal: only the error remains) and GLIDE (linear between the holds)
                if self.mode < 1.0 / 3.0 {
                    self.held
                } else if self.mode < 2.0 / 3.0 {
                    x - self.held
                } else {
                    let t = (self.phase / self.interval).clamp(0.0, 1.0);
                    self.held_prev + (self.held - self.held_prev) * t
                }
            }
            Family::RingMod | Family::FShift => {
                let step = TAU * self.fc / self.sr;
                self.car = (self.car + step) % TAU;
                let w = if self.fam == Family::RingMod {
                    let c = self.car.sin();
                    x * ((1.0 - self.mode) * c + self.mode * (0.5 + 0.5 * c))
                } else {
                    let mut a = x;
                    let mut b = x;
                    for k in 0..4 {
                        a = self.hil_a[k].tick(a, HIL_A[k] * HIL_A[k]);
                        b = self.hil_b[k].tick(b, HIL_B[k] * HIL_B[k]);
                    }
                    // quadrature: the B path delayed by one sample
                    let (i, q) = (a, self.hil_dly);
                    self.hil_dly = b;
                    let s = 1.0 - 2.0 * self.mode; // 1 up, 0 ring-like, -1 down
                    i * self.car.cos() - s * q * self.car.sin()
                };
                let w = w - self.wet_hp.lp(w, self.hp_a);
                let w = w - self.wet_hp2.lp(w, self.hp_a);
                let w = self.wet_lp.lp(w, self.lp_a);
                self.wet_lp2.lp(w, self.lp_a)
            }
            Family::Formant => {
                let mut o = 0.0;
                for k in 0..3 {
                    let (_, bp, _) = self.fm[k].tick(x, self.fm_g[k], self.fm_r2);
                    // band-pass normalised to unity at its peak
                    let b = bp * self.fm_r2;
                    o += self.fm_amp[k] * Self::fb(sh, b);
                }
                o
            }
            Family::Tank => {
                let n = TANK_N;
                // input diffusion: two Schroeder allpass
                let mut v = x;
                for (a, (buf, wi)) in self.t_ap.iter_mut().enumerate() {
                    let len = if a == 0 { 255 } else { 380 };
                    let r = (*wi + 2048 - len) % 2048;
                    let z = buf[r];
                    let u = v + self.t_dif * z;
                    buf[*wi] = u;
                    *wi = (*wi + 1) % 2048;
                    v = z - self.t_dif * u;
                }
                let mut out = [0.0; 4];
                for k in 0..4 {
                    let rd = self.tw as f64 - self.t_len[k];
                    let rd = if rd < 0.0 { rd + n as f64 } else { rd };
                    let i0 = rd.floor() as usize % n;
                    let fr = rd - rd.floor();
                    let b = &self.tb[k * n..(k + 1) * n];
                    let d = b[i0] * (1.0 - fr) + b[(i0 + 1) % n] * fr;
                    let l = self.t_lp[k].lp(d, self.t_a);
                    out[k] = if self.t_hpa > 0.0 { l - self.t_hp[k].lp(l, self.t_hpa) } else { l };
                }
                // Hadamard / 2 mixing, an orthogonal matrix: the loop gain is exactly the feedback gain
                let m = [
                    0.5 * (out[0] + out[1] + out[2] + out[3]),
                    0.5 * (out[0] - out[1] + out[2] - out[3]),
                    0.5 * (out[0] + out[1] - out[2] - out[3]),
                    0.5 * (out[0] - out[1] - out[2] + out[3]),
                ];
                for k in 0..4 {
                    let w = v * 0.5 + self.t_fb * Self::fb_loop(sh, m[k]);
                    self.tb[k * n + self.tw] = w;
                }
                self.tw = (self.tw + 1) % n;
                let o = 0.5 * (out[0] + out[1] + out[2] + out[3]);
                if self.t_olpa < 1.0 {
                    self.t_olp.lp(o, self.t_olpa)
                } else {
                    o
                }
            }
            _ => x,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{render, Stage};
    use sateq_dsp::analysis::{bin_freq, rms_db, sine, Spec};

    const SR: f64 = 48000.0;
    const N: usize = 1 << 15;
    const WARM: usize = 1 << 14;

    fn p(f: Family, fc: f64) -> FilterParams {
        let mut q = FilterParams::new(Family::Svf, Resp::Lp, fc, 0.0);
        q.family = f;
        q.mode = 0.0;
        q
    }

    fn level(q: &FilterParams, f: f64) -> f64 {
        let x = sine(bin_freq(f, N, SR), -30.0, N + WARM, SR);
        let y = render(q, SR, &x);
        rms_db(&y[WARM..]) - rms_db(&x[WARM..])
    }

    #[test]
    fn every_family_is_finite_and_bounded_at_full_resonance_with_the_shaper_in_the_loop() {
        let x: Vec<f64> = sateq_dsp::analysis::noise(1 << 15, 2).iter().map(|v| v * 0.3).collect();
        for fam in [Family::Dual, Family::Triple, Family::Allpass, Family::Comb, Family::RingMod, Family::FShift, Family::Crush, Family::Formant, Family::Tank] {
            for stage in [Stage::Off, Stage::Pre, Stage::Post, Stage::Loop] {
                for mode in [0.0, 0.5, 1.0] {
                    let mut q = p(fam, 800.0).stage(stage);
                    q.res = 1.0;
                    q.mode = mode;
                    q.sat_drive_db = 12.0;
                    q.shape = 1;
                    let y = render(&q, SR, &x);
                    let pk = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                    assert!(pk.is_finite() && pk < 60.0, "{fam:?} {stage:?} mode {mode}: peak {pk}");
                }
            }
        }
    }

    #[test]
    fn dual_lh_rejects_between_the_two_cutoffs_and_triple_covers_the_spectrum() {
        let mut d = p(Family::Dual, 1000.0);
        d.mode = 0.4; // the LH anchor
        d.p1 = 0.5; // one octave each side
        d.slope = 24;
        let (lo, mid, hi) = (level(&d, 100.0), level(&d, 1000.0), level(&d, 10000.0));
        assert!(lo > -3.0 && hi > -3.0 && mid < lo - 10.0, "{lo} {mid} {hi}");
        let mut t = p(Family::Triple, 1000.0);
        t.mode = 0.0;
        t.p1 = 0.5;
        t.slope = 12;
        for f in [100.0, 1000.0, 10000.0] {
            let l = level(&t, f);
            assert!(l > -6.0 && l < 6.0, "triple {f}: {l}");
        }
    }

    #[test]
    fn dual_and_triple_interpolate_their_shapes_along_the_anchor_path() {
        // anchors: LL passes the lows and cuts the highs, HH the opposite; in between the level at a fixed frequency moves in
        // small steps (a deep interpolated reject moves, it does not jump)
        let mut d = p(Family::Dual, 1000.0);
        d.p1 = 0.5;
        d.slope = 12;
        d.mode = 0.0;
        assert!(level(&d, 100.0) > -6.0 && level(&d, 10000.0) < -12.0);
        d.mode = 1.0;
        assert!(level(&d, 10000.0) > -6.0 && level(&d, 100.0) < -12.0);
        for fam in [Family::Dual, Family::Triple] {
            let mut last: Option<f64> = None;
            for i in 0..=50 {
                let mut q = p(fam, 1000.0);
                q.mode = i as f64 / 50.0;
                q.p1 = 0.5;
                q.slope = 12;
                let l = level(&q, 100.0).max(-30.0);
                if let Some(a) = last {
                    assert!((l - a).abs() < 6.0, "{fam:?} mode {}: {a} -> {l} dB at 100 Hz", q.mode);
                }
                last = Some(l);
            }
        }
    }

    #[test]
    fn allpass_keeps_the_magnitude_and_a_mix_of_it_notches() {
        let mut a = p(Family::Allpass, 1000.0);
        a.mode = 4.0 / 11.0;
        for f in [200.0, 1000.0, 5000.0] {
            assert!(level(&a, f).abs() < 0.2, "{f}: {}", level(&a, f));
        }
        // the phaser: dry + allpass notches near the allpass frequency
        let x = sine(bin_freq(1000.0, N, SR), -30.0, N + WARM, SR);
        let y = render(&a, SR, &x);
        let mixed: Vec<f64> = x.iter().zip(&y).map(|(d, w)| 0.5 * (d + w)).collect();
        let notch = rms_db(&mixed[WARM..]) - rms_db(&x[WARM..]);
        let away = {
            let x2 = sine(bin_freq(150.0, N, SR), -30.0, N + WARM, SR);
            let y2 = render(&a, SR, &x2);
            let m2: Vec<f64> = x2.iter().zip(&y2).map(|(d, w)| 0.5 * (d + w)).collect();
            rms_db(&m2[WARM..]) - rms_db(&x2[WARM..])
        };
        assert!(notch < away - 6.0, "notch {notch} away {away}");
    }

    #[test]
    fn comb_peaks_at_the_cutoff_and_its_harmonics_and_the_negative_comb_notches_there() {
        let mut c = p(Family::Comb, 1000.0);
        c.res = 0.8;
        let (at, between) = (level(&c, 1000.0), level(&c, 1500.0));
        assert!(at > between + 6.0, "+ comb {at} {between}");
        c.mode = 0.5; // negative
        let (at2, between2) = (level(&c, 1000.0), level(&c, 1500.0));
        assert!(at2 < between2 - 6.0, "- comb {at2} {between2}");
    }

    #[test]
    fn crush_holds_at_the_rate_and_quantises() {
        let mut c = p(Family::Crush, 2400.0); // hold rate 4.8 kHz
        c.p1 = 1.0; // 2 bits
        c.p2 = 0.0;
        let x = sine(bin_freq(300.0, N, SR), -6.0, N + WARM, SR);
        let y = render(&c, SR, &x);
        let mut levels: Vec<i64> = y[WARM..].iter().map(|v| (v * 8192.0).round() as i64).collect();
        levels.sort();
        levels.dedup();
        assert!(levels.len() <= 6, "{} distinct levels at 2 bits", levels.len());
        // 4.8 kHz hold at 48 kHz: ten samples
        let runs = y[WARM..WARM + 400].windows(2).filter(|w| w[0] != w[1]).count();
        assert!(runs <= 400 / 10 + 2, "{runs} changes in 400 samples");
    }

    #[test]
    fn crush_hold_minus_is_the_input_minus_the_held_signal_and_the_rate_is_twice_the_cutoff() {
        // measured on Serum 2: a 220 Hz sine through a 140 Hz SampHold shows images at k R +- 220 with R = 282 Hz = 2 x cutoff
        let x = sine(bin_freq(220.0, N, SR), -10.0, N + WARM, SR);
        let mut c = p(Family::Crush, 140.0);
        c.p1 = 0.0;
        c.p2 = 0.0;
        let y = render(&c, SR, &x);
        let s = Spec::new(&y[WARM..], N, SR);
        let at = |f: f64| s.db_at(bin_freq(f, N, SR));
        // zero-order hold: the image at R - f is louder than the signal by f / (R - f) (about +11 dB here)
        assert!(at(62.0) > at(220.0) + 8.0, "image at 62 Hz {} vs 220 Hz {}", at(62.0), at(220.0));
        assert!((at(502.0) - at(220.0) + 7.2).abs() < 3.0, "image at R + f {} vs signal {}", at(502.0), at(220.0));
        // HOLD- = input - held: sums back to the input with HOLD
        let mut d = c;
        d.mode = 0.5;
        let yd = render(&d, SR, &x);
        for i in WARM..WARM + 2000 {
            assert!((y[i] + yd[i] - x[i]).abs() < 1e-9, "{i}");
        }
    }

    #[test]
    fn ringmod_makes_sum_and_difference_and_fshift_moves_a_tone() {
        let peak = |y: &[f64], lo: f64, hi: f64| {
            let s = Spec::new(y, N, SR);
            let mut best = (0.0, -200.0);
            let mut f = lo;
            while f <= hi {
                let d = s.db_at(bin_freq(f, N, SR));
                if d > best.1 {
                    best = (f, d);
                }
                f += 20.0;
            }
            best.0
        };
        let x = sine(bin_freq(1000.0, N, SR), -20.0, N + WARM, SR);
        let mut r = p(Family::RingMod, 300.0);
        r.p1 = 0.0;
        r.p2 = 0.0;
        let y = render(&r, SR, &x);
        let (a, b) = (Spec::new(&y[WARM..], N, SR).db_at(bin_freq(700.0, N, SR)), Spec::new(&y[WARM..], N, SR).db_at(bin_freq(1300.0, N, SR)));
        let c = Spec::new(&y[WARM..], N, SR).db_at(bin_freq(1000.0, N, SR));
        assert!(a > c + 15.0 && b > c + 15.0, "700 {a} 1300 {b} carrier-free 1000 {c}");
        // frequency shifter: 1 kHz + 200 Hz up, - 200 Hz down
        for (mode, want) in [(0.0, 1200.0), (1.0, 800.0)] {
            let mut fs = p(Family::FShift, 200.0);
            fs.mode = mode;
            fs.p1 = 0.0;
            fs.p2 = 0.0;
            let y = render(&fs, SR, &x);
            let got = peak(&y[WARM..], 400.0, 2000.0);
            assert!((got - want).abs() < 60.0, "mode {mode}: peak at {got}, wanted {want}");
        }
    }

    #[test]
    fn formant_vowels_have_their_first_two_formants_and_tank_decays() {
        let x: Vec<f64> = sateq_dsp::analysis::noise(N + WARM, 6);
        // A: formants 800 and 1150; I: 270 and 2140
        let mut f = p(Family::Formant, 1000.0);
        f.res = 0.5;
        f.mode = 0.0;
        let a = render(&f, SR, &x);
        let sa = Spec::new(&a[WARM..], N, SR);
        assert!(sa.db_at(bin_freq(800.0, N, SR)) > sa.db_at(bin_freq(4500.0, N, SR)) + 8.0);
        f.mode = 0.5; // I
        let i = render(&f, SR, &x);
        let si = Spec::new(&i[WARM..], N, SR);
        assert!(si.db_at(bin_freq(270.0, N, SR)) > si.db_at(bin_freq(800.0, N, SR)) + 6.0, "I has F1 at 270");
        // tank: an impulse rings and decays, a longer decay rings longer
        let ring = |res: f64| {
            let mut t = p(Family::Tank, 8000.0);
            t.res = res;
            let mut imp = vec![0.0; 1 << 17];
            imp[0] = 1.0;
            let y = render(&t, SR, &imp);
            let e = |a: usize, b: usize| y[a..b].iter().map(|v| v * v).sum::<f64>();
            (e(1 << 14, 1 << 15), e(1 << 16, 1 << 17))
        };
        let (s_early, s_late) = ring(0.3);
        let (l_early, l_late) = ring(0.9);
        assert!(s_late < s_early * 0.5, "short tank does not decay");
        assert!(l_late / l_early > s_late / s_early, "longer decay rings longer");
        assert!(l_early > 0.0);
    }
}
