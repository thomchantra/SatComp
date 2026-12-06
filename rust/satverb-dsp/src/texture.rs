//! The TEXTURE module (spec 19.4): VAPORIZE, SHIMMER, RESONATOR.
//!
//! - VAPORIZE: the grain engine on the module's input (no feedback in v1); its MOD row is the per-grain FX in place of a sat
//!   strip.
//! - SHIMMER: its own loop, so it shimmers in any chain position (Valhalla's structure): VAST's ring of diffuse delay lines
//!   with the grain shifter (SHIFT, MODE) on the ring's return path, before the loop gain. The outputs are the ring's taps,
//!   so FEEDBACK 0 = no pitch heard (only the diffusion's own tail). SMOOTH 1 = clean grains (organ-like with the
//!   REV modes); lower = randomised grains, whose sidebands are the noise bed under the chord (19.11).
//! - RESONATOR: the modal bank, struck by the input.

use crate::blocks::coef;
use crate::cores::Knobs;
use crate::filter::{Band, FLOOR_HZ};
use crate::grains::{GrainSet, Grains, RATE_PER_GRAIN};
use crate::module::{mix_gains, Ctx, Swap};
use crate::resonator::{ResoParams, Resonator};
use crate::strip::{LoopSat, SatStrip, StripParams, POST, PRE};
use crate::vast::Vast;

