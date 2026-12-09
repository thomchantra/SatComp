//! The MOD department (spec 24): one MODE per member with a DEPTH macro, MOD (excursion) and RATE. The modes that break
//! ringing best inside a loop (WOBBLE, DRIFT; RESONATOR's WANDER / STRIKE) live in the engines; the rest run here, on the
//! member's wet after its core: VIBRATO, CHORUS, FLANGE, PHASER. MOD 0 = the post block is a pass-through and costs nothing.

use crate::blocks::Line;
use std::f64::consts::TAU;

// mode ids (the engine reads these; each family's menu lists its own subset, see `family_modes`)
pub const WOBBLE: u8 = 0;
pub const DRIFT: u8 = 1;
pub const CHORUS: u8 = 2;
pub const FLANGE: u8 = 3;
pub const PHASER: u8 = 4;
pub const VIBRATO: u8 = 5;
pub const WANDER: u8 = 6;
pub const STRIKE: u8 = 7;
pub const SHIFT: u8 = 8;
pub const MODE_NAMES: [&str; 9] = ["WOBBLE", "DRIFT", "CHORUS", "FLANGE", "PHASER", "VIBRATO", "WANDER", "STRIKE", "SHIFT"];

/// The menus, as mode ids in menu order: DELAY / the reverbs / SHIMMER (looped engines), RESONATOR, the other textures.
pub const LOOP_MODES: [u8; 6] = [WOBBLE, DRIFT, CHORUS, FLANGE, PHASER, SHIFT];
pub const RSO_MODES: [u8; 7] = [VIBRATO, WANDER, STRIKE, CHORUS, FLANGE, PHASER, SHIFT];
pub const TXT_MODES: [u8; 5] = [VIBRATO, CHORUS, FLANGE, PHASER, SHIFT];
pub const FAM_LOOP: u8 = 0;
pub const FAM_RSO: u8 = 1;
pub const FAM_TXT: u8 = 2;

pub fn family_modes(fam: u8) -> &'static [u8] {
    match fam {
        FAM_RSO => &RSO_MODES,
        FAM_TXT => &TXT_MODES,
        _ => &LOOP_MODES,
    }
}

/// A family's menu index -> mode id.
pub fn mode_of(fam: u8, index: f64) -> u8 {
    let m = family_modes(fam);
    m[(index.max(0.0) as usize).min(m.len() - 1)]
}

/// Does `mode` run in the post block (else inside the engine)?
pub fn is_post(mode: u8) -> bool {
    matches!(mode, CHORUS | FLANGE | PHASER | VIBRATO | SHIFT)
}

/// An engine's line wobble for its MOD department: (depth in samples, phase step per sample, shape) from MODE, DEPTH, the
/// wobble MOD / RATE set (`wob`, `inc`) and the stored SHAPE (`sine`, the pre-pass-8 presets). WOBBLE: DEPTH blends an even
/// sine (0) into the smooth random (1, the old RND); DRIFT: a slower, wider random sweep (pitch drift; DEPTH = how far, to
/// 4 ms); the post modes keep a quarter of the wobble so the tail stays alive under them.
pub fn mod_knobs(mode: u8, depth: f64, wob: f64, inc: f64, sine: bool, sr: f64) -> (f64, f64, f64) {
    let depth = depth.clamp(0.0, 1.0);
    match mode {
        WOBBLE => (wob, inc, if sine { 0.0 } else { depth }),
        DRIFT => ((wob * (1.0 + 5.0 * depth)).min(0.004 * sr), inc * 0.25, 1.0),
        _ => (wob * POST_WOB, inc, if sine { 0.0 } else { 1.0 }),
    }
}

/// The share of MOD the engine's own line wobble keeps while a post mode runs (the tail stays alive under the effect).
pub const POST_WOB: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModSpec {
    pub mode: u8,
    /// DEPTH, the mode's macro, 0..1
    pub depth: f64,
    /// MOD, the excursion, 0..1
    pub amt: f64,
    /// RATE, Hz
    pub rate: f64,
}

