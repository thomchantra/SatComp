//! The SatVerb engine (DSP stages D1 + D2):
//!
//! ```text
//! in -> PRE EQ -> [looper records] -> [sat PRE] -> pre-delay -> algo core (sat LOOP + IN-LOOP EQ inside) -> width
//!    -> [sat POST] -> wet HP / LP -> GATE / DUCK -> + dry (MIX) -> OUT GAIN
//! ```
//!
//! FREEZE: TAIL holds the core (FRZ DECAY = how much it still fades, FRZ FILTER = a high-pass in the loop); LOOP captures the
//! last window (FRZ RATE) and loops it in place of the dry, into the verb too; L>VRB feeds the loop to the verb only (the
//! dry gives way to it). The sat stage is SatGate's: scenes A / B, MORPH = resting blend, DEPTH pushes it from a follower
//! (TAIL = the wet, DRY = the input, DUCK = clean while the input plays), SPEED its time.

use crate::blocks::{coef, Line, LoopShaper};
use crate::cores::{Echo, Fdn, Grain, Knobs, Metal, Plate, Spring};
use crate::freeze::Looper;
use crate::{Algo, ALGOS};
use satcomp_dsp::biquad::{bq, hp, lp, Coef, IDENTITY};
use satcomp_dsp::eq::EqSection;
use satcomp_dsp::{EqStageParams, SatParams, Saturator};
use satdiff_dsp::follower::Follower;
use satgate_dsp::gate::{Detector, Gate};
pub use satgate_dsp::params::{DIV_BEATS, DIV_NAMES};

pub const FRZ_TAIL: u8 = 0;
pub const FRZ_LOOP: u8 = 1;
pub const FRZ_LOOP_VERB: u8 = 2;

pub const GATE_GATE: u8 = 0;
pub const GATE_DUCK: u8 = 1;
pub const SRC_DRY: u8 = 0;
pub const SRC_EXT: u8 = 1;
pub const SRC_MIDI: u8 = 2;

pub const STAGE_PRE: u8 = 0;
pub const STAGE_LOOP: u8 = 1;
pub const STAGE_POST: u8 = 2;

pub const MORPH_TAIL: u8 = 0;
pub const MORPH_DRY: u8 = 1;
pub const MORPH_DUCK: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VerbParams {
    pub algo: usize,
    /// delay time (DLY algos, GRAIN), ms (FREE)
    pub time_ms: f64,
    /// TIME SYNC: the delay is `time_div` (`DIV_NAMES`) at the host tempo
    pub time_sync: bool,
    pub time_div: usize,
    /// 0..1
    pub size: f64,
    /// 0..1.2: the decay (verbs: as a time, 0.2 s .. 30 s below 1), the repeats' gain (delays); past 1 = growth held by the shaper
    pub feedback: f64,
    pub diffusion: f64,
    /// 0 = bright .. 1 = dark (in-loop low-pass 20 kHz .. 250 Hz)
    pub damp: f64,
    /// 0 = mono wet .. 1 = full
    pub width: f64,
    pub pre_ms: f64,
    /// the algo's character cells, 0..1 (`AlgoInfo::cells` names them)
    pub c: [f64; 3],
    /// WOBBLE 0..1, its rate (Hz), shape (0 = smooth random, 1 = sine) and target (0 = lines, 1 = diffusers, 2 = both)
    pub wobble: f64,
    pub wob_rate: f64,
    pub wob_shape: u8,
    pub wob_target: u8,
    // FREEZE
    pub freeze: bool,
    pub frz_mode: u8,
    /// LOOP window, ms (FRZ RATE FREE); with `frz_sync` the window is `frz_div` at the host tempo
    pub frz_window_ms: f64,
    pub frz_sync: bool,
    pub frz_div: usize,
    /// 0..1
    pub frz_filter: f64,
    pub frz_decay: f64,
    // GATE / DUCK on the wet
    pub gate_on: bool,
    pub gate_mode: u8,
    pub gate_src: u8,
    pub gate_thresh_db: f64,
    pub gate_hyst_db: f64,
    pub gate_attack_ms: f64,
    pub gate_hold_ms: f64,
    pub gate_release_ms: f64,
    /// the closed (GATE) / ducked (DUCK) level, dB (-90 = silent)
    pub gate_range_db: f64,
    // EQ
    pub eq_on: bool,
    pub eq_pre: EqStageParams,
    pub eq_loop: EqStageParams,
    // SAT
    pub sat_on: bool,
    pub sat_stage: u8,
    pub sat_a: SatParams,
    pub sat_b: SatParams,
    /// 0..1
    pub sat_mix: f64,
    /// resting blend A -> B, push from the follower, its speed (all 0..1), what it follows
    pub morph: f64,
    pub morph_depth: f64,
    pub morph_speed: f64,
    pub morph_mode: u8,
    /// wet high-pass / low-pass (0 = off)
    pub hp_hz: f64,
    pub lp_hz: f64,
    /// 0 = dry .. 1 = wet (equal power)
    pub mix: f64,
    pub out_db: f64,
}

