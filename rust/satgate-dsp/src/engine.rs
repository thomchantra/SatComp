//! SatGate engine (build steps 2-3 of docs/internal/SatGate_spec.md):
//!
//! ```text
//! key (SC INT = the input, SC EXT = the sidechain) -> HPF / LPF -> detector -> gate (threshold, hysteresis, A / H / R)
//! MIDI note-on / off (note + channel filter) ---------------------------------> gate (held)
//! gate envelope e -> REDUCTION floor, INVERT -> gain g
//!
//! input -> lookahead delay -> PRE:  sat(A / B blend) -> x g (delayed by the saturator's latency)
//!                             POST: x g -> sat(A / B blend)
//!       -> MIX (against the input at the full latency) -> OUT GAIN -> BYPASS
//! ```
//!
//! The key is not delayed, so the gate opens LOOKAHEAD ms before the hit reaches it. Latency = lookahead + the saturator's
//! oversampler, the same in PRE and POST. The A / B blend: MORPH is its resting position, DEPTH pushes it with the envelope
//! (GATE = the gate envelope, LEVEL = the key level; SOURCE MIDI has no key level, so LEVEL follows the gate there). PHASE is
//! reserved: until it is prototyped the blend rests at MORPH. With ENVELOPE MODE on, the drawn envelope (env.rs) replaces the
//! gate's A / H / R shape. PUNCH / SUSTAIN and MIDI out come in later steps.

use crate::env::EnvPlayer;
use crate::gate::{Detector, Gate};
use crate::params::*;
use satcomp_dsp::delay::{Delay, StereoDelay};
use satcomp_dsp::keyinput::KeyInput;
use satcomp_dsp::level::{one_pole, LN10_20};
use satcomp_dsp::{MeterRing, ScopeRing, Saturator};
use satdiff_dsp::follower::Follower;
use std::sync::Arc;

/// Delay ring length: larger than the longest latency (10 ms lookahead + the x8 oversampler at 192 kHz).
const RING: usize = 4096;
/// DRIFT ring: 10 ms lookahead + 200 ms drift at 192 kHz (heap-boxed).
const DRIFT_RING: usize = 65536;

/// A MIDI note event at a sample offset in the block. `ch` 1..16.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteEvent {
    /// `vel` 1..127 (VEL>GATE / VEL>SAT)
    On { at: usize, note: u8, ch: u8, vel: u8 },
    Off { at: usize, note: u8, ch: u8 },
}

impl NoteEvent {
    fn at(&self) -> usize {
        match *self {
            NoteEvent::On { at, .. } | NoteEvent::Off { at, .. } => at,
        }
    }
}

pub struct GateEngine {
    sr: f64,
    sr_prev: f64,
    p: GateParams,
    dirty: bool,
    first_set: bool,
    snap: bool,
    /// smooth the continuous controls (set false for null tests)
    pub smoothing: bool,
    /// shaper crossfade time when the shape changes, ms
    pub morph_ms: f64,
    key: KeyInput,
    det: Detector,
    gate: Gate,
    envp: EnvPlayer,
    /// the input, delayed for the processed path (lookahead), the dry / bypass path and the cue
    inp: StereoDelay<RING>,
    /// the filtered key, delayed to the full latency (CUE)
    cue_ring: StereoDelay<RING>,
    /// the gate gain, delayed by the saturator's latency (PRE: the gain meets the saturated signal it belongs to)
    g_ring: Delay<RING>,
    /// the morph envelope, delayed by `drift_d` (DRIFT, measured from the hit as heard)
    drift_ring: Delay<DRIFT_RING>,
    drift_d: usize,
    la: usize,
    sat: Saturator,
    sat_b: Saturator,
    b_on: bool,
    /// LEVEL mode's follower (SatDiff's, SPEED sets its time constants)
    follow: Follower,
    /// GATE mode: the envelope smoothed by SPEED
    u_s: f64,
    u_c: f64,
    /// blend position: target and the value in use
    m_t: f64,
    m_s: f64,
    morph_s: f64,
    depth_s: f64,
    floor_t: f64,
    floor_s: f64,
    mix_t: f64,
    mix_s: f64,
    og_t: f64,
    og_s: f64,
    byp_s: f64,
    cue_s: f64,
    sm_c: f64,
    byp_c: f64,
    /// MIDI: held notes, one bit per channel per note
    held: [u16; 128],
    n_held: u32,
    /// the latest note-on velocity 0..1: target and the value in use (SOURCE MIDI: VEL>GATE / VEL>SAT)
    vel_t: f64,
    vel_s: f64,
    /// host tempo, BPM (ENV SYNC, step 5)
    pub tempo: f64,
    pub scope: Arc<ScopeRing>,
    /// per 2 ms bucket: 0 gate gain, 1 blend position, 2 key peak, 3 gate open (0 / 1), 4 the threshold (linear), 5 the drawn
    /// envelope's position 0..1 (-1 at rest)
    pub meter: Arc<MeterRing>,
    sc_len: usize,
    sc_n: usize,
    sc_o: f64,
    sc_p: f64,
    sc_k: f64,
    // telemetry, audio -> UI (the shell takes the peaks and clears them)
    /// input peak per channel, linear
    pub ipk: [f64; 2],
    /// key peak (after the key filters), linear
    pub kpk: f64,
    /// output peak per channel, linear
    pub opk: [f64; 2],
    /// lowest gate gain since last cleared (the GATE meter)
    pub g_min: f64,
    /// the gate opened since last cleared
    pub trig: bool,
    /// I>O: 0.3 s mean squares of the dry input (latency-aligned) and the output after OUT GAIN
    ims: f64,
    oms: f64,
    io_c: f64,
}

