//! Filter cores: the stage shaper in ratio form, a parametric zero-delay-feedback ladder (custom ladder, K35 as its 2-pole
//! positive-feedback case) and a cascaded TPT SVF (SVF, WARP). Mono, f64, no allocation.
//!
//! Ratio form: a nonlinear one-pole `dy/dt = wc * (S(u) - S(y))` is run as `dy/dt = wc * (tr(u) u - tr(y) y)` with
//! `tr(x) = S(x) / x` taken from the previous sample (clamped to 0..1), so the zero-delay solve stays linear.

use satcomp_dsp::shapers::{Curve, ShaperLut, CUSTOM};
use std::f64::consts::PI;

/// Response of a core. The ladder has no notch (spec 4.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resp {
    Lp,
    Hp,
    Bp,
    Notch,
}

/// The normaliser's fixed reference noise (2048 samples, sigma ~0.1) and its energy: the same sequence every time, so it is
/// generated once (it used to be regenerated on every `Shaper::set` that moved the bias: ~10 us per call while automating).
fn ref_noise() -> &'static (Vec<f64>, f64) {
    static N: std::sync::OnceLock<(Vec<f64>, f64)> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        let mut st = 0x2545_f491_4f6c_dd1du64;
        let mut xs = Vec::with_capacity(2048);
        let mut i2 = 0.0;
        for _ in 0..2048 {
            let mut u = 0.0;
            for _ in 0..4 {
                st = st.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                u += ((st >> 33) as f64 / (1u64 << 31) as f64) - 0.5;
            }
            let x = u * 0.35;
            i2 += x * x;
            xs.push(x);
        }
        (xs, i2)
    })
}

/// Conductance table: `tr` sampled on the shaper table's grid (256 per unit over -8..8), read with the same interpolation.
const CT_LEN: usize = 16 * 256 + 2;
/// Chunks the shape and bias must hold still before the table is (re)built; while they move `tr` computes directly.
const CT_SETTLE: u32 = 4;

/// Shapers whose conductance S(x) / x is smooth through 0, so the table matches the direct computation (null 80-117 dB in
/// every stable LOOP config of the 2026-11-27 sweep). The others (folds, Wrap, Rectify, Crossover, Bitcrush, Rational, Diode,
/// Ratio 2:1, drawn curves) have a jump or a sharp turn near 0 that interpolation smears, and keep the direct form.
fn table_safe(sel: i32) -> bool {
    matches!(sel, 0 | 1 | 3 | 4 | 8 | 16)
}

/// The stage shaper: a SatComp factory shaper with a bias, `f(x) = S(x + bias) - S(bias)` (so f(0) = 0), normalised to a
/// small-signal gain of 1. `on` switches the in-loop use (`tr`); `apply` is the plain shaper for the PRE / POST / DELTA / RESID blocks.
pub struct Shaper {
    lut: ShaperLut,
    sel: i32,
    /// the drawn curve the table was baked from (while `sel` is CUSTOM)
    curve: Curve,
    bias: f64,
    /// S(bias): the zero of the plain (in-loop) shaper
    f0: f64,
    /// the zero of the ASYM-corrected shaper, S(bias) (1 - 2 r)
    f0a: f64,
    /// ASYM as the share of the even part about the bias point that is taken away, r = (1 - asym) / 2 (0 = the curve as drawn)
    r: f64,
    slope0: f64,
    /// shaper pre-gain (linear): the saturation intensity, independent of the filter's staging gain
    g: f64,
    keyed: bool,
    pub on: bool,
    /// `tr` as a table (built once shape and bias have settled, see `CT_SETTLE`), whether it is current, chunks since a change
    ct: Vec<f64>,
    ct_ok: bool,
    ct_wait: u32,
    /// 1 / slope0 (the in-loop element multiplies by it: one division less per conductance)
    inv_s0: f64,
    /// wrap mode the table was baked with (0 off, 1 mirror, 2 repeat; the drawn curve carries its own)
    tile: u8,
    /// SAT MIX inside the loop: the in-loop element blends the shaped with the linear path (1 = shaped only)
    mix: f64,
    /// the bias the level normaliser (`slope0`) was measured at: a modulated bias re-measures only after it moved 0.02 (the
    /// measurement is 2048 table reads), and exactly once it settles
    norm_bias: f64,
}

