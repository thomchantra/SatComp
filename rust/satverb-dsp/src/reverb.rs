//! The REVERB module (spec 19.4): ROOM, PLATE, HALL, CLOUD, TANK (the pass-1 cores) and VAST.
//!
//! ```text
//! in -> [sat PRE] -> PRE-DLY -> core (band as damping, sat LOOP / WEAR inside) -> width -> [sat POST] -> MIX with in
//! ```
//!
//! FEEDBACK keeps each family's own size / decay character (the pass-1 mapping, 0.2 .. 30 s, past 100 % held by the
//! shaper); VAST reads it as the ring's loop gain. MOD: SHAPE (RND smooth random | SINE) and TARGET (LINES | DIFF | BOTH),
//! each line and diffuser its own seed. CHARACTER per algo (spec 20.4): ROOM EARLY, PLATE BANDWIDTH, CLOUD SPREAD / BLOOM;
//! HALL / TANK / VAST have none.

use crate::blocks::{coef, Line};
use crate::cores::{self, Fdn, Knobs, Plate};
use crate::filter::{Band, FLOOR_HZ};
use crate::module::{mix_gains, out_gain, width, Ctx, OutPeaks, Swap};
use crate::strip::{SatStrip, StripParams, POST, PRE};
use crate::vast::Vast;

pub const ROOM: u8 = 0;
pub const PLATE: u8 = 1;
pub const HALL: u8 = 2;
pub const CLOUD: u8 = 3;
pub const TANK: u8 = 4;
pub const VAST: u8 = 5;
pub const ALGO_NAMES: [&str; 6] = ["ROOM", "PLATE", "HALL", "CLOUD", "TANK", "VAST"];
/// Wet trims so the algos sit near each other (verbbench's noise measure for the pass-1 cores; VAST by verbref).
const GAIN: [f64; 6] = [0.923, 1.135, 1.288, 1.462, 1.288, 1.0];
pub const MOD_SHAPES: [&str; 2] = ["RND", "SINE"];
pub const MOD_TARGETS: [&str; 3] = ["LINES", "DIFF", "BOTH"];
pub const TGT_LINES: u8 = 0;
pub const TGT_DIFF: u8 = 1;
pub const TGT_BOTH: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbParams {
    pub on: bool,
    pub algo: u8,
    pub pre_ms: f64,
    /// 0..1
    pub size: f64,
    /// 0..1.2
    pub feedback: f64,
    pub diffusion: f64,
    pub width: f64,
    /// MOD depth 0..1 and RATE (Hz)
    pub mod_depth: f64,
    pub mod_rate: f64,
    pub band: Band,
    pub mix: f64,
    /// PRE / POST / LOOP / WEAR
    pub sat: StripParams,
    /// MOD: SINE (else smooth random) and TARGET (TGT_*)
    pub mod_sine: bool,
    pub mod_target: u8,
    /// CHARACTER, 0..1 each: ROOM EARLY, PLATE BANDWIDTH, CLOUD SPREAD and BLOOM
    pub early: f64,
    pub bandwidth: f64,
    pub spread: f64,
    pub bloom: f64,
    /// the module's OUT, dB
    pub out_db: f64,
}

impl ReverbParams {
    /// The core's character cells for an algo.
    pub fn cells(&self, algo: u8) -> [f64; 3] {
        match algo {
            ROOM => [self.early, 0.0, 0.0],
            PLATE => [self.bandwidth, 0.0, 0.0],
            CLOUD => [self.spread, self.bloom, 0.0],
            _ => [0.0; 3],
        }
    }
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self {
            on: true,
            algo: CLOUD,
            pre_ms: 12.0,
            size: 0.6,
            feedback: 0.7,
            diffusion: 0.8,
            width: 1.0,
            mod_depth: 0.3,
            mod_rate: 0.5,
            band: Band { freq: 800.0, bw: 0.89 },
            mix: 1.0,
            sat: StripParams::default(),
            mod_sine: false,
            mod_target: TGT_BOTH,
            early: 0.5,
            bandwidth: 0.7,
            spread: 0.5,
            bloom: 1.0,
            out_db: 0.0,
        }
    }
}

pub struct ReverbModule {
    p: ReverbParams,
    swap: Swap,
    kn: Knobs,
    pre: [Line; 2],
    pre_d: f64,
    fdn: Fdn,
    plate: Plate,
    vast: Vast,
    sat: SatStrip,
    dry_g: f64,
    wet_g: f64,
    out_g: f64,
    pub pk: f64,
    pub opk: OutPeaks,
}

impl ReverbModule {
    pub fn new(sr: f64) -> Self {
        let p = ReverbParams::default();
        let mut m = Self {
            p,
            swap: Swap::new(p.algo, sr),
            kn: Knobs::base(sr),
            pre: [Line::new((0.52 * sr) as usize), Line::new((0.52 * sr) as usize)],
            pre_d: 2.0,
            fdn: Fdn::new(sr),
            plate: Plate::new(sr),
            vast: Vast::new(sr),
            sat: SatStrip::new(sr),
            dry_g: 0.0,
            wet_g: 1.0,
            out_g: 1.0,
            pk: 0.0,
            opk: OutPeaks::default(),
        };
        m.configure();
        m.set(&p, &Ctx::new(sr), true);
        m
    }

    pub fn params(&self) -> &ReverbParams {
        &self.p
    }

    /// The algo playing now (a switch fades out, swaps, fades in).
    pub fn algo(&self) -> u8 {
        self.swap.cur
    }

    fn configure(&mut self) {
        self.fdn.kind = match self.swap.cur {
            ROOM => cores::ROOM,
            CLOUD => cores::CLOUD,
            TANK => cores::TANK,
            _ => cores::HALL,
        };
        self.fdn.hadamard = matches!(self.swap.cur, ROOM | TANK);
        self.kn.c = self.p.cells(self.swap.cur);
        self.clear_cores();
        self.lengths();
    }

