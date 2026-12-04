//! The SatVerb engine, DSP stage D1: pre-delay -> the algo core (loop shaper inside) -> width -> wet HP / LP -> mix ->
//! out gain, with the TAIL freeze. Stage D2 adds the LOOP / LOOP>VERB freezes, GATE / DUCK, the PRE / IN-LOOP EQ and the sat
//! stage with scenes.

use crate::blocks::{coef, Line, LoopShaper};
use crate::cores::{Echo, Fdn, Grain, Knobs, Metal, Plate, Spring};
use crate::{Algo, ALGOS};
use satcomp_dsp::biquad::{bq, hp, lp, Coef, IDENTITY};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VerbParams {
    pub algo: usize,
    /// delay time (DLY algos, GRAIN), ms
    pub time_ms: f64,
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
    /// the algo's character cells, 0..1 (`Algo::cells` names them)
    pub c: [f64; 3],
    /// WOBBLE 0..1, its rate (Hz), shape (0 = smooth random, 1 = sine) and target (0 = lines, 1 = diffusers, 2 = both)
    pub wobble: f64,
    pub wob_rate: f64,
    pub wob_shape: u8,
    pub wob_target: u8,
    /// the shaper inside the loop: drive 0..1 and the family shaper index (default Soft)
    pub loop_drive: f64,
    pub loop_shape: i32,
    pub freeze: bool,
    /// wet high-pass / low-pass (0 = off)
    pub hp_hz: f64,
    pub lp_hz: f64,
    /// 0 = dry .. 1 = wet (equal power)
    pub mix: f64,
    pub out_db: f64,
}

impl Default for VerbParams {
    fn default() -> Self {
        Self {
            algo: crate::HALL,
            time_ms: 380.0,
            size: 0.6,
            feedback: 0.7,
            diffusion: 0.8,
            damp: 0.4,
            width: 1.0,
            pre_ms: 12.0,
            c: ALGOS[crate::HALL].defaults,
            wobble: 0.3,
            wob_rate: 0.5,
            wob_shape: 0,
            wob_target: 0,
            loop_drive: 0.0,
            loop_shape: 1,
            freeze: false,
            hp_hz: 0.0,
            lp_hz: 0.0,
            mix: 0.35,
            out_db: 0.0,
        }
    }
}

pub struct Engine {
    sr: f64,
    p: VerbParams,
    k: Knobs,
    algo: usize,
    pending: Option<usize>,
    /// nothing has played since new / reset: an algo change takes effect at once
    fresh: bool,
    /// algo switch fade 0..1 and its step
    sw: f64,
    sw_step: f64,
    frz: f64,
    frz_c: f64,
    pre: [Line; 2],
    pre_d: f64,
    echo: Echo,
    fdn: Fdn,
    plate: Plate,
    grain: Grain,
    metal: Metal,
    spring: Spring,
    hpc: Coef,
    lpc: Coef,
    hps: [[f64; 2]; 2],
    lps: [[f64; 2]; 2],
    dry_g: f64,
    wet_g: f64,
    out_g: f64,
}

impl Engine {
    pub fn new(sr: f64) -> Self {
        let p = VerbParams::default();
        let mut e = Self {
            sr,
            p,
            k: knobs(&p, sr),
            algo: p.algo,
            pending: None,
            fresh: true,
            sw: 1.0,
            sw_step: 1.0 / (0.01 * sr),
            frz: 0.0,
            frz_c: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            pre: [Line::new((0.52 * sr) as usize), Line::new((0.52 * sr) as usize)],
            pre_d: 2.0,
            echo: Echo::new(sr),
            fdn: Fdn::new(sr),
            plate: Plate::new(sr),
            grain: Grain::new(sr),
            metal: Metal::new(sr),
            spring: Spring::new(sr),
            hpc: IDENTITY,
            lpc: IDENTITY,
            hps: [[0.0; 2]; 2],
            lps: [[0.0; 2]; 2],
            dry_g: 1.0,
            wet_g: 0.0,
            out_g: 1.0,
        };
        e.configure(p.algo);
        e.set(&p);
        e
    }

    pub fn params(&self) -> &VerbParams {
        &self.p
    }

    /// The algo playing now (a switch fades out, swaps, fades in).
    pub fn algo(&self) -> usize {
        self.algo
    }

    pub fn reset(&mut self) {
        self.pre.iter_mut().for_each(|l| l.clear());
        self.echo.clear();
        self.fdn.clear();
        self.plate.clear();
        self.grain.clear();
        self.metal.clear();
        self.spring.clear();
        self.hps = [[0.0; 2]; 2];
        self.lps = [[0.0; 2]; 2];
        self.frz = if self.p.freeze { 1.0 } else { 0.0 };
        self.fresh = true;
    }

    fn configure(&mut self, algo: usize) {
        match ALGOS[algo].core {
            Algo::Echo(m) => self.echo.mode = m,
            Algo::Fdn(m) => self.fdn.kind = m,
            _ => {}
        }
        self.clear_core(algo);
    }

    fn clear_core(&mut self, algo: usize) {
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
        self.k = knobs(p, self.sr);
        self.fdn.set(&self.k);
        self.plate.set(&self.k);
        self.pre_d = (p.pre_ms.clamp(0.0, 500.0) * 0.001 * self.sr).max(2.0);
        self.hpc = if p.hp_hz > 0.0 { hp(p.hp_hz, 0.707, self.sr) } else { IDENTITY };
        self.lpc = if p.lp_hz > 0.0 { lp(p.lp_hz, 0.707, self.sr) } else { IDENTITY };
        let m = p.mix.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
        self.dry_g = m.cos();
        self.wet_g = m.sin();
        self.out_g = 10f64.powf(p.out_db / 20.0);
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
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
            }
        } else if self.sw < 1.0 {
            self.sw = (self.sw + self.sw_step).min(1.0);
        }
        let target = if self.p.freeze { 1.0 } else { 0.0 };
        self.frz += (target - self.frz) * self.frz_c;
        if (self.frz - target).abs() < 1e-6 {
            self.frz = target;
        }
        let mut u = [0.0; 2];
        for c in 0..2 {
            u[c] = self.pre[c].read(self.pre_d);
            self.pre[c].push(x[c]);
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
        // width (mid / side), wet filters
        let (m, s) = (0.5 * (w[0] + w[1]), 0.5 * (w[0] - w[1]) * self.p.width.clamp(0.0, 1.0));
        let mut wet = [m + s, m - s];
        let g = self.wet_g * self.sw * ALGOS[self.algo].gain;
        for c in 0..2 {
            let v = bq(&mut self.hps[c], &self.hpc, wet[c]);
            wet[c] = bq(&mut self.lps[c], &self.lpc, v) * g;
        }
        [(x[0] * self.dry_g + wet[0]) * self.out_g, (x[1] * self.dry_g + wet[1]) * self.out_g]
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            let y = self.tick([*a as f64, *b as f64]);
            *a = y[0] as f32;
            *b = y[1] as f32;
        }
    }
}

fn knobs(p: &VerbParams, sr: f64) -> Knobs {
    let wob = p.wobble.clamp(0.0, 1.0);
    let rt = 0.2 * 150f64.powf(p.feedback.clamp(0.0, 1.0));
    let mut c = p.c;
    c.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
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
        wob_sine: p.wob_shape == 1,
        wob_lines: p.wob_target != 1,
        wob_diff: p.wob_target >= 1,
        sh: LoopShaper::new(p.loop_shape, p.loop_drive),
        slew: 1.0 - (-1.0 / (0.08 * sr)).exp(),
    }
}
