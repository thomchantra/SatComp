//! The TEXTURE module (spec 19.4): VAPORIZE, SHIMMER, RESONATOR.
//!
//! - VAPORIZE: the grain engine on the module's input (no feedback in v1); its MOD row is the per-grain FX in place of a sat
//!   strip.
//! - SHIMMER: its own loop, so it shimmers in any chain position (Valhalla's structure): VAST's ring of diffuse delay lines
//!   with the grain shifter (SHIFT, MODE) on the ring's return path, before the loop gain. The outputs are the ring's taps,
//!   so FEEDBACK 0 = no pitch heard (only the diffusion's own tail). SMOOTH 1 = clean grains (organ-like with the
//!   REV modes); lower = randomised grains, whose sidebands are the noise bed under the chord (19.11).
//! - RESONATOR: the modal bank, struck by the input; MOD / RATE vibrato and TAME (spec 20.5).
//!
//! Pass 5 (spec 22.4): the module also hosts RAIN and WATERDROP (TEXTURE family) and BOUNCE and GRAIN DELAY (shown in
//! the DELAY family, `chain::family`): every engine here shares the module's strip, MIX and OUT. RAIN adds its noise to
//! the dry (MIX = the noise amount, the dry stays at unity).
//!
//! Pass 3: VAPORIZE DENSITY 1..200 grains/s, LENGTH 10 ms..2 s, DETUNE 0..100 cents, PITCH on a SCALE (its random draws too);
//! SHIMMER's SHIFT on a SCALE and MOD / RATE on its ring; OUT on the module.

use crate::blocks::coef;
use crate::bounce::{Bounce, BounceParams};
use crate::drops::{DropParams, Drops};
use crate::graindelay::{GrainDelay, GrainDelayParams};
use crate::rain::{Rain, RainParams};
use crate::cores::Knobs;
use crate::filter::{Band, FLOOR_HZ};
use crate::grains::{chord_pool, snap_scale, GrainSet, Grains, RATE_PER_GRAIN};
use crate::module::{mix_gains, out_gain, Ctx, OutPeaks};
use crate::resonator::{ResoParams, Resonator};
use crate::strip::{LoopSat, SatStrip, StripParams, POST, PRE};
use crate::modfx::{mod_knobs, ModFx, ModSpec};
use crate::vast::Vast;

