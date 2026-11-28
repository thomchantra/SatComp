//! Stereo engine for the plug-in: two filter scenes (A and B, each with its own cutoff LFO and wet level) routed single / series /
//! parallel, output gain, dry / wet mix against the delay-matched input, bypass, the spectrum taps, plus the small-signal
//! response probe the viewport draws.

use crate::filter::{Filter, FilterParams, Stage};
use crate::filter::Family;
use crate::lfo::*;
use sateq_dsp::analysis::fft;
use satcomp_dsp::delay::StereoDelay;
use satcomp_dsp::eq::EqSection;
use satcomp_dsp::params::EqStageParams;
use satdiff_dsp::color::ColorFx;
use satdiff_dsp::phase::Rotator;
pub use satdiff_dsp::DiffParams;
use satcomp_dsp::halfband::latency as os_latency;
use satcomp_dsp::TapRing;
use std::sync::Arc;

/// Everything drawn that is not a parameter: the two scenes' waveshapes and each scene's four modulator cycles (stage 6). Presets,
/// the plug-in's saved state and the CLI carry it as one.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Drawn {
    pub shaper: [satcomp_dsp::shapers::Curve; 2],
    pub mods: [[ModCurve; NMOD]; 2],
}

impl Drawn {
    pub fn plain() -> Self {
        Self { shaper: [satcomp_dsp::shapers::Curve::linear(); 2], mods: [[ModCurve::default(); NMOD]; 2] }
    }
}

/// Hand each modulator slot its drawn cycle where it plays for the slot's shape (CUSTOM, or the edited stock shape).
pub fn apply_mod_curves(p: &mut EngineParams, mods: &[[ModCurve; NMOD]; 2]) {
    for sc in 0..2 {
        for k in 0..NMOD {
            let m = &mut p.mods[sc][k];
            m.curve = if mods[sc][k].plays_for(m.shape) { Some(mods[sc][k].curve) } else { None };
        }
    }
}

/// Scene routing (the `route` parameter): A alone, A into B, B into A, A and B side by side.
pub const ROUTE_A: u8 = 0;
pub const ROUTE_AB: u8 = 1;
pub const ROUTE_BA: u8 = 2;
pub const ROUTE_PAR: u8 = 3;

#[derive(Clone, Copy, Debug)]
pub struct EngineParams {
    /// scene A
    pub f: FilterParams,
    /// scene B (runs only when the route uses it)
    pub fb: FilterParams,
    /// each scene's four modulator slots and its MODULATE switch: [A, B]
    pub mods: [[ModParams; NMOD]; 2],
    pub mod_on: [bool; 2],
    /// ROUTE_A / ROUTE_AB / ROUTE_BA / ROUTE_PAR
    pub route: u8,
    /// each scene's filter wet, 0..100 % (the dry / wet around that one filter; the global MIX is separate)
    pub wet_a: f64,
    pub wet_b: f64,
    pub out_gain_db: f64,
    /// 0..100 %
    pub mix: f64,
    pub bypass: bool,
    /// zero-latency safety limiter on the output (a buffer safety net, not a mastering limiter)
    pub limit: bool,
    /// SatComp's EQ stages around the scene pair: [pre, post], and whether each runs (its own switch and the module's)
    pub eq: [EqStageParams; 2],
    pub eq_en: [bool; 2],
    /// each scene's colour FX (SatDiff's; only its `fx_*` fields are read): [A, B]
    pub fx: [DiffParams; 2],
}

impl EngineParams {
    /// Scene A only, everything else at its default (B parked, 100 % wet, unity).
    pub fn single(f: FilterParams) -> Self {
        Self { f, fb: f, mods: [[ModParams::default(); NMOD]; 2], mod_on: [true; 2], route: ROUTE_A, wet_a: 100.0, wet_b: 100.0, out_gain_db: 0.0, mix: 100.0, bypass: false, limit: false, eq: [EqStageParams::default(); 2], eq_en: [false; 2], fx: [DiffParams::default(); 2] }
    }

    /// Does the route run scene B?
    pub fn b_in_route(&self) -> bool {
        self.route != ROUTE_A
    }

    /// PDC latency (samples) of the whole chain: the oversampler of each scene the route uses (series adds them, parallel takes
    /// the longer path and delays the shorter one to match).
    pub fn latency(&self) -> usize {
        let la = os_latency(self.f.eff_os());
        let lb = os_latency(self.fb.eff_os());
        match self.route {
            ROUTE_A => la,
            ROUTE_PAR => la.max(lb),
            _ => la + lb,
        }
    }
}

/// Output ceiling of the safety limiter (linear): 0 dBFS.
const CEIL: f64 = 1.0;

/// The cutoff and the smoothed gains move in chunks of this many samples.
const CHUNK: usize = 32;
/// IN>OUT level followers' time constant, seconds (as SatEQ's).
const IO_S: f64 = 0.4;
/// Bypass cross-fade time constant, seconds.
const BYP_S: f64 = 0.01;

/// Below this wet level a scene in the chain is skipped (no filter work, the signal passes aligned).
const WET_OFF: f64 = 0.0005;

/// One filter scene: the L / R filters, the cutoff ramp and LFO, the smoothed wet, and the delays that keep its dry input and its
/// output aligned (the input at the scene's own latency, the output at the parallel path's).
struct Scene {
    filt: [Filter; 2],
    /// the modulator slots' oscillators and their ROUND slew state (per channel)
    lfo: [Lfo; NMOD],
    slew: [[f64; 2]; NMOD],
    cut: f64,
    /// smoothed wet 0..1
    wet: f64,
    /// the input delayed by this scene's latency
    dly: StereoDelay<64>,
    /// the output, delayed to match a longer parallel path
    out: StereoDelay<64>,
    /// the cutoff modulation at the last chunk, octaves per channel (the viewport's underlay)
    lfo_now: [f64; 2],
    /// every target's modulated value at the last chunk in the slot's own units (the editor's slider marks); NaN = unmodulated
    live: [f32; NDEST],
    /// each slot's cycle position (0..1) and output (-1..1) at the last chunk (the MODULATE view's playhead)
    mph: [f32; NMOD],
    mval: [f32; NMOD],
    /// each slot's read position in cycles (the random shapes' window in the editor)
    mpos: [f64; NMOD],
    /// each slot's sidechain detector, which key feeds it (0 none, 1 the scene's input, 2 the aux input), its gain reduction (dB)
    det: [Det; NMOD],
    det_src: [u8; NMOD],
    mgr: [f32; NMOD],
    /// the colour FX settings of the last block (the colour targets modulate a copy)
    fxp: DiffParams,
    /// does the filter run (false: skipped, bypassing at its latency)
    run: bool,
    /// peak of what was fed to the scene since the editor last took it (the saturator view's signal marker)
    pk: f64,
    /// phase rotator on the filter's input (SatDiff's; an exact bypass at 0 degrees)
    rot: Rotator,
    /// colour FX (SatDiff's, every type's wet through HPF / LPF) before (pos 0) or after (pos 1) the filter; its last output
    /// (the colour view's tap)
    fx: ColorFx,
    fx_pos: i32,
    fx_out: [f64; 2],
}

impl Scene {
    fn new(sr: f64, p: &FilterParams, wet: f64) -> Self {
        Self { filt: [Filter::new(sr, *p), Filter::new(sr, *p)], lfo: std::array::from_fn(|_| Lfo::new(sr)), slew: [[0.0; 2]; NMOD], live: [f32::NAN; NDEST], mph: [0.0; NMOD], mval: [0.0; NMOD], mpos: [0.0; NMOD], det: [Det::default(); NMOD], det_src: [0; NMOD], mgr: [0.0; NMOD], fxp: DiffParams::default(), cut: p.cutoff, wet: wet * 0.01, dly: StereoDelay::new(), out: StereoDelay::new(), lfo_now: [0.0; 2], run: true, pk: 0.0, rot: {
            let mut r = Rotator::new(sr);
            r.set(p.rot, true);
            r
        }, fx: {
            let mut c = ColorFx::new(sr);
            c.set_filter_all(true);
            c
        }, fx_pos: 0, fx_out: [0.0; 2] }
    }

    fn reset_filters(&mut self) {
        for f in self.filt.iter_mut() {
            f.reset();
        }
    }

    fn reset(&mut self) {
        self.reset_filters();
        self.fx.reset();
        self.dly.clear();
        self.out.clear();
    }

    /// The colour FX's settings (once per block). Moving between PRE and POST starts its state clean (SatDiff's rule).
    fn set_fx(&mut self, p: &DiffParams, snap: bool) {
        self.fxp = *p;
        self.fx.set(p, snap);
        let pos = p.fx_pos.clamp(0, 1);
        if pos != self.fx_pos {
            self.fx_pos = pos;
            self.fx.reset();
        }
    }

