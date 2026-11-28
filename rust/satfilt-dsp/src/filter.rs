//! One SatFilt filter (mono) with the saturation stage. Parameters, flavour table, oversampling rule and the seven stage
//! arrangements:
//!
//! ```text
//! Off     x*g > FILTER                                  (delayed to the oversampler's latency)
//! Pre     x*g > SAT > FILTER
//! Post    x*g > FILTER > SAT
//! Loop    x*g > FILTER with the shaper in the loop (ratio form), run at the oversampled rate
//! Delta   d = FILTER(x*g) - x*g, shaped, added back (+ tracked in-phase gain of the shaper on d)
//! DeltaH  as Delta with that gain put back to 1: the filter keeps its set response, only harmonics added
//! Resid   the cleaned harmonic residue of shaping the filter output, added to the output
//! ```

use crate::core::{Ladder, LadderCfg, Shaper, Svf};
use satcomp_dsp::shapers::Curve;
use crate::fx::Fx;
pub use crate::core::Resp;
use satcomp_dsp::biquad::{bq, hp as hp_coef, Coef};
use satcomp_dsp::delay::Delay;
use satcomp_dsp::halfband::{latency, Oversampler, Taps};
use std::cell::RefCell;
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Svf,
    Ladder,
    K35,
    /// SVF with the shaper on the integrator states (always LOOP-capable; the stage still selects where the shaper sits)
    Warp,
    /// the creative cores, see `fx.rs` (ids 4..12 of the frozen family list)
    Dual,
    Triple,
    Allpass,
    Comb,
    RingMod,
    FShift,
    Crush,
    Formant,
    Tank,
}

impl Family {
    /// Has a feedback / state path the stage shaper can sit in (LOOP); the others run LOOP as POST.
    pub fn has_loop(self) -> bool {
        !matches!(self, Family::RingMod | Family::FShift | Family::Crush)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Off,
    Pre,
    Post,
    Loop,
    Delta,
    DeltaH,
    Resid,
}

pub const STAGES: [Stage; 7] = [Stage::Off, Stage::Pre, Stage::Post, Stage::Loop, Stage::Delta, Stage::DeltaH, Stage::Resid];

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Off => "OFF",
            Stage::Pre => "PRE",
            Stage::Post => "POST",
            Stage::Loop => "LOOP",
            Stage::Delta => "DELTA",
            Stage::DeltaH => "DELTA-H",
            Stage::Resid => "RESID",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    Moog,
    Diode,
    Transistor,
    Soft,
    Hard,
    Custom,
}

pub const FLAVORS: [Flavor; 5] = [Flavor::Moog, Flavor::Diode, Flavor::Transistor, Flavor::Soft, Flavor::Hard];

impl Flavor {
    pub fn name(self) -> &'static str {
        match self {
            Flavor::Moog => "MOOG",
            Flavor::Diode => "DIODE",
            Flavor::Transistor => "TRANSISTOR",
            Flavor::Soft => "SOFT",
            Flavor::Hard => "HARD",
            Flavor::Custom => "CUSTOM",
        }
    }
}