impl Default for ModSpec {
    fn default() -> Self {
        Self { mode: WOBBLE, depth: 1.0, amt: 0.0, rate: 0.5 }
    }
}

const PH_STAGES: usize = 6;
/// control-rate step for the phaser's coefficients
const CSTEP: u32 = 16;

pub struct ModFx {
    sr: f64,
    m: ModSpec,
    line: [Line; 2],
    ph: f64,
    inc: f64,
    /// FLANGE / PHASER feedback state per side
    fb: [f64; 2],
    /// PHASER: allpass states [side][stage], the coefficient now and its step
    ap: [[f64; PH_STAGES]; 2],
    a: [f64; 2],
    da: [f64; 2],
    cn: u32,
    /// SHIFT: the sweep phase
    sh_ph: f64,
}

impl ModFx {
    pub fn new(sr: f64) -> Self {
        let n = (0.05 * sr) as usize + 16;
        Self { sr, m: ModSpec::default(), line: [Line::new(n), Line::new(n)], ph: 0.0, inc: 0.0, fb: [0.0; 2], ap: [[0.0; PH_STAGES]; 2], a: [0.0; 2], da: [0.0; 2], cn: 0, sh_ph: 0.0 }
    }

    pub fn clear(&mut self) {
        self.line.iter_mut().for_each(|l| l.clear());
        self.fb = [0.0; 2];
        self.ap = [[0.0; PH_STAGES]; 2];
    }

    pub fn set(&mut self, m: &ModSpec) {
        if !self.active() && is_post(m.mode) && m.amt > 0.0 {
            // starting from silence: no stale tail in the lines
            self.clear();
        }
        self.m = *m;
        self.inc = m.rate.clamp(0.01, 20.0) / self.sr;
    }

    #[inline]
    pub fn active(&self) -> bool {
        is_post(self.m.mode) && self.m.amt > 0.0
    }