impl Default for VerbParams {
    fn default() -> Self {
        let sat = SatParams { shape: 1, drive: 30.0, asym: Some(100.0), steep: true, ..SatParams::default() };
        Self {
            algo: crate::HALL,
            time_ms: 380.0,
            time_sync: false,
            time_div: 9,
            size: 0.6,
            feedback: 0.7,
            diffusion: 0.8,
            damp: 0.4,
            width: 1.0,
            pre_ms: 12.0,
            c: [0.5, 0.5, 0.3],
            wobble: 0.3,
            wob_rate: 0.5,
            wob_shape: 0,
            wob_target: 0,
            freeze: false,
            frz_mode: FRZ_TAIL,
            frz_window_ms: 500.0,
            frz_sync: true,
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
            eq_on: false,
            eq_pre: EqStageParams::default(),
            eq_loop: EqStageParams::default(),
            sat_on: false,
            sat_stage: STAGE_LOOP,
            sat_a: sat,
            sat_b: SatParams { drive: 70.0, ..sat },
            sat_mix: 1.0,
            morph: 0.0,
            morph_depth: 0.0,
            morph_speed: 0.5,
            morph_mode: MORPH_TAIL,
            hp_hz: 0.0,
            lp_hz: 0.0,
            mix: 0.35,
            out_db: 0.0,
        }
    }
}

pub struct Engine {
    sr: f64,
    /// the params as set, and with the sync divisions resolved at `bpm`
    p_in: VerbParams,
    p: VerbParams,
    bpm: f64,
    k: Knobs,
    algo: usize,
    pending: Option<usize>,
    /// nothing has played since new / reset: an algo change takes effect at once
    fresh: bool,
    /// algo switch fade 0..1 and its step
    sw: f64,
    sw_step: f64,
    /// TAIL freeze 0..1
    frz: f64,
    frz_c: f64,
    looper: Looper,
    pre: [Line; 2],
    pre_d: f64,
    echo: Echo,
    fdn: Fdn,
    plate: Plate,
    grain: Grain,
    metal: Metal,
    spring: Spring,
    eq_pre: EqSection<5>,
    sat: Saturator,
    sat_b: Saturator,
    follow: Follower,
    /// morph target and its smoothed value, the last wet level (TAIL mode follows it)
    m_t: f64,
    m_s: f64,
    m_c: f64,
    wet_lvl: f64,
    det: Detector,
    gate: Gate,
    notes: u32,
    hpc: Coef,
    lpc: Coef,
    hps: [[f64; 2]; 2],
    lps: [[f64; 2]; 2],
    range: f64,
    dry_g: f64,
    wet_g: f64,
    out_g: f64,
    snap: bool,
    /// peaks since the host last read them (`take_peaks`): 0 the dry input, 1 the wet before GATE / DUCK, 2 after it, 3 the key
    pk: [f64; 4],
}