pub const VAPORIZE: u8 = 0;
pub const SHIMMER: u8 = 1;
pub const RESONATOR: u8 = 2;
pub const ALGO_NAMES: [&str; 3] = ["VAPORIZE", "SHIMMER", "RESONATOR"];
pub const SHIMMER_MODES: [&str; 4] = ["SINGLE", "DUAL", "SINGLE REV", "DUAL REV"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VaporParams {
    pub shape: u8,
    /// 0..1 = 1 .. 100 grains/s
    pub density: f64,
    /// 0..1 = 0 .. 50 cents of random detune per grain
    pub detune: f64,
    /// REV: the reversed share
    pub rev: f64,
    /// 0..1 = 10 .. 1000 ms
    pub length: f64,
    pub length_rand: f64,
    /// semitones -24..24, RAND 0..1 = 0 .. 24 whole semitones
    pub sem: f64,
    pub sem_rand: f64,
    /// 0..1 = 5 .. 2000 ms back
    pub pos: f64,
    pub pos_rand: f64,
    pub pan: f64,
    pub pan_rand: f64,
    /// 0..1 linear
    pub gain: f64,
    pub gain_rand: f64,
    /// Hz; >= 100 = per grain
    pub rand_rate: f64,
    /// MOD row: FX kind (grains::FX_NAMES), the shaper for SAT, DRIVE, RAND
    pub fx: u8,
    pub fx_shape: i32,
    pub fx_drive: f64,
    pub fx_rand: f64,
}

impl Default for VaporParams {
    fn default() -> Self {
        Self {
            shape: 0,
            density: 0.7,
            detune: 0.15,
            rev: 0.0,
            length: 0.6,
            length_rand: 0.2,
            sem: 0.0,
            sem_rand: 0.0,
            pos: 0.55,
            pos_rand: 0.3,
            pan: 0.0,
            pan_rand: 1.0,
            gain: 1.0,
            gain_rand: 0.2,
            rand_rate: RATE_PER_GRAIN,
            fx: 0,
            fx_shape: 0,
            fx_drive: 0.5,
            fx_rand: 0.0,
        }
    }
}

impl VaporParams {
    pub fn grain_set(&self) -> GrainSet {
        GrainSet {
            shape: self.shape.min(7),
            density: 100f64.powf(self.density.clamp(0.0, 1.0)),
            len: 0.01 * 100f64.powf(self.length.clamp(0.0, 1.0)),
            len_rand: self.length_rand,
            sem: self.sem.clamp(-24.0, 24.0),
            sem_rand: 24.0 * self.sem_rand.clamp(0.0, 1.0),
            detune_ct: 50.0 * self.detune.clamp(0.0, 1.0),
            dual: false,
            rev: self.rev,
            pos: 0.005 * 400f64.powf(self.pos.clamp(0.0, 1.0)),
            pos_rand: self.pos_rand,
            pan: self.pan,
            pan_rand: self.pan_rand,
            gain: self.gain.clamp(0.0, 1.0),
            gain_rand: self.gain_rand,
            rand_rate: self.rand_rate,
            fx: self.fx,
            fx_shape: self.fx_shape,
            fx_drive: self.fx_drive,
            fx_rand: self.fx_rand,
            jitter: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShimmerParams {
    /// semitones -24..24
    pub shift: f64,
    pub mode: u8,
    /// 0..1.1
    pub feedback: f64,
    pub diffusion: f64,
    /// 0..1, VAST's size range
    pub size: f64,
    pub smooth: f64,
    pub band: Band,
}

impl Default for ShimmerParams {
    fn default() -> Self {
        // dark by default (~7 kHz top, the low edge open to the 8 Hz floor): kills the shifter's aliasing, lets the bed build
        Self { shift: 12.0, mode: 0, feedback: 0.6, diffusion: 0.9, size: 0.3, smooth: 0.5, band: Band { freq: 320.0, bw: 0.97 } }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureParams {
    pub on: bool,
    pub algo: u8,
    pub vapor: VaporParams,
    pub shimmer: ShimmerParams,
    pub reso: ResoParams,
    pub mix: f64,
    /// SHIMMER: PRE / POST / LOOP; RESONATOR: PRE / POST (VAPORIZE uses its MOD row)
    pub sat: StripParams,
}

impl Default for TextureParams {
    fn default() -> Self {
        Self {
            on: false,
            algo: VAPORIZE,
            vapor: VaporParams::default(),
            shimmer: ShimmerParams::default(),
            reso: ResoParams::default(),
            mix: 0.5,
            sat: StripParams::default(),
        }
    }
}

/// SHIMMER = VAST's ring (Valhalla's diffuse delay lines) with the grain shifter on its return path.
struct Shimmer {
    ring: Vast,
    kn: Knobs,
    grains: Grains,
    gs: GrainSet,
}

impl Shimmer {
    fn new(sr: f64) -> Self {
        Self { ring: Vast::new(sr), kn: Knobs::base(sr), grains: Grains::new(sr, 41), gs: GrainSet::default() }
    }

    fn clear(&mut self) {
        self.ring.clear();
        self.grains.clear();
    }

    fn set(&mut self, p: &ShimmerParams, sat: LoopSat, ctx: &Ctx) {
        let sr = ctx.sr;
        let rough = 1.0 - p.smooth.clamp(0.0, 1.0);
        let len = 0.11 - 0.05 * rough;
        self.gs = GrainSet {
            shape: 0,
            density: 4.0 / len,
            len,
            len_rand: 0.45 * rough,
            sem: p.shift.clamp(-24.0, 24.0),
            detune_ct: 12.0 * rough,
            dual: p.mode == 1 || p.mode == 3,
            rev: if p.mode >= 2 { 1.0 } else { 0.0 },
            pos: 0.004,
            pos_rand: 0.0,
            jitter: rough,
            ..GrainSet::default()
        };
        let (lo, hi) = p.band.edges();
        self.kn = Knobs {
            size: p.size.clamp(0.0, 1.0),
            fb: p.feedback.clamp(0.0, 1.1),
            diff: p.diffusion.clamp(0.0, 1.0),
            damp_a: if hi > 0.0 { coef(hi, sr) } else { 1.0 },
            hp_a: coef(if lo > 0.0 { lo } else { FLOOR_HZ }, sr),
            wob: 0.15 * 0.15 * 0.003 * sr,
            wob_inc: 0.4 / sr,
            sh: sat.sh,
            q: sat.q,
            frz_tg: ctx.frz_tg,
            frz_hp: ctx.frz_hp,
            ..Knobs::base(sr)
        };
        self.ring.set(&self.kn);
    }

    #[inline]
    fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let k = self.kn;
        let (g, gs) = (&mut self.grains, &self.gs);
        self.ring.tick_fx(x, &k, frz, |v| g.tick([v, v], true, gs)[0])
    }
}

pub struct TextureModule {
    p: TextureParams,
    swap: Swap,
    vapor: Grains,
    vset: GrainSet,
    shimmer: Shimmer,
    reso: Resonator,
    sat: SatStrip,
    dry_g: f64,
    wet_g: f64,
    pub pk: f64,
}

impl TextureModule {
    pub fn new(sr: f64) -> Self {
        let p = TextureParams::default();
        let mut m = Self {
            p,
            swap: Swap::new(p.algo, sr),
            vapor: Grains::new(sr, 23),
            vset: GrainSet::default(),
            shimmer: Shimmer::new(sr),
            reso: Resonator::new(sr),
            sat: SatStrip::new(sr),
            dry_g: 1.0,
            wet_g: 0.0,
            pk: 0.0,
        };
        m.set(&p, &Ctx::new(sr), true);
        m
    }

    pub fn params(&self) -> &TextureParams {
        &self.p
    }

    pub fn algo(&self) -> u8 {
        self.swap.cur
    }

    /// VAPORIZE's live grains (position back 0..1, age 0..1) for the viz.
    /// VAPORIZE's live grains (see `Grains::snapshot`); 0 while another algo runs.
    pub fn grains(&self, out: &mut [[f32; 3]]) -> usize {
        if self.p.algo == VAPORIZE && self.p.on {
            self.vapor.snapshot(out)
        } else {
            0
        }
    }

    pub fn clear(&mut self) {
        self.vapor.clear();
        self.shimmer.clear();
        self.reso.clear();
        self.sat.clear();
    }

    pub fn set(&mut self, p: &TextureParams, ctx: &Ctx, snap: bool) {
        self.p = *p;
        if self.swap.request(p.algo.min(RESONATOR)) {
            self.clear();
        }
        self.vset = p.vapor.grain_set();
        let mut sp = p.sat;
        if p.algo == RESONATOR && sp.stage > POST {
            sp.stage = PRE;
        }
        self.sat.set(&sp, ctx.os, ctx.sr, snap);
        self.shimmer.set(&p.shimmer, self.sat.loop_sat(), ctx);
        self.reso.set(&p.reso);
        (self.dry_g, self.wet_g) = mix_gains(p.mix);
    }

    pub fn begin_block(&mut self) {
        self.sat.begin_block();
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let (sw, swapped) = self.swap.step();
        if swapped {
            self.clear();
        }
        let algo = self.swap.cur;
        let stage = if algo == VAPORIZE { None } else { self.sat.stage() };
        let v = if stage == Some(PRE) { self.sat.tick(x) } else { x };
        let mut y = match algo {
            // frozen, the grains keep scrubbing what the buffer holds
            VAPORIZE => self.vapor.tick(v, frz < 0.999, &self.vset),
            SHIMMER => self.shimmer.tick(v, frz),
            _ => self.reso.tick([v[0] * (1.0 - frz), v[1] * (1.0 - frz)]),
        };
        if stage == Some(POST) {
            y = self.sat.tick(y);
        }
        let wg = self.wet_g * sw;
        self.pk = self.pk.max(y[0].abs().max(y[1].abs()) * wg);
        [x[0] * self.dry_g + y[0] * wg, x[1] * self.dry_g + y[1] * wg]
    }
}