impl GateEngine {
    pub fn new(sr: f64) -> Self {
        let mut e = Self {
            sr,
            sr_prev: 0.0,
            p: GateParams::default(),
            dirty: true,
            first_set: true,
            snap: true,
            smoothing: true,
            morph_ms: 30.0,
            key: KeyInput::new(),
            det: Detector::default(),
            gate: Gate::default(),
            envp: EnvPlayer::default(),
            inp: StereoDelay::new(),
            cue_ring: StereoDelay::new(),
            g_ring: Delay::new(),
            drift_ring: Delay::new(),
            drift_d: 0,
            la: 0,
            sat: Saturator::new(),
            sat_b: Saturator::new(),
            b_on: false,
            follow: Follower::default(),
            u_s: 0.0,
            u_c: 1.0,
            m_t: 0.0,
            m_s: 0.0,
            morph_s: 0.0,
            depth_s: 0.0,
            floor_t: 0.0,
            floor_s: 0.0,
            mix_t: 1.0,
            mix_s: 1.0,
            og_t: 1.0,
            og_s: 1.0,
            byp_s: 0.0,
            cue_s: 0.0,
            sm_c: 1.0,
            byp_c: 1.0,
            held: [0; 128],
            n_held: 0,
            vel_t: 1.0,
            vel_s: 1.0,
            tempo: 120.0,
            scope: Arc::new(ScopeRing::new()),
            meter: Arc::new(MeterRing::new()),
            sc_len: 96,
            sc_n: 0,
            sc_o: 0.0,
            sc_p: 0.0,
            sc_k: 0.0,
            ipk: [0.0; 2],
            kpk: 0.0,
            opk: [0.0; 2],
            g_min: 1.0,
            trig: false,
            ims: 0.0,
            oms: 0.0,
            io_c: 0.0,
        };
        e.derive();
        e
    }

    pub fn sample_rate(&self) -> f64 {
        self.sr
    }

    pub fn set_sample_rate(&mut self, sr: f64) {
        self.sr = sr;
        self.dirty = true;
    }

    pub fn params(&self) -> &GateParams {
        &self.p
    }

    pub fn set_params(&mut self, p: &GateParams) {
        if self.first_set {
            // a fresh engine starts at the host's settings instead of gliding there from the defaults
            self.first_set = false;
            self.p = *p;
            self.snap = true;
            self.derive();
            return;
        }
        if *p != self.p {
            if p.source != self.p.source {
                self.det.reset();
            }
            if p.env_mode != self.p.env_mode {
                self.envp.reset();
            }
            self.p = *p;
            self.derive(); // at once, so latency() is valid before the next block
        }
    }

    /// I>O: the output level against the input level over the last ~0.3 s, dB; None while the input is silent.
    pub fn io_db(&self) -> Option<f64> {
        if self.ims > 1e-10 {
            Some(10.0 * (self.oms.max(1e-20) / self.ims).log10())
        } else {
            None
        }
    }

    /// PDC latency to report: lookahead + the saturator's oversampler.
    pub fn latency(&self) -> u32 {
        (self.la + self.sat.latency()) as u32
    }

    /// The A / B blend position in use, 0 (scene A) .. 1 (scene B).
    pub fn morph_pos(&self) -> f64 {
        self.m_s.clamp(0.0, 1.0)
    }

    /// The gate envelope, 0 closed .. 1 open.
    pub fn gate_env(&self) -> f64 {
        self.gate.env
    }