    /// Start of a chunk of `m` samples: ramp the cutoff, step the modulators, hand the filters their (modulated) parameters,
    /// smooth the wet. Each playing slot adds its directed, depth-scaled output to its target; the sum moves the target from its
    /// base value and is clamped to the target's range. A target no slot plays is left exactly as set.
    fn chunk(&mut self, sr: f64, f: &FilterParams, mods: &[ModParams; NMOD], mod_on: bool, midi_trig: bool, wet_target: f64, m: usize) {
        self.cut *= (f.cutoff / self.cut).powf((m as f64 / (sr * 0.004)).min(1.0));
        let mut oct = [0.0f64; 2];
        let mut off = [[0.0f64; 2]; NDEST];
        let mut any = [false; NDEST];
        for k in 0..NMOD {
            let mp = &mods[k];
            let live = mod_on && mp.plays();
            // the detector runs (in `tick`) for a playing sidechain slot; its crossings since the last chunk trigger now
            let ds = if live { match mp.src { SRC_SC_INT => 1, SRC_SC_EXT => 2, _ => 0 } } else { 0 };
            if ds != self.det_src[k] {
                self.det[k].reset();
                self.det_src[k] = ds;
            }
            if ds != 0 {
                self.det[k].set(mp, sr);
                self.mgr[k] = self.det[k].gr_db() as f32;
            } else {
                self.mgr[k] = 0.0;
            }
            if !live {
                self.mval[k] = 0.0;
                continue;
            }
            let trig = match mp.src {
                SRC_MIDI => midi_trig,
                SRC_SC_INT | SRC_SC_EXT => std::mem::take(&mut self.det[k].trig),
                _ => false,
            };
            let lp = mp.lfo();
            let mut v = if mp.follows() {
                let f = self.det[k].follow();
                [f, f]
            } else {
                if trig && mp.cycle != CYC_FREE {
                    self.lfo[k].trigger();
                }
                self.lfo[k].step(&lp, m)
            };
            if mp.round > 0.0 {
                // ROUND: a one-pole slew, its time a share of the cycle (100 % turns a saw into a rounded wave)
                let tau = mp.round * mp.round * self.lfo[k].period(&lp) * 0.25;
                let a = 1.0 - (-(m as f64) / (tau * sr).max(1e-9)).exp();
                for c in 0..2 {
                    self.slew[k][c] += (v[c] - self.slew[k][c]) * a;
                    v[c] = self.slew[k][c];
                }
            } else {
                self.slew[k] = v;
            }
            self.mph[k] = self.lfo[k].last_phase as f32;
            self.mpos[k] = self.lfo[k].last_pos;
            self.mval[k] = v[0] as f32;
            let d = (mp.dest as usize).min(NDEST - 1);
            any[d] = true;
            for c in 0..2 {
                let mv = mp.directed(v[c]);
                if d == DEST_CUTOFF {
                    oct[c] += mv * mp.depth_oct;
                } else {
                    off[d][c] += mv * mp.depth;
                }
            }
        }
        self.lfo_now = oct;
        let top = (sr * 0.45).min(20000.0);
        let mut live = [f32::NAN; NDEST];
        for c in 0..2 {
            let mut fp = *f;
            fp.cutoff = (self.cut * oct[c].exp2()).clamp(20.0, top);
            if any[DEST_RES] {
                fp.res = (f.res + off[DEST_RES][c]).clamp(0.0, 1.0);
            }
            if any[DEST_GAIN] {
                fp.drive_db = (f.drive_db + off[DEST_GAIN][c] * 60.0).clamp(-24.0, 36.0);
            }
            if any[DEST_SHAPE] {
                *shape_slot(&mut fp) = (shape_value_of(f) + off[DEST_SHAPE][c]).clamp(0.0, 1.0);
            }
            if any[DEST_DRIVE] {
                fp.sat_drive_db = (f.sat_drive_db + off[DEST_DRIVE][c] * 36.0).clamp(0.0, 36.0);
            }
            if any[DEST_BIAS] {
                fp.bias = (f.bias + off[DEST_BIAS][c] * 2.0).clamp(-1.0, 1.0);
            }
            if any[DEST_SAT_MIX] {
                fp.sat_mix = (f.sat_mix + off[DEST_SAT_MIX][c]).clamp(0.0, 1.0);
            }
            if c == 0 {
                // what the editor marks on the sliders (left channel), in each slider's own units
                live[DEST_CUTOFF] = if any[DEST_CUTOFF] { fp.cutoff as f32 } else { f32::NAN };
                live[DEST_RES] = if any[DEST_RES] { (fp.res * 100.0) as f32 } else { f32::NAN };
                live[DEST_GAIN] = if any[DEST_GAIN] { fp.drive_db as f32 } else { f32::NAN };
                live[DEST_SHAPE] = if any[DEST_SHAPE] { (shape_value_of(&fp) * 100.0) as f32 } else { f32::NAN };
                live[DEST_DRIVE] = if any[DEST_DRIVE] { (fp.sat_drive_db / 0.36) as f32 } else { f32::NAN }; // the slider reads percent
                live[DEST_BIAS] = if any[DEST_BIAS] { (fp.bias * 100.0) as f32 } else { f32::NAN };
                live[DEST_SAT_MIX] = if any[DEST_SAT_MIX] { (fp.sat_mix * 100.0) as f32 } else { f32::NAN };
            }
            fp.ch = c as u8;
            self.filt[c].set(&fp);
        }
        // the colour targets: one stereo effect, so the mid of the two channels' offsets
        if any[DEST_COLOR_AMOUNT] || any[DEST_COLOR_MIX] {
            let mut q = self.fxp;
            let mid = |d: usize| (off[d][0] + off[d][1]) * 0.5;
            if any[DEST_COLOR_AMOUNT] {
                let a = mid(DEST_COLOR_AMOUNT);
                let v = match q.fx_type {
                    1 | 3 => {
                        q.fx_freq = (q.fx_freq * (a * 10.0).exp2()).clamp(20.0, 20000.0);
                        q.fx_freq
                    }
                    2 => {
                        q.fx_delay = (q.fx_delay * (a * 6.64).exp2()).clamp(0.1, 10.0);
                        q.fx_delay
                    }
                    4 => {
                        q.fx_shift = (q.fx_shift + a * 2000.0).clamp(-1000.0, 1000.0);
                        q.fx_shift
                    }
                    _ => {
                        q.fx_spread = (q.fx_spread + a * 100.0).clamp(0.0, 100.0);
                        q.fx_spread
                    }
                };
                live[DEST_COLOR_AMOUNT] = v as f32;
            }
            if any[DEST_COLOR_MIX] {
                q.fx_mix = (q.fx_mix + mid(DEST_COLOR_MIX) * 100.0).clamp(0.0, 100.0);
                live[DEST_COLOR_MIX] = q.fx_mix as f32;
            }
            self.fx.set(&q, false);
        }
        self.live = live;
        let k = 1.0 - (-(m as f64) / (0.01 * sr)).exp();
        let was = self.run;
        self.wet += (wet_target * 0.01 - self.wet) * k;
        self.run = self.wet > WET_OFF || wet_target > 0.05;
        if self.run && !was {
            // woken from a skip: the filters hold stale state, start them clean
            for f in self.filt.iter_mut() {
                f.reset();
            }
        }
    }

    /// One sample in: the filter output `y` and the input `d`, both at this scene's latency `lat`.
    #[inline]
    fn tick(&mut self, x: [f64; 2], lat: usize, ext: f64) -> ([f64; 2], [f64; 2]) {
        let lvl = x[0].abs().max(x[1].abs());
        self.pk = self.pk.max(lvl);
        for k in 0..NMOD {
            match self.det_src[k] {
                1 => self.det[k].tick(lvl),
                2 => self.det[k].tick(ext),
                _ => {}
            }
        }
        self.dly.advance();
        self.dly.put(x);
        let d = self.dly.tap(lat);
        let y = if self.run {
            let mut u = self.rot.tick(x);
            if self.fx_pos == 0 {
                u = self.fx.tick(u);
                self.fx_out = u;
            }
            let mut y = [self.filt[0].tick(u[0]), self.filt[1].tick(u[1])];
            if self.fx_pos == 1 {
                y = self.fx.tick(y);
                self.fx_out = y;
            }
            y
        } else {
            d
        };
        (y, d)
    }

    /// The scene's wet applied to `(y, d)`.
    #[inline]
    fn blend(&self, y: [f64; 2], d: [f64; 2]) -> [f64; 2] {
        if self.wet >= 0.9999 {
            y
        } else {
            [d[0] + (y[0] - d[0]) * self.wet, d[1] + (y[1] - d[1]) * self.wet]
        }
    }
}

