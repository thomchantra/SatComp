//! The D4 engine (spec 19): three modules in any order, then the output column.
//!
//! ```text
//! in -> [looper: LOOP / L>VRB] -> slot 1 -> slot 2 -> slot 3 -> slot 4 -> MIX with the dry -> OUT GAIN
//! ```
//!
//! ROUTING is a permutation of DLY / RVB / TXT / GTE (spec 20.7), serial only (each module has its own MIX). GATE / DUCK at
//! the end acts on the whole chain (the classic gated tail); before a module it gates what feeds it, and that module rings
//! out on its own. A module off is skipped after a
//! 10 ms fade (and cleared, so it starts clean when it comes back). Global MIX is a linear crossfade between the dry and the
//! chain's output (the chain output already carries each module's own dry share, so with every module off MIX changes
//! nothing). FREEZE: TAIL holds every module's loop and fades the dry out (18.1); LOOP / L>VRB as in pass 1. CLEAR (a
//! momentary button, `clear`): fade the wet out, wipe every line, buffer and capture, fade back in.

use crate::delay::{DelayModule, DelayParams};
use crate::freeze::Looper;
use crate::blocks::coef;
use crate::module::Ctx;
use crate::reverb::{ReverbModule, ReverbParams};
use crate::texture::{TextureModule, TextureParams};
use satgate_dsp::gate::{Detector, Gate};
use satgate_dsp::params::DIV_BEATS;

pub const DLY: u8 = 0;
pub const RVB: u8 = 1;
pub const TXT: u8 = 2;
pub const GTE: u8 = 3;
pub const MODULE_NAMES: [&str; 4] = ["DLY", "RVB", "TXT", "GTE"];

pub const FRZ_TAIL: u8 = 0;
pub const FRZ_LOOP: u8 = 1;
pub const FRZ_LOOP_VERB: u8 = 2;
pub const GATE_GATE: u8 = 0;
pub const GATE_DUCK: u8 = 1;
pub const SRC_DRY: u8 = 0;
pub const SRC_EXT: u8 = 1;
pub const SRC_MIDI: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainParams {
    /// slot ids in signal order (a permutation of DLY, RVB, TXT, GTE)
    pub order: [u8; 4],
    pub delay: DelayParams,
    pub reverb: ReverbParams,
    pub texture: TextureParams,
    /// OS for every sat stage: 0 off, 1 x2, 2 x4
    pub os: i32,
    pub freeze: bool,
    pub frz_mode: u8,
    pub frz_sync: bool,
    pub frz_window_ms: f64,
    pub frz_div: usize,
    pub frz_filter: f64,
    pub frz_decay: f64,
    pub gate_on: bool,
    pub gate_mode: u8,
    pub gate_src: u8,
    pub gate_thresh_db: f64,
    pub gate_hyst_db: f64,
    pub gate_attack_ms: f64,
    pub gate_hold_ms: f64,
    pub gate_release_ms: f64,
    pub gate_range_db: f64,
    /// MIDI source filter: note (-1 = any) and channel (0 = any, 1..16)
    pub gate_note: i32,
    pub gate_channel: u8,
    pub mix: f64,
    pub out_db: f64,
}

impl Default for ChainParams {
    fn default() -> Self {
        Self {
            order: [DLY, RVB, TXT, GTE],
            delay: DelayParams::default(),
            reverb: ReverbParams::default(),
            texture: TextureParams::default(),
            os: 0,
            freeze: false,
            frz_mode: FRZ_TAIL,
            frz_sync: true,
            frz_window_ms: 500.0,
            frz_div: 9,
            frz_filter: 0.0,
            frz_decay: 1.0,
            gate_on: false,
            gate_mode: GATE_GATE,
            gate_src: SRC_DRY,
            gate_thresh_db: -30.0,
            gate_hyst_db: 3.0,
            gate_attack_ms: 1.0,
            gate_hold_ms: 120.0,
            gate_release_ms: 80.0,
            gate_range_db: -90.0,
            gate_note: -1,
            gate_channel: 0,
            mix: 0.35,
            out_db: 0.0,
        }
    }
}

