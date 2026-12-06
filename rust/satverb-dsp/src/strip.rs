//! The per-module sat strip (spec 19.6): [on][curve icon][shape] / STAGE, DRIVE. Family preset shapes only (no custom curve).
//!
//! - PRE / POST: SatComp's saturator (ASYM 100 %, steep filters off, the plug-in's OS), its DRIVE gain compensated from a fixed
//!   table per shape x drive (`comp_gain`): a rough loudness match measured once on a sine, leaving ~+1 dB at full drive so the
//!   strip reads as an exciter, never a boost into the effect (pass 1's LOOP EQ lesson). No level follower: it would pump.
//! - LOOP (CEILING, 18.3 a): the level-neutral loop shaper (unity below its knee), so FEEDBACK past 100 % blooms without
//!   running away.
//! - WEAR (18.3 c): the loop shaper plus a bit reduction per pass that deepens with DRIVE: every pass is a bit more worn and
//!   quiet tails crumble into the quantiser.

use crate::blocks::LoopShaper;
use satcomp_dsp::shapers::{is_periodic, shaper, CUSTOM, SHAPER_COUNT};
use satcomp_dsp::{SatParams, Saturator};
use std::sync::OnceLock;

pub const PRE: u8 = 0;
pub const POST: u8 = 1;
pub const LOOP: u8 = 2;
pub const WEAR: u8 = 3;
pub const STAGE_NAMES: [&str; 4] = ["PRE", "POST", "LOOP", "WEAR"];

/// The shapes the strip offers, in menu order (SatComp's roster without Custom).
pub const SHAPES: [i32; SHAPER_COUNT - 1] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripParams {
    pub on: bool,
    /// a SatComp shaper index (Custom falls back to Tube)
    pub shape: i32,
    /// 0..1
    pub drive: f64,
    /// PRE / POST / LOOP / WEAR (which a module allows is up to it)
    pub stage: u8,
}

impl Default for StripParams {
    fn default() -> Self {
        Self { on: false, shape: 0, drive: 0.3, stage: PRE }
    }
}

const DRIVE_STEPS: usize = 21;
/// The levels the tables are measured at: a sine peaking at -12 dBFS (a typical send into an effect, PRE), and 8 dB under
/// it for POST (a wet return is quieter: with one table a full-drive POST lifted a reverb tail by ~8 dB).
const REF_AMP: f64 = 0.25;
const REF_POST: f64 = 0.25 * 0.398;
/// What is left at full drive, dB.
const LIFT_DB: f64 = 1.0;

type Table = [[f64; DRIVE_STEPS]; SHAPER_COUNT];

fn table(post: bool) -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    static P: OnceLock<Table> = OnceLock::new();
    if post {
        P.get_or_init(|| build(REF_POST))
    } else {
        T.get_or_init(|| build(REF_AMP))
    }
}

fn build(amp: f64) -> Table {
    {
        let mut t = [[1.0; DRIVE_STEPS]; SHAPER_COUNT];
        let n = 2048;
        for (sel, row) in t.iter_mut().enumerate() {
            if sel as i32 == CUSTOM {
                continue;
            }
            for (j, v) in row.iter_mut().enumerate().skip(1) {
                let d = j as f64 / (DRIVE_STEPS - 1) as f64;
                // SatComp's DRIVE: 0..100 % = 0..+36 dB into the shaper
                let pre = 10f64.powf(36.0 * d / 20.0);
                // as the saturator sees it: periodic shapers keep folding past the table's +-8 (the others clamp there), and
                // its DC blocker takes out what a lopsided curve (Rectify) leaves
                let periodic = is_periodic(sel as i32);
                let ys: Vec<f64> = (0..n)
                    .map(|i| {
                        let x = amp * (std::f64::consts::TAU * i as f64 / n as f64).sin() * pre;
                        shaper(sel as i32, if periodic { x } else { x.clamp(-8.0, 8.0) })
                    })
                    .collect();
                let mean = ys.iter().sum::<f64>() / n as f64;
                let ei = amp * amp * 0.5 * n as f64;
                let eo: f64 = ys.iter().map(|y| (y - mean) * (y - mean)).sum();
                let lift = 10f64.powf(LIFT_DB * d / 20.0);
                *v = if eo > 1e-12 { (ei / eo).sqrt() * lift } else { 1.0 };
            }
        }
        t
    }
}

/// The make-up gain for a shape at a drive (0..1): roughly level-matched at the reference level, +1 dB at full drive.
pub fn comp_gain(shape: i32, drive: f64) -> f64 {
    comp_gain_at(shape, drive, false)
}

/// `comp_gain` for PRE (`post` false) or POST (the quieter reference).
pub fn comp_gain_at(shape: i32, drive: f64, post: bool) -> f64 {
    let s = (if shape == CUSTOM { 0 } else { shape }).clamp(0, SHAPER_COUNT as i32 - 1) as usize;
    let x = drive.clamp(0.0, 1.0) * (DRIVE_STEPS - 1) as f64;
    let i = (x as usize).min(DRIVE_STEPS - 2);
    let f = x - i as f64;
    let row = &table(post)[s];
    row[i] + (row[i + 1] - row[i]) * f
}

