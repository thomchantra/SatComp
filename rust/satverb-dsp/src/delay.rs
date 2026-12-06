//! The DELAY module (spec 19.4): ECHO, PING, DUAL, SPRING.
//!
//! ```text
//! in -> [sat PRE] -> two lines L / R -> wet -> width -> [sat POST] -> DUCK -> MIX with in
//!                     ^-- band (FREQ / BW, cut only) <- crosstalk <- ceiling --'
//! ```
//!
//! ECHO: both sides at RATE. PING: the input (mono) enters the left line and the repeats cross sides each pass. DUAL: RATE L
//! and RATE R set directly (one FREE | SYNC for both), XTALK = how much of each side's feedback goes to the other. SPRING: the
//! pass-1 spring tank (dispersion chain in a loop), RATE = the spring's length in ms (FREE only), FEEDBACK = its decay.
//! DUCK (a slider over the scope) pulls the wet down while the input plays.

use crate::blocks::{coef, Line, LoopShaper};
use crate::cores::{Knobs, Spring};
use crate::filter::{Band, BandFilter};
use crate::module::{frz_g, mix_gains, width, Ctx, Swap};
use crate::strip::{SatStrip, StripParams, POST, PRE};

pub const ECHO: u8 = 0;
pub const PING: u8 = 1;
pub const DUAL: u8 = 2;
pub const SPRING: u8 = 3;
pub const MODE_NAMES: [&str; 4] = ["ECHO", "PING", "DUAL", "SPRING"];