/// The family control the SHAPE target moves (0..1): the LP-BP-HP / pair / vowel / ring-AM / up-down morph, ALLPASS's spread,
/// COMB's damping, TANK's size, CRUSH's jitter.
fn shape_slot(f: &mut FilterParams) -> &mut f64 {
    match f.family {
        Family::Allpass | Family::Comb | Family::Tank => &mut f.p1,
        Family::Crush => &mut f.p2,
        _ => &mut f.mode,
    }
}

fn shape_value_of(f: &FilterParams) -> f64 {
    let mut g = *f;
    *shape_slot(&mut g)
}

/// Whether the family has a continuous control for the SHAPE target (all of them do today).
pub fn shape_target_of(_f: Family) -> bool {
    true
}

pub struct Engine {
    sr: f64,
    a: Scene,
    b: Scene,
    /// the input, for the global dry / wet (aligned at the chain's latency)
    dly: StereoDelay<256>,
    /// the pre-EQ'd input, aligned the same way: the dry share of the parallel route
    dly_e: StereoDelay<256>,
    /// SatComp's EQ stages: [pre (ahead of the scenes), post (after them)]
    eq: [EqSection; 2],
    /// the colour FX output of scene `fx_tap_sc` as mid / side, for the COLOR tab's view (fed while `fx_tap_on`)
    pub tap_fx_m: Arc<TapRing>,
    pub tap_fx_s: Arc<TapRing>,
    pub fx_tap_on: bool,
    pub fx_tap_sc: usize,
    p: EngineParams,
    gain: f64,
    mixv: f64,
    /// bypass crossfade (0 = processed, 1 = the aligned input) and its per-sample coefficient
    byp: f64,
    byp_c: f64,
    first: bool,
    b_was: bool,
    pub tap_out: Arc<TapRing>,
    pub tap_dry: Arc<TapRing>,
    /// the side signal (L - R) / 2 of the output and of the aligned input, for the viewport's SIDE view
    pub tap_out_s: Arc<TapRing>,
    pub tap_dry_s: Arc<TapRing>,
    pub tap_on: bool,
    /// input peaks per channel since the owner last reset them
    pub ipk: [f64; 2],
    /// each scene's cutoff modulation (octaves per channel) at the last chunk, for the viewport's modulation underlay
    pub lfo_now: [f64; 2],
    pub lfo_now_b: [f64; 2],
    /// per scene: every target's modulated value (NaN = unmodulated), each slot's cycle position and output
    pub mod_live: [[f32; NDEST]; 2],
    pub mod_ph: [[f32; NMOD]; 2],
    pub mod_val: [[f32; NMOD]; 2],
    pub mod_pos: [[f64; NMOD]; 2],
    /// per scene: each slot's detector gain reduction (dB), the GR meter
    pub mod_gr: [[f32; NMOD]; 2],
    /// note-on sample offsets in the coming block (MIDI triggers), fixed capacity: no allocation on the audio thread
    notes: [u32; 64],
    nnotes: usize,
    /// output peaks per channel since the last time the owner reset them
    pub opk: [f64; 2],
    /// deepest gain reduction (dB, positive) of the limiter since the owner last reset it
    pub gr_max: f64,
    /// output level against input level, dB (slow power followers on the aligned input and the output), for IN>OUT
    pub io_db: f32,
    pin: f64,
    pout: f64,
    io_c: f64,
    lim_g: f64,
    lim_rel: f64,
    tr: Transport,
}

impl Engine {
    pub fn new(sr: f64, p: EngineParams) -> Self {
        Self {
            sr,
            a: Scene::new(sr, &p.f, p.wet_a),
            b: Scene::new(sr, &p.fb, p.wet_b),
            dly: StereoDelay::new(),
            dly_e: StereoDelay::new(),
            eq: [EqSection::default(), EqSection::default()],
            tap_fx_m: Arc::new(TapRing::new()),
            tap_fx_s: Arc::new(TapRing::new()),
            fx_tap_on: false,
            fx_tap_sc: 0,
            p,
            gain: 10f64.powf(p.out_gain_db / 20.0),
            mixv: p.mix * 0.01,
            byp: if p.bypass { 1.0 } else { 0.0 },
            byp_c: 1.0 - (-1.0 / (BYP_S * sr)).exp(),
            first: true,
            b_was: p.b_in_route(),
            tap_out: Arc::new(TapRing::new()),
            tap_dry: Arc::new(TapRing::new()),
            tap_out_s: Arc::new(TapRing::new()),
            tap_dry_s: Arc::new(TapRing::new()),
            tap_on: false,
            ipk: [0.0; 2],
            lfo_now: [0.0; 2],
            lfo_now_b: [0.0; 2],
            mod_live: [[f32::NAN; NDEST]; 2],
            mod_ph: [[0.0; NMOD]; 2],
            mod_val: [[0.0; NMOD]; 2],
            mod_pos: [[0.0; NMOD]; 2],
            mod_gr: [[0.0; NMOD]; 2],
            notes: [0; 64],
            nnotes: 0,
            opk: [0.0; 2],
            gr_max: 0.0,
            io_db: 0.0,
            pin: 0.0,
            pout: 0.0,
            io_c: 1.0 - (-1.0 / (IO_S * sr)).exp(),
            lim_g: 1.0,
            lim_rel: (-1.0 / (0.08 * sr)).exp(),
            tr: Transport::default(),
        }
    }

    /// The host's time at the start of the next block (SYNC takes its phase from it).
    pub fn set_transport(&mut self, t: Transport) {
        self.tr = t;
    }

    pub fn sample_rate(&self) -> f64 {
        self.sr
    }

    /// PDC latency (samples): the oversamplers of the scenes the route uses, fixed by the type and the dropdown.
    pub fn latency(&self) -> u32 {
        self.p.latency() as u32
    }

    /// Each scene's input peak (linear) since the last call, then cleared.
    pub fn take_sat_pk(&mut self) -> [f64; 2] {
        [std::mem::take(&mut self.a.pk), std::mem::take(&mut self.b.pk)]
    }

    pub fn set_params(&mut self, p: &EngineParams) {
        let (q, bq) = (&self.p.f, &self.p.fb);
        if !self.first {
            let diff = |q: &FilterParams, p: &FilterParams| q.family != p.family || q.stage != p.stage || q.eff_os() != p.eff_os() || q.shape != p.shape;
            // a different structure: start its state clean (a click once, not a hang-over of the old loop)
            if diff(q, &p.f) {
                self.a.reset_filters();
            }
            if diff(bq, &p.fb) {
                self.b.reset_filters();
            }
            // B joining the chain starts clean (its delay lines hold whatever ran last)
            if p.b_in_route() && !self.b_was {
                self.b.reset();
            }
        }
        self.b_was = p.b_in_route();
        for st in 0..2 {
            self.eq[st].derive(&p.eq[st], p.eq_en[st], self.sr, self.first);
        }
        self.a.set_fx(&p.fx[0], self.first);
        self.b.set_fx(&p.fx[1], self.first);
        if self.first {
            self.a.cut = p.f.cutoff;
            self.b.cut = p.fb.cutoff;
            self.a.wet = p.wet_a * 0.01;
            self.b.wet = p.wet_b * 0.01;
            self.gain = 10f64.powf(p.out_gain_db / 20.0);
            self.mixv = p.mix * 0.01;
            self.byp = if p.bypass { 1.0 } else { 0.0 };
        }
        self.first = false;
        self.p = *p;
    }