    #[inline]
    fn lfo(&self, off: f64) -> f64 {
        (TAU * (self.ph + off)).sin()
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.active() {
            return x;
        }
        self.ph += self.inc;
        if self.ph >= 1.0 {
            self.ph -= 1.0;
        }
        let ms = self.sr * 0.001;
        let (d, amt) = (self.m.depth.clamp(0.0, 1.0), self.m.amt.clamp(0.0, 1.0));
        let mut y = [0.0; 2];
        match self.m.mode {
            VIBRATO => {
                // up to 50 cents at MOD 100; DEPTH = the sides' phase apart (0 .. half a cycle)
                let dev = 2f64.powf(50.0 * amt / 1200.0) - 1.0;
                let vamp = (dev * self.sr / (TAU * self.m.rate.max(0.01))).min(0.01 * self.sr);
                for c in 0..2 {
                    self.line[c].push(x[c]);
                    let off = 0.5 * d * c as f64;
                    y[c] = self.line[c].read(vamp * (1.0 + self.lfo(off)) + 2.0);
                }
            }
            CHORUS => {
                // three voices around 12 ms, swept up to +-4 ms, a third of a cycle apart (the right side a quarter on);
                // DEPTH = how much of them is heard
                for c in 0..2 {
                    self.line[c].push(x[c]);
                    let mut v = 0.0;
                    for k in 0..3 {
                        let off = k as f64 / 3.0 + 0.25 * c as f64;
                        v += self.line[c].read(12.0 * ms + 4.0 * ms * amt * self.lfo(off));
                    }
                    y[c] = x[c] * (1.0 - 0.5 * d) + v * (0.3 * d);
                }
            }
            FLANGE => {
                // 0.3 .. 4.3 ms swept; DEPTH = feedback (up to 75 %)
                let g = 0.75 * d;
                for c in 0..2 {
                    let t = (0.3 + 4.0 * amt * (0.5 + 0.5 * self.lfo(0.25 * c as f64))) * ms;
                    let v = self.line[c].read(t.max(2.0));
                    self.line[c].push(x[c] + g * self.fb[c]);
                    self.fb[c] = v;
                    y[c] = 0.7 * (x[c] + v);
                }
            }
            PHASER => {
                // six first-order allpasses swept over up to five octaves from 200 Hz; DEPTH = feedback (up to 70 %)
                if self.cn == 0 {
                    for c in 0..2 {
                        let s = 0.5 + 0.5 * (TAU * (self.ph + CSTEP as f64 * self.inc + 0.25 * c as f64)).sin();
                        let f = (200.0 * 2f64.powf(5.0 * amt * s)).min(0.45 * self.sr);
                        let t = (std::f64::consts::PI * f / self.sr).tan();
                        let a = (t - 1.0) / (t + 1.0);
                        self.da[c] = (a - self.a[c]) / CSTEP as f64;
                    }
                    self.cn = CSTEP;
                }
                self.cn -= 1;
                let g = 0.7 * d;
                for c in 0..2 {
                    self.a[c] += self.da[c];
                    let a = self.a[c];
                    let mut v = x[c] + g * self.fb[c];
                    for st in self.ap[c].iter_mut() {
                        // y = a v + s; s = v - a y (transposed direct form II of (a + z^-1) / (1 + a z^-1))
                        let o = a * v + *st;
                        *st = v - a * o + 1e-24;
                        v = o;
                    }
                    self.fb[c] = v;
                    y[c] = 0.7 * (x[c] + v);
                }
            }
            SHIFT => {
                // a few cents up (50 at MOD 100) by two crossfaded taps on a sawtooth-swept delay (the classic shifter, 40 ms
                // window); DEPTH = how much of the shifted voice is heard against the dry
                let win = 0.04 * self.sr;
                let r = 2f64.powf(50.0 * amt / 1200.0) - 1.0;
                self.sh_ph = (self.sh_ph + r / win).rem_euclid(1.0);
                for c in 0..2 {
                    self.line[c].push(x[c]);
                    let mut v = 0.0;
                    for k in 0..2 {
                        let p = (self.sh_ph + 0.5 * k as f64).rem_euclid(1.0);
                        v += self.line[c].read(2.0 + win * (1.0 - p)) * (std::f64::consts::PI * p).sin();
                    }
                    y[c] = x[c] * (1.0 - d) + v * d;
                }
            }
            _ => return x,
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: ModSpec) -> (f64, f64) {
        let sr = 48000.0;
        let mut f = ModFx::new(sr);
        f.set(&m);
        let mut e_in = 0.0;
        let mut diff = 0.0;
        for i in 0..48000 {
            let s = (TAU * 440.0 * i as f64 / sr).sin() * 0.5;
            let y = f.tick([s, s]);
            assert!(y[0].is_finite() && y[0].abs() < 4.0);
            if i > 4800 {
                e_in += s * s;
                diff += (y[0] - s).powi(2);
            }
        }
        (e_in, diff)
    }

    #[test]
    fn mod_zero_or_an_engine_mode_passes_through_and_each_post_mode_changes_the_signal() {
        for mode in [WOBBLE, DRIFT, WANDER, STRIKE] {
            let (_, d) = run(ModSpec { mode, depth: 1.0, amt: 1.0, rate: 1.0 });
            assert_eq!(d, 0.0, "{} runs in the engine", MODE_NAMES[mode as usize]);
        }
        for mode in [VIBRATO, CHORUS, FLANGE, PHASER, SHIFT] {
            let (_, d0) = run(ModSpec { mode, depth: 1.0, amt: 0.0, rate: 1.0 });
            assert_eq!(d0, 0.0, "MOD 0 = through");
            let (e, d) = run(ModSpec { mode, depth: 0.8, amt: 0.8, rate: 1.0 });
            assert!(d > 0.01 * e, "{} moves the signal: {d} vs {e}", MODE_NAMES[mode as usize]);
        }
    }

    #[test]
    fn menus_map_to_modes() {
        assert_eq!(mode_of(FAM_LOOP, 0.0), WOBBLE);
        assert_eq!(mode_of(FAM_RSO, 1.0), WANDER);
        assert_eq!(mode_of(FAM_TXT, 9.0), SHIFT);
        assert_eq!(mode_of(FAM_LOOP, 5.0), SHIFT);
    }
}