impl Engine {
    pub fn new(sr: f64) -> Self {
        let p = VerbParams::default();
        let mut e = Self {
            sr,
            p_in: p,
            p,
            bpm: 120.0,
            k: knobs(&p, sr),
            algo: p.algo,
            pending: None,
            fresh: true,
            sw: 1.0,
            sw_step: 1.0 / (0.01 * sr),
            frz: 0.0,
            frz_c: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            looper: Looper::new(sr),
            pre: [Line::new((0.52 * sr) as usize), Line::new((0.52 * sr) as usize)],
            pre_d: 2.0,
            echo: Echo::new(sr),
            fdn: Fdn::new(sr),
            plate: Plate::new(sr),
            grain: Grain::new(sr),
            metal: Metal::new(sr),
            spring: Spring::new(sr),
            eq_pre: EqSection::default(),
            sat: Saturator::new(),
            sat_b: Saturator::new(),
            follow: Follower::default(),
            m_t: 0.0,
            m_s: 0.0,
            m_c: 1.0,
            wet_lvl: 0.0,
            det: Detector::default(),
            gate: Gate::default(),
            notes: 0,
            hpc: IDENTITY,
            lpc: IDENTITY,
            hps: [[0.0; 2]; 2],
            lps: [[0.0; 2]; 2],
            range: 0.0,
            dry_g: 1.0,
            wet_g: 0.0,
            out_g: 1.0,
            snap: true,
            pk: [0.0; 4],
        };
        e.configure(p.algo);
        e.set(&p);
        e
    }

    /// The params in use (sync divisions resolved to ms at the host tempo).
    pub fn params(&self) -> &VerbParams {
        &self.p
    }

    /// The host tempo for TIME / FRZ RATE SYNC (re-derives on a change).
    pub fn set_tempo(&mut self, bpm: f64) {
        let bpm = bpm.clamp(20.0, 999.0);
        if (bpm - self.bpm).abs() > 1e-6 {
            self.bpm = bpm;
            if self.p_in.time_sync || self.p_in.frz_sync {
                let p = self.p_in;
                self.set(&p);
            }
        }
    }

    pub fn tempo(&self) -> f64 {
        self.bpm
    }

    /// The algo playing now (a switch fades out, swaps, fades in).
    pub fn algo(&self) -> usize {
        self.algo
    }

    /// The morph position 0..1 (A -> B), for the sat viz.
    pub fn morph_pos(&self) -> f64 {
        self.m_s
    }

    /// The gate envelope 0..1 (1 = open), for the GTE scope.
    pub fn gate_env(&self) -> f64 {
        self.gate.env
    }

    /// Peaks since the last call: the dry input, the wet before GATE / DUCK, the wet after it, the gate's key (meters, scope).
    pub fn take_peaks(&mut self) -> [f64; 4] {
        std::mem::take(&mut self.pk)
    }

    /// The LOOP freeze's level 0..1 (it ramps in and out).
    pub fn loop_level(&self) -> f64 {
        self.looper.level()
    }

    /// The TAIL freeze 0..1.
    pub fn tail_frozen(&self) -> f64 {
        self.frz
    }

    /// The LOOP freeze's position 0..1 while it plays.
    pub fn loop_pos(&self) -> Option<f64> {
        self.looper.playing()
    }

    pub fn reset(&mut self) {
        self.pre.iter_mut().for_each(|l| l.clear());
        self.echo.clear();
        self.fdn.clear();
        self.plate.clear();
        self.grain.clear();
        self.metal.clear();
        self.spring.clear();
        self.looper.clear();
        self.eq_pre.bank.clear();
        self.gate.reset();
        self.det.reset();
        self.hps = [[0.0; 2]; 2];
        self.lps = [[0.0; 2]; 2];
        self.frz = if self.p.freeze && self.p.frz_mode == FRZ_TAIL { 1.0 } else { 0.0 };
        self.notes = 0;
        self.fresh = true;
    }