    /// A note-on at `offset` samples into the next block (MIDI triggers).
    pub fn note_on(&mut self, offset: u32) {
        if self.nnotes < self.notes.len() {
            self.notes[self.nnotes] = offset;
            self.nnotes += 1;
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.process_sc(l, r, None);
    }

    /// `sc`: the aux (sidechain) input, the SC EXT key; none = silence.
    pub fn process_sc(&mut self, l: &mut [f32], r: &mut [f32], sc: Option<(&[f32], &[f32])>) {
        let n = l.len().min(r.len());
        let p = self.p;
        let (la, lb) = (os_latency(p.f.eff_os()), os_latency(p.fb.eff_os()));
        let lat = p.latency();
        let (gt, mt) = (10f64.powf(p.out_gain_db / 20.0), p.mix * 0.01);
        let bt = if p.bypass { 1.0 } else { 0.0 };
        for k in 0..NMOD {
            self.a.lfo[k].begin_block(&self.tr);
            self.b.lfo[k].begin_block(&self.tr);
        }
        self.eq[0].begin_block(n);
        self.eq[1].begin_block(n);
        let use_b = p.b_in_route();
        if !use_b {
            self.mod_live[1] = [f32::NAN; NDEST];
        }
        let mut i = 0;
        while i < n {
            let m = CHUNK.min(n - i);
            // a note-on inside this chunk triggers the MIDI slots at its start (at most a chunk early)
            let midi = self.notes[..self.nnotes].iter().any(|&o| (o as usize) >= i && (o as usize) < i + m) || (i == 0 && self.notes[..self.nnotes].iter().any(|&o| o as usize >= n));
            self.a.chunk(self.sr, &p.f, &p.mods[0], p.mod_on[0], midi, p.wet_a, m);
            self.lfo_now = self.a.lfo_now;
            (self.mod_live[0], self.mod_ph[0], self.mod_val[0], self.mod_pos[0], self.mod_gr[0]) = (self.a.live, self.a.mph, self.a.mval, self.a.mpos, self.a.mgr);
            if use_b {
                self.b.chunk(self.sr, &p.fb, &p.mods[1], p.mod_on[1], midi, p.wet_b, m);
                self.lfo_now_b = self.b.lfo_now;
                (self.mod_live[1], self.mod_ph[1], self.mod_val[1], self.mod_pos[1], self.mod_gr[1]) = (self.b.live, self.b.mph, self.b.mval, self.b.mpos, self.b.mgr);
            }
            let k = 1.0 - (-(m as f64) / (0.01 * self.sr)).exp();
            self.gain += (gt - self.gain) * k;
            self.mixv += (mt - self.mixv) * k;
            for j in i..i + m {
                let x = [l[j] as f64, r[j] as f64];
                let ext = match sc {
                    Some((a, b)) if j < a.len() && j < b.len() => (a[j] as f64).abs().max((b[j] as f64).abs()),
                    _ => 0.0,
                };
                self.ipk[0] = self.ipk[0].max(x[0].abs());
                self.ipk[1] = self.ipk[1].max(x[1].abs());
                self.dly.advance();
                self.dly.put(x);
                let d = self.dly.tap(lat);
                // pre EQ: what the scenes get (the global dry / wet keeps the untouched input)
                let x = self.eq[0].tick(x);
                self.dly_e.advance();
                self.dly_e.put(x);
                let z = match p.route {
                    ROUTE_A => {
                        let (y, dd) = self.a.tick(x, la, ext);
                        self.a.blend(y, dd)
                    }
                    ROUTE_AB => {
                        let (y, dd) = self.a.tick(x, la, ext);
                        let za = self.a.blend(y, dd);
                        let (y, dd) = self.b.tick(za, lb, ext);
                        self.b.blend(y, dd)
                    }
                    ROUTE_BA => {
                        let (y, dd) = self.b.tick(x, lb, ext);
                        let zb = self.b.blend(y, dd);
                        let (y, dd) = self.a.tick(zb, la, ext);
                        self.a.blend(y, dd)
                    }
                    _ => {
                        // side by side: each filter's output scaled by its wet plus the dry input for what the wets leave under 100 %
                        // (A alone at w is the usual dry / wet, both at 100 % add, both at 50 % of the same filter is that filter)
                        let (ya, _) = self.a.tick(x, la, ext);
                        let (yb, _) = self.b.tick(x, lb, ext);
                        self.a.out.advance();
                        self.a.out.put(ya);
                        self.b.out.advance();
                        self.b.out.put(yb);
                        let (ya, yb) = (self.a.out.tap(lat - la), self.b.out.tap(lat - lb));
                        let (wa, wb) = (self.a.wet, self.b.wet);
                        let rest = (1.0 - wa - wb).max(0.0);
                        let de = self.dly_e.tap(lat);
                        [ya[0] * wa + yb[0] * wb + de[0] * rest, ya[1] * wa + yb[1] * wb + de[1] * rest]
                    }
                };
                // post EQ, before the global dry / wet, OUT GAIN and the limiter
                let z = self.eq[1].tick(z);
                if self.fx_tap_on {
                    let f = if self.fx_tap_sc == 1 { self.b.fx_out } else { self.a.fx_out };
                    self.tap_fx_m.push(((f[0] + f[1]) * 0.5) as f32);
                    self.tap_fx_s.push(((f[0] - f[1]) * 0.5) as f32);
                }
                // the processed path (mix, gain, limiter) keeps running under the bypass, so both ways cross-fade from a
                // settled state instead of switching (the switch clicked)
                let mut o = [0.0; 2];
                for c in 0..2 {
                    o[c] = (d[c] + (z[c] - d[c]) * self.mixv) * self.gain;
                }
                if p.limit {
                    // instant attack on the linked peak (no lookahead, no latency: the output never exceeds the ceiling),
                    // 80 ms release; unity and bit-exact while the signal stays under the ceiling
                    let pk = o[0].abs().max(o[1].abs());
                    let need = if pk > CEIL { CEIL / pk } else { 1.0 };
                    self.lim_g = if need < self.lim_g { need } else { 1.0 - (1.0 - self.lim_g) * self.lim_rel };
                    let g = self.lim_g.min(need);
                    o[0] *= g;
                    o[1] *= g;
                    if g < 1.0 && self.byp < 1.0 {
                        self.gr_max = self.gr_max.max(-20.0 * g.log10());
                    }
                } else {
                    self.lim_g = 1.0;
                }
                self.byp += (bt - self.byp) * self.byp_c;
                if (self.byp - bt).abs() < 1e-6 {
                    self.byp = bt;
                }
                if self.byp >= 1.0 {
                    o = d;
                } else if self.byp > 0.0 {
                    for c in 0..2 {
                        o[c] += (d[c] - o[c]) * self.byp;
                    }
                }
                for c in 0..2 {
                    self.opk[c] = self.opk[c].max(o[c].abs());
                }
                self.pin += ((d[0] * d[0] + d[1] * d[1]) * 0.5 - self.pin) * self.io_c;
                self.pout += ((o[0] * o[0] + o[1] * o[1]) * 0.5 - self.pout) * self.io_c;
                if self.tap_on {
                    self.tap_out.push(((o[0] + o[1]) * 0.5) as f32);
                    self.tap_dry.push(((d[0] + d[1]) * 0.5) as f32);
                    self.tap_out_s.push(((o[0] - o[1]) * 0.5) as f32);
                    self.tap_dry_s.push(((d[0] - d[1]) * 0.5) as f32);
                }
                l[j] = o[0] as f32;
                r[j] = o[1] as f32;
            }
            i += m;
        }
        self.nnotes = 0;
        self.io_db = if self.pin > 1e-10 && self.pout > 1e-14 { (10.0 * (self.pout / self.pin).log10()).clamp(-48.0, 48.0) as f32 } else { 0.0 };
    }
}

/// Small-signal magnitude response in dB at the `n / 2 + 1` bins of an `n`-point FFT at `sr`: the linear filter (stage OFF, no
/// drive, no oversampling) driven by an impulse. A nonlinear core shows what it does at low level.
pub fn response(p: &FilterParams, sr: f64, n: usize) -> Vec<f32> {
    let mut q = *p;
    q.stage = Stage::Off;
    q.drive_db = 0.0;
    q.os = 0;
    let mut f = Filter::new(sr, q);
    let lat = f.latency();
    let mut re: Vec<f64> = (0..n + lat).map(|i| f.tick(if i == 0 { 1.0 } else { 0.0 })).skip(lat).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..=n / 2).map(|k| (10.0 * (re[k] * re[k] + im[k] * im[k] + 1e-20).log10()) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{Family, Resp};

    fn params(f: FilterParams) -> EngineParams {
        EngineParams::single(f)
    }

    #[test]
    fn response_matches_the_analytic_lowpass() {
        // LP12 Butterworth at 1 kHz: -3 dB at the cutoff, -12 dB per octave above
        let p = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.0);
        let r = response(&p, 48000.0, 16384);
        let at = |f: f64| r[(f / 48000.0 * 16384.0).round() as usize];
        assert!((at(1000.0) + 3.0).abs() < 0.3, "{}", at(1000.0));
        assert!(at(100.0).abs() < 0.2);
        assert!((at(4000.0) - at(8000.0) - 12.0).abs() < 2.5);
    }