pub const VAPORIZE: u8 = 0;
pub const SHIMMER: u8 = 1;
pub const RESONATOR: u8 = 2;
pub const RAIN: u8 = 3;
pub const WATERDROP: u8 = 4;
pub const BOUNCE: u8 = 5;
pub const GRAIN_DELAY: u8 = 6;
pub const ALGOS: usize = 7;
pub const ALGO_NAMES: [&str; ALGOS] = ["VAPORIZE", "SHIMMER", "RESONATOR", "RAIN", "WATERDROP", "BOUNCE", "GRAIN DELAY"];
/// Wet trims per engine (spec 22.3 gain staging): a dense chord through each member at its defaults comes out near the
/// level it went in (chainref's loudness probe, `examples/loudness.rs`).
/// (SHIMMER -1 dB; RESONATOR -9 dB: a chord landing on its modes rang about +9 .. +12 dB hot; WATERDROP +4 dB: its steady
/// fall (pass 6) sat near -13 dB under a held chord, peaks near -3: matching the RMS fully would push the drops' peaks over.)
const GAIN: [f64; ALGOS] = [1.0, 0.89, 0.355, 1.0, 1.585, 1.0, 1.0];
pub const SHIMMER_MODES: [&str; 4] = ["SINGLE", "DUAL", "SINGLE REV", "DUAL REV"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VaporParams {
    pub shape: u8,
    /// 0..1 = 1 .. 200 grains/s
    pub density: f64,
    /// 0..1 = 0 .. 100 cents of random detune per grain
    pub detune: f64,
    /// REV: the reversed share
    pub rev: f64,
    /// 0..1 = 10 .. 2000 ms
    pub length: f64,
    pub length_rand: f64,
    /// PITCH, semitones -24..24 (snapped to the set `scale`); CHANCE 0..1 = how often a grain takes a chord tone of the set
    /// instead (`chord_pool`); OCT = the octave stack on those (grains::OCT_NAMES)
    pub sem: f64,
    pub sem_rand: f64,
    pub oct: u8,
    /// grains::SET_NAMES index
    pub scale: u8,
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
            // pass 2's 25 grains/s, 7.5 cents and 158 ms on the wider pass-3 ranges
            density: 0.61,
            detune: 0.08,
            rev: 0.0,
            length: 0.52,
            length_rand: 0.2,
            sem: 0.0,
            sem_rand: 0.0,
            oct: 0,
            scale: 0,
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
        let sem = snap_scale(self.scale, self.sem.clamp(-24.0, 24.0));
        let (pool, n_pool) = chord_pool(self.scale, sem);
        GrainSet {
            shape: self.shape.min(7),
            density: 200f64.powf(self.density.clamp(0.0, 1.0)),
            len: 0.01 * 200f64.powf(self.length.clamp(0.0, 1.0)),
            len_rand: self.length_rand,
            sem,
            sem_rand: self.sem_rand.clamp(0.0, 1.0),
            oct: self.oct.min(3),
            pool,
            n_pool,
            detune_ct: 100.0 * self.detune.clamp(0.0, 1.0),
            scale: self.scale,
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
    /// semitones -24..24 (snapped to the set `scale`)
    pub shift: f64,
    /// grains::SET_NAMES index
    pub scale: u8,
    /// MOD depth 0..1 and RATE (Hz) on the ring's lines (the reverb's mapping)
    pub mod_depth: f64,
    pub mod_rate: f64,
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
        Self { shift: 12.0, scale: 0, mod_depth: 0.15, mod_rate: 0.4f32 as f64, mode: 0, feedback: 0.6, diffusion: 0.9, size: 0.3, smooth: 0.5, band: Band { freq: 320.0, bw: 0.97 } }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureParams {
    pub on: bool,
    pub algo: u8,
    pub vapor: VaporParams,
    pub shimmer: ShimmerParams,
    pub reso: ResoParams,
    pub rain: RainParams,
    pub drops: DropParams,
    pub bounce: BounceParams,
    pub gdly: GrainDelayParams,
    pub mix: f64,
    /// SHIMMER: PRE / POST / LOOP; RESONATOR: PRE / POST (VAPORIZE uses its MOD row)
    pub sat: StripParams,
    /// the module's OUT, dB
    pub out_db: f64,
    /// the MOD department (spec 24): MODE (a modfx id) and DEPTH; MOD / RATE for the members without their own (SHIMMER and
    /// RESONATOR read theirs from their params)
    pub mod_mode: u8,
    pub mod_macro: f64,
    pub mod_depth: f64,
    pub mod_rate: f64,
}

impl Default for TextureParams {
    fn default() -> Self {
        Self {
            on: false,
            algo: VAPORIZE,
            vapor: VaporParams::default(),
            shimmer: ShimmerParams::default(),
            reso: ResoParams::default(),
            rain: RainParams::default(),
            drops: DropParams::default(),
            bounce: BounceParams::default(),
            gdly: GrainDelayParams::default(),
            mix: 0.5,
            sat: StripParams::default(),
            out_db: 0.0,
            mod_mode: crate::modfx::VIBRATO,
            mod_macro: 1.0,
            mod_depth: 0.0,
            mod_rate: 0.5,
        }
    }
}

/// SHIMMER = a four-segment version of VAST's ring (Valhalla's diffuse delay lines; `Vast::half`) with the grain shifter on its
/// return path.
struct Shimmer {
    ring: Vast,
    kn: Knobs,
    grains: Grains,
    gs: GrainSet,
}

impl Shimmer {
    fn new(sr: f64) -> Self {
        Self { ring: Vast::half(sr), kn: Knobs::base(sr), grains: Grains::new(sr, 41), gs: GrainSet::default() }
    }

    fn clear(&mut self) {
        self.ring.clear();
        self.grains.clear();
    }

    fn set(&mut self, p: &ShimmerParams, sat: LoopSat, ctx: &Ctx, mode: u8, depth: f64) {
        let sr = ctx.sr;
        let rough = 1.0 - p.smooth.clamp(0.0, 1.0);
        let len = 0.11 - 0.05 * rough;
        self.gs = GrainSet {
            shape: 0,
            density: 4.0 / len,
            len,
            len_rand: 0.45 * rough,
            sem: snap_scale(p.scale, p.shift.clamp(-24.0, 24.0)),
            detune_ct: 12.0 * rough,
            dual: p.mode == 1 || p.mode == 3,
            rev: if p.mode >= 2 { 1.0 } else { 0.0 },
            pos: 0.004,
            pos_rand: 0.0,
            jitter: rough,
            ..GrainSet::default()
        };
        let (lo, hi) = p.band.edges();
        let (wob, wob_inc, wob_rnd) = mod_knobs(mode, depth, p.mod_depth.clamp(0.0, 1.0).powi(2) * 0.003 * sr, p.mod_rate.clamp(0.01, 20.0) / sr, false, sr);
        self.kn = Knobs {
            size: p.size.clamp(0.0, 1.0),
            fb: p.feedback.clamp(0.0, 1.1),
            diff: p.diffusion.clamp(0.0, 1.0),
            damp_a: if hi > 0.0 { coef(hi, sr) } else { 1.0 },
            hp_a: coef(if lo > 0.0 { lo } else { FLOOR_HZ }, sr),
            wob,
            wob_inc,
            wob_rnd,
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

/// The engine a member runs.
enum Engine {
    Vapor(Box<Grains>),
    Shimmer(Box<Shimmer>),
    Reso(Box<Resonator>),
    Rain(Box<Rain>),
    Drops(Box<Drops>),
    Bounce(Box<Bounce>),
    GrainDelay(Box<GrainDelay>),
}

/// A TEXTURE member (spec 21.1): VAPORIZE, SHIMMER or RESONATOR, fixed at construction, with its own MIX, OUT and strip.
pub struct TextureModule {
    p: TextureParams,
    algo: u8,
    eng: Engine,
    vset: GrainSet,
    sat: SatStrip,
    /// the MOD department's post modes on the wet
    mfx: ModFx,
    dry_g: f64,
    wet_g: f64,
    out_g: f64,
    pub pk: f64,
    pub opk: OutPeaks,
}

impl TextureParams {
    /// A member's defaults (its algo set; VAPORIZE, the default chain's texture, starts off as before, SHIMMER / RESONATOR on
    /// so a member picked into a slot is heard: spec 21.2).
    pub fn member(algo: u8) -> Self {
        let algo = algo.min(GRAIN_DELAY);
        // (tools/gen_vparams.py's NEWTX mix column mirrors these)
        let mix = if algo == GRAIN_DELAY { 0.4 } else { 0.5 };
        // MOD departments: SHIMMER's ring wobbles (loop family), RESONATOR's DEPTH starts at half (the old quarter-cycle offset)
        let (mod_mode, mod_macro) = match algo {
            SHIMMER => (crate::modfx::WOBBLE, 1.0),
            RESONATOR => (crate::modfx::VIBRATO, 0.5),
            _ => (crate::modfx::VIBRATO, 1.0),
        };
        Self { algo, on: algo != VAPORIZE, mix, mod_mode, mod_macro, ..Self::default() }
    }
}

impl TextureModule {
    pub fn new(sr: f64, algo: u8) -> Self {
        let algo = algo.min(GRAIN_DELAY);
        let p = TextureParams::member(algo);
        let eng = match algo {
            VAPORIZE => Engine::Vapor(Box::new(Grains::new(sr, 23))),
            SHIMMER => Engine::Shimmer(Box::new(Shimmer::new(sr))),
            RAIN => Engine::Rain(Box::new(Rain::new(sr))),
            WATERDROP => Engine::Drops(Box::new(Drops::new(sr))),
            BOUNCE => Engine::Bounce(Box::new(Bounce::new(sr))),
            GRAIN_DELAY => Engine::GrainDelay(Box::new(GrainDelay::new(sr))),
            _ => Engine::Reso(Box::new(Resonator::new(sr))),
        };
        let mut m = Self { p, algo, eng, vset: GrainSet::default(), sat: SatStrip::new(sr), mfx: ModFx::new(sr), dry_g: 1.0, wet_g: 0.0, out_g: 1.0, pk: 0.0, opk: OutPeaks::default() };
        m.set(&p, &Ctx::new(sr), true);
        m
    }

    pub fn params(&self) -> &TextureParams {
        &self.p
    }

    pub fn algo(&self) -> u8 {
        self.algo
    }

    /// VAPORIZE's live grains (see `Grains::snapshot`); 0 for the other members.
    pub fn grains(&self, out: &mut [[f32; 3]]) -> usize {
        match &self.eng {
            Engine::Vapor(g) if self.p.on => g.snapshot(out),
            _ => 0,
        }
    }

    /// A MIDI note: RESONATOR's TRACK MIDI.
    pub fn note(&mut self, on: bool, note: u8) {
        if let Engine::Reso(r) = &mut self.eng {
            r.note(on, note);
        }
    }

    /// RESONATOR's lowest mode now, as a note (None for the other engines).
    pub fn reso_root(&self) -> Option<f64> {
        match &self.eng {
            Engine::Reso(r) => Some(r.root()),
            _ => None,
        }
    }

    /// The sat strip's input peak since the last call (the curve animation).
    pub fn take_sat_peak(&mut self) -> f64 {
        self.sat.take_peak()
    }

    pub fn clear(&mut self) {
        match &mut self.eng {
            Engine::Vapor(g) => g.clear(),
            Engine::Shimmer(s) => s.clear(),
            Engine::Reso(r) => r.clear(),
            Engine::Rain(r) => r.clear(),
            Engine::Drops(d) => d.clear(),
            Engine::Bounce(b) => b.clear(),
            Engine::GrainDelay(g) => g.clear(),
        }
        self.sat.clear();
        self.mfx.clear();
    }

    pub fn set(&mut self, p: &TextureParams, ctx: &Ctx, snap: bool) {
        self.p = TextureParams { algo: self.algo, ..*p };
        let p = self.p;
        let mut sp = p.sat;
        if self.algo >= RESONATOR && sp.stage > POST {
            sp.stage = PRE;
        }
        self.sat.set(&sp, ctx.os, ctx.sr, snap);
        let ls = self.sat.loop_sat();
        match &mut self.eng {
            Engine::Vapor(_) => self.vset = p.vapor.grain_set(),
            Engine::Shimmer(s) => s.set(&p.shimmer, ls, ctx, p.mod_mode, p.mod_macro),
            Engine::Reso(r) => r.set(&ResoParams { mode: p.mod_mode, macro_depth: p.mod_macro, ..p.reso }),
            Engine::Rain(r) => r.set(&p.rain),
            Engine::Drops(d) => d.set(&p.drops),
            Engine::Bounce(b) => b.set(&p.bounce, ctx),
            Engine::GrainDelay(g) => g.set(&p.gdly, ctx),
        }
        // the post modes: MOD / RATE are SHIMMER's, RESONATOR's and RAIN's own, the generic pair for the rest
        let (amt, rate) = match self.algo {
            SHIMMER => (p.shimmer.mod_depth, p.shimmer.mod_rate),
            RESONATOR => (p.reso.mod_depth, p.reso.mod_rate),
            RAIN => (p.rain.mod_depth, p.rain.mod_rate),
            _ => (p.mod_depth, p.mod_rate),
        };
        // RESONATOR's and RAIN's VIBRATO are their own (in the engine); the post block's is for the rest
        let post = if matches!(self.algo, RESONATOR | RAIN) && p.mod_mode == crate::modfx::VIBRATO { crate::modfx::WANDER } else { p.mod_mode };
        self.mfx.set(&ModSpec { mode: post, depth: p.mod_macro, amt, rate });
        (self.dry_g, self.wet_g) = mix_gains(p.mix);
        if self.algo == RAIN {
            // additive: the noise rides under the untouched dry
            (self.dry_g, self.wet_g) = (1.0, p.mix.clamp(0.0, 1.0));
        }
        self.out_g = out_gain(p.out_db);
    }

    pub fn begin_block(&mut self) {
        self.sat.begin_block();
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frz: f64) -> [f64; 2] {
        let stage = if self.algo == VAPORIZE { None } else { self.sat.stage() };
        let v = if stage == Some(PRE) { self.sat.tick(x) } else { x };
        let mut y = match &mut self.eng {
            // frozen, the grains keep scrubbing what the buffer holds
            Engine::Vapor(g) => g.tick(v, frz < 0.999, &self.vset),
            Engine::Shimmer(s) => s.tick(v, frz),
            Engine::Reso(r) => r.tick([v[0] * (1.0 - frz), v[1] * (1.0 - frz)]),
            Engine::Rain(r) => r.tick(v, frz),
            Engine::Drops(d) => d.tick(v, frz),
            Engine::Bounce(b) => b.tick(v, frz),
            Engine::GrainDelay(g) => g.tick(v, frz),
        };
        y = self.mfx.tick(y);
        if stage == Some(POST) {
            y = self.sat.tick(y);
        }
        let wg = self.wet_g * GAIN[self.algo as usize];
        self.pk = self.pk.max(y[0].abs().max(y[1].abs()) * wg);
        let o = [(x[0] * self.dry_g + y[0] * wg) * self.out_g, (x[1] * self.dry_g + y[1] * wg) * self.out_g];
        self.opk.feed(o);
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grains::{pitch_pool, snap_scale, SET_CHROM, SET_NAMES};

    #[test]
    fn sets_snap_to_their_intervals() {
        let set = |n: &str| SET_NAMES.iter().position(|s| *s == n).unwrap() as u8;
        let (oct, fifth, maj, dom7) = (set("OCT"), set("5TH"), set("MAJ"), set("DOM7"));
        assert_eq!([snap_scale(oct, 5.0), snap_scale(oct, 7.0), snap_scale(oct, -13.0)], [0.0, 12.0, -12.0]);
        assert_eq!([snap_scale(fifth, 5.0), snap_scale(fifth, 10.0), snap_scale(fifth, -3.0)], [7.0, 12.0, -5.0]);
        assert_eq!([snap_scale(maj, 6.0), snap_scale(maj, 3.4), snap_scale(maj, -1.0)], [7.0, 4.0, 0.0]);
        assert_eq!([snap_scale(dom7, 9.0), snap_scale(dom7, -2.0)], [10.0, -2.0]);
        assert_eq!([snap_scale(SET_CHROM, 6.4), snap_scale(SET_CHROM, -0.6)], [6.0, -1.0]);
    }

    /// A random draw picks a set member in reach; past an octave the root's octaves are in the pool twice.
    #[test]
    fn the_pitch_pool_holds_set_members_and_doubles_the_root_octaves_past_12() {
        let set = |n: &str| SET_NAMES.iter().position(|s| *s == n).unwrap() as u8;
        let (p, n) = pitch_pool(set("5TH"), 0.0, 12.0);
        assert_eq!(&p[..n as usize], &[-12, -5, 0, 7, 12]);
        // around PITCH +7: still the set counted from what plays (no 14 = a 9th)
        let (p, n) = pitch_pool(set("5TH"), 7.0, 12.0);
        assert_eq!(&p[..n as usize], &[-5, 0, 7, 12, 19]);
        let (p, n) = pitch_pool(set("5TH"), 0.0, 19.0);
        let v = &p[..n as usize];
        assert_eq!(v.iter().filter(|&&s| s == 12).count(), 2, "{v:?}");
        assert_eq!(v.iter().filter(|&&s| s == -12).count(), 2, "{v:?}");
        assert!(v.contains(&19) && v.contains(&-17) && !v.contains(&24), "{v:?}");
        let (p, n) = pitch_pool(set("MAJ7"), 0.0, 24.0);
        let v = &p[..n as usize];
        assert!(v.iter().all(|s| [0, 4, 7, 11].contains(&(*s as i32).rem_euclid(12))), "{v:?}");
        assert_eq!(v.iter().filter(|&&s| s == 24).count(), 2);
        assert_eq!(pitch_pool(SET_CHROM, 24.0, 24.0).1, 53);
        assert_eq!(pitch_pool(set("OCT"), 0.0, 0.0).1, 1);
    }

    #[test]
    fn the_new_grain_ranges() {
        let g = VaporParams { density: 1.0, length: 1.0, detune: 1.0, sem: 7.0, scale: 0, ..VaporParams::default() }.grain_set();
        assert!((g.density - 200.0).abs() < 1e-9 && (g.len - 2.0).abs() < 1e-9 && (g.detune_ct - 100.0).abs() < 1e-9);
        assert_eq!(g.sem, 12.0, "OCT: +7 lands on the octave");
        // dense long grains through the 64 voices stay bounded and finite
        let sr = 48000.0;
        let mut m = TextureModule::new(sr, VAPORIZE);
        m.set(&TextureParams { on: true, mix: 1.0, vapor: VaporParams { density: 1.0, length: 0.8, ..VaporParams::default() }, ..TextureParams::default() }, &Ctx::new(sr), true);
        let mut r = crate::blocks::Rng::new(5);
        let mut pk = 0.0f64;
        for _ in 0..96000 {
            let x = r.next() * 0.3;
            let y = m.tick([x, x], 0.0);
            assert!(y[0].is_finite());
            pk = pk.max(y[0].abs());
        }
        assert!(pk < 4.0 && pk > 0.01, "{pk}");
    }
}