    /// A MIDI note for SOURCE MIDI (the gate is open while any note is held).
    pub fn note(&mut self, on: bool) {
        self.notes = if on { self.notes + 1 } else { self.notes.saturating_sub(1) };
    }

    /// Every held note released (a stopped transport never leaves the gate held open).
    pub fn notes_off(&mut self) {
        self.notes = 0;
    }

    fn configure(&mut self, algo: usize) {
        match ALGOS[algo].core {
            Algo::Echo(m) => self.echo.mode = m,
            Algo::Fdn(m) => self.fdn.kind = m,
            _ => {}
        }
        match ALGOS[algo].core {
            Algo::Echo(_) => self.echo.clear(),
            Algo::Fdn(_) => self.fdn.clear(),
            Algo::Plate => self.plate.clear(),
            Algo::Grain => self.grain.clear(),
            Algo::Metal => self.metal.clear(),
            Algo::Spring => self.spring.clear(),
        }
    }

    pub fn set(&mut self, p: &VerbParams) {
        self.p_in = *p;
        let mut q = *p;
        let beat_ms = 60000.0 / self.bpm;
        if q.time_sync {
            q.time_ms = DIV_BEATS[q.time_div.min(DIV_BEATS.len() - 1)] * beat_ms;
        }
        if q.frz_sync {
            q.frz_window_ms = DIV_BEATS[q.frz_div.min(DIV_BEATS.len() - 1)] * beat_ms;
        }
        let p = &q;
        let sr = self.sr;
        let algo = p.algo.min(ALGOS.len() - 1);
        if algo != self.algo && self.pending != Some(algo) {
            if self.fresh {
                self.algo = algo;
                self.pending = None;
                self.configure(algo);
            } else {
                self.pending = Some(algo);
            }
        }
        self.p = *p;
        let m = self.k.m;
        self.k = knobs(p, sr);
        self.k.m = m;
        self.fdn.set(&self.k);
        self.plate.set(&self.k);
        self.pre_d = (p.pre_ms.clamp(0.0, 500.0) * 0.001 * sr).max(2.0);
        self.hpc = if p.hp_hz > 0.0 { hp(p.hp_hz, 0.707, sr) } else { IDENTITY };
        self.lpc = if p.lp_hz > 0.0 { lp(p.lp_hz, 0.707, sr) } else { IDENTITY };
        let mx = p.mix.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
        self.dry_g = mx.cos();
        self.wet_g = mx.sin();
        self.out_g = 10f64.powf(p.out_db / 20.0);
        // EQ
        self.eq_pre.derive(&p.eq_pre, p.eq_on, sr, self.snap);
        for eq in [&mut self.echo.eq, &mut self.fdn.eq, &mut self.plate.eq, &mut self.grain.eq, &mut self.metal.eq, &mut self.spring.eq] {
            eq.derive(&p.eq_loop, p.eq_on, sr, self.snap);
        }
        // sat PRE / POST scenes (the LOOP stage uses their shapes and drives level-neutral, in `knobs`)
        for (s, sp) in [(&mut self.sat, &p.sat_a), (&mut self.sat_b, &p.sat_b)] {
            s.set_dc_comp(true);
            s.derive(&SatParams { mix: 100.0, ..*sp }, sr, self.snap, true);
        }
        self.follow.set_speed(p.morph_speed, sr);
        let slow = 1.0 - p.morph_speed.clamp(0.0, 1.0);
        self.m_c = 1.0 - (-1.0 / ((0.0005 + slow * slow * 0.3) * sr)).exp();
        // gate
        self.det.set(5.0, sr);
        self.gate.set(p.gate_thresh_db, p.gate_hyst_db, p.gate_attack_ms, p.gate_hold_ms, p.gate_release_ms, sr);
        self.range = if p.gate_range_db <= -89.0 { 0.0 } else { 10f64.powf(p.gate_range_db.min(0.0) / 20.0) };
        self.snap = false;
    }