impl Shaper {
    pub fn new() -> Self {
        let mut s = Self { lut: ShaperLut::new(1), sel: 1, curve: Curve::linear(), bias: 0.0, f0: 0.0, f0a: 0.0, r: 0.0, slope0: 1.0, g: 1.0, keyed: false, on: false, ct: vec![1.0; CT_LEN], ct_ok: false, ct_wait: 0, inv_s0: 1.0, tile: 0, mix: 1.0, norm_bias: f64::NAN };
        s.set(1, 0.0, &Curve::linear());
        s
    }

    /// `curve` is the drawn waveshape, used when `sel` is CUSTOM (the comparison is skipped for every other shaper: this runs
    /// every chunk).
    /// `curve.tile` is the wrap mode for every shaper (the caller sets it to 0 where wrapping does not apply).
    pub fn set(&mut self, sel: i32, bias: f64, curve: &Curve) {
        let custom = sel == CUSTOM;
        if sel == self.sel && bias == self.bias && self.keyed && curve.tile == self.tile && !(custom && self.curve != *curve) {
            // settled: the normaliser catches up with a bias that moved in small steps, the in-loop element gets its conductance
            // table once nothing has moved for a few chunks
            if self.norm_bias != self.bias {
                self.normalize();
            }
            if self.on && !self.ct_ok && table_safe(self.sel) {
                self.ct_wait += 1;
                if self.ct_wait >= CT_SETTLE {
                    self.build_ct();
                }
            }
            return;
        }
        self.ct_ok = false;
        self.ct_wait = 0;
        let mut rebuilt = !self.keyed;
        if custom {
            rebuilt |= self.sel != CUSTOM || self.curve != *curve;
            self.lut.build_custom(curve);
            self.curve = *curve;
            self.sel = sel;
        } else if sel != self.sel || curve.tile != self.tile {
            self.lut.build_tiled(sel, curve.tile);
            self.sel = sel;
            rebuilt = true;
        }
        self.tile = curve.tile;
        self.bias = bias;
        self.f0 = self.lut.eval(bias);
        self.f0a = self.f0 * (1.0 - 2.0 * self.r);
        self.keyed = true;
        if rebuilt || !((bias - self.norm_bias).abs() < 0.02) {
            self.normalize();
        }
    }

    /// The level normaliser at the current bias (small-signal slope, or the RMS gain at the reference level).
    fn normalize(&mut self) {
        let bias = self.bias;
        self.norm_bias = bias;
        let e = 1e-3;
        let sl = (self.lut.eval(bias + e) - self.lut.eval(bias - e)) / (2.0 * e);
        // RMS gain of the shaper on a fixed noise at a reference level (sigma ~0.1, -20 dBFS), the audit's level reference
        let (xs, i2) = ref_noise();
        let mut o2 = 0.0;
        for &x in xs.iter() {
            let y = self.lut.eval(x + bias) - self.f0;
            o2 += y * y;
        }
        let g_rms = (o2 / i2).sqrt();
        // small-signal gain 1 is the rule; where the shaper's RMS gain at the reference level disagrees with it by more than
        // about 3 dB (Crossover, Rectify, Bitcrush: a dead zone or a fold at 0, or a steep outer slope) the reference level is
        // the normaliser instead, so these sit at the level of the others (audit 2026-11-25: +3 .. +13 dB, -16 dB)
        self.slope0 = if sl > 0.05 && g_rms / sl > 0.7 && g_rms / sl < 1.4 {
            sl
        } else if g_rms > 1e-3 {
            g_rms
        } else {
            1.0
        };
        self.inv_s0 = 1.0 / self.slope0;
    }

    /// ASYM, 0..100 %: how much of the even part about the bias point is kept (the family's ASYM, in its static form: the
    /// stage blocks' DC blockers take the DC it leaves). 100 = the curve as drawn. Not used by the in-loop element (LOOP).
    pub fn set_asym(&mut self, pct: f64) {
        self.r = 0.5 * (1.0 - (pct * 0.01).clamp(0.0, 1.0));
        self.f0a = self.f0 * (1.0 - 2.0 * self.r);
    }

    /// The shaper with ASYM applied at `v` (bias included): S(v) - r (S(v) + S(2 bias - v)). Its slope at the bias point is
    /// S's, so the small-signal normaliser `slope0` holds for it too.
    #[inline]
    fn s_asym(&self, v: f64) -> f64 {
        let y = self.lut.eval(v);
        if self.r > 0.0 {
            y * (1.0 - self.r) - self.r * self.lut.eval(2.0 * self.bias - v)
        } else {
            y
        }
    }