/// A flavour is data: (stage shaper, bias, coupling, feedback tap, resonance compensation). SatComp shapers: 0 Tube, 1 Soft,
/// 2 Rational, 4 Hard. No baked level compensation (`rescomp` 0): the lab build lets the owner judge whether it is needed.
pub fn flavor(f: Flavor) -> (i32, f64, f64, i32, f64) {
    match f {
        Flavor::Moog => (1, 0.0, 0.0, -4, 0.0),
        Flavor::Diode => (1, 0.0, 0.7, -4, 0.0),
        Flavor::Transistor => (0, 0.15, 0.2, -4, 0.0),
        Flavor::Soft => (2, 0.0, 0.0, -4, 0.0),
        Flavor::Hard => (4, 0.0, 0.0, -4, 0.0),
        Flavor::Custom => (1, 0.0, 0.0, -4, 0.0),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FilterParams {
    pub family: Family,
    pub resp: Resp,
    /// continuous LP (0) .. BP (0.5) .. HP (1) morph for the classic families; negative = off (the discrete `resp`); ignored for NOTCH
    pub mode: f64,
    /// dB / oct: 6 .. 24 for the ladder, 6 .. 48 for SVF / WARP (K35 is fixed at 12)
    pub slope: u32,
    pub cutoff: f64,
    /// 0..1
    pub res: f64,
    /// dB, 0..36: gain ahead of the filter (and into the shaper)
    pub drive_db: f64,
    /// dB, 0..36: pre-gain into the stage shaper (saturation intensity; `drive_db` is the filter's staging gain)
    pub sat_drive_db: f64,
    pub stage: Stage,
    pub shape: i32,
    pub bias: f64,
    /// ASYM 0..100 % (100 = the curve as drawn); PRE / POST / DELTA / DELTA-H / RESID only, never inside the loop
    pub asym: f64,
    /// the drawn waveshape (shaper 14, CUSTOM)
    pub curve: Curve,
    /// user oversampling 0 x1, 1 x2, 2 x4, 3 x8
    pub os: i32,
    pub coupling: f64,
    pub fbtap: i32,
    pub rescomp: f64,
    /// ladder / K35 in LOOP: % over the critical feedback gain at res 100 %
    pub osc_pct: f64,
    /// SVF / WARP: the Q reached at res 100 %
    pub qmax: f64,
    /// family-specific 0..1 controls (`p1..p3` of the id table)
    pub p1: f64,
    pub p2: f64,
    pub p3: f64,
    /// fourth family control (the TANK's output low-pass)
    pub p4: f64,
    /// "sat out" (draft 4, spec 18.4): high-pass / low-pass on the shaped signal (Hz; 20 / 20000 = open, skipped) and the
    /// shaped / unshaped blend 0..1 (1 = shaped only, skipped). Where they act depends on the stage, see `Filter::tick`.
    pub sat_hp: f64,
    pub sat_lp: f64,
    pub sat_mix: f64,
    /// phase rotator at the scene input, degrees (0 = through); the scene runs it, not the filter
    pub rot: f64,
    /// channel (0 L, 1 R): the TANK offsets its delays between the two
    pub ch: u8,
}

impl FilterParams {
    pub fn new(family: Family, resp: Resp, cutoff: f64, res: f64) -> Self {
        let (shape, bias, coupling, fbtap, rescomp) = flavor(Flavor::Moog);
        let (fbtap, coupling, rescomp, bias, shape) = if family == Family::K35 { (2, 0.0, 0.0, 0.05, 0) } else { (fbtap, coupling, rescomp, bias, shape) };
        Self { family, resp, mode: -1.0, slope: if family == Family::Svf || family == Family::Warp { 12 } else { 24 }, cutoff, res, drive_db: 0.0, sat_drive_db: 0.0, stage: Stage::Off, shape, bias, asym: 100.0, curve: Curve::linear(), os: 0, coupling, fbtap, rescomp, osc_pct: 5.0, qmax: 20.0, p1: 0.5, p2: 0.5, p3: 0.5, p4: 0.0, sat_hp: 20.0, sat_lp: 20000.0, sat_mix: 1.0, rot: 0.0, ch: 0 }
    }

    pub fn with_flavor(mut self, f: Flavor) -> Self {
        let (shape, bias, coupling, fbtap, rescomp) = flavor(f);
        self.shape = shape;
        self.bias = bias;
        self.coupling = coupling;
        self.fbtap = fbtap;
        self.rescomp = rescomp;
        self
    }

    pub fn stage(mut self, s: Stage) -> Self {
        self.stage = s;
        self
    }

    pub fn drive(mut self, db: f64) -> Self {
        self.drive_db = db;
        self
    }

    pub fn os(mut self, os: i32) -> Self {
        self.os = os;
        self
    }

    /// Effective oversampling: the in-loop families run x2 at least, whatever the stage (SatDiff's forced rate).
    pub fn eff_os(&self) -> i32 {
        if self.family == Family::Crush {
            return 0; // the aliasing is the effect
        }
        let forced = matches!(self.family, Family::Ladder | Family::K35 | Family::Warp) as i32;
        // a wrapped (tiled) shaper folds hard: x4 at least while the saturator runs (SatDiff's rule)
        let tiled = if self.curve.tile != 0 && self.stage != Stage::Off { 2 } else { 0 };
        self.os.clamp(0, 3).max(forced).max(tiled)
    }
}

const RING: usize = 256;

/// "Sat out" filter: a 2-pole TPT state-variable filter (Butterworth Q), high-pass or low-pass. Cheap and safe to move every
/// chunk (the modulators will). `on` false = an exact bypass.
#[derive(Clone, Copy)]
struct SatOut {
    a1: f64,
    a2: f64,
    a3: f64,
    ic1: f64,
    ic2: f64,
    hp: bool,
    on: bool,
}

impl SatOut {
    const K: f64 = std::f64::consts::SQRT_2;

    fn new(hp: bool) -> Self {
        Self { a1: 0.0, a2: 0.0, a3: 0.0, ic1: 0.0, ic2: 0.0, hp, on: false }
    }

    fn set(&mut self, fc: f64, sr: f64, on: bool) {
        if !on {
            if self.on {
                self.reset();
            }
            self.on = false;
            return;
        }
        let g = (PI * fc.clamp(10.0, sr * 0.45) / sr).tan();
        self.a1 = 1.0 / (1.0 + g * (g + Self::K));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
        self.on = true;
    }

    fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    #[inline]
    fn tick(&mut self, v0: f64) -> f64 {
        if !self.on {
            return v0;
        }
        let v3 = v0 - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        if self.hp {
            v0 - Self::K * v1 - v2
        } else {
            v2
        }
    }
}

struct Dcb {
    x1: f64,
    y1: f64,
    r: f64,
}

impl Dcb {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

pub struct Filter {
    sr: f64,
    p: FilterParams,
    sh: Shaper,
    ladder: Ladder,
    svf: Svf,
    fx: Fx,
    /// the stage that runs: LOOP on a family without a loop runs as POST
    st: Stage,
    ov: Oversampler,
    taps: Taps,
    d_f: Delay<RING>,
    d_k: Delay<RING>,
    dcb: Dcb,
    /// "sat out" high-pass / low-pass (base rate) and the blend (1 = shaped only)
    so_hp: SatOut,
    so_lp: SatOut,
    mix: f64,
    hp: [Coef; 2],
    hps: [[f64; 2]; 2],
    num: f64,
    den: f64,
    tc: f64,
    gain: f64,
    os: i32,
}

impl Filter {
    pub fn new(sr: f64, p: FilterParams) -> Self {
        let mut f = Self {
            sr,
            p,
            sh: Shaper::new(),
            ladder: Ladder::new(),
            svf: Svf::new(),
            fx: Fx::new(sr),
            st: Stage::Off,
            ov: Oversampler::default(),
            taps: Taps::new(),
            d_f: Delay::new(),
            d_k: Delay::new(),
            dcb: Dcb { x1: 0.0, y1: 0.0, r: 1.0 - 2.0 * PI * 8.0 / sr },
            so_hp: SatOut::new(true),
            so_lp: SatOut::new(false),
            mix: 1.0,
            hp: [[1.0, 0.0, 0.0, 0.0, 0.0]; 2],
            hps: [[0.0; 2]; 2],
            num: 0.0,
            den: 0.0,
            tc: 1.0 - (-1.0 / (0.06 * sr)).exp(),
            gain: 1.0,
            os: 0,
        };
        f.set(&p);
        f
    }

    /// PDC latency (base-rate samples), fixed by the type and the oversampling dropdown, not by the stage.
    pub fn latency(&self) -> usize {
        latency(self.os)
    }

    pub fn set(&mut self, p: &FilterParams) {
        self.p = *p;
        self.os = p.eff_os();
        self.gain = 10f64.powf(p.drive_db / 20.0);
        self.sh.set(p.shape, p.bias, &p.curve);
        self.sh.set_drive_db(p.sat_drive_db);
        self.st = if p.stage == Stage::Loop && !p.family.has_loop() { Stage::Post } else { p.stage };
        let in_loop = self.st == Stage::Loop;
        self.sh.on = in_loop;
        self.sh.set_asym(if in_loop { 100.0 } else { p.asym });
        // "sat out": the filters run at the base rate on the shaped signal (LOOP: on the filter output, never in the loop);
        // SAT MIX blends shaped / unshaped (LOOP: inside the loop, on the shaper, which stays level-neutral)
        let sat = self.st != Stage::Off;
        self.so_hp.set(p.sat_hp, self.sr, sat && p.sat_hp > 20.5);
        self.so_lp.set(p.sat_lp, self.sr, sat && p.sat_lp < 19999.5);
        self.mix = if sat { p.sat_mix.clamp(0.0, 1.0) } else { 1.0 };
        self.sh.set_mix(if in_loop { self.mix } else { 1.0 });
        // LP-BP-HP morph: the structure (pole count parity, ladder BP needs two poles) follows the position
        let morph = if p.mode >= 0.0 && p.resp != Resp::Notch { Some(p.mode.clamp(0.0, 1.0)) } else { None };
        let structure = match morph {
            Some(m) if m < 0.001 => Resp::Lp,
            Some(m) if m > 0.999 => Resp::Hp,
            Some(_) => Resp::Bp,
            None => p.resp,
        };
        // the core runs at the oversampled rate in LOOP, at the base rate otherwise
        let sr = if in_loop { self.sr * (1u32 << self.os) as f64 } else { self.sr };
        match p.family {
            Family::Svf | Family::Warp => {
                self.svf.set(p.cutoff, p.res, sr, p.slope, structure, p.qmax);
                self.svf.set_morph(morph);
            }
            Family::Dual | Family::Triple | Family::Allpass | Family::Comb | Family::RingMod | Family::FShift | Family::Crush | Family::Formant | Family::Tank => self.fx.set(p, sr),
            Family::Ladder | Family::K35 => {
                let k35 = p.family == Family::K35;
                let cfg = LadderCfg { resp: structure, n: if k35 { 2 } else { (p.slope / 6) as usize }, tap: if k35 { 2 } else { p.fbtap }, coupling: if k35 { 0.0 } else { p.coupling }, rescomp: if k35 { 0.0 } else { p.rescomp } };
                self.ladder.set(p.cutoff, p.res, sr, cfg, in_loop, p.osc_pct);
                self.ladder.set_morph(morph);
            }
        }
        let fh = (0.7 * p.cutoff).max(40.0);
        self.hp = [hp_coef(fh, 0.5412, self.sr), hp_coef(fh, 1.3066, self.sr)];
    }

    pub fn reset(&mut self) {
        self.ladder.reset();
        self.svf.reset();
        self.fx.reset();
        self.ov.clear();
        self.so_hp.reset();
        self.so_lp.reset();
        self.hps = [[0.0; 2]; 2];
        self.dcb.x1 = 0.0;
        self.dcb.y1 = 0.0;
        self.num = 0.0;
        self.den = 0.0;
    }

    #[inline]
    fn core(&mut self, v: f64) -> f64 {
        match self.p.family {
            Family::Svf | Family::Warp => self.svf.tick(v, &self.sh),
            Family::Ladder | Family::K35 => self.ladder.tick(v, &self.sh),
            _ => self.fx.tick(v, &self.sh),
        }
    }

    /// PRE / POST saturator: drive as plain pre-gain, fixed level constant, no drive compensation.
    #[inline]
    fn sat_bleed(&mut self, v: f64) -> f64 {
        let sh = &self.sh;
        self.ov.process_fn(&self.taps, self.os, v, |u| sh.apply_bleed(u))
    }

    #[inline]
    fn sat(&mut self, v: f64) -> f64 {
        let sh = &self.sh;
        self.ov.process_fn(&self.taps, self.os, v, |u| sh.apply(u))
    }

    /// The "sat out" high-pass then low-pass (each an exact bypass while open).
    #[inline]
    fn sat_out(&mut self, v: f64) -> f64 {
        let v = self.so_hp.tick(v);
        self.so_lp.tick(v)
    }

    #[inline]
    fn harm(&mut self, s: f64, r: f64) -> (f64, f64) {
        self.num += (s * r - self.num) * self.tc;
        self.den += (r * r - self.den) * self.tc;
        let g = if self.den > 1e-14 { (self.num / self.den).clamp(0.0, 2.0) } else { 1.0 };
        let mut v = s - g * r;
        for k in 0..2 {
            v = bq(&mut self.hps[k], &self.hp[k], v);
        }
        (v, g)
    }

    #[inline]
    pub fn tick(&mut self, x: f64) -> f64 {
        let xg = x * self.gain;
        let l = latency(self.os);
        match self.st {
            Stage::Off => {
                let f = self.core(xg);
                self.d_f.advance();
                self.d_f.put(f);
                self.d_f.tap(l)
            }
            Stage::Pre => {
                let s = self.sat_bleed(xg);
                let s = self.dcb.run(s);
                let s = self.sat_out(s);
                // the unshaped input, at the oversampler's latency, for SAT MIX
                self.d_k.advance();
                self.d_k.put(xg);
                let s = if self.mix < 1.0 {
                    let u = self.d_k.tap(l);
                    u + (s - u) * self.mix
                } else {
                    s
                };
                self.core(s)
            }
            Stage::Post => {
                let f = self.core(xg);
                let s = self.sat_bleed(f);
                let s = self.dcb.run(s);
                let s = self.sat_out(s);
                self.d_f.advance();
                self.d_f.put(f);
                if self.mix < 1.0 {
                    let u = self.d_f.tap(l);
                    u + (s - u) * self.mix
                } else {
                    s
                }
            }
            Stage::Loop => {
                let sh = &self.sh;
                // drive = pre-gain into the loop (no makeup): unity at drive 0 dB
                let xg = xg * sh.gain();
                let y = match self.p.family {
                    Family::Svf | Family::Warp => {
                        let c = RefCell::new(&mut self.svf);
                        self.ov.process_fn(&self.taps, self.os, xg, |u| c.borrow_mut().tick(u, sh))
                    }
                    Family::Ladder | Family::K35 => {
                        let c = RefCell::new(&mut self.ladder);
                        self.ov.process_fn(&self.taps, self.os, xg, |u| c.borrow_mut().tick(u, sh))
                    }
                    _ => {
                        let c = RefCell::new(&mut self.fx);
                        self.ov.process_fn(&self.taps, self.os, xg, |u| c.borrow_mut().tick(u, sh))
                    }
                };
                // an asymmetric shaper in the loop moves the operating point and leaves DC at the output
                let y = self.dcb.run(y);
                self.sat_out(y)
            }
            Stage::Delta | Stage::DeltaH | Stage::Resid => {
                let f = self.core(xg);
                let key = if self.st == Stage::Resid { f } else { f - xg };
                self.d_f.advance();
                self.d_f.put(f);
                self.d_k.advance();
                self.d_k.put(key);
                let s = self.sat(key);
                let (fd, kd) = (self.d_f.tap(l), self.d_k.tap(l));
                let (h, g) = self.harm(s, kd);
                // "sat out" filters the added harmonics; SAT MIX scales what the stage adds
                let h = self.sat_out(h);
                if self.mix < 1.0 {
                    let add = if self.st == Stage::Delta { (g - 1.0) * kd + h } else { h };
                    fd + add * self.mix
                } else if self.st == Stage::Delta {
                    fd + (g - 1.0) * kd + h
                } else {
                    fd + h
                }
            }
        }
    }
}

/// Renders a mono signal through one filter with static parameters.
pub fn render(p: &FilterParams, sr: f64, x: &[f64]) -> Vec<f64> {
    let mut f = Filter::new(sr, *p);
    x.iter().map(|&v| f.tick(v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sateq_dsp::analysis::*;

    const SR: f64 = 48000.0;
    const N: usize = 1 << 15;
    const WARM: usize = 1 << 14;

    fn tone(f: f64, db: f64) -> Vec<f64> {
        sine(bin_freq(f, N, SR), db, N + WARM, SR)
    }

    /// Steady-state gain in dB of a filter at `f` for a small sine.
    fn gain_db(p: &FilterParams, f: f64) -> f64 {
        let fb = bin_freq(f, N, SR);
        let y = render(p, SR, &tone(f, -60.0));
        Spec::new(&y, N, SR).db_at(fb) + 60.0
    }

    /// Analytic warped frequency ratio of the TPT filters.
    fn wr(f: f64, fc: f64) -> f64 {
        (PI * f / SR).tan() / (PI * fc / SR).tan()
    }

    #[test]
    fn svf_lp12_matches_butterworth_prototype() {
        let p = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.0);
        for f in [100.0, 500.0, 1000.0, 2000.0, 6000.0] {
            let w = wr(bin_freq(f, N, SR), 1000.0);
            let q = Svf::butter_q(2, 1);
            let want = -10.0 * ((1.0 - w * w).powi(2) + (w / q).powi(2)).log10();
            let got = gain_db(&p, f);
            assert!((got - want).abs() < 0.15, "f {f}: {got} vs {want}");
        }
    }

    #[test]
    fn svf_slope_is_pole_count_times_6db() {
        for slope in [12u32, 24, 36, 48] {
            let fc = if slope >= 48 { 1500.0 } else { 500.0 }; // keep the 48 dB measurement above the analysis floor
            let mut p = FilterParams::new(Family::Svf, Resp::Lp, fc, 0.0);
            p.slope = slope;
            // two octaves above in the warped domain: deep in the asymptote
            let (a, b) = (gain_db(&p, 4000.0), gain_db(&p, 8000.0));
            let per_oct = (a - b) / (wr(bin_freq(8000.0, N, SR), fc) / wr(bin_freq(4000.0, N, SR), fc)).log2();
            assert!((per_oct - slope as f64).abs() < 2.5, "slope {slope}: {per_oct} dB/oct");
        }
    }

    #[test]
    fn ladder_linear_taps_match_analytic() {
        // LP4: 1 / (1 + jw)^4 ; HP4: (jw / (1 + jw))^4 ; res 0
        let fc = 1000.0;
        for (resp, name) in [(Resp::Lp, "lp"), (Resp::Hp, "hp")] {
            let p = FilterParams::new(Family::Ladder, resp, fc, 0.0);
            for f in [150.0, 600.0, 1000.0, 1700.0, 5000.0] {
                let w = wr(bin_freq(f, N, SR), fc);
                let want = match resp {
                    Resp::Lp => -40.0 * (1.0 + w * w).log10(),
                    _ => 20.0 * (w.powi(4) / (1.0 + w * w).powi(2)).log10(),
                };
                let got = gain_db(&p, f);
                assert!((got - want).abs() < 0.15, "{name} f {f}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn ladder_moog_resonance_matches_closed_loop() {
        // |1 / ((1 + jw)^4 + k)|, input gain compensation off
        let fc = 1000.0;
        let mut p = FilterParams::new(Family::Ladder, Resp::Lp, fc, 0.5);
        p.rescomp = 0.0;
        let k = 0.5 * 4.0 * 0.98;
        for f in [200.0, 800.0, 1000.0, 1200.0] {
            let w = wr(bin_freq(f, N, SR), fc);
            let (re, im) = ((1.0f64, w).0, w);
            // (1 + jw)^4
            let (mut a, mut b) = (1.0, 0.0);
            for _ in 0..4 {
                (a, b) = (a * re - b * im, a * im + b * re);
            }
            let want = -10.0 * ((a + k).powi(2) + b * b).log10();
            let got = gain_db(&p, f);
            assert!((got - want).abs() < 0.3, "f {f}: {got} vs {want}");
        }
    }

    #[test]
    fn k35_matches_sallen_key_second_order() {
        // 1 / (s^2 + (2 - k) s + 1), k = res * 2 * 0.98
        let fc = 1000.0;
        let p = FilterParams::new(Family::K35, Resp::Lp, fc, 0.6);
        let k = 0.6 * 2.0 * 0.98;
        for f in [300.0, 900.0, 1000.0, 1100.0, 3000.0] {
            let w = wr(bin_freq(f, N, SR), fc);
            let want = -10.0 * ((1.0 - w * w).powi(2) + ((2.0 - k) * w).powi(2)).log10();
            let got = gain_db(&p, f);
            assert!((got - want).abs() < 0.3, "f {f}: {got} vs {want}");
        }
    }

    fn all_params() -> Vec<(String, FilterParams)> {
        let mut v = vec![];
        for fl in FLAVORS {
            for resp in [Resp::Lp, Resp::Hp, Resp::Bp] {
                v.push((format!("ladder {} {:?}", fl.name(), resp), FilterParams::new(Family::Ladder, resp, 1000.0, 1.0).with_flavor(fl)));
            }
        }
        for resp in [Resp::Lp, Resp::Hp] {
            v.push((format!("k35 {:?}", resp), FilterParams::new(Family::K35, resp, 1000.0, 1.0)));
        }
        for (fam, nm) in [(Family::Svf, "svf"), (Family::Warp, "warp")] {
            for resp in [Resp::Lp, Resp::Hp, Resp::Bp, Resp::Notch] {
                for slope in [12u32, 24, 48] {
                    let mut p = FilterParams::new(fam, resp, 1000.0, 1.0);
                    p.slope = slope;
                    v.push((format!("{nm} {:?} {slope}", resp), p));
                }
            }
        }
        v
    }

    #[test]
    fn every_core_is_stable_at_full_resonance_over_the_cutoff_sweep() {
        let noise_in: Vec<f64> = noise(SR as usize, 3).iter().map(|v| v * 0.5).collect();
        for (name, p0) in all_params() {
            for stage in [Stage::Off, Stage::Loop] {
                for os in [0, 1] {
                    let mut p = p0.stage(stage).os(os).drive(12.0);
                    let mut f = Filter::new(SR, p);
                    let mut mx: f64 = 0.0;
                    let mut sum = 0.0;
                    for (i, &x) in noise_in.iter().enumerate() {
                        // exponential sweep 20 Hz .. 18 kHz over the second, set every sample
                        p.cutoff = 20.0 * (900.0f64).powf(i as f64 / noise_in.len() as f64);
                        f.set(&p);
                        let y = f.tick(x);
                        assert!(y.is_finite(), "{name} {:?} os{os}: NaN at {i}", stage);
                        mx = mx.max(y.abs());
                        sum += y;
                    }
                    assert!(mx < 200.0, "{name} {:?} os{os}: peak {mx}", stage);
                    assert!((sum / noise_in.len() as f64).abs() < 5.0, "{name}: mean {}", sum / noise_in.len() as f64);
                }
            }
        }
    }

    #[test]
    fn linear_ladders_decay_and_looped_ones_ring_bounded_at_full_resonance_on_a_static_grid() {
        let mut imp = vec![0.0; 2 * SR as usize];
        imp[0] = 0.1;
        let mut cases: Vec<(String, FilterParams)> = vec![];
        for fl in FLAVORS {
            cases.push((fl.name().into(), FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 1.0).with_flavor(fl)));
        }
        cases.push(("k35".into(), FilterParams::new(Family::K35, Resp::Lp, 1000.0, 1.0)));
        for tap in [-4, -3, 2, 3, 4] {
            for c in [0.0, 0.5, 1.0] {
                let mut p = FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 1.0).with_flavor(Flavor::Custom);
                p.fbtap = tap;
                p.coupling = c;
                cases.push((format!("custom tap {tap} c {c}"), p));
            }
        }
        for (name, p0) in cases {
            for fc in [50.0, 200.0, 1000.0, 6000.0, 15000.0] {
                let mut p = p0;
                p.cutoff = fc;
                let run = |st: Stage| {
                    let y = render(&p.stage(st), SR, &imp);
                    assert!(y.iter().all(|v| v.is_finite()), "{name} {fc} {st:?}");
                    y
                };
                // linear: decaying (the last window is quieter than one at 0.5 s; near the threshold at a low cutoff the decay is slow)
                let y = run(Stage::Off);
                let (mid, end) = (rms_db(&y[SR as usize / 2..SR as usize / 2 + 8192]), rms_db(&y[y.len() - 8192..]));
                assert!(end < mid - 0.5 || end < -120.0, "{name} @ {fc}: linear res 100 % must decay: {mid} -> {end} dB");
                let pk = run(Stage::Loop).iter().fold(0.0f64, |a, v| a.max(v.abs()));
                assert!(pk < 20.0, "{name} @ {fc}: looped peak {pk}");
            }
        }
    }

    #[test]
    fn folding_shapers_in_the_loop_stay_bounded() {
        // Tri Fold, Sine Fold, Wrap, Asym Fold: tr goes negative and is clamped
        for shape in [5, 6, 9, 12, 7, 11] {
            for (fam, resp) in [(Family::Ladder, Resp::Lp), (Family::Warp, Resp::Lp), (Family::K35, Resp::Hp)] {
                let mut p = FilterParams::new(fam, resp, 800.0, 1.0).stage(Stage::Loop).drive(30.0);
                p.shape = shape;
                let x = noise(SR as usize, 9);
                let y = render(&p, SR, &x);
                let mx = y.iter().fold(0.0f64, |a, v| a.max(v.abs()));
                assert!(y.iter().all(|v| v.is_finite()) && mx < 200.0, "shape {shape} {fam:?}: peak {mx}");
            }
        }
    }

    #[test]
    fn loop_at_drive_zero_and_small_signal_equals_the_linear_core() {
        let x = tone(300.0, -80.0);
        for fl in FLAVORS {
            for res in [0.0, 0.5] {
                let base = FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, res).with_flavor(fl);
                let (mut a, mut b) = (base.stage(Stage::Off), base.stage(Stage::Loop));
                // the same loop gain on both sides: compare through the closed-form k (in_loop only moves the 1.02 factor)
                a.res = res * Ladder::margin(base.osc_pct, true) / Ladder::margin(base.osc_pct, false);
                b.res = res;
                let ya = render(&a, SR, &x);
                let yb = render(&b, SR, &x);
                let l = Filter::new(SR, a).latency();
                // coupling uses a 1-sample delay, the oversampled run differs from base rate: compare spectrally
                let (sa, sb) = (Spec::new(&ya, N, SR).db_at(bin_freq(300.0, N, SR)), Spec::new(&yb, N, SR).db_at(bin_freq(300.0, N, SR)));
                assert!((sa - sb).abs() < 0.3, "{} res {res}: {sa} vs {sb} (lat {l})", fl.name());
            }
        }
    }

    #[test]
    fn off_pre_post_collapse_to_the_plain_filter_at_low_level_and_share_latency() {
        let x = tone(300.0, -80.0);
        for fam in [Family::Svf, Family::Ladder] {
            for os in 0..3 {
                let base = FilterParams::new(fam, Resp::Lp, 1000.0, 0.3).os(os);
                let off = render(&base.stage(Stage::Off), SR, &x);
                for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::DeltaH, Stage::Resid] {
                    let y = render(&base.stage(st), SR, &x);
                    // magnitude at the tone (the PRE / POST DC blocker turns the phase by a degree or so at 300 Hz)
                    let fb = bin_freq(300.0, N, SR);
                    let (a, b) = (Spec::new(&off, N, SR).db_at(fb), Spec::new(&y, N, SR).db_at(fb));
                    assert!((a - b).abs() < 0.05, "{fam:?} os{os} {}: {b} vs off {a}", st.name());
                }
            }
        }
    }

    #[test]
    fn latency_depends_on_type_and_dropdown_only() {
        let mk = |f, os| Filter::new(SR, FilterParams::new(f, Resp::Lp, 1000.0, 0.0).os(os));
        assert_eq!(mk(Family::Svf, 0).latency(), 0);
        assert_eq!(mk(Family::Svf, 1).latency(), latency(1));
        for f in [Family::Ladder, Family::K35, Family::Warp] {
            assert_eq!(mk(f, 0).latency(), latency(1), "{f:?} is forced to x2");
            assert_eq!(mk(f, 2).latency(), latency(2));
        }
        for st in STAGES {
            let f = Filter::new(SR, FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 0.0).stage(st));
            assert_eq!(f.latency(), latency(1));
        }
    }

    #[test]
    fn delta_h_keeps_the_set_response_while_delta_changes_it() {
        // an LP at 500 Hz, a loud tone well above the cutoff: DELTA's shaper compresses the cut band, DELTA-H does not
        let f1 = bin_freq(3000.0, N, SR);
        let x = sine(f1, -6.0, N + WARM, SR);
        let base = FilterParams::new(Family::Svf, Resp::Lp, 500.0, 0.0).os(1).drive(0.0);
        let at = |st: Stage| Spec::new(&render(&base.stage(st), SR, &x), N, SR).db_at(f1);
        let off = at(Stage::Off);
        assert!((at(Stage::DeltaH) - off).abs() < 1.5, "delta-h {} vs off {off}", at(Stage::DeltaH));
        assert!((at(Stage::Delta) - off).abs() > 1.0, "delta {} vs off {off}", at(Stage::Delta));
    }

    #[test]
    fn bounded_resonance_rings_in_loop_but_decays_without() {
        let mut imp = vec![0.0; SR as usize];
        imp[0] = 0.1;
        let tail = |p: &FilterParams| {
            let y = render(p, SR, &imp);
            rms_db(&y[SR as usize / 2..])
        };
        let p = FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 1.0);
        assert!(tail(&p.stage(Stage::Off)) < -60.0, "off must decay");
        assert!(tail(&p.stage(Stage::Loop)) > -60.0, "loop at res 100 % must keep ringing, bounded");
    }

    #[test]
    fn sat_drive_and_gain_are_plain_gains_into_the_shaper() {
        // a quiet tone through a post-filter shaper: the saturation drive is a pre-gain with no makeup (it adds its dB at small
        // signal, like any saturator), the filter gain moves the level by exactly the dB set, and the two add up
        let x: Vec<f64> = (0..8192).map(|i| (i as f64 * 0.05).sin() * 0.0001).collect();
        let rms = |p: FilterParams| {
            let mut f = Filter::new(48000.0, p);
            let y: Vec<f64> = x.iter().map(|v| f.tick(*v)).collect();
            (y[4096..].iter().map(|v| v * v).sum::<f64>() / 4096.0).sqrt()
        };
        let base = FilterParams::new(Family::Svf, Resp::Lp, 8000.0, 0.0).stage(Stage::Post);
        let r0 = rms(base);
        let db = |r: f64| 20.0 * (r / r0).log10();
        let mut d = base;
        d.sat_drive_db = 24.0;
        assert!((db(rms(d)) - 24.0).abs() < 0.3, "sat drive did not add its dB: {}", db(rms(d)));
        let mut g = base;
        g.drive_db = 12.0;
        assert!((db(rms(g)) - 12.0).abs() < 0.3, "filter gain is not a plain gain: {}", db(rms(g)));
        g.sat_drive_db = 24.0;
        assert!((db(rms(g)) - 36.0).abs() < 0.3);
    }

    #[test]
    fn the_default_drive_puts_every_shaper_in_the_same_ballpark() {
        // the fixed level constant: noise at the reference level through each shaper at the default drive (0 dB) stays near unity
        let x: Vec<f64> = noise(1 << 15, 4).iter().map(|v| v * 0.14).collect();
        let lvl = rms_db(&x[1 << 14..]);
        for sh in 0..14 {
            if matches!(sh, 7 | 10 | 11) {
                continue; // Crossover, Rectify, Bitcrush: a dead zone or a fold at 0, level-dependent by nature
            }
            let mut p = FilterParams::new(Family::Svf, Resp::Lp, 20000.0, 0.0).stage(Stage::Post);
            p.shape = sh;
            p.sat_drive_db = 0.0;
            let y = render(&p, 48000.0, &x);
            let d = rms_db(&y[1 << 14..]) - lvl;
            assert!(d.abs() < 4.0, "shaper {sh}: {d} dB at drive 0");
        }
    }

    #[test]
    fn mode_morph_endpoints_are_lp_bp_hp_and_the_middle_is_band_pass() {
        for fam in [Family::Svf, Family::Ladder, Family::K35] {
            let mk = |m: f64| {
                let mut p = FilterParams::new(fam, Resp::Lp, 1000.0, 0.0);
                p.mode = m;
                p.slope = 24;
                p
            };
            let level = |p: &FilterParams, f: f64| {
                let x = tone(f, -30.0);
                let y = render(p, SR, &x);
                rms_db(&y[WARM..]) - rms_db(&x[WARM..])
            };
            // endpoints: the discrete responses
            for (m, resp) in [(0.0, Resp::Lp), (0.5, Resp::Bp), (1.0, Resp::Hp)] {
                let d = FilterParams::new(fam, resp, 1000.0, 0.0);
                let mut d = d;
                d.slope = 24;
                for f in [100.0, 1000.0, 8000.0] {
                    let (a, b) = (level(&mk(m), f), level(&d, f));
                    assert!((a - b).abs() < 0.05, "{fam:?} m {m} {f} Hz: {a} vs {b}");
                }
            }
            // in between: a quarter of the way is a blend (low and mid pass, highs cut), three quarters mirrors it
            let q = mk(0.25);
            assert!(level(&q, 100.0) > -14.0 && level(&q, 8000.0) < -20.0, "{fam:?} 0.25");
            let t = mk(0.75);
            assert!(level(&t, 8000.0) > -14.0 && level(&t, 100.0) < -20.0, "{fam:?} 0.75");
        }
    }

    #[test]
    fn a_drawn_curve_is_the_shaper_and_editing_it_rebakes_the_table() {
        use satcomp_dsp::shapers::{Curve, CUSTOM};
        // identity up to +-0.2 on the positive side, a hard ceiling of 0.2 above, untouched on the negative side
        let clip = Curve::from_points(&[(-1.0, -1.0), (-0.2, -0.2), (0.2, 0.2), (0.21, 0.2), (1.0, 0.2)]);
        let run = |curve: Curve| {
            let mut p = FilterParams::new(Family::Svf, Resp::Lp, 20000.0, 0.0).stage(Stage::Post);
            p.shape = CUSTOM;
            p.bias = 0.0;
            p.curve = curve;
            let mut f = Filter::new(48000.0, p);
            let y: Vec<f64> = (0..4800).map(|i| f.tick(0.8 * (i as f64 * 0.05).sin())).collect();
            let (hi, lo) = (y.iter().cloned().fold(f64::MIN, f64::max), y.iter().cloned().fold(f64::MAX, f64::min));
            (hi, lo)
        };
        let (hi, lo) = run(clip);
        assert!(hi < 0.35 && lo < -0.6, "positive peaks must be clipped, negative not: {hi} {lo}");
        let (hi, lo) = run(Curve::linear());
        assert!(hi > 0.6 && lo < -0.6, "the identity curve leaves both: {hi} {lo}");
        // switching the curve on a running filter rebuilds the table (no stale one)
        let mut p = FilterParams::new(Family::Svf, Resp::Lp, 20000.0, 0.0).stage(Stage::Post);
        p.shape = CUSTOM;
        p.curve = Curve::linear();
        let mut f = Filter::new(48000.0, p);
        for i in 0..2000 {
            f.tick(0.8 * (i as f64 * 0.05).sin());
        }
        p.curve = clip;
        f.set(&p);
        let hi = (0..2000).map(|i| f.tick(0.8 * (i as f64 * 0.05).sin())).fold(f64::MIN, f64::max);
        assert!(hi < 0.35, "{hi}");
    }

    #[test]
    fn asym_acts_on_the_stage_blocks_and_never_inside_the_loop() {
        let x = tone(200.0, -6.0);
        let mut base = FilterParams::new(Family::Ladder, Resp::Lp, 2000.0, 0.3).drive(18.0);
        base.shape = 0; // Tube
        base.bias = 0.3;
        let with = |st: Stage, asym: f64| {
            let mut p = base.stage(st);
            p.asym = asym;
            render(&p, SR, &x)
        };
        for st in [Stage::Pre, Stage::Post, Stage::Delta, Stage::Resid] {
            assert_ne!(with(st, 100.0), with(st, 0.0), "{st:?}: ASYM changes the stage block");
        }
        assert_eq!(with(Stage::Loop, 100.0), with(Stage::Loop, 0.0), "LOOP: ASYM is not used inside the filter loop");
    }

    #[test]
    fn the_loop_with_the_conductance_table_nulls_against_the_direct_form() {
        // a ladder in LOOP (default shape, Soft), resonant and driven: the table changes the output only far below it
        let x: Vec<f64> = noise(48000, 9).iter().map(|v| v * 0.4).collect();
        let p = FilterParams::new(Family::Ladder, Resp::Lp, 900.0, 0.85).stage(Stage::Loop).drive(9.0);
        let direct = render(&p, 48000.0, &x);
        let mut f = Filter::new(48000.0, p);
        for _ in 0..6 {
            f.set(&p); // settles the shaper: the table is built
        }
        let table: Vec<f64> = x.iter().map(|&v| f.tick(v)).collect();
        let r = (direct.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
        let d = (direct.iter().zip(&table).map(|(a, b)| (a - b) * (a - b)).sum::<f64>() / x.len() as f64).sqrt();
        let db = 20.0 * (r / d.max(1e-30)).log10();
        assert!(db > 80.0, "null {db:.1} dB");
    }
}