    /// Per host block, before its samples (the EQ and the saturators prepare their smoothing).
    pub fn begin_block(&mut self, n: usize) {
        self.eq_pre.begin_block(n);
        for eq in [&mut self.echo.eq, &mut self.fdn.eq, &mut self.plate.eq, &mut self.grain.eq, &mut self.metal.eq, &mut self.spring.eq] {
            eq.begin(n);
        }
        self.sat.begin_block();
        self.sat_b.begin_block();
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.tick_key(x, None)
    }

    #[inline]
    fn sat_blend(&mut self, x: [f64; 2], m: f64) -> [f64; 2] {
        let a = self.sat.tick(x, true);
        let s = if m > 1e-5 {
            let b = self.sat_b.tick(x, true);
            [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]
        } else {
            a
        };
        let w = self.p.sat_mix.clamp(0.0, 1.0);
        [x[0] + (s[0] - x[0]) * w, x[1] + (s[1] - x[1]) * w]
    }

    /// One sample; `key` = the external sidechain (SOURCE EXT).
    #[inline]
    pub fn tick_key(&mut self, x: [f64; 2], key: Option<[f64; 2]>) -> [f64; 2] {
        self.fresh = false;
        // algo switch: fade the wet out, swap and clear, fade back in
        if let Some(next) = self.pending {
            self.sw -= self.sw_step;
            if self.sw <= 0.0 {
                self.sw = 0.0;
                self.algo = next;
                self.pending = None;
                self.configure(next);
                let k = self.k;
                self.fdn.set(&k);
                self.plate.set(&k);
                self.spring.set(&k);
            }
        } else if self.sw < 1.0 {
            self.sw = (self.sw + self.sw_step).min(1.0);
        }
        let (freeze, mode) = (self.p.freeze, self.p.frz_mode);
        let target = if freeze && mode == FRZ_TAIL { 1.0 } else { 0.0 };
        self.frz += (target - self.frz) * self.frz_c;
        if (self.frz - target).abs() < 1e-6 {
            self.frz = target;
        }
        // PRE EQ, the looper
        let v = self.eq_pre.tick(x);
        let lo = self.looper.tick(v, freeze && mode != FRZ_TAIL, self.p.frz_window_ms, self.p.frz_filter, self.p.frz_decay);
        let lg = self.looper.level();
        let (dry, mut vin) = match mode {
            FRZ_LOOP => ([x[0] * (1.0 - lg) + lo[0], x[1] * (1.0 - lg) + lo[1]], [v[0] * (1.0 - lg) + lo[0], v[1] * (1.0 - lg) + lo[1]]),
            FRZ_LOOP_VERB => ([x[0] * (1.0 - lg), x[1] * (1.0 - lg)], [v[0] * (1.0 - lg) + lo[0], v[1] * (1.0 - lg) + lo[1]]),
            _ => (x, v),
        };
        // the morph: resting blend + DEPTH x the follower
        let p = &self.p;
        let (sat_on, stage) = (p.sat_on, p.sat_stage);
        if sat_on {
            let lvl = match p.morph_mode {
                MORPH_TAIL => self.wet_lvl,
                _ => x[0].abs().max(x[1].abs()),
            };
            let u = Follower::to_unit(self.follow.step(lvl));
            let u = if p.morph_mode == MORPH_DUCK { 1.0 - u } else { u };
            self.m_t = (p.morph + p.morph_depth * u).clamp(0.0, 1.0);
            self.m_s += (self.m_t - self.m_s) * self.m_c;
        }
        self.k.m = if sat_on && stage == STAGE_LOOP { self.m_s } else { 0.0 };
        if sat_on && stage == STAGE_PRE {
            vin = self.sat_blend(vin, self.m_s);
        }
        let mut u = [0.0; 2];
        for c in 0..2 {
            u[c] = self.pre[c].read(self.pre_d);
            self.pre[c].push(vin[c]);
        }
        let k = &self.k;
        let frz = self.frz;
        let w = match ALGOS[self.algo].core {
            Algo::Echo(_) => self.echo.tick(u, k, frz),
            Algo::Fdn(_) => self.fdn.tick(u, k, frz),
            Algo::Plate => self.plate.tick(u, k, frz),
            Algo::Grain => self.grain.tick(u, k, frz),
            Algo::Metal => self.metal.tick(u, k, frz),
            Algo::Spring => self.spring.tick(u, k, frz),
        };
        // width (mid / side), sat POST, wet filters
        let (m, s) = (0.5 * (w[0] + w[1]), 0.5 * (w[0] - w[1]) * self.p.width.clamp(0.0, 1.0));
        let mut wet = [m + s, m - s];
        if sat_on && stage == STAGE_POST {
            wet = self.sat_blend(wet, self.m_s);
        }
        let g = self.wet_g * self.sw * ALGOS[self.algo].gain;
        for c in 0..2 {
            let v = bq(&mut self.hps[c], &self.hpc, wet[c]);
            wet[c] = bq(&mut self.lps[c], &self.lpc, v) * g;
        }
        let wl = wet[0].abs().max(wet[1].abs());
        self.wet_lvl = wl / self.wet_g.max(1e-3);
        self.pk[0] = self.pk[0].max(x[0].abs().max(x[1].abs()));
        self.pk[1] = self.pk[1].max(wl);
        // GATE / DUCK on the wet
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
            wet = [wet[0] * gg, wet[1] * gg];
        }
        self.pk[2] = self.pk[2].max(wet[0].abs().max(wet[1].abs()));
        [(dry[0] * self.dry_g + wet[0]) * self.out_g, (dry[1] * self.dry_g + wet[1]) * self.out_g]
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.begin_block(l.len());
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            let y = self.tick([*a as f64, *b as f64]);
            *a = y[0] as f32;
            *b = y[1] as f32;
        }
    }

    /// `process` with an external sidechain (SOURCE EXT).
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