    /// BYPASS cross-fades instead of switching: a dark, quiet setting toggled on a bright loud tone never jumps further in one
    /// sample than the louder of the two signals moves on its own (the hard switch stepped by the full difference).
    #[test]
    fn bypass_does_not_click() {
        let sr = 48000.0;
        let mut f = FilterParams::new(crate::filter::Family::Svf, crate::filter::Resp::Lp, 150.0, 0.0);
        f.os = 0;
        let mut p = params(f);
        p.out_gain_db = -12.0;
        let n = 48000;
        let x: Vec<f32> = (0..n).map(|i| (0.8 * (std::f64::consts::TAU * 2000.0 * i as f64 / sr).sin()) as f32).collect();
        for start in [false, true] {
            p.bypass = start;
            let mut e = Engine::new(sr, p);
            e.set_params(&p);
            let (mut l, mut r) = (x.clone(), x.clone());
            let half = n / 2 - (n / 2) % 512;
            for (k, (cl, cr)) in l.chunks_mut(512).zip(r.chunks_mut(512)).enumerate() {
                if k * 512 == half {
                    p.bypass = !start;
                    e.set_params(&p);
                }
                e.process(cl, cr);
            }
            let step = |a: &[f32]| a.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
            let tone = step(&x[..4096]);
            let around = step(&l[half - 64..half + 4800]);
            assert!(around <= tone * 1.05, "bypass {start} -> {}: step {around} vs the tone's {tone}", !start);
        }
    }