    fn lengths(&mut self) {
        let k = self.kn;
        self.fdn.set(&k);
        self.plate.set(&k);
        self.vast.set(&k);
    }

    fn clear_cores(&mut self) {
        self.fdn.clear();
        self.plate.clear();
        self.vast.clear();
    }

    pub fn clear(&mut self) {
        self.pre.iter_mut().for_each(|l| l.clear());
        self.clear_cores();
        self.sat.clear();
    }

    pub fn set(&mut self, p: &ReverbParams, ctx: &Ctx, snap: bool) {
        self.p = *p;
        let sr = ctx.sr;
        if self.swap.request(p.algo.min(VAST)) {
            self.configure();
        }
        let d = p.mod_depth.clamp(0.0, 1.0);
        let (lo, hi) = p.band.edges();
        self.sat.set(&p.sat, ctx.os, sr, snap);
        let ls2 = self.sat.loop_sat();
        self.kn = Knobs {
            size: p.size.clamp(0.0, 1.0),
            fb: p.feedback.clamp(0.0, 1.2),
            rt: 0.2 * 150f64.powf(p.feedback.clamp(0.0, 1.0)),
            diff: p.diffusion.clamp(0.0, 1.0),
            damp_a: if hi > 0.0 { coef(hi, sr) } else { 1.0 },
            hp_a: coef(if lo > 0.0 { lo } else { FLOOR_HZ }, sr),
            c: p.cells(self.swap.cur),
            wob: d * d * 0.003 * sr,
            wob_inc: p.mod_rate.clamp(0.01, 20.0) / sr,
            wob_sine: p.mod_sine,
            wob_lines: p.mod_target != TGT_DIFF,
            wob_diff: p.mod_target != TGT_LINES,
            sh: ls2.sh,
            q: ls2.q,
            frz_tg: ctx.frz_tg,
            frz_hp: ctx.frz_hp,
            ..Knobs::base(sr)
        };
        self.lengths();
        self.pre_d = (p.pre_ms.clamp(0.0, 500.0) * 0.001 * sr).max(2.0);
        (self.dry_g, self.wet_g) = mix_gains(p.mix);
        self.out_g = out_gain(p.out_db);
    }

    pub fn begin_block(&mut self) {
        self.sat.begin_block();
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let (sw, swapped) = self.swap.step();
        if swapped {
            self.configure();
        }
        let stage = self.sat.stage();
        let v = if stage == Some(PRE) { self.sat.tick(x) } else { x };
        let mut u = [0.0; 2];
        for c in 0..2 {
            u[c] = self.pre[c].read(self.pre_d);
            self.pre[c].push(v[c]);
        }
        let k = &self.kn;
        let w = match self.swap.cur {
            PLATE => self.plate.tick(u, k, frz),
            VAST => self.vast.tick(u, k, frz),
            _ => self.fdn.tick(u, k, frz),
        };
        let mut y = width(w, self.p.width);
        if stage == Some(POST) {
            y = self.sat.tick(y);
        }
        let wg = self.wet_g * sw * GAIN[self.swap.cur as usize];
        self.pk = self.pk.max(y[0].abs().max(y[1].abs()) * wg);
        let o = [(x[0] * self.dry_g + y[0] * wg) * self.out_g, (x[1] * self.dry_g + y[1] * wg) * self.out_g];
        self.opk.feed(o);
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: ReverbParams, n: usize) -> Vec<[f64; 2]> {
        let sr = 48000.0;
        let mut m = ReverbModule::new(sr);
        m.set(&p, &Ctx::new(sr), true);
        (0..n).map(|i| m.tick(if i < 64 { [0.5, 0.5] } else { [0.0; 2] }, 0.0)).collect()
    }

    fn diff(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (x[0] - y[0]).abs() + (x[1] - y[1]).abs()).sum()
    }

    #[test]
    fn the_defaults_are_pass_twos_fixed_values() {
        let p = ReverbParams::default();
        assert_eq!((p.mod_sine, p.mod_target), (false, TGT_BOTH));
        assert_eq!([p.cells(ROOM), p.cells(PLATE), p.cells(CLOUD)], [[0.5, 0.0, 0.0], [0.7, 0.0, 0.0], [0.5, 1.0, 0.0]]);
    }

    #[test]
    fn mod_shape_target_and_character_change_the_tail() {
        let p = ReverbParams { mod_depth: 0.8, mod_rate: 1.5, ..ReverbParams::default() };
        let base = run(p, 24000);
        assert!(diff(&base, &run(ReverbParams { mod_sine: true, ..p }, 24000)) > 0.5, "SINE");
        assert!(diff(&base, &run(ReverbParams { mod_target: TGT_LINES, ..p }, 24000)) > 0.5, "LINES");
        assert!(diff(&base, &run(ReverbParams { bloom: 0.0, ..p }, 24000)) > 0.5, "CLOUD BLOOM");
        let room = ReverbParams { algo: ROOM, ..p };
        assert!(diff(&run(room, 9600), &run(ReverbParams { early: 1.0, ..room }, 9600)) > 0.5, "ROOM EARLY");
        let plate = ReverbParams { algo: PLATE, ..p };
        assert!(diff(&run(plate, 9600), &run(ReverbParams { bandwidth: 0.0, ..plate }, 9600)) > 0.5, "PLATE BANDWIDTH");
        let hall = ReverbParams { algo: HALL, ..p };
        assert_eq!(diff(&run(hall, 4800), &run(ReverbParams { early: 1.0, bloom: 0.0, ..hall }, 4800)), 0.0, "HALL has none");
    }
}