/// A valid routing (anything else falls back to DLY > RVB > TXT > GTE).
pub fn valid_order(o: [u8; 4]) -> [u8; 4] {
    let mut seen = [false; 4];
    for &m in &o {
        if m > 3 || seen[m as usize] {
            return [DLY, RVB, TXT, GTE];
        }
        seen[m as usize] = true;
    }
    o
}

pub struct Chain {
    ctx: Ctx,
    p_in: ChainParams,
    p: ChainParams,
    pub delay: DelayModule,
    pub reverb: ReverbModule,
    pub texture: TextureModule,
    /// module on / off fades and their step
    fade: [f64; 3],
    fade_step: f64,
    frz: f64,
    frz_c: f64,
    looper: Looper,
    det: Detector,
    gate: Gate,
    notes: u32,
    range: f64,
    out_g: f64,
    /// CLEAR: 0 idle, 1 fading out, 2 fading in; its gain
    clr: u8,
    clr_g: f64,
    /// peaks since the editor last read them: the input, the signal into GATE / DUCK, out of it, the gate's key
    pk: [f64; 4],
    /// output correlation (leaky sums of L*R, L*L, R*R)
    cs: [f64; 3],
    cs_c: f64,
    snap: bool,
}

impl Chain {
    pub fn new(sr: f64) -> Self {
        let p = ChainParams::default();
        let mut c = Self {
            ctx: Ctx::new(sr),
            p_in: p,
            p,
            delay: DelayModule::new(sr),
            reverb: ReverbModule::new(sr),
            texture: TextureModule::new(sr),
            fade: [0.0; 3],
            fade_step: 1.0 / (0.01 * sr),
            frz: 0.0,
            frz_c: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            looper: Looper::new(sr),
            det: Detector::default(),
            gate: Gate::default(),
            notes: 0,
            range: 0.0,
            out_g: 1.0,
            clr: 0,
            clr_g: 1.0,
            pk: [0.0; 4],
            cs: [0.0; 3],
            cs_c: 1.0 - (-1.0 / (0.3 * sr)).exp(),
            snap: true,
        };
        c.set(&p);
        c.fade = [p.delay.on, p.reverb.on, p.texture.on].map(|o| if o { 1.0 } else { 0.0 });
        c
    }

    pub fn params(&self) -> &ChainParams {
        &self.p
    }

    pub fn set_tempo(&mut self, bpm: f64) {
        let bpm = bpm.clamp(20.0, 999.0);
        if (bpm - self.ctx.bpm).abs() > 1e-6 {
            self.ctx.bpm = bpm;
            let p = self.p_in;
            self.set(&p);
        }
    }

    pub fn set(&mut self, p: &ChainParams) {
        self.p_in = *p;
        let mut q = *p;
        q.order = valid_order(p.order);
        if q.frz_sync {
            q.frz_window_ms = DIV_BEATS[q.frz_div.min(DIV_BEATS.len() - 1)] * 60000.0 / self.ctx.bpm;
        }
        let sr = self.ctx.sr;
        let f = q.frz_filter.clamp(0.0, 1.0);
        self.ctx.os = q.os.clamp(0, 2);
        // FRZ DECAY 0 still fades a frozen tail slowly (2 % a pass), 100 % holds it
        self.ctx.frz_tg = 1.0 - (1.0 - q.frz_decay.clamp(0.0, 1.0)) * 0.02;
        self.ctx.frz_hp = if f > 0.0 { coef(200.0 + 3000.0 * f, sr) * f } else { 0.0 };
        let snap = self.snap;
        let ctx = self.ctx;
        self.delay.set(&q.delay, &ctx, snap);
        self.reverb.set(&q.reverb, &ctx, snap);
        self.texture.set(&q.texture, &ctx, snap);
        self.det.set(5.0, sr);
        self.gate.set(q.gate_thresh_db, q.gate_hyst_db, q.gate_attack_ms, q.gate_hold_ms, q.gate_release_ms, sr);
        self.range = if q.gate_range_db <= -89.0 { 0.0 } else { 10f64.powf(q.gate_range_db.min(0.0) / 20.0) };
        self.out_g = 10f64.powf(q.out_db / 20.0);
        self.p = q;
        self.snap = false;
    }

    /// CLEAR (the panic button): fade the wet out, wipe everything, fade back in.
    pub fn clear(&mut self) {
        self.clr = 1;
    }