    /// Saturation drive in dB: pre-gain into the shaper, taken out again at small signal (the small-signal gain stays 1, so the
    /// drive changes how hard the shaper bites, not the level of what passes below it).
    pub fn set_drive_db(&mut self, db: f64) {
        self.g = 10f64.powf(db / 20.0);
    }

    /// Level-neutral form (small-signal gain 1 whatever the drive): the DELTA / DELTA-H / RESID blocks, which add only a cleaned
    /// harmonic residue and must not change the level of the clean signal.
    #[inline]
    pub fn apply(&self, x: f64) -> f64 {
        (self.s_asym(x * self.g + self.bias) - self.f0a) / (self.slope0 * self.g)
    }

    /// Saturator form (PRE / POST): the drive is a plain pre-gain with no makeup. The small-signal gain is the drive itself (1 at
    /// drive 0 dB, so the default config passes the level unchanged), the normaliser being the shaper's fixed `slope0`.
    #[inline]
    pub fn apply_bleed(&self, x: f64) -> f64 {
        (self.s_asym(x * self.g + self.bias) - self.f0a) / self.slope0
    }

    /// SAT MIX for the in-loop element, 0..1 (1 = the shaper alone). The loop stays level-neutral at any value.
    pub fn set_mix(&mut self, m: f64) {
        self.mix = m.clamp(0.0, 1.0);
    }

    /// The level-neutral shaper blended by SAT MIX: the in-loop form of the feedback families (ALLPASS, COMB, TANK).
    #[inline]
    pub fn apply_mixed(&self, x: f64) -> f64 {
        let y = self.apply(x);
        if self.mix < 1.0 {
            x + (y - x) * self.mix
        } else {
            y
        }
    }

    /// The saturator form blended by SAT MIX: FORMANT's per-band shaper in LOOP.
    #[inline]
    pub fn bleed_mixed(&self, x: f64) -> f64 {
        let y = self.apply_bleed(x);
        if self.mix < 1.0 {
            x + (y - x) * self.mix
        } else {
            y
        }
    }

    /// Pre-gain (linear) of the saturation drive.
    #[inline]
    pub fn gain(&self) -> f64 {
        self.g
    }

    /// Un-driven shaper, small-signal gain 1: the in-loop element (the drive is applied to the signal entering the loop).
    #[inline]
    fn plain(&self, x: f64) -> f64 {
        (self.lut.eval(x + self.bias) - self.f0) * self.inv_s0
    }

    /// Effective conductance `S(x) / x` in 0..1 (1 when the in-loop shaper is off). From the table once it is built (one read,
    /// no division: this was about half the cost of a ladder in LOOP), computed directly while the shape or bias moves and
    /// beyond the table's range.
    #[inline]
    pub fn tr(&self, x: f64) -> f64 {
        if !self.on || x.abs() < 1e-7 {
            return 1.0;
        }
        let t = if self.ct_ok && x.abs() < 7.99 { ShaperLut::eval_table(&self.ct, false, x) } else { self.tr_exact(x) };
        if self.mix < 1.0 {
            1.0 + (t - 1.0) * self.mix
        } else {
            t
        }
    }

    #[inline]
    fn tr_exact(&self, x: f64) -> f64 {
        // abs: a shaper that reverses the sign (Rectify) still gives a bounded conductance 0..1 for the ratio form
        (self.plain(x) / x).abs().clamp(0.0, 1.0)
    }

    /// Sample `tr` on the table grid. The point at 0 takes the limit, the shaper's slope there (normalised), so the table
    /// interpolates smoothly through it.
    fn build_ct(&mut self) {
        for i in 0..CT_LEN {
            let x = (i as f64) / 256.0 - 8.0;
            self.ct[i] = if x.abs() < 1e-9 {
                let h = 1.0 / 1024.0;
                ((self.plain(h) - self.plain(-h)) / (2.0 * h)).abs().clamp(0.0, 1.0)
            } else {
                self.tr_exact(x)
            };
        }
        self.ct_ok = true;
    }