/// SPRING's length range, ms.
pub const SPRING_MS: (f64, f64) = (20.0, 110.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DelayParams {
    pub on: bool,
    pub mode: u8,
    pub sync: bool,
    /// RATE (RATE L in DUAL), ms when FREE, `div` (DIV_NAMES) when SYNC
    pub time_ms: f64,
    pub div: usize,
    /// DUAL's RATE R
    pub time_r_ms: f64,
    pub div_r: usize,
    /// 0..1.1 (past 1 = growth held by the ceiling)
    pub feedback: f64,
    /// DUAL's crosstalk 0..1
    pub xtalk: f64,
    pub width: f64,
    pub band: Band,
    pub mix: f64,
    pub duck: f64,
    /// PRE / POST
    pub sat: StripParams,
}

impl Default for DelayParams {
    fn default() -> Self {
        Self {
            on: false,
            mode: ECHO,
            sync: true,
            time_ms: 380.0,
            div: 7,
            time_r_ms: 570.0,
            div_r: 9,
            feedback: 0.4,
            xtalk: 0.3,
            width: 1.0,
            band: Band { freq: 1800.0, bw: 0.78 },
            mix: 0.4,
            duck: 0.0,
            sat: StripParams::default(),
        }
    }
}

pub struct DelayModule {
    p: DelayParams,
    sr: f64,
    swap: Swap,
    l: [Line; 2],
    cur: [f64; 2],
    tgt: [f64; 2],
    slew: f64,
    g: f64,
    xa: f64,
    filt: BandFilter,
    ceil: LoopShaper,
    spring: Spring,
    kn: Knobs,
    sat: SatStrip,
    duck_env: f64,
    duck_a: f64,
    duck_r: f64,
    dry_g: f64,
    wet_g: f64,
    /// the wet's peak since the editor last read it (the scope)
    pub pk: f64,
}

impl DelayModule {
    pub fn new(sr: f64) -> Self {
        let p = DelayParams::default();
        let mut m = Self {
            p,
            sr,
            swap: Swap::new(p.mode, sr),
            l: [Line::new((4.2 * sr) as usize), Line::new((4.2 * sr) as usize)],
            cur: [0.0; 2],
            tgt: [0.38 * sr; 2],
            slew: 1.0 - (-1.0 / (0.08 * sr)).exp(),
            g: 0.4,
            xa: 0.0,
            filt: BandFilter::default(),
            ceil: LoopShaper::default(),
            spring: Spring::new(sr),
            kn: Knobs::base(sr),
            sat: SatStrip::new(sr),
            duck_env: 0.0,
            duck_a: 1.0 - (-1.0 / (0.003 * sr)).exp(),
            duck_r: 1.0 - (-1.0 / (0.25 * sr)).exp(),
            dry_g: 1.0,
            wet_g: 0.0,
            pk: 0.0,
        };
        m.set(&p, &Ctx::new(sr), true);
        m
    }

    pub fn params(&self) -> &DelayParams {
        &self.p
    }

    pub fn clear(&mut self) {
        self.l.iter_mut().for_each(|l| l.clear());
        self.cur = [0.0; 2];
        self.filt.clear();
        self.spring.clear();
        self.sat.clear();
        self.duck_env = 0.0;
    }

    pub fn set(&mut self, p: &DelayParams, ctx: &Ctx, snap: bool) {
        self.p = *p;
        let sr = ctx.sr;
        if self.swap.request(p.mode.min(SPRING)) {
            self.clear();
        }
        let ms = sr * 0.001;
        let tl = ctx.time_ms(p.sync, p.time_ms, p.div).clamp(1.0, 4000.0);
        let tr = match p.mode {
            DUAL => ctx.time_ms(p.sync, p.time_r_ms, p.div_r).clamp(1.0, 4000.0),
            _ => tl,
        };
        self.tgt = [(tl * ms).max(2.0), (tr * ms).max(2.0)];
        self.g = p.feedback.clamp(0.0, 1.1);
        self.xa = match p.mode {
            PING => 1.0,
            DUAL => p.xtalk.clamp(0.0, 1.0),
            _ => 0.0,
        };
        self.filt.set(&p.band, true, sr);
        // SPRING: the pass-1 tank through its knobs (RATE = length, FEEDBACK = decay 0.3 .. 6 s, the band as one-poles)
        let len = p.time_ms.clamp(SPRING_MS.0, SPRING_MS.1) * 0.001;
        let (lo, hi) = p.band.edges();
        self.kn = Knobs {
            c: [0.6, (len / 0.085).ln() / 0.3f64.ln(), 0.0],
            fb: p.feedback.clamp(0.0, 1.1),
            rt: 0.3 * 20f64.powf(p.feedback.clamp(0.0, 1.0)),
            damp_a: if hi > 0.0 { coef(hi, sr) } else { 1.0 },
            hp_a: coef(if lo > 0.0 { lo } else { crate::filter::FLOOR_HZ }, sr),
            frz_tg: ctx.frz_tg,
            frz_hp: ctx.frz_hp,
            ..Knobs::base(sr)
        };
        self.sat.set(&p.sat, ctx.os, sr, snap);
        (self.dry_g, self.wet_g) = mix_gains(p.mix);
        self.sr = sr;
    }

    pub fn begin_block(&mut self) {
        self.sat.begin_block();
    }

    /// One sample; `frz` = the TAIL freeze 0..1 (input muted, loop held).
    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let (sw, swapped) = self.swap.step();
        if swapped {
            self.clear();
        }
        let stage = self.sat.stage();
        let mut v = if stage == Some(PRE) { self.sat.tick(x) } else { x };
        v = [v[0] * (1.0 - frz), v[1] * (1.0 - frz)];
        let mut y = if self.swap.cur == SPRING {
            let k = self.kn;
            self.spring.tick(v, &k, frz)
        } else {
            for c in 0..2 {
                if self.cur[c] == 0.0 {
                    self.cur[c] = self.tgt[c];
                }
                self.cur[c] += (self.tgt[c] - self.cur[c]) * self.slew;
            }
            let y = [self.l[0].read(self.cur[0]), self.l[1].read(self.cur[1])];
            let f = self.filt.tick(y);
            // frozen: the damping opens (the filter keeps running so it rejoins smoothly)
            let f = if frz > 0.0 { [f[0] + (y[0] - f[0]) * frz, f[1] + (y[1] - f[1]) * frz] } else { f };
            let g = frz_g(self.g, frz, self.kn.frz_tg);
            let xa = self.xa;
            let f = [((1.0 - xa) * f[0] + xa * f[1]) * g, ((1.0 - xa) * f[1] + xa * f[0]) * g];
            let f = [self.ceil.tick(f[0]), self.ceil.tick(f[1])];
            if self.swap.cur == PING {
                self.l[0].push(0.5 * (v[0] + v[1]) + f[0]);
                self.l[1].push(f[1]);
            } else {
                self.l[0].push(v[0] + f[0]);
                self.l[1].push(v[1] + f[1]);
            }
            y
        };
        y = width(y, self.p.width);
        if stage == Some(POST) {
            y = self.sat.tick(y);
        }
        if self.p.duck > 0.0 {
            let e = x[0].abs().max(x[1].abs());
            let a = if e > self.duck_env { self.duck_a } else { self.duck_r };
            self.duck_env += (e - self.duck_env) * a;
            // -50 dBFS .. -10 dBFS of input = none .. all of DUCK
            let lvl = ((20.0 * self.duck_env.max(1e-9).log10() + 50.0) / 40.0).clamp(0.0, 1.0);
            let gd = 1.0 - self.p.duck.clamp(0.0, 1.0) * lvl;
            y = [y[0] * gd, y[1] * gd];
        }
        let wg = self.wet_g * sw;
        self.pk = self.pk.max(y[0].abs().max(y[1].abs()) * wg);
        [x[0] * self.dry_g + y[0] * wg, x[1] * self.dry_g + y[1] * wg]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: DelayParams, n: usize) -> Vec<[f64; 2]> {
        let sr = 48000.0;
        let mut d = DelayModule::new(sr);
        d.set(&p, &Ctx::new(sr), true);
        (0..n).map(|i| d.tick(if i == 0 { [1.0, 1.0] } else { [0.0; 2] }, 0.0)).collect()
    }

    #[test]
    fn echo_repeats_at_rate_and_dual_sides_differ() {
        let p = DelayParams { on: true, sync: false, time_ms: 100.0, mix: 1.0, band: Band { freq: 1000.0, bw: 1.0 }, ..DelayParams::default() };
        let y = run(p, 20000);
        let pk = (1..20000).max_by(|&a, &b| y[a][0].abs().total_cmp(&y[b][0].abs())).unwrap();
        assert!((pk as i64 - 4800).abs() < 8, "first repeat at {pk}");
        let y = run(DelayParams { mode: DUAL, time_r_ms: 150.0, xtalk: 0.0, ..p }, 20000);
        let pr = (1..20000).max_by(|&a, &b| y[a][1].abs().total_cmp(&y[b][1].abs())).unwrap();
        assert!((pr as i64 - 7200).abs() < 8, "right side at {pr}");
    }

    #[test]
    fn ping_crosses_sides() {
        let p = DelayParams { on: true, mode: PING, sync: false, time_ms: 50.0, mix: 1.0, band: Band { freq: 1000.0, bw: 1.0 }, ..DelayParams::default() };
        let y = run(p, 6000);
        assert!(y[2400][0].abs() > 0.1 && y[2400][1].abs() < 1e-6, "first repeat left only");
        assert!(y[4800][1].abs() > 0.05 && y[4800][0].abs() < 1e-6, "second repeat right only");
    }

    #[test]
    fn feedback_past_one_stays_bounded_and_spring_rings() {
        let p = DelayParams { on: true, sync: false, time_ms: 20.0, feedback: 1.1, mix: 1.0, ..DelayParams::default() };
        let y = run(p, 96000);
        assert!(y.iter().all(|v| v[0].abs() < 4.0 && v[0].is_finite()));
        let y = run(DelayParams { mode: SPRING, feedback: 0.6, ..p }, 48000);
        let e: f64 = y[12000..24000].iter().map(|v| v[0] * v[0]).sum();
        assert!(e > 1e-6, "spring tail {e}");
    }
}