/// The loop's shaping for LOOP / WEAR, copied into the cores' `Knobs`.
#[derive(Clone, Copy, Debug)]
pub struct LoopSat {
    pub sh: LoopShaper,
    /// WEAR: the quantiser step per pass (0 = none)
    pub q: f64,
}

impl Default for LoopSat {
    fn default() -> Self {
        Self { sh: LoopShaper::default(), q: 0.0 }
    }
}

impl LoopSat {
    #[inline]
    pub fn tick(&self, x: f64) -> f64 {
        let y = self.sh.tick(x);
        if self.q > 0.0 {
            (y / self.q).round() * self.q
        } else {
            y
        }
    }
}

pub struct SatStrip {
    sat: Saturator,
    p: StripParams,
    comp: f64,
    comp_s: f64,
    comp_c: f64,
}

impl SatStrip {
    pub fn new(sr: f64) -> Self {
        let mut sat = Saturator::new();
        sat.set_dc_comp(true);
        Self { sat, p: StripParams::default(), comp: 1.0, comp_s: 1.0, comp_c: 1.0 - (-1.0 / (0.02 * sr)).exp() }
    }

    pub fn set(&mut self, p: &StripParams, os: i32, sr: f64, snap: bool) {
        let shape = if p.shape == CUSTOM { 0 } else { p.shape };
        self.p = StripParams { shape, ..*p };
        let drive = p.drive.clamp(0.0, 1.0);
        let sp = SatParams { shape, drive: drive * 100.0, asym: Some(100.0), os, mix: 100.0, ..SatParams::default() };
        self.sat.derive(&sp, sr, snap, true);
        self.comp = if drive > 0.0 { comp_gain_at(shape, drive, p.stage == POST) } else { 1.0 };
        if snap {
            self.comp_s = self.comp;
        }
    }

    pub fn begin_block(&mut self) {
        self.sat.begin_block();
    }

    pub fn clear(&mut self) {
        self.sat.rewarm();
    }

    /// The stage this strip runs at, if on.
    pub fn stage(&self) -> Option<u8> {
        self.p.on.then_some(self.p.stage)
    }

    /// PRE / POST: the shaped signal, gain compensated (only call when `stage()` is this position).
    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.comp_s += (self.comp - self.comp_s) * self.comp_c;
        let y = self.sat.tick(x, true);
        [y[0] * self.comp_s, y[1] * self.comp_s]
    }

    /// LOOP / WEAR: the loop shaper for the cores (the ceiling alone when the strip is off or elsewhere).
    pub fn loop_sat(&self) -> LoopSat {
        match self.stage() {
            Some(LOOP) => LoopSat { sh: LoopShaper::new(self.p.shape, self.p.drive), q: 0.0 },
            Some(WEAR) => {
                let d = self.p.drive.clamp(0.0, 1.0);
                LoopSat { sh: LoopShaper::new(self.p.shape, 0.5 * d), q: 2f64.powf(-(14.0 - 10.0 * d)) }
            }
            _ => LoopSat::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_comp_table_levels_every_shape_within_a_few_db() {
        for &s in SHAPES.iter() {
            for d in [0.25, 0.5, 1.0] {
                let g = comp_gain(s, d);
                let pre = 10f64.powf(36.0 * d / 20.0);
                let xs: Vec<f64> = (0..4800).map(|i| REF_AMP * (std::f64::consts::TAU * 220.0 * i as f64 / 48000.0).sin()).collect();
                let ys: Vec<f64> = xs
                    .iter()
                    .map(|x| {
                        let v = x * pre;
                        shaper(s, if is_periodic(s) { v } else { v.clamp(-8.0, 8.0) }) * g
                    })
                    .collect();
                // the saturator's DC blocker takes out what lopsided curves (Rectify, Asym Fold) leave
                let mean = ys.iter().sum::<f64>() / ys.len() as f64;
                let ei: f64 = xs.iter().map(|x| x * x).sum();
                let eo: f64 = ys.iter().map(|y| (y - mean) * (y - mean)).sum();
                let db = 10.0 * (eo / ei).log10();
                assert!(db > -0.5 && db < LIFT_DB * d + 0.5, "shape {s} drive {d}: {db:.2} dB");
            }
        }
    }

    #[test]
    fn wear_quantises_harder_with_drive() {
        let mut s = SatStrip::new(48000.0);
        s.set(&StripParams { on: true, shape: 1, drive: 1.0, stage: WEAR }, 0, 48000.0, true);
        let l = s.loop_sat();
        assert!(l.q > 0.05);
        assert_eq!(l.tick(0.01), 0.0, "quiet tails crumble into the quantiser");
    }
}