    /// Build the conductance table now if the in-loop element is on (tests and offline renders, which never call `set` again).
    pub fn settle(&mut self) {
        if self.on && !self.ct_ok && table_safe(self.sel) {
            self.build_ct();
        }
    }
}

impl Default for Shaper {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn warp_g(fc: f64, sr: f64) -> f64 {
    (PI * fc.clamp(5.0, sr * 0.45) / sr).tan()
}

/// Feedback gain at which the linear loop self-oscillates, by tap (index = |tap|): negative feedback from pole m (Moog), and
/// positive feedback from `y(m-1) - y(m)` (K35 / Sallen-Key; derived from `(1 + jw)^m - k jw = 0`).
const KCRIT_NEG: [f64; 5] = [0.0, 0.0, 40.0, 8.0, 4.0];
const KCRIT_POS: [f64; 5] = [0.0, 0.0, 2.0, 8.0 / 3.0, 3.313_708];

/// Coupling moves the self-oscillation point (the loading changes the loop's phase). Exact critical gain, independent of the
/// cutoff because the coupling is solved zero-delay; fit of `examples/calib.rs` to within 0.5 %: `1 + a c + b c^2` by tap.
pub fn coupling_scale(tap: i32, c: f64) -> f64 {
    let (a, b) = match tap {
        -4 => (0.708, 0.447),
        -3 => (1.0675, 0.7625),
        2 => (0.2442, 0.0),
        3 => (0.275, 0.031),
        4 => (0.474, 0.2017),
        _ => (0.0, 0.0),
    };
    1.0 + a * c + b * c * c
}

#[derive(Clone, Copy, Debug)]
pub struct LadderCfg {
    pub resp: Resp,
    /// output pole (1-4); HP / BP are binomial mixes of the stage outputs
    pub n: usize,
    /// feedback tap: -2..-4 negative feedback from that pole, +2..+4 positive feedback from `y(m-1) - y(m)`
    pub tap: i32,
    /// 0..1 loading between adjacent stages
    pub coupling: f64,
    /// 0..1: input gain `1 + k * rescomp` against the bass loss of the negative feedback
    pub rescomp: f64,
}

pub struct Ladder {
    g: f64,
    k: f64,
    comp: f64,
    cfg: LadderCfg,
    /// continuous LP-BP-HP morph weights (low-pass, band-pass, high-pass); `morph` off = the discrete `cfg.resp`
    morph: bool,
    mw: [f64; 3],
    s: [f64; 4],
    y: [f64; 4],
    u: f64,
    f: f64,
    /// calibration: multiplies the critical feedback gain (the coupling moves the self-oscillation point)
    pub kscale: f64,
    /// signed binomial weights of the HP and BP mixes for the current pole count (set in `set`, read every sample)
    hpw: [f64; 5],
    bpw: [f64; 5],
}

fn binom(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |a, i| a * (n - i) as f64 / (i + 1) as f64)
}

impl Ladder {
    pub fn new() -> Self {
        Self { g: 0.1, k: 0.0, comp: 1.0, cfg: LadderCfg { resp: Resp::Lp, n: 4, tap: -4, coupling: 0.0, rescomp: 0.0 }, morph: false, mw: [1.0, 0.0, 0.0], s: [0.0; 4], y: [0.0; 4], u: 0.0, f: 0.0, kscale: 1.0, hpw: [0.0; 5], bpw: [0.0; 5] }
    }

    /// Continuous LP-BP-HP morph (see `Svf::set_morph`): HP / BP are binomial mixes of the stage outputs, so the position mixes
    /// those coefficient sets.
    pub fn set_morph(&mut self, m: Option<f64>) {
        self.morph = m.is_some();
        if let Some(m) = m {
            self.mw = morph_weights(m);
        }
    }

    pub fn reset(&mut self) {
        self.s = [0.0; 4];
        self.y = [0.0; 4];
        self.u = 0.0;
        self.f = 0.0;
    }

    /// Fraction of the critical feedback gain at res 100 %: `1 + osc_pct / 100` in the loop (over critical, the shaper bounds the
    /// oscillation), 2 % under otherwise (the coupling fit is within 0.5 %).
    pub fn margin(osc_pct: f64, in_loop: bool) -> f64 {
        if in_loop {
            1.0 + osc_pct.max(0.0) * 0.01
        } else {
            0.98
        }
    }