fn knobs(p: &VerbParams, sr: f64) -> Knobs {
    let wob = p.wobble.clamp(0.0, 1.0);
    let rt = 0.2 * 150f64.powf(p.feedback.clamp(0.0, 1.0));
    let mut c = p.c;
    c.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
    let in_loop = p.sat_on && p.sat_stage == STAGE_LOOP;
    let (sh, sh_b) = if in_loop {
        (LoopShaper::new(p.sat_a.shape, p.sat_a.drive * 0.01), LoopShaper::new(p.sat_b.shape, p.sat_b.drive * 0.01))
    } else {
        (LoopShaper::default(), LoopShaper::default())
    };
    let f = p.frz_filter.clamp(0.0, 1.0);
    Knobs {
        sr,
        time: (p.time_ms.clamp(1.0, 4000.0) * 0.001 * sr).max(2.0),
        size: p.size.clamp(0.0, 1.0),
        fb: p.feedback.clamp(0.0, 1.2),
        rt,
        diff: p.diffusion.clamp(0.0, 1.0),
        damp_a: coef(20000.0 * 0.0125f64.powf(p.damp.clamp(0.0, 1.0)), sr),
        hp_a: coef(40.0, sr),
        c,
        wob: wob * wob * 0.003 * sr,
        wob_inc: p.wob_rate.clamp(0.01, 20.0) / sr,
        wob_rnd: if p.wob_shape == 1 { 0.0 } else { 1.0 },
        wob_lines: p.wob_target != 1,
        wob_diff: p.wob_target >= 1,
        sh,
        sh_b,
        m: 0.0,
        sh_mix: if in_loop { p.sat_mix.clamp(0.0, 1.0) } else { 1.0 },
        q: 0.0,
        // FRZ DECAY 0 still fades a frozen tail slowly (2 % per pass), 100 % holds it
        frz_tg: 1.0 - (1.0 - p.frz_decay.clamp(0.0, 1.0)) * 0.02,
        frz_hp: if f > 0.0 { coef(200.0 + 3000.0 * f, sr) * f } else { 0.0 },
        slew: 1.0 - (-1.0 / (0.08 * sr)).exp(),
    }
}