    fn wipe(&mut self) {
        self.delay.clear();
        self.reverb.clear();
        self.texture.clear();
        self.looper.clear();
    }

    pub fn reset(&mut self) {
        self.wipe();
        self.gate.reset();
        self.det.reset();
        self.notes = 0;
        self.frz = if self.p.freeze && self.p.frz_mode == FRZ_TAIL { 1.0 } else { 0.0 };
        self.clr = 0;
        self.clr_g = 1.0;
    }

    /// A MIDI note for SOURCE MIDI, filtered by the gate's NOTE / CH.
    pub fn note(&mut self, on: bool, note: u8, channel: u8) {
        let p = &self.p;
        if (p.gate_note >= 0 && p.gate_note != note as i32) || (p.gate_channel > 0 && p.gate_channel != channel) {
            return;
        }
        self.notes = if on { self.notes + 1 } else { self.notes.saturating_sub(1) };
    }

    pub fn notes_off(&mut self) {
        self.notes = 0;
    }

    pub fn take_peaks(&mut self) -> [f64; 4] {
        std::mem::take(&mut self.pk)
    }

    /// Each module's output peaks per side since the last call, in DLY, RVB, TXT order (their meters).
    pub fn take_module_peaks(&mut self) -> [[f64; 2]; 3] {
        [self.delay.opk.take(), self.reverb.opk.take(), self.texture.opk.take()]
    }

    /// The output's L / R correlation, -1..1 (the correlation meter).
    pub fn correlation(&self) -> f64 {
        let d = (self.cs[1] * self.cs[2]).sqrt();
        if d > 1e-12 {
            (self.cs[0] / d).clamp(-1.0, 1.0)
        } else {
            1.0
        }
    }

    /// The gate envelope 0..1 (1 = open), for the GATE page's scope.
    pub fn gate_env(&self) -> f64 {
        self.gate.env
    }

    /// The host tempo the SYNC times follow, BPM.
    pub fn tempo(&self) -> f64 {
        self.ctx.bpm
    }

    pub fn tail_frozen(&self) -> f64 {
        self.frz
    }

    pub fn loop_level(&self) -> f64 {
        self.looper.level()
    }

    pub fn loop_pos(&self) -> Option<f64> {
        self.looper.playing()
    }

    /// Each module's on / off fade 0..1, in DLY, RVB, TXT order (the router chips).
    pub fn activity(&self) -> [f64; 3] {
        self.fade
    }

    pub fn begin_block(&mut self, _n: usize) {
        self.delay.begin_block();
        self.reverb.begin_block();
        self.texture.begin_block();
    }