    /// `res` 0..1, 1 = self-oscillating when the shaper is in the loop (see `margin`), just short of it otherwise.
    pub fn set(&mut self, fc: f64, res: f64, sr: f64, cfg: LadderCfg, in_loop: bool, osc_pct: f64) {
        self.g = warp_g(fc, sr);
        self.cfg = cfg;
        self.cfg.n = cfg.n.clamp(1, 4);
        if self.cfg.resp == Resp::Bp {
            self.cfg.n = self.cfg.n.max(2);
        }
        let (n, a) = (self.cfg.n, self.cfg.n / 2);
        let sg = |i: usize| if i % 2 == 0 { 1.0 } else { -1.0 };
        self.hpw = std::array::from_fn(|i| if i <= n { binom(n, i) * sg(i) } else { 0.0 });
        self.bpw = std::array::from_fn(|i| if i <= a { binom(a, i) * sg(i) } else { 0.0 });
        let m = (cfg.tap.unsigned_abs() as usize).clamp(2, 4);
        let kc = if cfg.tap < 0 { KCRIT_NEG[m] } else { KCRIT_POS[m] };
        let c = cfg.coupling.clamp(0.0, 1.0);
        self.k = res.clamp(0.0, 1.0) * kc * coupling_scale(cfg.tap, c) * self.kscale * Self::margin(osc_pct, in_loop);
        self.comp = if cfg.tap < 0 { 1.0 + self.k * cfg.rescomp.clamp(0.0, 1.0) } else { 1.0 };
    }

    #[inline]
    pub fn tick(&mut self, x: f64, sh: &Shaper) -> f64 {
        let g = self.g;
        // Stage i: Y_i (1 + g to_i) = s_i + g ti_i (Y_{i-1} + h (Y_{i+1} - Y_i)), h = coupling / 2 (no coupling past the last
        // stage). A 4 x 4 tridiagonal system solved exactly each sample for the response to the cascade input u:
        // Y_j = aa[j] u + bb[j] (Y_0 = u). Everything is zero-delay, so the coupling cannot destabilise a high cutoff.
        let h = 0.5 * self.cfg.coupling;
        let mut dg = [0.0; 4];
        let mut lo = [0.0; 4];
        let mut up = [0.0; 4];
        let mut ra = [0.0; 4];
        for i in 0..4 {
            let uin = if i == 0 { self.u } else { self.y[i - 1] };
            let (ti, to) = (sh.tr(uin), sh.tr(self.y[i]));
            let c = if i < 3 { g * ti * h } else { 0.0 };
            dg[i] = 1.0 + g * to + c;
            lo[i] = -g * ti;
            up[i] = -c;
            if i == 0 {
                ra[0] = g * ti;
            }
        }
        let mut cp = [0.0; 4];
        let (mut xa, mut xb) = ([0.0; 4], [0.0; 4]);
        for i in 0..4 {
            let w = if i == 0 { dg[0] } else { dg[i] - lo[i] * cp[i - 1] };
            cp[i] = up[i] / w;
            let (pa, pb) = if i == 0 { (0.0, 0.0) } else { (xa[i - 1], xb[i - 1]) };
            let l = if i == 0 { 0.0 } else { lo[i] };
            // the first row's lo multiplies Y_0 = u: it is the right-hand side of the u response
            xa[i] = (ra[i] - l * pa) / w;
            xb[i] = (self.s[i] - l * pb) / w;
        }
        for i in (0..3).rev() {
            xa[i] -= cp[i] * xa[i + 1];
            xb[i] -= cp[i] * xb[i + 1];
        }
        // the response of stage j to the cascade input: Y_j = a(j) u + b(j), Y_0 = u (read straight from the solve: building
        // 5-element arrays for it cost a library fill call on every sample)
        let a = |j: usize| if j == 0 { 1.0 } else { xa[j - 1] };
        let b = |j: usize| if j == 0 { 0.0 } else { xb[j - 1] };
        let m = (self.cfg.tap.unsigned_abs() as usize).clamp(2, 4);
        let pos = self.cfg.tap > 0;
        let (fa, fb) = if pos { (a(m - 1) - a(m), b(m - 1) - b(m)) } else { (a(m), b(m)) };
        let kk = (if pos { self.k } else { -self.k }) * sh.tr(self.f);
        let den = (1.0 - kk * fa).max(0.05);
        let u = (x * self.comp + kk * fb) / den;
        let y = [u, xa[0] * u + xb[0], xa[1] * u + xb[1], xa[2] * u + xb[2], xa[3] * u + xb[3]];
        for i in 0..4 {
            self.s[i] = 2.0 * y[i + 1] - self.s[i];
            self.y[i] = y[i + 1];
        }
        self.u = u;
        self.f = if pos { y[m - 1] - y[m] } else { y[m] };
        let n = self.cfg.n;
        let (hw, bw) = (&self.hpw, &self.bpw);
        let hp = |y: &[f64; 5]| -> f64 { (0..=n).map(|i| hw[i] * y[i]).sum() };
        let bp = |y: &[f64; 5]| -> f64 {
            let a = n / 2;
            (0..=a).map(|i| bw[i] * y[i + n - a]).sum()
        };
        if self.morph {
            let w = self.mw;
            let mut o = 0.0;
            if w[0] > 0.0 {
                o += w[0] * y[n];
            }
            if w[1] > 0.0 {
                o += w[1] * bp(&y);
            }
            if w[2] > 0.0 {
                o += w[2] * hp(&y);
            }
            return o;
        }
        match self.cfg.resp {
            Resp::Lp | Resp::Notch => y[n],
            Resp::Hp => hp(&y),
            Resp::Bp => bp(&y),
        }
    }
}

