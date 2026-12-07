//! The per-module sat strip (spec 19.6, 20.2): [on][curve icon][shape] / STAGE, DRIVE, and the extended view's BIAS, TILE,
//! ASYM and a drawn custom curve (the shape menu's last entry, Custom; saved with presets, not a parameter).
//!
//! - PRE / POST: SatComp's saturator (ASYM 100 %, steep filters off, the plug-in's OS), its DRIVE gain compensated from a fixed
//!   table per shape x drive (`comp_gain`): a rough loudness match measured once on a sine, leaving ~+1 dB at full drive so the
//!   strip reads as an exciter, never a boost into the effect (pass 1's LOOP EQ lesson). No level follower: it would pump.
//! - LOOP (CEILING, 18.3 a): the level-neutral loop shaper (unity below its knee), so FEEDBACK past 100 % blooms without
//!   running away.
//! - WEAR (18.3 c): the loop shaper plus a bit reduction per pass that deepens with DRIVE: every pass is a bit more worn and
//!   quiet tails crumble into the quantiser.

use crate::blocks::LoopShaper;
use satcomp_dsp::shapers::{is_periodic, shaper, tile_applies, Curve, CUSTOM, SHAPER_COUNT};
use satcomp_dsp::{SatParams, Saturator};
use std::sync::OnceLock;

pub const PRE: u8 = 0;
pub const POST: u8 = 1;
pub const LOOP: u8 = 2;
pub const WEAR: u8 = 3;
pub const STAGE_NAMES: [&str; 4] = ["PRE", "POST", "LOOP", "WEAR"];

/// The shapes the strip offers, in menu order (SatComp's menu order: Custom last).
pub const SHAPES: [i32; SHAPER_COUNT] = satcomp_dsp::shapers::MENU_ORDER;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripParams {
    pub on: bool,
    /// a SatComp shaper index (Custom = `curve`; LOOP / WEAR read Custom as Tube)
    pub shape: i32,
    /// 0..1
    pub drive: f64,
    /// PRE / POST / LOOP / WEAR (which a module allows is up to it)
    pub stage: u8,
    /// -1..1 (SatDiff's BIAS)
    pub bias: f64,
    /// 0..1: the even part kept (SatComp's ASYM; 1 = the plain curve)
    pub asym: f64,
    /// 0 flat, 1 mirror, 2 repeat (SatDiff's TILE; the periodic shapers tile themselves)
    pub tile: u8,
    /// the drawn curve (Custom)
    pub curve: Curve,
}

impl Default for StripParams {
    fn default() -> Self {
        Self { on: false, shape: 0, drive: 0.3, stage: PRE, bias: 0.0, asym: 1.0, tile: 0, curve: Curve::linear() }
    }
}

impl StripParams {
    /// TILE as it acts: 0 where the shaper tiles itself.
    pub fn effective_tile(&self) -> u8 {
        if self.tile != 0 && tile_applies(self.shape) {
            self.tile.min(2)
        } else {
            0
        }
    }