    /// IN>OUT reads the output level against the input level: OUT GAIN -6 dB on a tone the filter passes reads -6.
    #[test]
    fn in_out_reads_the_level_difference() {
        let sr = 48000.0;
        let mut f = FilterParams::new(crate::filter::Family::Svf, crate::filter::Resp::Lp, 18000.0, 0.0);
        f.os = 0;
        let mut p = params(f);
        p.out_gain_db = -6.0;
        let mut e = Engine::new(sr, p);
        e.set_params(&p);
        let x: Vec<f32> = (0..96000).map(|i| (0.3 * (std::f64::consts::TAU * 200.0 * i as f64 / sr).sin()) as f32).collect();
        let (mut l, mut r) = (x.clone(), x);
        for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            e.process(cl, cr);
        }
        assert!((e.io_db + 6.0).abs() < 0.1, "{}", e.io_db);
    }

    /// A saturator in the feedback loop never keeps a tail alive: TANK, ALLPASS and COMB at high RES and heavy LOOP drive keep
    /// decaying after a short burst. (The drive used to raise the loop gain: TANK at RES 54 %, +3.7 dB rang at -18 dB forever.)
    #[test]
    fn loop_drive_never_sustains_a_tail() {
        use crate::filter::{Family, Resp, Stage};
        let sr = 48000.0;
        for fam in [Family::Tank, Family::Allpass, Family::Comb] {
            for (res, drive) in [(0.54, 3.7), (0.9, 12.0), (1.0, 24.0)] {
                let mut f = FilterParams::new(fam, Resp::Lp, 5000.0, res);
                f.stage = Stage::Loop;
                f.sat_drive_db = drive;
                f.os = 0;
                let p = params(f);
                let mut e = Engine::new(sr, p);
                e.set_params(&p);
                let n = (sr * 12.0) as usize;
                let mut l: Vec<f32> = (0..n).map(|i| if i < 2400 { 0.5 * (i as f32 * 0.37).sin() } else { 0.0 }).collect();
                let mut r = l.clone();
                for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                    e.process(a, b);
                }
                // a long tail (RES 100 % is a reverb of several seconds) is fine as long as it keeps falling: a sustained one is flat
                let pk = |a: f64, b: f64| l[(sr * a) as usize..(sr * b) as usize].iter().fold(1e-30f32, |m, v| m.max(v.abs()));
                let (mid, end) = (pk(5.0, 6.0), pk(11.0, 12.0));
                let db = |v: f32| 20.0 * v.log10();
                assert!(end < 0.01 && (end < 1e-6 || end < mid * 0.3), "{fam:?} res {res} drive {drive}: {:.1} dB at 5 s, {:.1} dB at 11 s", db(mid), db(end));
            }
        }
    }

    /// Renders a stereo test signal (a decaying chirp-ish tone plus noise, different per side) through `p`, 512-sample blocks.
    fn render2(p: &EngineParams, n: usize) -> (Vec<f32>, Vec<f32>) {
        let mut e = Engine::new(48000.0, *p);
        e.set_params(p);
        let mut seed = 1u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.0 - 0.5
        };
        let mut l: Vec<f32> = (0..n).map(|i| 0.4 * ((i as f32) * (0.01 + i as f32 * 2e-6)).sin() + 0.1 * rnd()).collect();
        let mut r: Vec<f32> = (0..n).map(|i| 0.3 * ((i as f32) * 0.033).sin() + 0.1 * rnd()).collect();
        for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            e.process(a, b);
        }
        (l, r)
    }

    const ALL_STAGES: [Stage; 6] = [Stage::Pre, Stage::Post, Stage::Loop, Stage::Delta, Stage::DeltaH, Stage::Resid];

    /// Draft 4 defaults are neutral: sat out open, SAT MIX 100 %, rotator 0 and the EQ off render bit for bit what the chain
    /// rendered without them (the explicit defaults against `FilterParams::new`, in every stage, on a looped and a plain family).
    #[test]
    fn draft4_defaults_are_bit_exact() {
        for fam in [Family::Ladder, Family::Svf, Family::Comb, Family::Formant] {
            for st in ALL_STAGES {
                let mut f = FilterParams::new(fam, Resp::Lp, 900.0, 0.6).stage(st).drive(6.0);
                f.sat_drive_db = 12.0;
                let base = render2(&params(f), 8192);
                f.sat_hp = 20.0;
                f.sat_lp = 20000.0;
                f.sat_mix = 1.0;
                f.rot = 0.0;
                let mut p = params(f);
                p.eq_en = [true, true]; // enabled but flat: passes untouched
                assert!(render2(&p, 8192) == base, "{fam:?} {st:?}");
            }
        }
    }

    /// The pre / post EQ is SatComp's `EqSection` sample for sample (pre ahead of the scenes, post after them; a scene at
    /// wet 0 passes its input, so the chain is the two EQs back to back).
    #[test]
    fn eq_matches_satcomp_eq_section() {
        use satcomp_dsp::params::EqBandParams;
        let mut p = params(FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.3));
        p.wet_a = 0.0;
        p.eq[0].bands[1] = EqBandParams { ty: 0.0, freq: 900.0, gain: 6.0, q: 1.2 };
        p.eq[0].tilt = 3.0;
        p.eq[1].bands[2] = EqBandParams { ty: 0.0, freq: 5000.0, gain: -4.5, q: 0.7 };
        p.eq[1].out_gain = -2.0;
        p.eq_en = [true, true];
        let (l, r) = render2(&p, 8192);
        let (x0l, x0r) = {
            let mut q = p;
            q.mix = 0.0; // the delay-matched input
            q.eq_en = [false, false];
            render2(&q, 8192)
        };
        let mut eq = [EqSection::default(), EqSection::default()];
        for st in 0..2 {
            eq[st].derive(&p.eq[st], true, 48000.0, true);
        }
        let (mut wl, mut wr) = (Vec::new(), Vec::new());
        for blk in 0..8192 / 512 {
            eq[0].begin_block(512);
            eq[1].begin_block(512);
            for j in blk * 512..(blk + 1) * 512 {
                let u = eq[0].tick([x0l[j] as f64, x0r[j] as f64]);
                let v = eq[1].tick(u);
                wl.push(v[0] as f32);
                wr.push(v[1] as f32);
            }
        }
        assert!(l == wl && r == wr, "max diff {}", l.iter().zip(&wl).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max));
        assert!(l.iter().zip(&x0l).any(|(a, b)| a != b), "the EQ did something");
    }

    /// Sat out acts per stage: a closed HPF takes the lows out of what the stage adds or shapes, SAT MIX 0 is the unshaped path.
    #[test]
    fn sat_out_filters_and_mix_act_in_every_stage() {
        let lo = |v: &[f32]| {
            // energy below ~300 Hz: a one-pole low-pass at 48 kHz
            let (mut y, mut e) = (0.0f32, 0.0f32);
            for &x in &v[4096..] {
                y += (x - y) * 0.04;
                e += y * y;
            }
            e
        };
        for st in ALL_STAGES {
            let mut f = FilterParams::new(Family::Svf, Resp::Lp, 3000.0, 0.3).stage(st);
            f.sat_drive_db = 18.0;
            let base = render2(&params(f), 16384);
            let mut g = f;
            g.sat_hp = 1500.0;
            let hp = render2(&params(g), 16384);
            assert!(hp.0 != base.0, "{st:?}: HPF did nothing");
            if matches!(st, Stage::Pre | Stage::Post | Stage::Loop) {
                assert!(lo(&hp.0) < lo(&base.0) * 0.5, "{st:?}: HPF left the lows ({} vs {})", lo(&hp.0), lo(&base.0));
            }
            let mut m = f;
            m.sat_mix = 0.0;
            let dry = render2(&params(m), 16384);
            assert!(dry.0 != base.0, "{st:?}: SAT MIX did nothing");
            if matches!(st, Stage::Delta | Stage::DeltaH | Stage::Resid) {
                // nothing added: the plain filter, aligned
                let mut off = f;
                off.stage = Stage::Off;
                let o = render2(&params(off), 16384);
                let d = dry.0.iter().zip(&o.0).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
                assert!(d < 1e-5, "{st:?}: SAT MIX 0 is the filter alone (diff {d})");
            }
        }
    }

    /// LOOP with the sat-out filters and SAT MIX in play still never sustains a tail (the loop stays level-neutral).
    #[test]
    fn loop_with_sat_out_never_sustains_a_tail() {
        let sr = 48000.0;
        for fam in [Family::Tank, Family::Comb, Family::Ladder, Family::Svf] {
            for (hp, lp, mix) in [(400.0, 3000.0, 1.0), (20.0, 20000.0, 0.5), (1000.0, 20000.0, 0.2)] {
                let mut f = FilterParams::new(fam, Resp::Lp, 2000.0, 0.9);
                f.stage = Stage::Loop;
                f.sat_drive_db = 18.0;
                (f.sat_hp, f.sat_lp, f.sat_mix) = (hp, lp, mix);
                let p = params(f);
                let mut e = Engine::new(sr, p);
                e.set_params(&p);
                let n = (sr * 8.0) as usize;
                let mut l: Vec<f32> = (0..n).map(|i| if i < 2400 { 0.5 * (i as f32 * 0.37).sin() } else { 0.0 }).collect();
                let mut r = l.clone();
                for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                    e.process(a, b);
                }
                let pk = |a: f64, b: f64| l[(sr * a) as usize..(sr * b) as usize].iter().fold(1e-30f32, |m, v| m.max(v.abs()));
                let (mid, end) = (pk(3.0, 4.0), pk(7.0, 8.0));
                assert!(end < 0.01 && (end < 1e-6 || end < mid * 0.3), "{fam:?} {hp}/{lp}/{mix}: {mid} at 3 s, {end} at 7 s");
            }
        }
    }

    /// WRAP forces x4 while the saturator runs and the shaper does not wrap itself; PDC follows.
    #[test]
    fn wrap_forces_x4_and_the_latency_follows() {
        let x4 = os_latency(2);
        let mut f = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.3).stage(Stage::Post);
        f.shape = 1;
        assert_eq!(params(f).latency(), os_latency(0));
        f.curve.tile = 1;
        assert_eq!(params(f).latency(), x4);
        f.stage = Stage::Off;
        assert_eq!(params(f).latency(), os_latency(0), "sat off: no wrap, no oversampling");
        f.stage = Stage::Post;
        let (a, _) = render2(&params(f), 8192);
        f.curve.tile = 0;
        let (b, _) = render2(&params(f), 8192);
        assert!(a != b, "the wrap changes the sound");
    }

    /// The rotator turns the phase of what the filter gets (a non-zero angle changes the output, the dry path stays put).
    #[test]
    fn rotator_changes_the_filter_input() {
        let mut f = FilterParams::new(Family::Svf, Resp::Lp, 2000.0, 0.3).stage(Stage::Post);
        f.sat_drive_db = 18.0;
        let (a, _) = render2(&params(f), 8192);
        f.rot = 90.0;
        let (b, _) = render2(&params(f), 8192);
        assert!(a != b);
        let mut p = params(f);
        p.mix = 0.0;
        let mut q = p;
        q.f.rot = 0.0;
        assert!(render2(&p, 4096) == render2(&q, 4096), "global dry untouched");
    }

    /// Stage 3: the colour FX runs per scene before (PRE-FILT) or after (POST-FILT) the filter, off is bit-exact, scene B's is
    /// its own, and the view's tap carries the edited scene's colour output.
    #[test]
    fn colour_fx_sits_before_or_after_the_filter() {
        let f = FilterParams::new(Family::Svf, Resp::Lp, 800.0, 0.6).stage(Stage::Post);
        let base = render2(&params(f), 8192);
        let mut p = params(f);
        p.fx[0] = DiffParams { fx_on: true, fx_type: 3, fx_freq: 1200.0, fx_depth: 100.0, fx_mix: 100.0, ..DiffParams::default() };
        let pre = render2(&p, 8192);
        p.fx[0].fx_pos = 1;
        let post = render2(&p, 8192);
        assert!(pre != base && post != base && pre != post, "ringmod PRE vs POST");
        // scene B's colour does nothing to scene A alone
        let mut q = params(f);
        q.fx[1] = p.fx[0];
        assert!(render2(&q, 8192) == base);
        // off = bit-exact whatever the other settings
        let mut r = p;
        r.fx[0].fx_on = false;
        assert!(render2(&r, 8192) == base);
        // the tap
        let mut e = Engine::new(48000.0, p);
        e.set_params(&p);
        e.fx_tap_on = true;
        let (mut l, mut rr) = (vec![0.3f32; 1024], vec![0.1f32; 1024]);
        let w0 = e.tap_fx_m.w.load(std::sync::atomic::Ordering::Relaxed);
        e.process(&mut l, &mut rr);
        assert_eq!(e.tap_fx_m.w.load(std::sync::atomic::Ordering::Relaxed).wrapping_sub(w0), 1024);
    }

    /// Runs `p` over a stereo signal in 512-sample blocks and returns, per block, scene A's live value of `dest`.
    fn live_of(p: &EngineParams, dest: usize, blocks: usize) -> Vec<f32> {
        let mut e = Engine::new(48000.0, *p);
        e.set_params(p);
        (0..blocks)
            .map(|i| {
                let (mut l, mut r) = (vec![0.1f32 * (i as f32).sin(); 512], vec![0.1f32; 512]);
                e.process(&mut l, &mut r);
                e.mod_live[0][dest]
            })
            .collect()
    }

    fn slot(dest: usize, depth: f64) -> ModParams {
        ModParams { on: true, dest: dest as u8, hz: 3.0, depth, depth_oct: depth * 4.0, ..ModParams::default() }
    }

    /// Stage 4: every target moves its parameter (the output changes, the live value leaves the base), an unplayed target stays
    /// exactly as set.
    #[test]
    fn every_target_modulates_its_parameter() {
        let mut f = FilterParams::new(Family::Svf, Resp::Lp, 1200.0, 0.4).stage(Stage::Post);
        f.sat_drive_db = 12.0;
        f.mode = 0.3;
        let mut base = params(f);
        base.fx[0] = DiffParams { fx_on: true, fx_type: 1, fx_mix: 50.0, ..DiffParams::default() };
        let plain = render2(&base, 16384);
        for d in 0..NDEST {
            let mut p = base;
            p.mods[0][0] = slot(d, 0.5);
            assert!(render2(&p, 16384) != plain, "target {d} changes the output");
            let live = live_of(&p, d, 40);
            let (lo, hi) = live.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
            assert!(hi - lo > 1e-3, "target {d} moves: {lo} .. {hi}");
            for e in 0..NDEST {
                if e != d {
                    assert!(live_of(&p, e, 3).iter().all(|v| v.is_nan()), "target {e} untouched by a slot on {d}");
                }
            }
        }
    }

    /// POS only raises, NEG only lowers, UNI goes both ways; two slots on one target add up and stay inside its range.
    #[test]
    fn direction_summing_and_clamping() {
        let f = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.5).stage(Stage::Post);
        let run = |dir: u8| {
            let mut p = params(f);
            p.mods[0][0] = ModParams { dir, ..slot(DEST_RES, 0.4) };
            live_of(&p, DEST_RES, 60)
        };
        assert!(run(DIR_POS).iter().all(|&v| v >= 50.0 - 1e-3) && run(DIR_POS).iter().any(|&v| v > 60.0));
        assert!(run(DIR_NEG).iter().all(|&v| v <= 50.0 + 1e-3) && run(DIR_NEG).iter().any(|&v| v < 40.0));
        let u = run(DIR_UNI);
        assert!(u.iter().any(|&v| v > 60.0) && u.iter().any(|&v| v < 40.0));
        let mut p = params(f);
        p.mods[0][0] = slot(DEST_RES, 1.0);
        p.mods[0][1] = ModParams { hz: 1.7, ..slot(DEST_RES, 1.0) };
        let v = live_of(&p, DEST_RES, 80);
        assert!(v.iter().all(|&x| (0.0..=100.0).contains(&x)), "clamped");
        assert!(v.iter().any(|&x| x == 100.0) && v.iter().any(|&x| x == 0.0), "the sum reaches both ends");
    }

    /// PINGPONG differs from FREE; MODULATE off, an off slot and the stage-5 sources / ENVELOPE are inert; ROUND smooths.
    #[test]
    fn cycles_switches_and_round() {
        let f = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.5).stage(Stage::Post);
        let plain = render2(&params(f), 8192);
        let mut p = params(f);
        p.mods[0][0] = ModParams { shape: 3, hz: 20.0, ..slot(DEST_CUTOFF, 0.5) }; // a few cycles inside the render: pingpong comes back
        let free = render2(&p, 8192);
        p.mods[0][0].pingpong = true;
        assert!(render2(&p, 8192) != free, "pingpong");
        for (label, edit) in [
            ("mod_on", Box::new(|q: &mut EngineParams| q.mod_on[0] = false) as Box<dyn Fn(&mut EngineParams)>),
            ("slot off", Box::new(|q: &mut EngineParams| q.mods[0][0].on = false)),
            ("envelope with the LFO source (no trigger)", Box::new(|q: &mut EngineParams| q.mods[0][0].cycle = CYC_ENVELOPE)),
        ] {
            let mut q = p;
            edit(&mut q);
            assert!(render2(&q, 8192) == plain, "{label} is inert");
        }
        // ROUND: a square's jumps become ramps (smaller steps between blocks)
        let step = |round: f64| {
            let mut q = params(f);
            q.mods[0][0] = ModParams { shape: 2, round, ..slot(DEST_RES, 0.5) };
            let v = live_of(&q, DEST_RES, 120);
            v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
        };
        assert!(step(0.8) < step(0.0) * 0.5, "{} vs {}", step(0.8), step(0.0));
    }

    /// Runs blocks of `p` with a per-block input level (`loud[i]`) and an aux level, calling `note` before block i when it says so;
    /// returns scene A's live value of `dest` and slot 0's GR per block.
    fn drive(p: &EngineParams, dest: usize, loud: &[f32], aux: f32, note: impl Fn(usize) -> bool) -> (Vec<f32>, Vec<f32>) {
        let mut e = Engine::new(48000.0, *p);
        e.set_params(p);
        let (mut v, mut g) = (Vec::new(), Vec::new());
        for (i, &a) in loud.iter().enumerate() {
            if note(i) {
                e.note_on(0);
            }
            let (mut l, mut r) = ((0..512).map(|k| a * ((k as f32) * 0.3).sin()).collect::<Vec<_>>(), vec![0.0f32; 512]);
            let (sl, sr) = (vec![aux; 512], vec![aux; 512]);
            e.process_sc(&mut l, &mut r, Some((&sl, &sr)));
            v.push(e.mod_live[0][dest]);
            g.push(e.mod_gr[0][0]);
        }
        (v, g)
    }

    fn sc_slot(src: u8, cycle: u8) -> ModParams {
        ModParams { on: true, src, cycle, dest: DEST_RES as u8, dir: DIR_POS, depth: 0.5, thres_db: -30.0, ratio: 8.0, atk_ms: 1.0, rel_ms: 30.0, hz: 2.0, shape: 4, ..ModParams::default() }
    }

    /// Stage 5: SC INT in FREE follows the scene's input (the target rises with the level, the GR meter shows it); SC EXT
    /// listens to the aux input only.
    #[test]
    fn the_detector_follows_its_key() {
        let f = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.2).stage(Stage::Post);
        let mut p = params(f);
        p.mods[0][0] = sc_slot(SRC_SC_INT, CYC_FREE);
        let loud: Vec<f32> = (0..60).map(|i| if (20..40).contains(&i) { 0.7 } else { 0.0 }).collect();
        let (v, g) = drive(&p, DEST_RES, &loud, 0.0, |_| false);
        assert!(v[10] < 21.0 && v[35] > 35.0 && v[58] < 25.0, "quiet {} loud {} after {}", v[10], v[35], v[58]);
        assert!(g[35] > 10.0 && g[10] == 0.0, "GR {} {}", g[10], g[35]);
        // SC EXT: the main input alone does nothing, the aux key does
        p.mods[0][0] = sc_slot(SRC_SC_EXT, CYC_FREE);
        let (v, _) = drive(&p, DEST_RES, &loud, 0.0, |_| false);
        assert!(v.iter().all(|&x| x < 21.0), "the main input is not the key");
        let (v, g) = drive(&p, DEST_RES, &vec![0.0; 30], 0.7, |_| false);
        assert!(v[25] > 35.0 && g[25] > 10.0, "the aux key moves it: {} {}", v[25], g[25]);
    }

    /// A detector hit restarts SYNC at its start (from then on at the division rate, its own phase); MIDI fires ENVELOPE once
    /// per note-on and it rests at its end between them; FREE ignores triggers.
    #[test]
    fn triggers_restart_sync_and_fire_the_envelope() {
        let f = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.2).stage(Stage::Post);
        // ENVELOPE from MIDI: saw down (1 -> -1) at 2 Hz, POS at 50 % depth: rests at the base (RES 20 %), jumps to 70 % at the
        // note, decays back
        let mut p = params(f);
        p.mods[0][0] = ModParams { src: SRC_MIDI, cycle: CYC_ENVELOPE, ..sc_slot(SRC_MIDI, CYC_ENVELOPE) };
        let (v, _) = drive(&p, DEST_RES, &vec![0.1; 80], 0.0, |i| i == 20);
        assert!((v[10] - 20.0).abs() < 0.5, "at rest before the note: {}", v[10]);
        assert!(v[21] > 65.0, "fires at the note: {}", v[21]);
        assert!(v[40] < v[30] && v[30] < v[22], "decays: {} {} {}", v[22], v[30], v[40]);
        assert!((v[79] - 20.0).abs() < 0.5, "rests again: {}", v[79]);
        // SYNC from the detector: each hit restarts the saw at its top
        let mut q = params(f);
        q.mods[0][0] = sc_slot(SRC_SC_INT, CYC_SYNC);
        q.mods[0][0].div = 15; // one bar: slow, so a restart shows
        let loud: Vec<f32> = (0..90).map(|i| if (30..33).contains(&i) || (60..63).contains(&i) { 0.7 } else { 0.0 }).collect();
        let (v, _) = drive(&q, DEST_RES, &loud, 0.0, |_| false);
        assert!(v[31] > 65.0 && v[61] > 65.0, "restarts at the top: {} {}", v[31], v[61]);
        assert!(v[29] < v[31] && v[59] < v[61], "it had fallen before each hit");
        // FREE with MIDI is the plain LFO
        let mut r = params(f);
        r.mods[0][0] = ModParams { src: SRC_MIDI, cycle: CYC_FREE, ..sc_slot(SRC_MIDI, CYC_FREE) };
        let mut s = r;
        s.mods[0][0].src = SRC_LFO;
        assert_eq!(drive(&r, DEST_RES, &vec![0.1; 30], 0.0, |i| i == 10).0, drive(&s, DEST_RES, &vec![0.1; 30], 0.0, |_| false).0);
    }

    /// Stage 6: CUSTOM plays the slot's drawn cycle; a stock shape plays its exact formula until it is edited, then its curve
    /// (only while that shape is picked).
    #[test]
    fn drawn_cycles_play_where_they_belong() {
        let f = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.5).stage(Stage::Post);
        let mut p = params(f);
        p.mods[0][0] = ModParams { shape: 1, ..slot(DEST_RES, 0.5) };
        let tri = live_of(&p, DEST_RES, 30);
        let mut mods = [[ModCurve::default(); NMOD]; 2];
        let mut q = p;
        apply_mod_curves(&mut q, &mods);
        assert_eq!(live_of(&q, DEST_RES, 30), tri, "no drawn cycle: the formula");
        // an edited triangle (its top moved) plays the edit; picking another shape plays that shape's formula
        let mut c = crate::lfo::template(1);
        c.p[1].1 = 0.2;
        mods[0][0] = ModCurve { curve: c, base: 1 };
        let mut r = p;
        apply_mod_curves(&mut r, &mods);
        let edited = live_of(&r, DEST_RES, 30);
        assert!(edited != tri && edited.iter().all(|&v| v <= 50.0 + 0.5 * 0.2 * 100.0 + 1e-3), "the edited top caps it");
        let mut s = p;
        s.mods[0][0].shape = 0;
        let sine = live_of(&s, DEST_RES, 30);
        apply_mod_curves(&mut s, &mods);
        assert_eq!(live_of(&s, DEST_RES, 30), sine, "the edit belongs to the triangle only");
        // CUSTOM plays the drawn cycle (a constant 0.5 here: RES sits at 50 + 25)
        mods[0][0] = ModCurve { curve: satcomp_dsp::shapers::Curve::from_points_bends(&[(-1.0, 0.5), (1.0, 0.5)], &[], true), base: 6 };
        let mut t = p;
        t.mods[0][0].shape = 6;
        apply_mod_curves(&mut t, &mods);
        assert!(live_of(&t, DEST_RES, 10).iter().all(|&v| (v - 75.0).abs() < 1e-3));
    }

    #[test]
    fn mix_zero_and_bypass_are_the_delay_matched_input_and_latency_is_reported() {
        let x: Vec<f32> = (0..4096).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect();
        for (mix, byp) in [(0.0, false), (100.0, true)] {
            let fp = FilterParams::new(Family::Ladder, Resp::Lp, 500.0, 0.5).stage(Stage::Loop).drive(12.0);
            let mut p = params(fp);
            p.mix = mix;
            p.bypass = byp;
            let mut e = Engine::new(48000.0, p);
            let lat = e.latency() as usize;
            assert!(lat > 0);
            let (mut l, mut r) = (x.clone(), x.clone());
            for (a, b) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
                e.process(a, b);
            }
            for i in lat..x.len() {
                assert!((l[i] - x[i - lat]).abs() < 1e-6, "mix {mix} byp {byp} @ {i}");
            }
        }
    }

    #[test]
    fn the_safety_limiter_holds_the_ceiling_and_is_transparent_below_it() {
        let loud: Vec<f32> = (0..8192).map(|i| ((i as f32) * 0.02).sin() * if (3000..3400).contains(&i) { 6.0 } else { 0.5 }).collect();
        let run = |lim: bool, x: &[f32]| {
            let fp = FilterParams::new(Family::Svf, Resp::Lp, 20000.0, 0.0);
            let mut p = params(fp);
            p.limit = lim;
            let mut e = Engine::new(48000.0, p);
            let (mut l, mut r) = (x.to_vec(), x.to_vec());
            for (a, b) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
                e.process(a, b);
            }
            (l, e.gr_max)
        };
        let (y, gr) = run(true, &loud);
        assert!(y.iter().all(|v| v.abs() <= 1.0 + 1e-6), "over the ceiling");
        assert!(gr > 10.0, "gr {gr}");
        let quiet: Vec<f32> = loud.iter().map(|v| v.clamp(-0.5, 0.5)).collect();
        let (a, g0) = run(true, &quiet);
        let (b, _) = run(false, &quiet);
        assert_eq!(a, b);
        assert_eq!(g0, 0.0);
    }

    #[test]
    fn the_lfo_sweeps_the_cutoff_and_off_is_the_static_filter() {
        let x: Vec<f32> = (0..24000).map(|i| ((i as f32) * 0.7).sin() * 0.3).collect(); // a tone far above the cutoff
        let run = |on: bool| {
            let fp = FilterParams::new(Family::Svf, Resp::Lp, 500.0, 0.0);
            let mut p = params(fp);
            p.mods[0][0] = ModParams { on, hz: 4.0, depth_oct: 3.0, shape: 0, ..ModParams::default() };
            let mut e = Engine::new(48000.0, p);
            let (mut l, mut r) = (x.clone(), x.clone());
            for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                e.process(a, b);
            }
            l
        };
        let (off, on) = (run(false), run(true));
        let rms = |v: &[f32]| (v.iter().map(|a| a * a).sum::<f32>() / v.len() as f32).sqrt();
        // the 0.7 rad / sample tone (5.3 kHz) is attenuated by a 500 Hz low-pass; a cutoff swept up to 4 kHz lets it through
        let wins: Vec<f32> = on.chunks(2400).map(rms).collect();
        let (lo, hi) = (wins.iter().cloned().fold(f32::MAX, f32::min), wins.iter().cloned().fold(0.0f32, f32::max));
        assert!(hi > 4.0 * lo, "no sweep: {lo} {hi}");
        assert!(rms(&on) > 2.0 * rms(&off));
    }

    #[test]
    fn engine_with_a_static_cutoff_equals_the_filter() {
        let fp = FilterParams::new(Family::Svf, Resp::Lp, 800.0, 0.3).stage(Stage::Pre).drive(6.0);
        let x: Vec<f32> = (0..2048).map(|i| ((i as f32) * 0.11).sin() * 0.3).collect();
        let mut e = Engine::new(48000.0, params(fp));
        let (mut l, mut r) = (x.clone(), x.clone());
        e.process(&mut l, &mut r);
        let mut f = Filter::new(48000.0, fp);
        for (i, v) in x.iter().enumerate() {
            let want = f.tick(*v as f64) as f32;
            assert!((l[i] - want).abs() < 1e-6, "{i}");
        }
        assert_eq!(l, r);
    }

    fn run_engine(p: EngineParams, x: &[f32]) -> Vec<f32> {
        let mut e = Engine::new(48000.0, p);
        let (mut l, mut r) = (x.to_vec(), x.to_vec());
        for (a, b) in l.chunks_mut(96).zip(r.chunks_mut(96)) {
            e.process(a, b);
        }
        l
    }

    fn tone(n: usize) -> Vec<f32> {
        (0..n).map(|i| ((i as f32) * 0.07).sin() * 0.3 + ((i as f32) * 0.9).sin() * 0.2).collect()
    }

    #[test]
    fn series_is_the_cascade_of_the_two_filters_and_the_latencies_add() {
        let fa = FilterParams::new(Family::Svf, Resp::Lp, 800.0, 0.2);
        let fb = FilterParams::new(Family::Svf, Resp::Hp, 300.0, 0.2);
        let x = tone(4096);
        for route in [ROUTE_AB, ROUTE_BA] {
            let mut p = params(fa);
            p.fb = fb;
            p.route = route;
            assert_eq!(p.latency(), 0);
            let y = run_engine(p, &x);
            let (mut f1, mut f2) = if route == ROUTE_AB { (Filter::new(48000.0, fa), Filter::new(48000.0, fb)) } else { (Filter::new(48000.0, fb), Filter::new(48000.0, fa)) };
            for (i, v) in x.iter().enumerate() {
                let want = f2.tick(f1.tick(*v as f64)) as f32;
                assert!((y[i] - want).abs() < 1e-5, "route {route} @ {i}");
            }
        }
        // two oversampled scenes: the reported latency is the sum
        let mut p = params(FilterParams::new(Family::Ladder, Resp::Lp, 800.0, 0.2));
        p.fb = p.f;
        p.route = ROUTE_AB;
        assert_eq!(p.latency(), 48);
        assert_eq!(Engine::new(48000.0, p).latency(), 48);
    }

    #[test]
    fn a_scene_at_zero_wet_passes_the_signal_at_its_own_latency() {
        // A (no latency) then B (ladder, 24 samples) at 0 % wet: the output is A alone, 24 samples later
        let fa = FilterParams::new(Family::Svf, Resp::Lp, 900.0, 0.3);
        let fb = FilterParams::new(Family::Ladder, Resp::Lp, 300.0, 0.3);
        let x = tone(4096);
        let alone = run_engine(params(fa), &x);
        let mut p = params(fa);
        p.fb = fb;
        p.route = ROUTE_AB;
        p.wet_b = 0.0;
        let y = run_engine(p, &x);
        assert_eq!(p.latency(), 24);
        for i in 24..x.len() {
            assert!((y[i] - alone[i - 24]).abs() < 1e-5, "{i}");
        }
        // parallel with B at 0 %: the same
        p.route = ROUTE_PAR;
        let y = run_engine(p, &x);
        for i in 24..x.len() {
            assert!((y[i] - alone[i - 24]).abs() < 1e-5, "par {i}");
        }
    }

    #[test]
    fn parallel_adds_the_two_paths_aligned_and_a_complementary_pair_is_flat() {
        // LP + HP at the same cutoff and Q: the sum keeps the level (unlike one filter), whatever the path latencies
        let fa = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.0);
        let mut fb = FilterParams::new(Family::Ladder, Resp::Hp, 1000.0, 0.0);
        fb.slope = 12;
        let x = tone(8192);
        let mut p = params(fa);
        p.fb = fb;
        p.route = ROUTE_PAR;
        let y = run_engine(p, &x);
        // the same sum by hand: A delayed by the 24-sample gap
        let (mut f1, mut f2) = (Filter::new(48000.0, fa), Filter::new(48000.0, fb));
        let ya: Vec<f64> = x.iter().map(|v| f1.tick(*v as f64)).collect();
        let yb: Vec<f64> = x.iter().map(|v| f2.tick(*v as f64)).collect();
        for i in 24..x.len() {
            let want = (ya[i - 24] + yb[i]) as f32;
            assert!((y[i] - want).abs() < 1e-4, "{i}: {} {}", y[i], want);
        }
        // and 50 / 50 of one filter is that filter
        let mut q = params(fa);
        q.fb = fa;
        q.route = ROUTE_PAR;
        q.wet_a = 50.0;
        q.wet_b = 50.0;
        let a = run_engine(params(fa), &x);
        let b = run_engine(q, &x);
        for i in 0..x.len() {
            assert!((a[i] - b[i]).abs() < 1e-4, "{i}");
        }
    }
}