impl Default for Ladder {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Default)]
struct Sec {
    s1: f64,
    s2: f64,
    hp: f64,
    bp: f64,
}

/// Cascade of TPT SVF sections (12 dB each) plus one 6 dB one-pole for odd pole counts. The shaper, when on, scales the
/// integrator rates (ratio form on what each integrator integrates: `g1 = g tr(hp)`, `g2 = g tr(bp)`).
pub struct Svf {
    g: f64,
    resp: Resp,
    n2: usize,
    one: bool,
    one_s: f64,
    r2: [f64; 4],
    sec: [Sec; 4],
    morph: bool,
    mw: [f64; 3],
}

/// LP-BP-HP morph weights for a position 0 (LP) .. 0.5 (BP) .. 1 (HP).
pub fn morph_weights(m: f64) -> [f64; 3] {
    let m = m.clamp(0.0, 1.0);
    [(1.0 - 2.0 * m).max(0.0), 1.0 - (2.0 * m - 1.0).abs(), (2.0 * m - 1.0).max(0.0)]
}

impl Svf {
    pub fn new() -> Self {
        Self { g: 0.1, resp: Resp::Lp, n2: 1, one: false, one_s: 0.0, r2: [1.414; 4], sec: [Sec::default(); 4], morph: false, mw: [1.0, 0.0, 0.0] }
    }

    pub fn reset(&mut self) {
        self.one_s = 0.0;
        self.sec = [Sec::default(); 4];
    }

    /// Butterworth section Q (k = 1 is the highest) of an order-`n` filter.
    pub fn butter_q(n: usize, k: usize) -> f64 {
        1.0 / (2.0 * ((2 * k - 1) as f64 * PI / (2.0 * n as f64)).sin())
    }

    /// Continuous LP-BP-HP morph (`m` 0 LP .. 0.5 BP .. 1 HP); `None` = the discrete response of the last `set`. The cascade
    /// structure comes from `set` (call it with Bp for in-between positions so the pole count is even).
    pub fn set_morph(&mut self, m: Option<f64>) {
        self.morph = m.is_some();
        if let Some(m) = m {
            self.mw = morph_weights(m);
        }
    }