    /// The curve the shaper table is built from (the tile mode rides on it for the factory shapes too).
    pub fn tiled_curve(&self) -> Curve {
        Curve { tile: self.effective_tile(), ..self.curve }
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

/// The make-up gain for a drawn curve at a drive, measured the same way as the tables (once per change of curve or drive,
/// 512 points).
pub fn comp_gain_curve(curve: &Curve, drive: f64, post: bool) -> f64 {
    let d = drive.clamp(0.0, 1.0);
    if d <= 0.0 {
        return 1.0;
    }
    let amp = if post { REF_POST } else { REF_AMP };
    let pre = 10f64.powf(36.0 * d / 20.0);
    let n = 512;
    let mut ys = [0.0f64; 512];
    for (i, y) in ys.iter_mut().enumerate() {
        let x = amp * (std::f64::consts::TAU * i as f64 / n as f64).sin() * pre;
        *y = curve.eval_tiled(if curve.tile != 0 { x } else { x.clamp(-8.0, 8.0) });
    }
    let mean = ys.iter().sum::<f64>() / n as f64;
    let ei = amp * amp * 0.5 * n as f64;
    let eo: f64 = ys.iter().map(|y| (y - mean) * (y - mean)).sum();
    let lift = 10f64.powf(LIFT_DB * d / 20.0);
    if eo > 1e-12 {
        ((ei / eo).sqrt() * lift).min(64.0)
    } else {
        1.0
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
    /// (curve, drive, post) the custom comp was last measured for
    comp_key: Option<(Curve, f64, bool)>,
    comp_custom: f64,
    comp: f64,
    comp_s: f64,
    comp_c: f64,
    /// the shaper's input peak since the last `take_peak` (PRE / POST only: the curve animation)
    pk: f64,
}

impl SatStrip {
    pub fn new(sr: f64) -> Self {
        let mut sat = Saturator::new();
        sat.set_dc_comp(true);
        Self { sat, p: StripParams::default(), comp_key: None, comp_custom: 1.0, comp: 1.0, comp_s: 1.0, comp_c: 1.0 - (-1.0 / (0.02 * sr)).exp(), pk: 0.0 }
    }

    pub fn set(&mut self, p: &StripParams, os: i32, sr: f64, snap: bool) {
        self.p = *p;
        let drive = p.drive.clamp(0.0, 1.0);
        let curve = p.tiled_curve();
        let sp = SatParams {
            shape: p.shape,
            curve,
            drive: drive * 100.0,
            bias: p.bias.clamp(-1.0, 1.0) * 100.0,
            asym: Some(p.asym.clamp(0.0, 1.0) * 100.0),
            os,
            mix: 100.0,
            ..SatParams::default()
        };
        self.sat.derive(&sp, sr, snap, true);
        let post = p.stage == POST;
        self.comp = if drive <= 0.0 {
            1.0
        } else if p.shape == CUSTOM {
            let key = (curve, drive, post);
            if self.comp_key != Some(key) {
                self.comp_custom = comp_gain_curve(&curve, drive, post);
                self.comp_key = Some(key);
            }
            self.comp_custom
        } else {
            comp_gain_at(p.shape, drive, post)
        };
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

    /// The shaper's input peak since the last call (0 while the strip is off or in the loop).
    pub fn take_peak(&mut self) -> f64 {
        std::mem::take(&mut self.pk)
    }

    /// The stage this strip runs at, if on.
    pub fn stage(&self) -> Option<u8> {
        self.p.on.then_some(self.p.stage)
    }

    /// PRE / POST: the shaped signal, gain compensated (only call when `stage()` is this position).
    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.comp_s += (self.comp - self.comp_s) * self.comp_c;
        self.pk = self.pk.max(x[0].abs()).max(x[1].abs());
        let y = self.sat.tick(x, true);
        [y[0] * self.comp_s, y[1] * self.comp_s]
    }

    /// The loop shaper's shape: a factory one (Custom reads as Tube inside a loop).
    fn loop_shape(&self) -> i32 {
        if self.p.shape == CUSTOM {
            0
        } else {
            self.p.shape
        }
    }

    /// LOOP / WEAR: the loop shaper for the cores (the ceiling alone when the strip is off or elsewhere).
    pub fn loop_sat(&self) -> LoopSat {
        match self.stage() {
            Some(LOOP) => LoopSat { sh: LoopShaper::new(self.loop_shape(), self.p.drive), q: 0.0 },
            Some(WEAR) => {
                let d = self.p.drive.clamp(0.0, 1.0);
                LoopSat { sh: LoopShaper::new(self.loop_shape(), 0.5 * d), q: 2f64.powf(-(14.0 - 10.0 * d)) }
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
        for &s in SHAPES.iter().filter(|s| **s != CUSTOM) {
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
        s.set(&StripParams { on: true, shape: 1, drive: 1.0, stage: WEAR, ..StripParams::default() }, 0, 48000.0, true);
        let l = s.loop_sat();
        assert!(l.q > 0.05);
        assert_eq!(l.tick(0.01), 0.0, "quiet tails crumble into the quantiser");
    }

    #[test]
    fn a_drawn_curve_is_level_matched_and_bias_changes_the_sound() {
        let sr = 48000.0;
        let run = |p: StripParams| {
            let mut s = SatStrip::new(sr);
            s.set(&p, 0, sr, true);
            let ys: Vec<f64> = (0..9600).map(|i| s.tick([REF_AMP * (std::f64::consts::TAU * 220.0 * i as f64 / sr).sin(); 2])[0]).collect();
            ys
        };
        let rms = |y: &[f64]| (y[4800..].iter().map(|v| v * v).sum::<f64>() / 4800.0).sqrt();
        // a hard-knee drawn curve (a clipper at 0.5)
        let curve = Curve::from_points(&[(-1.0, -0.5), (-0.5, -0.5), (0.5, 0.5), (1.0, 0.5)]);
        let p = StripParams { on: true, shape: CUSTOM, drive: 0.6, curve, ..StripParams::default() };
        let y = run(p);
        let db = 20.0 * (rms(&y) / (REF_AMP / 2f64.sqrt())).log10();
        assert!(db.abs() < 2.0, "custom curve level {db:.2} dB");
        let yb = run(StripParams { bias: 0.4, ..p });
        let diff: f64 = y.iter().zip(&yb).skip(4800).map(|(a, b)| (a - b).abs()).sum();
        assert!(diff > 1.0, "bias moves the curve");
    }
}