    #[inline]
    fn module(&mut self, id: u8, x: [f64; 2], frz: f64) -> [f64; 2] {
        let on = match id {
            DLY => self.p.delay.on,
            RVB => self.p.reverb.on,
            _ => self.p.texture.on,
        };
        let i = id as usize;
        let f = &mut self.fade[i];
        if on {
            *f = (*f + self.fade_step).min(1.0);
        } else if *f > 0.0 {
            *f = (*f - self.fade_step).max(0.0);
            if *f == 0.0 {
                match id {
                    DLY => self.delay.clear(),
                    RVB => self.reverb.clear(),
                    _ => self.texture.clear(),
                }
                return x;
            }
        } else {
            return x;
        }
        let g = self.fade[i];
        let y = match id {
            DLY => self.delay.tick(x, frz),
            RVB => self.reverb.tick(x, frz),
            _ => self.texture.tick(x, frz),
        };
        if g >= 1.0 {
            y
        } else {
            [x[0] + (y[0] - x[0]) * g, x[1] + (y[1] - x[1]) * g]
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.tick_key(x, None)
    }

    /// GATE / DUCK on `v` (its slot), keyed by the input `x` or `key`.
    #[inline]
    fn gate_slot(&mut self, v: [f64; 2], x: [f64; 2], key: Option<[f64; 2]>) -> [f64; 2] {
        self.pk[1] = self.pk[1].max(v[0].abs().max(v[1].abs()));
        let mut w = v;
        if self.p.gate_on {
            let env = match self.p.gate_src {
                SRC_MIDI => self.gate.step_held(self.notes > 0),
                src => {
                    let kx = if src == SRC_EXT { key.unwrap_or([0.0; 2]) } else { x };
                    let lvl = self.det.step(kx[0].abs().max(kx[1].abs()));
                    self.pk[3] = self.pk[3].max(lvl);
                    self.gate.step_level(lvl)
                }
            };
            let gg = if self.p.gate_mode == GATE_DUCK { 1.0 - (1.0 - self.range) * env } else { self.range + (1.0 - self.range) * env };
            w = [v[0] * gg, v[1] * gg];
        }
        self.pk[2] = self.pk[2].max(w[0].abs().max(w[1].abs()));
        w
    }

    /// One sample; `key` = the external sidechain (SOURCE EXT).
    #[inline]
    pub fn tick_key(&mut self, x: [f64; 2], key: Option<[f64; 2]>) -> [f64; 2] {
        // CLEAR
        match self.clr {
            1 => {
                self.clr_g -= self.fade_step;
                if self.clr_g <= 0.0 {
                    self.clr_g = 0.0;
                    self.wipe();
                    self.clr = 2;
                }
            }
            2 => {
                self.clr_g += self.fade_step;
                if self.clr_g >= 1.0 {
                    self.clr_g = 1.0;
                    self.clr = 0;
                }
            }
            _ => {}
        }
        let (freeze, mode) = (self.p.freeze, self.p.frz_mode);
        let target = if freeze && mode == FRZ_TAIL { 1.0 } else { 0.0 };
        self.frz += (target - self.frz) * self.frz_c;
        if (self.frz - target).abs() < 1e-6 {
            self.frz = target;
        }
        let lo = self.looper.tick(x, freeze && mode != FRZ_TAIL, self.p.frz_window_ms, self.p.frz_filter, self.p.frz_decay);
        let lg = self.looper.level();
        let (dry, vin) = match mode {
            FRZ_LOOP => {
                let d = [x[0] * (1.0 - lg) + lo[0], x[1] * (1.0 - lg) + lo[1]];
                (d, d)
            }
            FRZ_LOOP_VERB => ([x[0] * (1.0 - lg), x[1] * (1.0 - lg)], [x[0] * (1.0 - lg) + lo[0], x[1] * (1.0 - lg) + lo[1]]),
            // TAIL: only the frozen tail is heard: the dry fades out with the freeze, and so does the live input into the
            // chain (else it would still pass through the modules' own dry shares)
            _ => {
                let d = [x[0] * (1.0 - self.frz), x[1] * (1.0 - self.frz)];
                (d, d)
            }
        };
        let frz = self.frz;
        let order = self.p.order;
        self.pk[0] = self.pk[0].max(x[0].abs().max(x[1].abs()));
        let mut v = vin;
        for id in order {
            v = if id == GTE { self.gate_slot(v, x, key) } else { self.module(id, v, frz) };
        }
        // the chain's own dry share counts as wet here (MIX crossfades dry against the whole chain)
        let wet = [v[0] * self.clr_g, v[1] * self.clr_g];
        let m = self.p.mix.clamp(0.0, 1.0);
        let y = [(dry[0] * (1.0 - m) + wet[0] * m) * self.out_g, (dry[1] * (1.0 - m) + wet[1] * m) * self.out_g];
        let c = self.cs_c;
        self.cs[0] += (y[0] * y[1] - self.cs[0]) * c;
        self.cs[1] += (y[0] * y[0] - self.cs[1]) * c;
        self.cs[2] += (y[1] * y[1] - self.cs[2]) * c;
        y
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.begin_block(l.len());
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            let y = self.tick([*a as f64, *b as f64]);
            *a = y[0] as f32;
            *b = y[1] as f32;
        }
    }

    pub fn process_key(&mut self, l: &mut [f32], r: &mut [f32], kl: &[f32], kr: &[f32]) {
        self.begin_block(l.len());
        for i in 0..l.len() {
            let k = [kl.get(i).copied().unwrap_or(0.0) as f64, kr.get(i).copied().unwrap_or(0.0) as f64];
            let y = self.tick_key([l[i] as f64, r[i] as f64], Some(k));
            l[i] = y[0] as f32;
            r[i] = y[1] as f32;
        }
    }
}