    /// `slope` in dB / oct: 6 .. 48. `res` 0..1 raises the Q of the highest-Q section from Butterworth to `qmax`.
    pub fn set(&mut self, fc: f64, res: f64, sr: f64, slope: u32, resp: Resp, qmax: f64) {
        self.g = warp_g(fc, sr);
        self.resp = resp;
        let mut n = ((slope / 6) as usize).clamp(1, 8);
        if matches!(resp, Resp::Bp | Resp::Notch) {
            n = (n / 2 * 2).max(2);
        }
        self.n2 = n / 2;
        self.one = n % 2 == 1;
        for k in 0..self.n2 {
            let mut q = Self::butter_q(n, k + 1);
            if k == 0 {
                // res 100 % reaches `qmax` (20 by default; a higher value runs towards self-oscillation)
                q += res.clamp(0.0, 1.0).powi(2) * (qmax.max(q) - q);
            }
            self.r2[k] = 1.0 / q;
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f64, sh: &Shaper) -> f64 {
        let mut v = x;
        if self.one {
            let gg = self.g / (1.0 + self.g);
            let t = (v - self.one_s) * gg;
            let lp = t + self.one_s;
            self.one_s = lp + t;
            v = if self.resp == Resp::Hp { v - lp } else { lp };
        }
        for k in 0..self.n2 {
            let c = &mut self.sec[k];
            let (g1, g2) = (self.g * sh.tr(c.hp), self.g * sh.tr(c.bp));
            let r2 = self.r2[k];
            let hp = (v - (r2 + g2) * c.s1 - c.s2) / (1.0 + r2 * g1 + g1 * g2);
            let bp = g1 * hp + c.s1;
            let lp = g2 * bp + c.s2;
            c.s1 = 2.0 * bp - c.s1;
            c.s2 = 2.0 * lp - c.s2;
            c.hp = hp;
            c.bp = bp;
            v = if self.morph {
                self.mw[0] * lp + self.mw[1] * bp * r2 + self.mw[2] * hp
            } else {
                match self.resp {
                    Resp::Lp => lp,
                    Resp::Hp => hp,
                    Resp::Bp => bp * r2,
                    Resp::Notch => hp + lp,
                }
            };
        }
        v
    }
}

impl Default for Svf {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod asym_tests {
    use super::*;

    #[test]
    fn asym_takes_away_the_even_part_about_the_bias_point_and_keeps_level_and_zero() {
        let mut s = Shaper::new();
        s.set(0, 0.3, &Curve::linear()); // Tube with bias: lopsided
        s.set_drive_db(12.0);
        let probe = |s: &Shaper| [-0.8, -0.3, 0.3, 0.8].map(|x| s.apply_bleed(x));
        let full = probe(&s);
        assert!((full[0] + full[3]).abs() > 0.02, "the biased Tube is lopsided: {full:?}");
        s.set_asym(0.0);
        let odd = probe(&s);
        assert!((odd[0] + odd[3]).abs() < 1e-9 && (odd[1] + odd[2]).abs() < 1e-9, "ASYM 0: odd about the bias point: {odd:?}");
        assert!(s.apply_bleed(0.0).abs() < 1e-12, "f(0) = 0 still");
        let e = 1e-4;
        let slope = |s: &Shaper| (s.apply(e) - s.apply(-e)) / (2.0 * e);
        let k0 = slope(&s);
        s.set_asym(100.0);
        assert!((slope(&s) - k0).abs() < 1e-6, "small-signal level unchanged by ASYM");
        assert_eq!(probe(&s), full, "ASYM 100 is the curve as drawn");
        // the in-loop element ignores it
        s.set_asym(0.0);
        s.on = true;
        let t0 = s.tr(0.5);
        s.set_asym(100.0);
        assert_eq!(s.tr(0.5), t0);
    }

    #[test]
    fn the_conductance_table_waits_for_the_shaper_to_settle_and_matches_the_direct_form() {
        let c = Curve::linear();
        let mut s = Shaper::new();
        s.on = true;
        s.set(1, 0.1, &c); // a change: the table is stale
        assert!(!s.ct_ok);
        for _ in 0..CT_SETTLE - 1 {
            s.set(1, 0.1, &c);
        }
        assert!(!s.ct_ok, "not before CT_SETTLE quiet chunks");
        s.set(1, 0.1, &c);
        assert!(s.ct_ok, "built once settled");
        // it tracks the direct form closely over the range a loop sees
        let mut worst = 0.0f64;
        for i in -3000..=3000 {
            let x = i as f64 * 0.002 + 0.0007;
            worst = worst.max((s.tr(x) - s.tr_exact(x)).abs());
        }
        assert!(worst < 2e-4, "table vs direct {worst}");
        // a bias move makes it stale again (automation runs the direct form)
        s.set(1, 0.12, &c);
        assert!(!s.ct_ok);
        // shapers with a jump or a sharp turn at 0 never use it
        for sel in [5, 9, 10, 11] {
            let mut s = Shaper::new();
            s.on = true;
            for _ in 0..10 {
                s.set(sel, 0.0, &c);
            }
            assert!(!s.ct_ok, "shape {sel}");
        }
    }
}