    /// The host tempo (BPM) for ENV SYNC; call per block.
    pub fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && (bpm - self.tempo).abs() > 1e-6 {
            self.tempo = bpm;
            self.dirty = true;
        }
    }

    /// The drawn envelope's length in seconds (LENGTH in FREE, the division at the host tempo in SYNC).
    pub fn env_len_s(&self) -> f64 {
        if self.p.env_cycle == 1 {
            DIV_BEATS[self.p.env_div.clamp(0, 19) as usize] * 60.0 / self.tempo.max(1.0)
        } else {
            self.p.env_len * 1e-3
        }
    }

    fn derive(&mut self) {
        let p = self.p;
        let sr = self.sr;
        self.dirty = false;
        if sr != self.sr_prev {
            self.sr_prev = sr;
            self.sm_c = one_pole(sr, 0.02);
            self.io_c = one_pole(sr, 0.3);
            self.byp_c = one_pole(sr, 0.01);
            self.sc_len = ((sr * ScopeRing::BUCKET_S).round() as usize).max(1);
        }
        self.key.derive(0.0, p.sc_hp, p.sc_lp, sr);
        self.det.set(p.rms_ms, sr);
        self.gate.set(p.thresh, p.hyst, p.attack, p.hold, p.release, sr);
        self.la = ((p.lookahead.clamp(0.0, 10.0) * 1e-3 * sr).round() as usize).min(RING / 2);
        // the trigger comes LOOKAHEAD early (the key is not delayed): OFFSET 0 starts the envelope with the hit as heard
        let start = (self.la as i64 + (p.env_offset * 1e-3 * sr).round() as i64).max(0) as u32;
        self.envp.set(self.env_len_s(), start, p.env_smooth * 0.01, &p.env_curve, sr);
        let steps = ((self.morph_ms * 0.001 * sr / satcomp_dsp::shapers::FADE_EVERY as f64).round() as u32).max(1);
        for (sat, sp) in [(&mut self.sat, p.sat()), (&mut self.sat_b, p.sat_b())] {
            sat.set_dc_comp(true);
            sat.set_morph_steps(steps);
            sat.derive(&sp, sr, self.snap, self.smoothing);
        }
        // SPEED: 100 % = 0.5 ms, 0 % = 300 ms (GATE mode); LEVEL mode hands it to the follower
        let slow = 1.0 - (p.morph_speed * 0.01).clamp(0.0, 1.0);
        self.u_c = one_pole(sr, 0.0005 + slow * slow * 0.3);
        // DRIFT, from the hit as heard (the key runs LOOKAHEAD early): 0 = with the hit, + up to 200 ms later (squared travel),
        // - up to the whole lookahead earlier
        let dr = (p.morph_drift * 0.01).clamp(-1.0, 1.0);
        let d = if dr >= 0.0 { self.la as f64 + dr * dr * 0.2 * sr } else { self.la as f64 * (1.0 + dr) };
        self.drift_d = (d.round().max(0.0) as usize).min(DRIFT_RING - 1);
        self.follow.set_speed(p.morph_speed * 0.01, sr);
        self.floor_t = if p.reduction <= REDUCTION_INF_DB { 0.0 } else { (p.reduction * LN10_20).exp() };
        self.mix_t = (p.mix * 0.01).clamp(0.0, 1.0);
        self.og_t = (p.out_gain * LN10_20).exp();
        if !p.blending() {
            self.m_t = 0.0;
        }
        if self.snap || !self.smoothing {
            self.floor_s = self.floor_t;
            self.mix_s = self.mix_t;
            self.og_s = self.og_t;
            self.morph_s = p.morph * 0.01;
            self.depth_s = p.morph_depth * 0.01;
        }
        if self.snap {
            self.byp_s = if p.bypass { 1.0 } else { 0.0 };
            self.cue_s = if self.cue_active() { 1.0 } else { 0.0 };
            self.snap = false;
        }
    }

    fn cue_active(&self) -> bool {
        self.p.cue && self.p.source != SRC_MIDI
    }

    fn note(&mut self, on: bool, note: u8, ch: u8, vel: u8) {
        let p = &self.p;
        if (p.midi_note >= 0 && p.midi_note != note as i32) || (p.midi_ch > 0 && p.midi_ch != ch as i32) || note > 127 || !(1..=16).contains(&ch) {
            return;
        }
        let bit = 1u16 << (ch - 1);
        let was = self.held[note as usize] & bit != 0;
        if on {
            // the latest note-on sets the velocity; from a closed gate it applies at once, over held notes it glides (no click)
            self.vel_t = (vel.clamp(1, 127) as f64) / 127.0;
            if self.n_held == 0 {
                self.vel_s = self.vel_t;
            }
        }
        if on && !was {
            self.held[note as usize] |= bit;
            self.n_held += 1;
        } else if !on && was {
            self.held[note as usize] &= !bit;
            self.n_held -= 1;
        }
    }

    /// Release every held note (transport stop, all-notes-off).
    pub fn all_notes_off(&mut self) {
        self.held = [0; 128];
        self.n_held = 0;
    }

    /// Per host block, before the samples.
    pub fn begin_block(&mut self) {
        if self.dirty || self.sr != self.sr_prev {
            self.derive();
        }
        self.sat.begin_block();
        self.sat_b.begin_block();
    }

    /// One block in place. `key` is the sidechain bus (SC EXT; ignored otherwise, silence when absent), `events` the block's
    /// MIDI notes sorted by offset.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>, events: &[NoteEvent]) {
        let n = left.len().min(right.len());
        self.begin_block();
        let mut ev = 0;
        for i in 0..n {
            while ev < events.len() && events[ev].at() <= i {
                match events[ev] {
                    NoteEvent::On { note, ch, vel, .. } => self.note(true, note, ch, vel),
                    NoteEvent::Off { note, ch, .. } => self.note(false, note, ch, 0),
                }
                ev += 1;
            }
            let k = key.map(|(kl, kr)| [kl.get(i).copied().unwrap_or(0.0) as f64, kr.get(i).copied().unwrap_or(0.0) as f64]);
            let (l, r) = self.tick([left[i] as f64, right[i] as f64], k);
            left[i] = l as f32;
            right[i] = r as f32;
        }
        while ev < events.len() {
            match events[ev] {
                NoteEvent::On { note, ch, vel, .. } => self.note(true, note, ch, vel),
                NoteEvent::Off { note, ch, .. } => self.note(false, note, ch, 0),
            }
            ev += 1;
        }
    }

    #[inline]
    fn sat_blend(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut s = self.sat.tick(x, self.smoothing);
        self.m_s = if self.smoothing { self.m_s + (self.m_t - self.m_s) * self.sm_c.max(self.u_c) } else { self.m_t };
        if self.m_s > 1e-5 || self.m_t > 0.0 {
            if !self.b_on {
                self.sat_b.rewarm();
                self.b_on = true;
            }
            let b = self.sat_b.tick(x, self.smoothing);
            let m = self.m_s.clamp(0.0, 1.0);
            s = [s[0] + (b[0] - s[0]) * m, s[1] + (b[1] - s[1]) * m];
        } else {
            self.b_on = false;
        }
        s
    }

    #[inline]
    pub fn tick(&mut self, inp: [f64; 2], key: Option<[f64; 2]>) -> (f64, f64) {
        // scalars only: the parameter struct carries three curves, too big to copy per sample
        let (source, invert, sat_mode, env_mode, stage, bypass) = (self.p.source, self.p.invert, self.p.sat_mode, self.p.env_mode, self.p.stage, self.p.bypass);
        let (morph, morph_depth, thresh, blending) = (self.p.morph, self.p.morph_depth, self.p.thresh, self.p.blending());
        self.ipk[0] = self.ipk[0].max(inp[0].abs());
        self.ipk[1] = self.ipk[1].max(inp[1].abs());
        let midi = source == SRC_MIDI;

        // key -> detector -> gate (the key is not delayed: the lookahead is the audio's)
        let raw = match source {
            SRC_INT => Some(inp),
            SRC_EXT => Some(key.unwrap_or([0.0; 2])),
            _ => None,
        };
        let k = self.key.tick(raw, 0);
        let ka = k[0].abs().max(k[1].abs());
        self.kpk = self.kpk.max(ka);
        let ge = if midi {
            self.gate.step_held(self.n_held > 0)
        } else {
            let lv = self.det.step(ka);
            self.gate.step_level(lv)
        };
        // ENVELOPE MODE: the drawn envelope takes the gate's place (the gate still says when)
        let e = if env_mode == ENV_OFF { ge } else { self.envp.step(&self.p.env_curve, self.gate.opened, self.gate.open, env_mode == ENV_CYCLE) };
        if self.gate.opened {
            self.trig = true;
        }
        let sm = self.smoothing;
        if sm {
            self.floor_s += (self.floor_t - self.floor_s) * self.sm_c;
        }
        let fl = self.floor_s;
        // VEL>GATE / VEL>SAT (SOURCE MIDI): the open level and the morph push follow the note's velocity
        let (vg, vs) = if midi {
            self.vel_s = if sm { self.vel_s + (self.vel_t - self.vel_s) * self.sm_c } else { self.vel_t };
            let v = self.vel_s;
            (1.0 + (v - 1.0) * self.p.vel_gate * 0.01, 1.0 + (v - 1.0) * self.p.vel_sat * 0.01)
        } else {
            (1.0, 1.0)
        };
        let eg = e * vg;
        let g = if invert { 1.0 - (1.0 - fl) * eg } else { fl + (1.0 - fl) * eg };

        // the A / B blend: MORPH at rest, DEPTH x the envelope on top (delayed by DRIFT; the ring moves every sample)
        self.drift_ring.advance();
        if blending {
            if sm {
                self.morph_s += (morph * 0.01 - self.morph_s) * self.sm_c;
                self.depth_s += (morph_depth * 0.01 - self.depth_s) * self.sm_c;
            }
            let u = if sat_mode == MODE_LEVEL && !midi {
                Follower::to_unit(self.follow.step(ka))
            } else if sat_mode == MODE_PHASE {
                0.0
            } else {
                // the gate's shape before VEL>GATE, so the two velocity amounts stay independent
                self.u_s += (e * vs - self.u_s) * self.u_c;
                self.u_s
            };
            self.drift_ring.put(u);
            let ud = self.drift_ring.tap(self.drift_d);
            let m = (self.morph_s + self.depth_s * ud).clamp(0.0, 1.0);
            self.m_t = if self.p.morph_flip { 1.0 - m } else { m };
        }

        // the processed path
        self.inp.advance();
        self.inp.put(inp);
        let a = self.inp.tap(self.la);
        let lat_s = self.sat.latency();
        self.g_ring.advance();
        self.g_ring.put(g);
        let (y, ungated) = if stage == STAGE_PRE {
            let s = self.sat_blend(a);
            let gd = self.g_ring.tap(lat_s);
            ([s[0] * gd, s[1] * gd], s)
        } else {
            let s = self.sat_blend([a[0] * g, a[1] * g]);
            let ad = self.inp.tap(self.la + lat_s);
            (s, ad)
        };

        // MIX against the input at the full latency, OUT GAIN, CUE, BYPASS
        let dry = self.inp.tap(self.la + lat_s);
        if sm {
            self.mix_s += (self.mix_t - self.mix_s) * self.sm_c;
            if (self.mix_s - self.mix_t).abs() < 1e-9 {
                self.mix_s = self.mix_t;
            }
            self.og_s += (self.og_t - self.og_s) * self.sm_c;
            if (self.og_s - self.og_t).abs() < 1e-12 {
                self.og_s = self.og_t;
            }
        }
        let mut out = if self.mix_s >= 1.0 {
            y
        } else {
            [dry[0] + (y[0] - dry[0]) * self.mix_s, dry[1] + (y[1] - dry[1]) * self.mix_s]
        };
        out = [out[0] * self.og_s, out[1] * self.og_s];
        self.ims += (0.5 * (dry[0] * dry[0] + dry[1] * dry[1]) - self.ims) * self.io_c;
        self.oms += (0.5 * (out[0] * out[0] + out[1] * out[1]) - self.oms) * self.io_c;
        self.cue_ring.advance();
        self.cue_ring.put(k);
        let cue_t = if self.cue_active() { 1.0 } else { 0.0 };
        self.cue_s += (cue_t - self.cue_s) * self.byp_c;
        if self.cue_s > 1e-4 {
            let kd = self.cue_ring.tap(self.la + lat_s);
            for c in 0..2 {
                out[c] += (kd[c] - out[c]) * self.cue_s;
            }
        } else {
            self.cue_s = 0.0;
        }
        let byp_t = if bypass { 1.0 } else { 0.0 };
        self.byp_s += (byp_t - self.byp_s) * self.byp_c;
        if (self.byp_s - byp_t).abs() < 1e-6 {
            self.byp_s = byp_t;
        }
        if self.byp_s > 0.0 {
            for c in 0..2 {
                out[c] += (dry[c] - out[c]) * self.byp_s;
            }
        }

        // telemetry
        self.opk[0] = self.opk[0].max(out[0].abs());
        self.opk[1] = self.opk[1].max(out[1].abs());
        self.g_min = self.g_min.min(g);
        self.sc_o = self.sc_o.max(y[0].abs().max(y[1].abs()));
        self.sc_p = self.sc_p.max(ungated[0].abs().max(ungated[1].abs()));
        self.sc_k = self.sc_k.max(ka);
        self.sc_n += 1;
        if self.sc_n >= self.sc_len {
            // the transient scope (SatLim's): the gated peak and the peak before the gate, so pre - out = what the gate removed
            self.scope.push(self.sc_o as f32, self.sc_p.max(self.sc_o) as f32);
            let open = if self.gate.open { 1.0 } else { 0.0 };
            let thr = 10f64.powf(thresh / 20.0);
            let ep = if env_mode == ENV_OFF { -1.0 } else { self.envp.playing().unwrap_or(-1.0) };
            self.meter.push([g as f32, self.morph_pos() as f32, self.sc_k as f32, open, thr as f32, ep as f32]);
            self.sc_o = 0.0;
            self.sc_p = 0.0;
            self.sc_k = 0.0;
            self.sc_n = 0;
        }
        (out[0], out[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const SR: f64 = 48000.0;

    fn sine(n: usize, f: f64, amp: f64) -> Vec<f32> {
        (0..n).map(|i| ((2.0 * PI * f * i as f64 / SR).sin() * amp) as f32).collect()
    }

    fn run(p: &GateParams, x: &[f32], key: Option<&[f32]>, ev: &[NoteEvent]) -> (Vec<f32>, GateEngine) {
        let mut e = GateEngine::new(SR);
        e.smoothing = false;
        e.set_params(p);
        let mut l = x.to_vec();
        let mut r = x.to_vec();
        e.process(&mut l, &mut r, key.map(|k| (k, k)), ev);
        (l, e)
    }

    /// The gate fully open and no saturation: the output is the input delayed by the latency, bit for bit.
    fn open_clean() -> GateParams {
        GateParams { reduction: 0.0, ..GateParams::default() }
    }

    #[test]
    fn reduction_0_db_without_saturation_is_an_exact_delayed_copy() {
        let x = sine(4800, 440.0, 0.5);
        for os in 0..4 {
            for la in [0.0, 2.5] {
                let p = GateParams { os, lookahead: la, ..open_clean() };
                let (y, e) = run(&p, &x, None, &[]);
                let d = e.latency() as usize;
                assert!(d > 0 || (os == 0 && la == 0.0));
                for i in d..x.len() {
                    assert_eq!(y[i], x[i - d], "os {os} la {la} at {i}");
                }
            }
        }
    }

    #[test]
    fn latency_is_lookahead_plus_the_oversampler_in_pre_and_post() {
        for stage in [STAGE_PRE, STAGE_POST] {
            let e0 = {
                let mut e = GateEngine::new(SR);
                e.set_params(&GateParams { os: 2, stage, ..GateParams::default() });
                e.latency()
            };
            let mut e = GateEngine::new(SR);
            e.set_params(&GateParams { os: 2, stage, lookahead: 5.0, ..GateParams::default() });
            assert_eq!(e.latency(), e0 + 240);
        }
    }

    #[test]
    fn closes_to_silence_under_the_threshold_and_passes_over_it() {
        let quiet = sine(9600, 200.0, 0.001); // -60 dB, under the -40 dB default
        let (y, _) = run(&GateParams::default(), &quiet, None, &[]);
        assert!(y[4800..].iter().all(|v| v.abs() < 1e-6));
        let loud = sine(9600, 200.0, 0.5);
        let (y, e) = run(&GateParams::default(), &loud, None, &[]);
        let d = e.latency() as usize;
        for i in 4800..9600 {
            assert!((y[i] - loud[i - d]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn reduction_sets_the_closed_floor_and_invert_swaps_open_and_closed() {
        let quiet = sine(9600, 200.0, 0.001);
        let pk = |y: &[f32]| y[4800..].iter().fold(0.0f32, |m, v| m.max(v.abs())) as f64;
        let (y, _) = run(&GateParams { reduction: -20.0, ..GateParams::default() }, &quiet, None, &[]);
        assert!((20.0 * (pk(&y) / 0.001).log10() + 20.0).abs() < 0.1, "{}", pk(&y));
        // inverted: the quiet (closed) signal passes, the loud (open) one sits at the floor
        let (y, _) = run(&GateParams { reduction: -20.0, invert: true, ..GateParams::default() }, &quiet, None, &[]);
        assert!((pk(&y) / 0.001 - 1.0).abs() < 0.01);
        let loud = sine(9600, 200.0, 0.5);
        let (y, _) = run(&GateParams { reduction: -20.0, invert: true, ..GateParams::default() }, &loud, None, &[]);
        assert!((20.0 * (pk(&y) / 0.5).log10() + 20.0).abs() < 0.1, "{}", pk(&y));
    }

    /// A click after silence: with LOOKAHEAD >= ATTACK the gate is fully open when the click reaches the output.
    #[test]
    fn lookahead_opens_the_gate_before_the_hit_arrives() {
        let mut x = vec![0.0f32; 4800];
        x[2400] = 0.9;
        let base = GateParams { attack: 2.0, release: 50.0, hold: 0.0, os: 0, ..GateParams::default() };
        let (y, e) = run(&GateParams { lookahead: 3.0, ..base }, &x, None, &[]);
        let d = e.latency() as usize;
        assert_eq!(y[2400 + d], 0.9, "fully open at the click");
        let (y, _) = run(&GateParams { lookahead: 0.0, ..base }, &x, None, &[]);
        assert!(y[2400].abs() < 0.01, "no lookahead: the click meets a closed gate (attack ramp)");
    }

    #[test]
    fn external_key_drives_the_gate_and_the_main_input_does_not() {
        let x = sine(9600, 200.0, 0.5);
        let silent = vec![0.0f32; 9600];
        let p = GateParams { source: SRC_EXT, ..GateParams::default() };
        let (y, _) = run(&p, &x, Some(&silent), &[]);
        assert!(y[4800..].iter().all(|v| v.abs() < 1e-6), "a silent key keeps it closed");
        let (y, _) = run(&p, &x, Some(&x), &[]);
        assert!(y[4800..].iter().any(|v| v.abs() > 0.4), "a loud key opens it");
        let (y, _) = run(&p, &x, None, &[]);
        assert!(y[4800..].iter().all(|v| v.abs() < 1e-6), "no sidechain bus = silence");
    }

    #[test]
    fn key_filters_shape_what_the_detector_hears() {
        // a 60 Hz tone at -20 dB against a -30 dB threshold: the key HPF at 1 kHz takes it under
        let x = sine(19200, 60.0, 0.1);
        let base = GateParams { thresh: -30.0, ..GateParams::default() };
        let (y, _) = run(&base, &x, None, &[]);
        assert!(y[9600..].iter().any(|v| v.abs() > 0.09));
        let (y, _) = run(&GateParams { sc_hp: 1000.0, ..base }, &x, None, &[]);
        assert!(y[9600..].iter().all(|v| v.abs() < 1e-3));
    }

    #[test]
    fn midi_notes_open_the_gate_with_the_note_and_channel_filter() {
        let x = sine(9600, 200.0, 0.001); // under the threshold: only MIDI can open it
        let p = GateParams { source: SRC_MIDI, midi_ch: 4, midi_note: 60, hold: 0.0, release: 1.0, attack: 0.01, os: 0, ..GateParams::default() };
        let on = |at, note, ch| NoteEvent::On { at, note, ch, vel: 100 };
        let off = |at, note, ch| NoteEvent::Off { at, note, ch };
        let (y, _) = run(&p, &x, None, &[on(1000, 60, 4), off(5000, 60, 4)]);
        assert!(y[..1000].iter().all(|v| v.abs() < 1e-9));
        assert_eq!(y[2000], x[2000], "open from the note-on");
        assert!(y[7000..].iter().all(|v| v.abs() < 1e-7), "closed after the note-off + release");
        // the note-on at sample n opens the gate at n
        assert!(y[999] == 0.0 && y[1000] == x[1000]);
        let (y, _) = run(&p, &x, None, &[on(1000, 60, 3), on(1000, 61, 4)]);
        assert!(y.iter().all(|v| v.abs() < 1e-9), "other channel / other note rejected");
        // ANY note, ANY channel
        let (y, _) = run(&GateParams { midi_ch: 0, midi_note: -1, ..p }, &x, None, &[on(1000, 61, 3)]);
        assert_eq!(y[2000], x[2000]);
    }

    #[test]
    fn vel_gate_sets_the_open_level_from_the_velocity() {
        let x = sine(9600, 200.0, 0.001);
        let p = GateParams { source: SRC_MIDI, hold: 0.0, release: 1.0, attack: 0.01, os: 0, ..GateParams::default() };
        let on = |vel| [NoteEvent::On { at: 1000, note: 60, ch: 1, vel }];
        let gain = |y: &[f32]| y[2000] / x[2000];
        // VEL>GATE 0: velocity ignored
        let (y, _) = run(&p, &x, None, &on(32));
        assert_eq!(gain(&y), 1.0);
        // VEL>GATE 100: the open level = velocity / 127; 50 %: halfway to it
        let (y, _) = run(&GateParams { vel_gate: 100.0, ..p }, &x, None, &on(32));
        assert!((gain(&y) - 32.0 / 127.0).abs() < 1e-4, "{}", gain(&y));
        let (y, _) = run(&GateParams { vel_gate: 50.0, ..p }, &x, None, &on(32));
        assert!((gain(&y) - (1.0 + 0.5 * (32.0 / 127.0 - 1.0))).abs() < 1e-4, "{}", gain(&y));
        // full velocity opens fully at any amount
        let (y, _) = run(&GateParams { vel_gate: 100.0, ..p }, &x, None, &on(127));
        assert!((gain(&y) - 1.0).abs() < 1e-6);
        // an audio source never sees a velocity
        let (y, _) = run(&GateParams { source: SRC_INT, vel_gate: 100.0, reduction: 0.0, ..p }, &x, None, &[]);
        assert!((y[2000] - x[2000]).abs() < 1e-9);
    }

    #[test]
    fn vel_sat_scales_the_morph_push_but_not_the_gate() {
        let x = sine(9600, 200.0, 0.001);
        let p = GateParams {
            source: SRC_MIDI,
            hold: 0.0,
            release: 1.0,
            attack: 0.01,
            morph_depth: 100.0,
            morph_speed: 100.0,
            sat_mode: MODE_GATE,
            ..scenes()
        };
        let on = |vel| [NoteEvent::On { at: 1000, note: 60, ch: 1, vel }];
        let (_, e) = run(&p, &x, None, &on(32));
        assert!((e.morph_pos() - 1.0).abs() < 1e-3, "VEL>SAT 0: the full push");
        let (y, e) = run(&GateParams { vel_sat: 100.0, ..p }, &x, None, &on(32));
        assert!((e.morph_pos() - 32.0 / 127.0).abs() < 2e-3, "{}", e.morph_pos());
        // the gate itself stays fully open (VEL>GATE 0), and VEL>GATE does not reach the morph
        assert!(y[5000].abs() > 0.0);
        let (_, e) = run(&GateParams { vel_gate: 100.0, ..p }, &x, None, &on(32));
        assert!((e.morph_pos() - 1.0).abs() < 1e-3, "{}", e.morph_pos());
    }

    #[test]
    fn pre_and_post_differ_only_through_the_saturator() {
        // gate fully open: PRE and POST must be the same signal
        let x = sine(4800, 200.0, 0.5);
        let base = GateParams { reduction: 0.0, drive: 60.0, shape: 1, ..GateParams::default() };
        let (a, e) = run(&GateParams { stage: STAGE_PRE, ..base }, &x, None, &[]);
        let (b, _) = run(&GateParams { stage: STAGE_POST, ..base }, &x, None, &[]);
        // (from the latency on: before it PRE's gain history is still empty)
        let d = e.latency() as usize;
        assert_eq!(a[d..], b[d..]);
        // with the gate working on a decaying hit, saturating after the gate keeps the tail cleaner (it is quieter there)
        let hit: Vec<f32> = (0..9600).map(|i| ((2.0 * PI * 100.0 * i as f64 / SR).sin() * 0.9 * (-(i as f64) / 2000.0).exp()) as f32).collect();
        let g = GateParams { reduction: -30.0, thresh: -12.0, release: 200.0, ..base };
        let (pre, _) = run(&GateParams { stage: STAGE_PRE, ..g }, &hit, None, &[]);
        let (post, _) = run(&GateParams { stage: STAGE_POST, ..g }, &hit, None, &[]);
        assert_ne!(pre, post);
    }

    #[test]
    fn sat_mix_0_is_no_saturation() {
        let x = sine(4800, 200.0, 0.5);
        let (clean, _) = run(&open_clean(), &x, None, &[]);
        let (y, _) = run(&GateParams { drive: 80.0, shape: 1, sat_mix: 0.0, ..open_clean() }, &x, None, &[]);
        for i in 0..x.len() {
            assert!((y[i] - clean[i]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn sat_off_is_no_saturation_at_the_same_latency() {
        let x = sine(4800, 200.0, 0.5);
        let p = GateParams { drive: 80.0, shape: 1, morph: 50.0, drive_b: 60.0, ..open_clean() };
        let (clean, ec) = run(&GateParams { drive: 0.0, morph: 0.0, ..open_clean() }, &x, None, &[]);
        let (y, e) = run(&GateParams { sat_on: false, ..p }, &x, None, &[]);
        assert_eq!(e.latency(), ec.latency());
        assert!(!GateParams { sat_on: false, ..p }.blending(), "scene B does not run while SAT is off");
        for i in 0..x.len() {
            assert!((y[i] - clean[i]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn in_out_reads_what_the_gate_takes() {
        // a steady tone under the threshold with REDUCTION -12 dB: the output sits 12 dB under the input
        let x = sine(48000, 200.0, 0.01);
        let (_, e) = run(&GateParams { thresh: -20.0, reduction: -12.0, ..GateParams::default() }, &x, None, &[]);
        let io = e.io_db().expect("the input is not silent");
        assert!((io + 12.0).abs() < 0.2, "{io}");
        let (_, e) = run(&open_clean(), &x, None, &[]);
        assert!(e.io_db().unwrap().abs() < 0.05);
        let (_, e) = run(&open_clean(), &vec![0.0; 4800], None, &[]);
        assert!(e.io_db().is_none());
    }

    fn scenes() -> GateParams {
        GateParams { reduction: 0.0, shape: 1, drive: 0.0, shape_b: 4, drive_b: 70.0, os: 0, ..GateParams::default() }
    }

    #[test]
    fn morph_0_and_depth_0_is_scene_a_alone() {
        let x = sine(4800, 200.0, 0.5);
        let (a, e) = run(&scenes(), &x, None, &[]);
        assert_eq!(e.morph_pos(), 0.0);
        let (a_ref, _) = run(&GateParams { shape_b: 0, drive_b: 0.0, ..scenes() }, &x, None, &[]);
        assert_eq!(a, a_ref, "scene B must not touch the sound while the blend is off");
    }

    #[test]
    fn morph_100_is_scene_b() {
        let x = sine(4800, 200.0, 0.5);
        let (b, _) = run(&GateParams { morph: 100.0, ..scenes() }, &x, None, &[]);
        let swapped = GateParams { shape: 4, drive: 70.0, ..scenes() };
        let (b_ref, _) = run(&swapped, &x, None, &[]);
        for i in 0..x.len() {
            assert!((b[i] - b_ref[i]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn gate_mode_moves_the_blend_with_the_gate_in_both_directions() {
        let mut x = sine(48000, 200.0, 0.5);
        for v in x[24000..].iter_mut() {
            *v *= 0.001; // the gate closes half way
        }
        // FLIP turns the push round: open = scene A, closed = scene B
        for (flip, open_pos, closed_pos) in [(false, 1.0, 0.0), (true, 0.0, 1.0)] {
            let depth = 100.0;
            let p = GateParams { morph_flip: flip, morph_depth: depth, morph_speed: 100.0, sat_mode: MODE_GATE, ..scenes() };
            let mut e = GateEngine::new(SR);
            e.smoothing = false;
            e.set_params(&p);
            let mut l = x.clone();
            let mut r = x.clone();
            e.process(&mut l[..20000], &mut r[..20000], None, &[]);
            assert!((e.morph_pos() - open_pos).abs() < 1e-3, "open {depth}: {}", e.morph_pos());
            e.process(&mut l[20000..], &mut r[20000..], None, &[]);
            assert!((e.morph_pos() - closed_pos).abs() < 1e-3, "closed {depth}: {}", e.morph_pos());
        }
    }

    #[test]
    fn flip_with_no_push_is_scene_b() {
        let x = sine(4800, 200.0, 0.5);
        let (b_only, _) = run(&GateParams { shape: 4, drive: 70.0, ..scenes() }, &x, None, &[]);
        let (y, e) = run(&GateParams { morph_flip: true, ..scenes() }, &x, None, &[]);
        assert!((e.morph_pos() - 1.0).abs() < 1e-9);
        for i in 0..x.len() {
            assert!((y[i] - b_only[i]).abs() < 1e-6, "{i}");
        }
    }

    /// When the blend first passes half way after the gate opens on a hit at sample `hit` (in the output).
    fn morph_rise(p: &GateParams, hit: usize) -> usize {
        let mut x = vec![0.0f32; 24000];
        for v in x[hit..].iter_mut() {
            *v = 0.5;
        }
        let mut e = GateEngine::new(SR);
        e.smoothing = false;
        e.set_params(p);
        let (mut l, mut r) = (x.clone(), x.clone());
        for i in 0..x.len() {
            e.process(&mut l[i..i + 1], &mut r[i..i + 1], None, &[]);
            if e.morph_pos() > 0.5 {
                return i;
            }
        }
        usize::MAX
    }

    #[test]
    fn drift_moves_the_morph_against_the_hit_as_heard() {
        let base = GateParams { morph_depth: 100.0, morph_speed: 100.0, sat_mode: MODE_GATE, attack: 0.01, lookahead: 5.0, ..scenes() };
        let la = (0.005 * SR) as usize;
        // (compared against each other: SPEED's own smoothing adds the same few samples to each)
        let t0 = morph_rise(&base, 6000);
        let tm = morph_rise(&GateParams { morph_drift: -100.0, ..base }, 6000);
        let tp = morph_rise(&GateParams { morph_drift: 100.0, ..base }, 6000);
        let th = morph_rise(&GateParams { morph_drift: 50.0, ..base }, 6000);
        // -100 % = the whole lookahead earlier (the key's own time, where the gate opens); it starts near the key's hit
        assert!(tm >= 6000 && tm < 6000 + 40, "{tm}");
        assert_eq!(t0 - tm, la, "DRIFT 0 = the hit as heard, LOOKAHEAD after the key");
        assert_eq!(tp - t0, (0.2 * SR) as usize, "+100 % = 200 ms later");
        assert_eq!(th - t0, (0.05 * SR) as usize, "+50 % = 50 ms (squared travel)");
    }

    #[test]
    fn level_mode_follows_the_key_level_not_the_gate() {
        // two loud-enough levels, both over the threshold: GATE sees open twice, LEVEL tells them apart
        let x: Vec<f32> = (0..96000).map(|i| ((2.0 * PI * 200.0 * i as f64 / SR).sin() * if i < 48000 { 0.6 } else { 0.05 }) as f32).collect();
        let pos = |mode| {
            let p = GateParams { thresh: -60.0, morph_depth: 100.0, morph_speed: 100.0, sat_mode: mode, ..scenes() };
            let mut e = GateEngine::new(SR);
            e.smoothing = false;
            e.set_params(&p);
            let (mut l, mut r) = (x.clone(), x.clone());
            e.process(&mut l[..47000], &mut r[..47000], None, &[]);
            let a = e.morph_pos();
            e.process(&mut l[47000..], &mut r[47000..], None, &[]);
            (a, e.morph_pos())
        };
        let (g1, g2) = pos(MODE_GATE);
        assert!(g1 > 0.99 && g2 > 0.99);
        let (l1, l2) = pos(MODE_LEVEL);
        assert!(l1 > 0.9 && l2 < 0.6 && l2 > 0.1, "{l1} {l2}");
    }

    #[test]
    fn phase_mode_rests_the_blend_at_morph() {
        let x = sine(24000, 200.0, 0.5);
        let p = GateParams { morph: 40.0, morph_depth: 100.0, sat_mode: MODE_PHASE, ..scenes() };
        let (_, e) = run(&p, &x, None, &[]);
        assert!((e.morph_pos() - 0.4).abs() < 1e-9);
    }

    #[test]
    fn mix_0_and_bypass_are_the_input_at_the_latency() {
        let x = sine(4800, 200.0, 0.001);
        for p in [GateParams { mix: 0.0, ..GateParams::default() }, GateParams { bypass: true, ..GateParams::default() }] {
            let (y, e) = run(&p, &x, None, &[]);
            let d = e.latency() as usize;
            for i in d..x.len() {
                assert_eq!(y[i], x[i - d]);
            }
        }
    }

    #[test]
    fn cue_outputs_the_filtered_key() {
        let x = sine(9600, 200.0, 0.5);
        let (y, _) = run(&GateParams { cue: true, sc_hp: 2000.0, ..open_clean() }, &x, None, &[]);
        let pk = y[4800..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(pk < 0.05, "a 200 Hz key through a 2 kHz HPF is mostly gone: {pk}");
    }

    fn flat_env() -> satcomp_dsp::shapers::Curve {
        // open for the first half of LENGTH, closed after
        satcomp_dsp::shapers::Curve::from_points_bends(&[(-1.0, 1.0), (-0.01, 1.0), (0.01, -1.0), (1.0, -1.0)], &[], true)
    }

    /// A click after silence with LOOKAHEAD: OFFSET 0 starts the envelope exactly on the click as heard.
    #[test]
    fn env_offset_0_lines_the_envelope_up_with_the_hit_as_heard() {
        let mut x = vec![0.0f32; 9600];
        x[2400] = 0.9;
        x[2401] = 0.9;
        let p = GateParams { env_mode: ENV_ONESHOT, env_curve: flat_env(), env_len: 10.0, lookahead: 3.0, os: 0, ..GateParams::default() };
        let (y, e) = run(&p, &x, None, &[]);
        let d = e.latency() as usize;
        assert_eq!(d, 144);
        assert_eq!(y[2400 + d], 0.9, "open on the click");
        // OFFSET +0.1 ms (5 samples): the envelope starts after the click
        let late = GateParams { env_offset: 0.1, ..p };
        let (y, _) = run(&late, &x, None, &[]);
        assert_eq!(y[2400 + d], 0.0);
    }

    #[test]
    fn one_shot_plays_length_regardless_of_the_release() {
        // a loud tone that stays over the threshold: ONE-SHOT still closes after the drawn LENGTH
        let x = sine(48000, 200.0, 0.5);
        let p = GateParams { env_mode: ENV_ONESHOT, env_curve: flat_env(), env_len: 100.0, release: 2000.0, os: 0, ..GateParams::default() };
        let (y, _) = run(&p, &x, None, &[]);
        assert!(y[1000..2000].iter().any(|v| v.abs() > 0.4), "open in the first half");
        assert!(y[4000..].iter().all(|v| v.abs() < 1e-6), "closed after it, the tone still playing");
        // CYCLE repeats while the gate is open
        let (y, _) = run(&GateParams { env_mode: ENV_CYCLE, ..p }, &x, None, &[]);
        assert!(y[4800 + 1000..4800 + 2000].iter().any(|v| v.abs() > 0.4), "second cycle open");
    }

    #[test]
    fn sync_length_follows_the_tempo() {
        let mut e = GateEngine::new(SR);
        e.set_params(&GateParams { env_mode: ENV_ONESHOT, env_cycle: 1, env_div: 9, ..GateParams::default() });
        e.set_tempo(120.0);
        assert!((e.env_len_s() - 0.5).abs() < 1e-12, "1/4 at 120 BPM");
        e.set_tempo(60.0);
        assert!((e.env_len_s() - 1.0).abs() < 1e-12);
    }

    /// Windows' host threads have a 1 MB stack (see the plug-in crates' guard tests): build and run the engine inside that budget.
    #[test]
    fn the_engine_fits_a_1_mb_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let mut e = GateEngine::new(SR);
                e.set_params(&GateParams { os: 3, lookahead: 10.0, morph: 50.0, ..GateParams::default() });
                let (mut l, mut r) = (vec![0.1f32; 512], vec![0.1f32; 512]);
                e.process(&mut l, &mut r, None, &[]);
            })
            .unwrap()
            .join()
            .expect("stack overflow");
    }

    #[test]
    fn telemetry_reads_the_gate() {
        let x = sine(48000, 200.0, 0.001);
        let (_, e) = run(&GateParams::default(), &x, None, &[]);
        assert!(e.g_min < 1e-6 && !e.trig);
        assert!(e.scope.head() > 400);
        let last = e.meter.get(e.meter.head() - 1);
        assert_eq!(last[3], 0.0);
    }
}
