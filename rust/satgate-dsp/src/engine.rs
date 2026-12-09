//! SatGate engine (spec section 14, draft 4):
//!
//! ```text
//! IN GAIN -> key (DRY = the input, EXT = the sidechain, ARP: the input for VOL) -> HPF / LPF -> detector -> gate (A / H / R)
//! MIDI note-on / off (note + channel filter) ------------------------------------------------> gate (held)
//! ARP: the square on the RATE clock (DUTY, SMOOTH; SYNC follows the host's beat; RETRIG: a note restarts it)
//! GATE | ENVELOPE: the gate's own shape, or the drawn envelope it triggers (ONE-SHOT / RETRIG / LOOP / CYCLE)
//! envelope e -> x lerp(1, v, VOL>GATE) -> REDUCTION floor, INVERT -> gain g
//!            -> x lerp(1, v, VOL>SAT) x DEPTH -> the push p          (v = velocity, or the key volume through VOL SPEED)
//!
//! input -> lookahead delay -> PRE:  sat(A pushed by p) -> x g (delayed by the saturator's latency)
//!                             POST: x g -> sat(A pushed by p)
//!       -> COMP (one knob + SPEED) -> MIX (against the input at the full latency) -> OUT GAIN -> BYPASS
//! ```
//!
//! The key is not delayed, so the gate opens LOOKAHEAD ms before the hit reaches it (the ARP clock is read LOOKAHEAD behind,
//! so its edges stay on the beat as heard). Latency = lookahead + the saturator's oversampler (OS x1 = none).
//! The sat stage: the resting shaper A (SHAPE at DRIVE) and the MODE's targets run in parallel on the same input, at the same
//! latency; p crossfades along A -> targets (MORPH walks a chain, the other modes have one target). PHASE reads A's output
//! through a short delay that follows its own level. DEPTH 0 = A alone, bit for bit.

use crate::env::{level as env_level, EnvPlayer};
use crate::gate::{Detector, Gate};
use crate::midiout::MidiOutState;
use crate::params::*;
use satcomp_dsp::delay::{Delay, StereoDelay};
use satcomp_dsp::keyinput::KeyInput;
use satcomp_dsp::level::{one_pole, LN10_20};
use satcomp_dsp::onecomp::OneComp;
use satcomp_dsp::{MeterRing, ScopeRing, Saturator};
use satdiff_dsp::follower::Follower;
use std::sync::Arc;

/// Delay ring length: larger than the longest latency (10 ms lookahead + the x4 oversampler at 192 kHz).
const RING: usize = 4096;
/// PHASE's delay ring (1 ms at 192 kHz + the interpolator's taps).
const PH_RING: usize = 512;
/// PHASE's longest delay, seconds.
const PH_MAX_S: f64 = 0.001;
/// The most targets a MODE has (MORPH's chain past A).
const MAX_T: usize = 3;
/// The shapes MORPH walks (TUBE > DIODE > SINE FOLD > TRI FOLD).
const MORPH_CHAIN: [i32; 4] = [0, 13, 6, 5];
/// HARD, SINE FOLD, BITCRUSH, RECTIFY (`satcomp_dsp::shapers` indices).
const SH_HARD: i32 = 4;
const SH_SINE_FOLD: i32 = 6;
const SH_CRUSH: i32 = 11;
const SH_RECT: i32 = 10;
/// Samples the processed path runs past the latency after resting, before the fade back to it starts (the saturators'
/// rewarm and smoothers settle).
const WAKE_N: usize = 64;
/// How long a MORPH target keeps running after the crossfade has left it, seconds (against restarting it on every wobble).
const TG_HOLD_S: f64 = 0.02;
/// The history a restarted MORPH target is warmed on, samples (up to; at least half): ~20 ms at 48 kHz.
const TG_WARM_N: usize = 960;
/// The least drive a target shaper runs at (a target at drive 0 would be the clean signal).
const TARGET_DRIVE: f64 = 40.0;

/// A MIDI note event at a sample offset in the block. `ch` 1..16.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteEvent {
    /// `vel` 1..127 (VOL>GATE / VOL>SAT with a velocity source)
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

/// The ARP square's level at phase `ph` (0..1): open over [0, duty), the edges tapered over `w` (a share of the period) with
/// a raised cosine (SatVerb's).
#[inline]
pub fn arp_shape(ph: f64, duty: f64, w: f64) -> f64 {
    let e = |t: f64| 0.5 - 0.5 * (std::f64::consts::PI * t.clamp(0.0, 1.0)).cos();
    if ph >= duty {
        0.0
    } else if ph < w {
        e(ph / w)
    } else if ph > duty - w {
        e((duty - ph) / w)
    } else {
        1.0
    }
}

/// The MODE's targets for resting shape `a` at `drive`: (shape, drive, bias) each, and how many.
pub fn targets(mode: i32, a: i32, drive: f64) -> ([(i32, f64, f64); MAX_T], usize) {
    let mut t = [(0, 0.0, 0.0); MAX_T];
    let td = drive.max(TARGET_DRIVE);
    let hot = (drive + 50.0).min(100.0);
    let one = |t: &mut [(i32, f64, f64); MAX_T], v: (i32, f64, f64)| {
        t[0] = v;
        1
    };
    let n = match mode {
        MODE_MORPH => {
            // no allocation: this runs on the audio thread whenever a parameter moves
            let mut chain = [0i32; MAX_T];
            let len = match MORPH_CHAIN.iter().position(|&s| s == a) {
                Some(3) => {
                    for (k, &s) in MORPH_CHAIN[..3].iter().rev().enumerate() {
                        chain[k] = s;
                    }
                    3
                }
                Some(i) => {
                    let rest = &MORPH_CHAIN[i + 1..];
                    chain[..rest.len()].copy_from_slice(rest);
                    rest.len()
                }
                None => {
                    chain.copy_from_slice(&MORPH_CHAIN[1..]);
                    3
                }
            };
            for (k, &s) in chain[..len].iter().enumerate() {
                t[k] = (s, td, 0.0);
            }
            len
        }
        MODE_DRIVE => one(&mut t, (a, drive + (100.0 - drive), 0.0)),
        MODE_CLIP => one(&mut t, (SH_HARD, hot, 0.0)),
        MODE_FOLD => one(&mut t, (SH_SINE_FOLD, hot, 0.0)),
        MODE_BIAS => one(&mut t, (a, td, 60.0)),
        MODE_CRUSH => one(&mut t, (SH_CRUSH, td, 0.0)),
        MODE_RECT => one(&mut t, (SH_RECT, td, 0.0)),
        _ => 0, // PHASE: no target shaper
    };
    (t, n)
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
    /// the MODE's targets never rest (a reference for measuring what resting them costs in sound)
    pub targets_always: bool,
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
    la: usize,
    /// the resting shaper A and the MODE's targets
    sat: Saturator,
    tg: [Saturator; MAX_T],
    /// what the saturators were last derived from (shape, drive, mode, os, sat_on, sr, smoothing, morph_ms)
    sat_key: Option<(i32, u64, i32, i32, bool, u64, bool, u64)>,
    n_t: usize,
    t_on: bool,
    /// which targets run, the samples left of each one's hold once the crossfade has left it, and the hold length
    tg_run: [bool; MAX_T],
    tg_hold: [u32; MAX_T],
    tg_hold_n: u32,
    /// CRUSH's sample-and-hold: the held sample and the phase towards the next grab
    sh_v: [f64; 2],
    sh_ph: f64,
    /// PHASE: A's output, and the longest delay in samples
    ph_ring: StereoDelay<PH_RING>,
    ph_max: f64,
    /// the volume follower (SatDiff's; VOL SPEED sets its time constants)
    follow: Follower,
    /// the push: target and the value in use (~1 ms slew)
    p_t: f64,
    p_s: f64,
    p_c: f64,
    /// ARP clock: phase 0..1, step per sample, the edge taper; the read is LOOKAHEAD behind (`arp_la`, a phase)
    arp_ph: f64,
    arp_inc: f64,
    arp_w: f64,
    arp_la: f64,
    arp_prev_open: bool,
    /// LOOP / CYCLE: the envelope read on the clock, slewed by SMOOTH
    env_out: f64,
    env_c: f64,
    env_ph: f64,
    playing: bool,
    in_t: f64,
    in_s: f64,
    floor_t: f64,
    floor_s: f64,
    mix_t: f64,
    mix_s: f64,
    og_t: f64,
    og_s: f64,
    byp_s: f64,
    mute_s: f64,
    cue_s: f64,
    sm_c: f64,
    byp_c: f64,
    comp: OneComp,
    /// the processed path rests (MIDI out only / BYPASS / MUTE, settled), and the samples left of its wake-up
    resting: bool,
    wake: u32,
    /// MIDI: held notes, one bit per channel per note
    held: [u16; 128],
    n_held: u32,
    /// the latest note-on velocity 0..1: target and the value in use
    vel_t: f64,
    vel_s: f64,
    /// host tempo, BPM (SYNC)
    pub tempo: f64,
    /// MIDI out: the block's messages (the shell sends them), and the sample's offset in the block
    pub midi: MidiOutState,
    blk_i: usize,
    /// v: the volume / velocity behind VOL>GATE / VOL>SAT, 0..1 (the editor's indicator)
    vol_v: f64,
    /// the follower's loudest level in this scope bucket (the VOL> indicator for the audio sources)
    sc_vl: f64,
    pub scope: Arc<ScopeRing>,
    /// per 2 ms bucket: the key level as the detector reads it (after the filters and RMS), the scope's key underlay
    pub kscope: Arc<ScopeRing>,
    /// per 2 ms bucket: 0 gate gain, 1 the push p, 2 key peak, 3 gate open (0 / 1), 4 v (VOL> / VEL>'s level), 5 the drawn
    /// envelope's position 0..1 (-1 at rest)
    pub meter: Arc<MeterRing>,
    sc_len: usize,
    sc_n: usize,
    sc_o: f64,
    sc_p: f64,
    sc_k: f64,
    sc_l: f64,
    // telemetry, audio -> UI (the shell takes the peaks and clears them)
    /// input peak per channel (after IN GAIN), linear
    pub ipk: [f64; 2],
    /// key peak (after the key filters), linear
    pub kpk: f64,
    /// output peak per channel, linear
    pub opk: [f64; 2],
    /// lowest gate gain since last cleared (the G meter)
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
            targets_always: false,
            key: KeyInput::new(),
            det: Detector::default(),
            gate: Gate::default(),
            envp: EnvPlayer::default(),
            inp: StereoDelay::new(),
            cue_ring: StereoDelay::new(),
            g_ring: Delay::new(),
            la: 0,
            sat: Saturator::new(),
            tg: [Saturator::new(), Saturator::new(), Saturator::new()],
            sat_key: None,
            n_t: 0,
            t_on: false,
            tg_run: [false; MAX_T],
            tg_hold: [0; MAX_T],
            tg_hold_n: 960,
            sh_v: [0.0; 2],
            sh_ph: 0.0,
            ph_ring: StereoDelay::new(),
            ph_max: 0.0,
            follow: Follower::default(),
            p_t: 0.0,
            p_s: 0.0,
            p_c: 1.0,
            arp_ph: 0.0,
            arp_inc: 0.0,
            arp_w: 0.0,
            arp_la: 0.0,
            arp_prev_open: false,
            env_out: 0.0,
            env_c: 1.0,
            env_ph: -1.0,
            playing: false,
            in_t: 1.0,
            in_s: 1.0,
            floor_t: 0.0,
            floor_s: 0.0,
            mix_t: 1.0,
            mix_s: 1.0,
            og_t: 1.0,
            og_s: 1.0,
            byp_s: 0.0,
            mute_s: 0.0,
            cue_s: 0.0,
            sm_c: 1.0,
            byp_c: 1.0,
            comp: OneComp::new(sr),
            resting: false,
            wake: 0,
            held: [0; 128],
            n_held: 0,
            vel_t: 1.0,
            vel_s: 1.0,
            tempo: 120.0,
            midi: MidiOutState::default(),
            blk_i: 0,
            vol_v: 0.0,
            sc_vl: 0.0,
            scope: Arc::new(ScopeRing::new()),
            kscope: Arc::new(ScopeRing::new()),
            meter: Arc::new(MeterRing::new()),
            sc_len: 96,
            sc_n: 0,
            sc_o: 0.0,
            sc_p: 0.0,
            sc_k: 0.0,
            sc_l: 0.0,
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
        if sr != self.sr {
            self.sr = sr;
            self.comp = OneComp::new(sr);
        }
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
                self.gate.reset();
            }
            if p.env_mode != self.p.env_mode || p.gate_op != self.p.gate_op {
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

    /// The push in use, 0..1 (DEPTH x the envelope x VOL>SAT).
    pub fn push(&self) -> f64 {
        self.p_s.clamp(0.0, 1.0)
    }

    /// The gate envelope, 0 closed .. 1 open.
    pub fn gate_env(&self) -> f64 {
        self.gate.env
    }

    /// COMP's most gain reduction (dB) since the last call.
    pub fn take_comp_gr(&mut self) -> f64 {
        self.comp.take_gr()
    }

    /// The host tempo (BPM) for SYNC; call per block.
    pub fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && (bpm - self.tempo).abs() > 1e-6 {
            self.tempo = bpm;
            self.dirty = true;
        }
    }

    /// The host transport at the block start: SYNC locks the ARP / LOOP / CYCLE clock to the beat position while playing
    /// (free-running otherwise; ARP RETRIG keeps its own phase). `beats` = the block's first sample in quarter notes.
    pub fn set_transport(&mut self, playing: bool, beats: Option<f64>) {
        self.playing = playing;
        let free = self.p.arp_retrig && self.p.source == SRC_ARP;
        if let (true, Some(b), true, false) = (playing, beats, self.p.sync == 1, free) {
            let len = DIV_BEATS[self.p.rate_div.clamp(0, 19) as usize];
            self.arp_ph = (b / len).rem_euclid(1.0);
        }
    }

    /// The drawn envelope's length in seconds (LENGTH in FREE or with LEN in ms, the division at the host tempo in SYNC).
    pub fn env_len_s(&self) -> f64 {
        if self.p.sync == 1 && !self.p.len_ms {
            DIV_BEATS[self.p.env_div.clamp(0, 19) as usize] * 60.0 / self.tempo.max(1.0)
        } else {
            self.p.env_len.clamp(1.0, 8000.0) * 1e-3
        }
    }

    /// The RATE clock's period in seconds.
    pub fn rate_s(&self) -> f64 {
        if self.p.sync == 1 {
            DIV_BEATS[self.p.rate_div.clamp(0, 19) as usize] * 60.0 / self.tempo.max(1.0)
        } else {
            1.0 / self.p.rate_hz.clamp(0.01, 100.0)
        }
    }

    /// The envelope's playhead 0..1 along the drawing, or None at rest (the editor draws it).
    pub fn env_playhead(&self) -> Option<f64> {
        if self.p.gate_op == OP_ENV && self.env_ph >= 0.0 {
            Some(self.env_ph)
        } else {
            None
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
            self.p_c = one_pole(sr, 0.001);
            self.sc_len = ((sr * ScopeRing::BUCKET_S).round() as usize).max(1);
            self.ph_max = (PH_MAX_S * sr).min((PH_RING - 4) as f64);
            self.tg_hold_n = (TG_HOLD_S * sr).round() as u32;
        }
        self.key.derive(0.0, p.sc_hp, p.sc_lp, sr);
        self.det.set(p.rms_ms, sr);
        self.gate.set(p.thresh, p.hyst, p.attack, p.hold, p.release, sr);
        self.la = ((p.lookahead.clamp(0.0, 10.0) * 1e-3 * sr).round() as usize).min(RING / 2);
        // the clock (ARP, LOOP, CYCLE) and its edges (0.5 ms at least: no click on a hard square)
        let period_s = self.rate_s();
        self.arp_inc = 1.0 / (period_s * sr).max(1.0);
        self.arp_la = self.la as f64 * self.arp_inc;
        let duty = (p.duty * 0.01).clamp(0.05, 0.95);
        let sm = (p.smooth * 0.01).clamp(0.0, 1.0);
        let half = 0.5 * duty.min(1.0 - duty);
        self.arp_w = (sm * half).max(0.0005 / period_s).min(half);
        // the envelope: the trigger comes LOOKAHEAD early (the key is not delayed), so DELAY 0 starts it with the hit as heard
        let start = (self.la as i64 + (p.env_offset * 1e-3 * sr).round() as i64).max(0) as u32;
        self.envp.set(self.env_len_s(), start, sm, &p.env_curve, sr);
        self.envp.warp = 2f64.powf((duty - 0.5) * 4.0);
        let t = (sm * sm * 0.05).max(if p.env_curve.step { crate::env::STEP_SLEW_S } else { 0.0 });
        self.env_c = if t <= 0.0 { 1.0 } else { one_pole(sr, t) };
        // the sat stage: A and the MODE's targets (only when something they read moved: automating the gate leaves them be)
        let sat_key = (p.shape, p.drive.to_bits(), p.mode, p.os, p.sat_on, sr.to_bits(), self.smoothing, self.morph_ms.to_bits());
        if self.snap || self.sat_key != Some(sat_key) {
            self.sat_key = Some(sat_key);
            let steps = ((self.morph_ms * 0.001 * sr / satcomp_dsp::shapers::FADE_EVERY as f64).round() as u32).max(1);
            let a = shape_of(p.shape);
            let (tg, n) = targets(p.mode, a, p.drive);
            self.n_t = n;
            self.sat.set_dc_comp(true);
            self.sat.set_morph_steps(steps);
            self.sat.derive(&p.sat(), sr, self.snap, self.smoothing);
            for (k, sat) in self.tg.iter_mut().enumerate() {
                let (sh, dr, bi) = if k < n { tg[k] } else { (a, p.drive, 0.0) };
                sat.set_dc_comp(true);
                sat.set_morph_steps(steps);
                sat.derive(&p.sat_for(sh, dr, bi), sr, self.snap, self.smoothing);
            }
        }
        self.follow.set_speed(p.vol_speed * 0.01, sr);
        self.comp.set_speed(p.comp * 0.01, p.comp_speed * 0.01);
        self.in_t = (p.in_gain * LN10_20).exp();
        self.floor_t = if p.reduction <= REDUCTION_INF_DB { 0.0 } else { (p.reduction * LN10_20).exp() };
        self.mix_t = (p.mix * 0.01).clamp(0.0, 1.0);
        self.og_t = (p.out_gain * LN10_20).exp();
        if self.snap || !self.smoothing {
            self.in_s = self.in_t;
            self.floor_s = self.floor_t;
            self.mix_s = self.mix_t;
            self.og_s = self.og_t;
        }
        if self.snap {
            self.byp_s = if p.bypass || p.out_mode == OUT_MIDI { 1.0 } else { 0.0 };
            self.mute_s = if p.mute && !p.bypass { 1.0 } else { 0.0 };
            self.cue_s = if self.cue_active() { 1.0 } else { 0.0 };
            self.snap = false;
        }
    }

    fn cue_active(&self) -> bool {
        self.p.cue && (self.p.source == SRC_DRY || self.p.source == SRC_EXT)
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
            if self.p.source == SRC_ARP && self.p.arp_retrig {
                self.arp_ph = self.arp_la;
                self.arp_prev_open = false;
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
        let at = self.blk_i;
        self.midi.release(at);
    }

    /// Per host block, before the samples.
    pub fn begin_block(&mut self) {
        if self.dirty || self.sr != self.sr_prev {
            self.derive();
        }
        self.sat.begin_block();
        for s in self.tg.iter_mut() {
            s.begin_block();
        }
    }

    /// One block in place. `key` is the sidechain bus (EXT; ignored otherwise, silence when absent), `events` the block's
    /// MIDI notes sorted by offset.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>, events: &[NoteEvent]) {
        let n = left.len().min(right.len());
        self.begin_block();
        self.midi.out.clear();
        let mut ev = 0;
        for i in 0..n {
            self.blk_i = i;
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

    /// The ARP / LOOP / CYCLE clock as heard: the phase LOOKAHEAD behind the running one.
    #[inline]
    fn clock(&self) -> f64 {
        (self.arp_ph - self.arp_la).rem_euclid(1.0)
    }

    /// The drawn envelope for this sample, triggered by the gate (ARP: the first half of each period).
    #[inline]
    fn env_step(&mut self) -> f64 {
        let ph = self.clock();
        let (opened, open) = if self.p.source == SRC_ARP {
            let open = ph < 0.5;
            let o = (open && !self.arp_prev_open, open);
            self.arp_prev_open = open;
            o
        } else {
            (self.gate.opened, self.gate.open)
        };
        match self.p.env_mode {
            ENV_ONESHOT | ENV_RETRIG => {
                let v = self.envp.step(&self.p.env_curve, opened, open, self.p.env_mode == ENV_RETRIG);
                self.env_ph = self.envp.playing().unwrap_or(-1.0);
                v
            }
            m => {
                // LOOP / CYCLE: the curve over one RATE period, its phase the clock
                let g = self.envp.warp;
                let lit = m == ENV_CYCLE || open;
                let target = if lit { env_level(&self.p.env_curve, if g == 1.0 { ph } else { ph.powf(g) }) } else { 0.0 };
                self.env_out += (target - self.env_out) * self.env_c;
                self.env_ph = if lit { ph } else { -1.0 };
                self.env_out
            }
        }
    }

    /// Restart target `j` mid-signal: settle it at the quietest of the samples TG_WARM_N / 2 .. TG_WARM_N back, then run it over
    /// what it heard since (its input is the delayed input, gated in POST), so its DC blocker and even-part filters have seen
    /// the signal instead of taking one sample of it for DC. The outputs are dropped.
    fn wake_target(&mut self, j: usize) {
        let post = self.p.stage == STAGE_POST;
        let (inp, g, la) = (&self.inp, &self.g_ring, self.la);
        // `inp` and `g_ring` hold this sample already: d samples back is tap(la + d) / tap(d)
        let xh = |d: usize| -> [f64; 2] {
            let a = inp.tap(la + d);
            if post {
                let gd = g.tap(d);
                [a[0] * gd, a[1] * gd]
            } else {
                a
            }
        };
        let mut d0 = TG_WARM_N;
        let mut m = f64::MAX;
        for d in TG_WARM_N / 2..=TG_WARM_N {
            let x = xh(d);
            let v = x[0].abs().max(x[1].abs());
            if v < m {
                m = v;
                d0 = d;
            }
        }
        let sm = self.smoothing;
        self.tg[j].rewarm();
        for d in (1..=d0).rev() {
            let x = xh(d);
            self.tg[j].tick(x, sm);
        }
    }

    /// The sat stage on `x`: A, pushed by the MODE by p.
    #[inline]
    fn sat_stage(&mut self, x: [f64; 2]) -> [f64; 2] {
        let sm = self.smoothing;
        self.p_s = if sm { self.p_s + (self.p_t - self.p_s) * self.p_c } else { self.p_t };
        // A idle and settled (no drive, no bias, x1) hands the input back: only its bookkeeping runs
        let a = if self.sat.idle_settled() { self.sat.idle_tick(x) } else { self.sat.tick(x, sm) };
        let p = self.p_s.clamp(0.0, 1.0);
        if self.p.mode == MODE_PHASE {
            self.ph_ring.advance();
            self.ph_ring.put(a);
            if p <= 1e-6 || !self.p.sat_on {
                return a;
            }
            let mut y = [0.0; 2];
            for c in 0..2 {
                let d = p * self.ph_max * (0.5 + 0.5 * a[c].clamp(-1.0, 1.0));
                y[c] = hermite(&self.ph_ring.0[c], d);
            }
            return y;
        }
        let n = self.n_t;
        if n == 0 || (!self.targets_always && p <= 1e-6 && self.p_t <= 0.0) {
            self.t_on = false;
            self.tg_run = [false; MAX_T];
            return a;
        }
        if !self.t_on {
            self.sh_ph = 1.0;
            self.t_on = true;
        }
        // along A -> o[0] -> .. -> o[n - 1]: segment k blends o[k - 1] (A for k = 0) into o[k], so only those two run; the
        // others rest (MORPH's chain: o[1] past p = 1/3, o[2] past 2/3) after a short hold, rewarmed when they are needed again.
        // A target always leaves at a weight of 0 (no step); the one-target modes run it whenever the push is on, as before.
        let pos = p * n as f64;
        let k = (pos.floor() as usize).min(n - 1);
        let f = pos - k as f64;
        let mut o = [[0.0; 2]; MAX_T];
        for j in 0..n {
            if j == k || j + 1 == k || self.targets_always {
                self.tg_hold[j] = self.tg_hold_n;
                if !self.tg_run[j] {
                    self.wake_target(j);
                    self.tg_run[j] = true;
                }
            } else if self.tg_run[j] {
                if self.tg_hold[j] == 0 {
                    self.tg_run[j] = false;
                } else {
                    self.tg_hold[j] -= 1;
                }
            }
            if self.tg_run[j] {
                o[j] = self.tg[j].tick(x, sm);
            }
        }
        if self.p.mode == MODE_CRUSH {
            // sample-and-hold of 1 + 15 p samples on the target
            self.sh_ph += 1.0 / (1.0 + 15.0 * p);
            if self.sh_ph >= 1.0 {
                self.sh_ph -= self.sh_ph.floor();
                self.sh_v = o[0];
            }
            o[0] = self.sh_v;
        }
        let lo = if k == 0 { a } else { o[k - 1] };
        let hi = o[k];
        [lo[0] + (hi[0] - lo[0]) * f, lo[1] + (hi[1] - lo[1]) * f]
    }

    #[inline]
    pub fn tick(&mut self, inp: [f64; 2], key: Option<[f64; 2]>) -> (f64, f64) {
        // scalars only: the parameter struct carries a curve, too big to copy per sample
        let (source, invert, gate_op, stage, bypass, thresh) = (self.p.source, self.p.invert, self.p.gate_op, self.p.stage, self.p.bypass, self.p.thresh);
        let sm = self.smoothing;
        self.in_s = if sm { self.in_s + (self.in_t - self.in_s) * self.sm_c } else { self.in_t };
        let inp = [inp[0] * self.in_s, inp[1] * self.in_s];
        self.ipk[0] = self.ipk[0].max(inp[0].abs());
        self.ipk[1] = self.ipk[1].max(inp[1].abs());
        let vel_src = self.p.vel_source();
        self.arp_ph += self.arp_inc;
        if self.arp_ph >= 1.0 {
            self.arp_ph -= 1.0;
        }

        // key -> detector -> gate (the key is not delayed: the lookahead is the audio's)
        let raw = match source {
            SRC_DRY | SRC_ARP => Some(inp),
            SRC_EXT => Some(key.unwrap_or([0.0; 2])),
            _ => None,
        };
        let k = self.key.tick(raw, 0);
        let ka = k[0].abs().max(k[1].abs());
        self.kpk = self.kpk.max(ka);
        let ge = match source {
            SRC_MIDI => self.gate.step_held(self.n_held > 0),
            SRC_ARP => {
                let a = arp_shape(self.clock(), (self.p.duty * 0.01).clamp(0.05, 0.95), self.arp_w);
                self.gate.env = a;
                self.gate.opened = a > 0.5 && !self.gate.open;
                self.gate.open = a > 0.5;
                a
            }
            _ => {
                let lv = self.det.step(ka);
                self.sc_l = self.sc_l.max(lv);
                self.gate.step_level(lv)
            }
        };
        // ENVELOPE: the drawn envelope takes the gate's place (the gate still says when)
        let e = if gate_op == OP_ENV { self.env_step() } else { ge };
        if self.gate.opened {
            self.trig = true;
        }
        if sm {
            self.floor_s += (self.floor_t - self.floor_s) * self.sm_c;
        }
        let fl = self.floor_s;
        // v: the velocity (MIDI, ARP RETRIG) or the key volume through VOL SPEED
        // (the follower's dB mapping, a log10, only when VOL> uses v: the indicator takes the bucket's loudest level instead,
        // the same value since the mapping only rises)
        let (vol_gate, vol_sat) = (self.p.vol_gate, self.p.vol_sat);
        let (vg, vs) = if vel_src {
            self.vel_s = if sm { self.vel_s + (self.vel_t - self.vel_s) * self.sm_c } else { self.vel_t };
            let v = self.vel_s;
            self.vol_v = self.vol_v.max(v);
            (1.0 + (v - 1.0) * vol_gate * 0.01, 1.0 + (v - 1.0) * vol_sat * 0.01)
        } else {
            let lv = self.follow.step(ka);
            self.sc_vl = self.sc_vl.max(lv);
            if vol_gate != 0.0 || vol_sat != 0.0 {
                let v = Follower::to_unit(lv);
                (1.0 + (v - 1.0) * vol_gate * 0.01, 1.0 + (v - 1.0) * vol_sat * 0.01)
            } else {
                (1.0, 1.0)
            }
        };
        let eg = e * vg;
        let g = if invert { 1.0 - (1.0 - fl) * eg } else { fl + (1.0 - fl) * eg };
        self.p_t = if self.p.sat_on { (self.p.depth * 0.01 * e * vs).clamp(0.0, 1.0) } else { 0.0 };

        // the processed path
        self.inp.advance();
        self.inp.put(inp);
        let a = self.inp.tap(self.la);
        let lat_s = self.sat.latency();
        let (open, opened, at) = (self.gate.open, self.gate.opened, self.blk_i);
        let vel = if vel_src { Some(self.vel_t) } else { None };
        self.midi.tick(&self.p, at, open, opened, ka, vel, self.la + lat_s, self.sr);
        self.g_ring.advance();
        self.g_ring.put(g);
        // MIDI out only / BYPASS / MUTE, settled: nobody hears the processed path, so it rests (the sat stage and COMP);
        // waking, it runs for the latency + a few samples (rewarmed) before the fade back starts
        let byp_t = if bypass || self.p.out_mode == OUT_MIDI { 1.0 } else { 0.0 };
        let mute_t = if self.p.mute && !bypass { 1.0 } else { 0.0 };
        let rest = self.byp_s == byp_t && self.mute_s == mute_t && (byp_t == 1.0 || mute_t == 1.0);
        if rest {
            if !self.resting {
                self.resting = true;
                self.t_on = false;
                self.tg_run = [false; MAX_T];
            }
        } else if self.resting {
            self.resting = false;
            self.wake = (lat_s + WAKE_N) as u32;
            self.sat.rewarm();
            self.comp.reset();
        }
        let (y, ungated) = if self.resting {
            // the push keeps moving for the editor; the scope shows the gate alone
            self.p_s = if sm { self.p_s + (self.p_t - self.p_s) * self.p_c } else { self.p_t };
            ([a[0] * g, a[1] * g], a)
        } else {
            let (y, ungated) = if stage == STAGE_PRE {
                let s = self.sat_stage(a);
                let gd = self.g_ring.tap(lat_s);
                ([s[0] * gd, s[1] * gd], s)
            } else {
                let s = self.sat_stage([a[0] * g, a[1] * g]);
                let ad = self.inp.tap(self.la + lat_s);
                (s, ad)
            };
            (self.comp.tick(y), ungated)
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
        // BYPASS, and MIDI out only: the audio passes through; MUTE: the audio out silenced (BYPASS wins). Both hold still
        // while the processed path wakes.
        if self.wake > 0 {
            self.wake -= 1;
        } else {
            self.byp_s += (byp_t - self.byp_s) * self.byp_c;
            if (self.byp_s - byp_t).abs() < 1e-6 {
                self.byp_s = byp_t;
            }
            self.mute_s += (mute_t - self.mute_s) * self.byp_c;
            if (self.mute_s - mute_t).abs() < 1e-6 {
                self.mute_s = mute_t;
            }
        }
        if self.resting {
            out = if self.mute_s >= 1.0 { [0.0; 2] } else { dry };
        } else {
            if self.byp_s > 0.0 {
                for c in 0..2 {
                    out[c] += (dry[c] - out[c]) * self.byp_s;
                }
            }
            if self.mute_s > 0.0 {
                out = [out[0] * (1.0 - self.mute_s), out[1] * (1.0 - self.mute_s)];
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
            self.kscope.push(self.sc_l as f32, self.sc_l as f32);
            let open = if self.gate.open { 1.0 } else { 0.0 };
            let _ = thresh;
            let ep = if gate_op == OP_ENV { self.env_ph } else { -1.0 };
            let vv = if self.sc_vl > 0.0 { self.vol_v.max(Follower::to_unit(self.sc_vl)) } else { self.vol_v };
            self.meter.push([g as f32, self.push() as f32, self.sc_k as f32, open, vv as f32, ep as f32]);
            self.vol_v = 0.0;
            self.sc_vl = 0.0;
            self.sc_o = 0.0;
            self.sc_p = 0.0;
            self.sc_k = 0.0;
            self.sc_l = 0.0;
            self.sc_n = 0;
        }
        (out[0], out[1])
    }
}

/// A fractional tap `d` samples back (d >= 0) from the newest sample of `r`, 4-point Hermite.
#[inline]
fn hermite<const N: usize>(r: &Delay<N>, d: f64) -> f64 {
    let i = d.floor() as usize;
    let f = d - i as f64;
    let xm1 = if i == 0 { r.tap(0) } else { r.tap(i - 1) };
    let (x0, x1, x2) = (r.tap(i), r.tap(i + 1), r.tap(i + 2));
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * f + c2) * f + c1) * f + x0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midiout::{MidiMsg, MidiOut};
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
        for os in 0..3 {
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
    fn vol_gate_sets_the_open_level_from_the_velocity() {
        let x = sine(9600, 200.0, 0.001);
        let p = GateParams { source: SRC_MIDI, hold: 0.0, release: 1.0, attack: 0.01, os: 0, ..GateParams::default() };
        let on = |vel| [NoteEvent::On { at: 1000, note: 60, ch: 1, vel }];
        let gain = |y: &[f32]| y[2000] / x[2000];
        // VOL>GATE 0: velocity ignored
        let (y, _) = run(&p, &x, None, &on(32));
        assert_eq!(gain(&y), 1.0);
        // VOL>GATE 100: the open level = velocity / 127; 50 %: halfway to it
        let (y, _) = run(&GateParams { vol_gate: 100.0, ..p }, &x, None, &on(32));
        assert!((gain(&y) - 32.0 / 127.0).abs() < 1e-4, "{}", gain(&y));
        let (y, _) = run(&GateParams { vol_gate: 50.0, ..p }, &x, None, &on(32));
        assert!((gain(&y) - (1.0 + 0.5 * (32.0 / 127.0 - 1.0))).abs() < 1e-4, "{}", gain(&y));
        // full velocity opens fully at any amount
        let (y, _) = run(&GateParams { vol_gate: 100.0, ..p }, &x, None, &on(127));
        assert!((gain(&y) - 1.0).abs() < 1e-6);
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
        let p = GateParams { gate_op: OP_ENV, env_mode: ENV_ONESHOT, sync: 0, env_curve: flat_env(), env_len: 10.0, lookahead: 3.0, os: 0, ..GateParams::default() };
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
        let p = GateParams { gate_op: OP_ENV, env_mode: ENV_ONESHOT, sync: 0, env_curve: flat_env(), env_len: 100.0, release: 2000.0, os: 0, ..GateParams::default() };
        let (y, _) = run(&p, &x, None, &[]);
        assert!(y[1000..2000].iter().any(|v| v.abs() > 0.4), "open in the first half");
        assert!(y[4000..].iter().all(|v| v.abs() < 1e-6), "closed after it, the tone still playing");
        // RETRIG repeats while the gate is open
        let (y, _) = run(&GateParams { env_mode: ENV_RETRIG, ..p }, &x, None, &[]);
        assert!(y[4800 + 1000..4800 + 2000].iter().any(|v| v.abs() > 0.4), "second cycle open");
    }

    #[test]
    fn sync_length_follows_the_tempo() {
        let mut e = GateEngine::new(SR);
        e.set_params(&GateParams { gate_op: OP_ENV, sync: 1, env_div: 9, rate_div: 3, ..GateParams::default() });
        e.set_tempo(120.0);
        assert!((e.env_len_s() - 0.5).abs() < 1e-12, "1/4 at 120 BPM");
        e.set_tempo(60.0);
        assert!((e.env_len_s() - 1.0).abs() < 1e-12);
        assert!((e.rate_s() - 0.25).abs() < 1e-12, "1/16 at 60 BPM");
    }

    /// Windows' host threads have a 1 MB stack (see the plug-in crates' guard tests): build and run the engine inside that budget.
    #[test]
    fn the_engine_fits_a_1_mb_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let mut e = GateEngine::new(SR);
                e.set_params(&GateParams { os: 2, lookahead: 10.0, depth: 50.0, ..GateParams::default() });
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

    #[test]
    fn in_gain_scales_the_input_and_what_the_key_hears() {
        let x = sine(9600, 200.0, 0.005); // -46 dB: under the -40 dB threshold
        let (y, _) = run(&GateParams::default(), &x, None, &[]);
        assert!(y[4800..].iter().all(|v| v.abs() < 1e-6));
        let (y, e) = run(&GateParams { in_gain: 12.0, ..GateParams::default() }, &x, None, &[]);
        let d = e.latency() as usize;
        let g = 10f32.powf(12.0 / 20.0);
        for i in 4800..9600 {
            assert!((y[i] - x[i - d] * g).abs() < 1e-5, "{i}");
        }
    }

    #[test]
    fn os_x1_is_the_default_and_has_no_latency() {
        let mut e = GateEngine::new(SR);
        e.set_params(&GateParams::default());
        assert_eq!(GateParams::default().os, 0);
        assert_eq!(e.latency(), 0);
    }

    /// A tone that opens the gate, then a stretch under the threshold (the gate closes).
    fn tone_then_quiet() -> Vec<f32> {
        let mut x = sine(48000, 200.0, 0.5);
        for v in x[24000..].iter_mut() {
            *v *= 0.001;
        }
        x
    }

    fn sat_base() -> GateParams {
        GateParams { reduction: 0.0, shape: 1, drive: 20.0, ..GateParams::default() }
    }

    #[test]
    fn depth_0_is_the_resting_shaper_alone_in_every_mode() {
        let x = tone_then_quiet();
        let (a, _) = run(&sat_base(), &x, None, &[]);
        for mode in 0..8 {
            let (y, e) = run(&GateParams { mode, ..sat_base() }, &x, None, &[]);
            assert_eq!(e.push(), 0.0);
            assert_eq!(y, a, "mode {mode}");
        }
    }

    #[test]
    fn every_mode_moves_the_sound_with_the_open_gate_and_lets_go_when_it_closes() {
        let x = tone_then_quiet();
        let (a, _) = run(&sat_base(), &x, None, &[]);
        for mode in 0..8 {
            let p = GateParams { mode, depth: 100.0, ..sat_base() };
            let (y, e) = run(&p, &x, None, &[]);
            let diff = |r: std::ops::Range<usize>| r.map(|i| (y[i] - a[i]).abs()).fold(0.0f32, f32::max);
            assert!(diff(12000..20000) > 0.02, "mode {mode}: open, pushed: {}", diff(12000..20000));
            assert!(diff(40000..48000) < 1e-4, "mode {mode}: closed, at rest: {}", diff(40000..48000));
            assert!(e.push() < 1e-3);
            assert!(y.iter().all(|v| v.is_finite() && v.abs() < 4.0), "mode {mode}");
        }
    }

    #[test]
    fn morph_walks_a_chain_and_ends_on_its_last_shape() {
        let (t, n) = targets(MODE_MORPH, 0, 30.0);
        assert_eq!((n, t[0].0, t[1].0, t[2].0), (3, 13, 6, 5), "TUBE > DIODE > SINE FOLD > TRI FOLD");
        let (t, n) = targets(MODE_MORPH, 6, 30.0);
        assert_eq!((n, t[0].0), (1, 5), "from SINE FOLD: TRI FOLD left");
        let (t, n) = targets(MODE_MORPH, 5, 30.0);
        assert_eq!((n, t[0].0, t[2].0), (3, 6, 0), "from TRI FOLD: backwards");
        let (t, n) = targets(MODE_MORPH, 4, 0.0);
        assert_eq!((n, t[0].0, t[0].1), (3, 13, TARGET_DRIVE), "A outside the chain; a target never runs at drive 0");
        // a full push = the chain's last shape alone (an open gate held long enough, no smoothing)
        let x = sine(24000, 200.0, 0.5);
        let p = GateParams { mode: MODE_MORPH, depth: 100.0, shape: 0, drive: 50.0, ..sat_base() };
        let (y, _) = run(&p, &x, None, &[]);
        let (z, _) = run(&GateParams { shape: 5, drive: 50.0, ..sat_base() }, &x, None, &[]);
        for i in 12000..24000 {
            assert!((y[i] - z[i]).abs() < 1e-3, "{i} {} {}", y[i], z[i]); // (the target's DC tracker warmed later than A's)
        }
    }

    #[test]
    fn vol_sat_follows_the_key_volume_and_velocity_where_there_is_one() {
        // two levels over the threshold: the gate is open in both, VOL>SAT 100 pushes less on the quiet one
        let x: Vec<f32> = (0..96000).map(|i| ((2.0 * PI * 200.0 * i as f64 / SR).sin() * if i < 48000 { 0.6 } else { 0.05 }) as f32).collect();
        let pos = |vol_sat| {
            let p = GateParams { thresh: -60.0, depth: 100.0, vol_sat, vol_speed: 100.0, ..sat_base() };
            let mut e = GateEngine::new(SR);
            e.smoothing = false;
            e.set_params(&p);
            let (mut l, mut r) = (x.clone(), x.clone());
            e.process(&mut l[..47000], &mut r[..47000], None, &[]);
            let a = e.push();
            e.process(&mut l[47000..], &mut r[47000..], None, &[]);
            (a, e.push())
        };
        let (g1, g2) = pos(0.0);
        assert!(g1 > 0.99 && g2 > 0.99);
        let (l1, l2) = pos(100.0);
        assert!(l1 > 0.9 && l2 < 0.6 && l2 > 0.1, "{l1} {l2}");
        // MIDI: the velocity, not the (absent) key
        let q = sine(9600, 200.0, 0.001);
        let p = GateParams { source: SRC_MIDI, hold: 0.0, release: 1.0, attack: 0.01, depth: 100.0, vol_sat: 100.0, ..sat_base() };
        let (_, e) = run(&p, &q, None, &[NoteEvent::On { at: 1000, note: 60, ch: 1, vel: 32 }]);
        assert!((e.push() - 32.0 / 127.0).abs() < 2e-3, "{}", e.push());
    }

    #[test]
    fn vol_gate_with_an_audio_source_opens_quiet_hits_less() {
        let x: Vec<f32> = (0..96000).map(|i| ((2.0 * PI * 200.0 * i as f64 / SR).sin() * if i < 48000 { 0.6 } else { 0.05 }) as f32).collect();
        let p = GateParams { thresh: -60.0, vol_gate: 100.0, vol_speed: 100.0, ..GateParams::default() };
        let (y, e) = run(&p, &x, None, &[]);
        let d = e.latency() as usize;
        let ratio = |r: std::ops::Range<usize>| {
            let (a, b) = r.clone().fold((0.0f32, 0.0f32), |(m, n), i| (m.max(y[i].abs()), n.max(x[i - d].abs())));
            a / b
        };
        assert!(ratio(40000..47000) > 0.9, "{}", ratio(40000..47000));
        assert!(ratio(90000..96000) < 0.7, "{}", ratio(90000..96000));
    }

    #[test]
    fn sat_off_is_no_saturation_and_no_push_at_the_same_latency() {
        let x = tone_then_quiet();
        let (clean, ec) = run(&GateParams { drive: 0.0, ..open_clean() }, &x, None, &[]);
        let (y, e) = run(&GateParams { sat_on: false, drive: 80.0, shape: 1, depth: 100.0, mode: MODE_FOLD, ..open_clean() }, &x, None, &[]);
        assert_eq!(e.latency(), ec.latency());
        assert_eq!(e.push(), 0.0);
        for i in 0..x.len() {
            assert!((y[i] - clean[i]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn comp_0_is_a_pass_through_and_more_comp_takes_more() {
        let x: Vec<f32> = (0..48000).map(|i| ((2.0 * PI * 200.0 * i as f64 / SR).sin() * if (i / 4800) % 2 == 0 { 0.8 } else { 0.1 }) as f32).collect();
        let (a, _) = run(&open_clean(), &x, None, &[]);
        let (y, mut e) = run(&GateParams { comp: 0.0, comp_speed: 90.0, ..open_clean() }, &x, None, &[]);
        assert_eq!(y, a);
        assert_eq!(e.take_comp_gr(), 0.0);
        let (_, mut e) = run(&GateParams { comp: 80.0, ..open_clean() }, &x, None, &[]);
        assert!(e.take_comp_gr() > 3.0);
    }

    #[test]
    fn arp_opens_and_closes_on_its_clock_with_duty() {
        let x = sine(48000, 200.0, 0.001); // under the threshold: only the clock opens it
        let p = GateParams { source: SRC_ARP, sync: 0, rate_hz: 10.0, duty: 25.0, smooth: 0.0, ..GateParams::default() };
        let (y, _) = run(&p, &x, None, &[]);
        // 4800 samples per period, open for the first quarter
        let pk = |r: std::ops::Range<usize>| r.map(|i| y[i].abs()).fold(0.0f32, f32::max);
        assert!(pk(4800 + 200..4800 + 1000) > 0.0009, "open early in the period");
        assert!(pk(4800 + 1300..4800 + 4700) < 1e-7, "closed past DUTY");
    }

    #[test]
    fn arp_sync_locks_to_the_transport_and_retrig_restarts_on_a_note() {
        let mut e = GateEngine::new(SR);
        e.set_params(&GateParams { source: SRC_ARP, sync: 1, rate_div: 9, ..GateParams::default() });
        e.set_transport(true, Some(2.25));
        assert!((e.arp_ph - 0.25).abs() < 1e-12, "1/4 note clock at beat 2.25: a quarter in");
        let mut e = GateEngine::new(SR);
        e.set_params(&GateParams { source: SRC_ARP, sync: 1, rate_div: 9, arp_retrig: true, ..GateParams::default() });
        e.set_transport(true, Some(2.25));
        assert_eq!(e.arp_ph, 0.0, "RETRIG keeps its own phase");
        e.arp_ph = 0.6;
        let (mut l, mut r) = (vec![0.0f32; 4], vec![0.0f32; 4]);
        e.process(&mut l, &mut r, None, &[NoteEvent::On { at: 0, note: 60, ch: 1, vel: 100 }]);
        assert!(e.arp_ph < 0.01, "a note restarts the cycle: {}", e.arp_ph);
    }

    #[test]
    fn cycle_runs_on_the_clock_whatever_the_gate_does_and_loop_only_while_open() {
        let x = sine(48000, 200.0, 0.001); // the gate stays closed
        let saw = satcomp_dsp::shapers::Curve::from_points_bends(&[(-1.0, 1.0), (1.0, -1.0)], &[], true);
        let p = GateParams { gate_op: OP_ENV, env_mode: ENV_CYCLE, env_curve: saw, sync: 0, rate_hz: 5.0, ..GateParams::default() };
        let (y, _) = run(&p, &x, None, &[]);
        assert!(y[24000..].iter().any(|v| v.abs() > 0.0009), "CYCLE plays through a closed gate");
        let (y, _) = run(&GateParams { env_mode: ENV_LOOP, ..p }, &x, None, &[]);
        assert!(y[24000..].iter().all(|v| v.abs() < 1e-7), "LOOP waits for the gate");
    }

    /// Hits: `n` bursts of a 200 Hz tone at `amps[k]`, 30 ms each, every 200 ms (silence between).
    fn bursts(amps: &[f32]) -> Vec<f32> {
        let per = (0.2 * SR) as usize;
        let on = (0.03 * SR) as usize;
        let mut x = vec![0.0f32; per * amps.len() + per];
        for (k, &a) in amps.iter().enumerate() {
            for i in 0..on {
                x[k * per + i] = a * (std::f32::consts::TAU * 200.0 * i as f32 / SR as f32).sin();
            }
        }
        x
    }

    fn midi_of(e: &GateEngine) -> Vec<MidiOut> {
        e.midi.out.clone()
    }

    fn midi_base() -> GateParams {
        GateParams { out_mode: OUT_BOTH, thresh: -30.0, hold: 5.0, release: 10.0, ..GateParams::default() }
    }

    #[test]
    fn midi_out_sends_one_note_per_opening_and_its_note_off() {
        let x = bursts(&[0.5, 0.5, 0.5]);
        let (_, e) = run(&midi_base(), &x, None, &[]);
        let m = midi_of(&e);
        let ons: Vec<_> = m.iter().filter(|o| matches!(o.msg, MidiMsg::On { .. })).collect();
        let offs: Vec<_> = m.iter().filter(|o| matches!(o.msg, MidiMsg::Off { .. })).collect();
        assert_eq!(ons.len(), 3, "{m:?}");
        assert_eq!(offs.len(), 3, "{m:?}");
        for (a, b) in ons.iter().zip(offs.iter()) {
            assert!(a.at < b.at);
            assert!(matches!(a.msg, MidiMsg::On { note: 60, ch: 1, vel: 100 }), "FIXED velocity: {:?}", a.msg);
        }
        // AUDIO sends nothing
        let (_, e) = run(&GateParams { out_mode: OUT_AUDIO, ..midi_base() }, &x, None, &[]);
        assert!(midi_of(&e).is_empty());
    }

    #[test]
    fn mapped_velocity_rises_with_the_hit() {
        let x = bursts(&[0.05, 0.15, 0.4, 0.9]);
        let p = GateParams { map_mode: MAP_MAPPED, map_target: TGT_VEL, map_in_lo: -40.0, map_in_hi: 0.0, ..midi_base() };
        let (_, e) = run(&p, &x, None, &[]);
        let vels: Vec<u8> = midi_of(&e).iter().filter_map(|o| if let MidiMsg::On { vel, .. } = o.msg { Some(vel) } else { None }).collect();
        assert_eq!(vels.len(), 4, "{vels:?}");
        assert!(vels.windows(2).all(|w| w[1] > w[0]), "monotonic: {vels:?}");
    }

    #[test]
    fn note_len_ends_the_note_on_time_and_the_note_comes_with_the_audio() {
        let x = bursts(&[0.5]);
        let p = GateParams { note_len: 100.0, lookahead: 5.0, ..midi_base() };
        let (_, e) = run(&p, &x, None, &[]);
        let m = midi_of(&e);
        let on = m.iter().find(|o| matches!(o.msg, MidiMsg::On { .. })).unwrap().at;
        let off = m.iter().find(|o| matches!(o.msg, MidiMsg::Off { .. })).unwrap().at;
        assert_eq!(off - on, (0.1 * SR) as usize, "{m:?}");
        // the hit starts at 0 and opens the gate at once: the note waits for the audio (L.AHEAD 5 ms = 240 samples)
        assert!((240..260).contains(&on), "{on}");
    }

    #[test]
    fn midi_mode_passes_the_audio_through() {
        let x = bursts(&[0.5, 0.01]);
        let p = GateParams { out_mode: OUT_MIDI, ..midi_base() };
        let (y, e) = run(&p, &x, None, &[]);
        assert_eq!(e.latency(), 0);
        for (a, b) in x.iter().zip(y.iter()) {
            assert!((a - b).abs() < 1e-6);
        }
        assert!(!midi_of(&e).is_empty());
    }

    #[test]
    fn mapped_cc_follows_the_key_while_open_and_returns_on_close() {
        let x = bursts(&[0.5]);
        let p = GateParams { map_mode: MAP_MAPPED, map_target: TGT_CC, map_cc: 74, map_smooth: 0.0, ..midi_base() };
        let (_, e) = run(&p, &x, None, &[]);
        let ccs: Vec<u8> = midi_of(&e).iter().filter_map(|o| if let MidiMsg::Cc { cc: 74, val, .. } = o.msg { Some(val) } else { None }).collect();
        assert!(ccs.iter().any(|&v| v > 100), "{ccs:?}");
        assert_eq!(*ccs.last().unwrap(), 0, "back to the bottom of the range: {ccs:?}");
    }

    #[test]
    fn len_ms_takes_length_in_ms_under_sync() {
        let mut e = GateEngine::new(SR);
        e.set_params(&GateParams { sync: 1, env_div: 9, env_len: 333.0, ..GateParams::default() });
        assert!((e.env_len_s() - 0.5).abs() < 1e-9, "1/4 at 120 BPM");
        e.set_params(&GateParams { sync: 1, env_div: 9, env_len: 333.0, len_ms: true, ..GateParams::default() });
        assert!((e.env_len_s() - 0.333).abs() < 1e-9);
    }

    #[test]
    fn mute_silences_the_audio_but_not_the_midi_and_bypass_wins() {
        let x = bursts(&[0.5, 0.5]);
        let (y, e) = run(&GateParams { mute: true, ..midi_base() }, &x, None, &[]);
        assert!(y.iter().all(|v| *v == 0.0));
        assert_eq!(midi_of(&e).iter().filter(|o| matches!(o.msg, MidiMsg::On { .. })).count(), 2);
        let (y, _) = run(&GateParams { mute: true, bypass: true, ..midi_base() }, &x, None, &[]);
        assert!(x.iter().zip(y.iter()).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    /// MIDI out only rests the processed path (x4, saturating). Waking it must not let out the audio its saturators held from
    /// before the rest: loud audio, then silence while resting, then AUDIO again stays silent.
    #[test]
    fn waking_from_midi_only_leaks_no_stale_audio() {
        let p = GateParams { os: 2, drive: 60.0, depth: 50.0, reduction: 0.0, ..GateParams::default() };
        let mut e = GateEngine::new(SR);
        e.set_params(&p);
        let loud = sine(4800, 300.0, 0.8);
        let (mut l, mut r) = (loud.clone(), loud.clone());
        e.process(&mut l, &mut r, None, &[]);
        e.set_params(&GateParams { out_mode: OUT_MIDI, ..p });
        for _ in 0..2 {
            // the fade to bypass settles in ~140 ms
            let (mut l, mut r) = (loud.clone(), loud.clone());
            e.process(&mut l, &mut r, None, &[]);
        }
        assert!(e.resting, "settled MIDI only rests");
        let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
        e.process(&mut l, &mut r, None, &[]);
        e.set_params(&p);
        let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
        e.process(&mut l, &mut r, None, &[]);
        assert!(!e.resting);
        let pk = l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(pk < 1e-6, "stale audio after waking: {pk}");
    }

    /// Resting gives the dry input exactly (MIDI out only) and silence (MUTE).
    #[test]
    fn resting_passes_the_dry_input_or_silence() {
        let x = sine(9600, 200.0, 0.5);
        let base = GateParams { drive: 40.0, depth: 80.0, comp: 50.0, ..GateParams::default() };
        let (y, e) = run(&GateParams { out_mode: OUT_MIDI, ..base }, &x, None, &[]);
        let d = e.latency() as usize;
        assert!(e.resting);
        assert!((d..x.len()).all(|i| y[i] == x[i - d]));
        let (y, e) = run(&GateParams { mute: true, ..base }, &x, None, &[]);
        assert!(e.resting);
        assert!(y.iter().all(|v| *v == 0.0));
    }

    /// MORPH rests the targets the crossfade is not using and warms them on what they missed when it comes back to them: the
    /// output stays close to targets that never rest (decaying hits that walk the push up and down the chain, x1 and x4).
    #[test]
    fn resting_morph_targets_stays_close_to_never_resting_them() {
        let x: Vec<f32> = (0..48000)
            .map(|i| {
                let t = (i % 7200) as f64 / SR;
                ((2.0 * PI * 90.0 * t).sin() * 0.8 * (-t * 9.0).exp() + (2.0 * PI * 1300.0 * i as f64 / SR).sin() * 0.05) as f32
            })
            .collect();
        for os in [0, 2] {
            let p = GateParams { drive: 30.0, depth: 90.0, os, thresh: -20.0, release: 60.0, ..GateParams::default() };
            let render = |always: bool| {
                let mut e = GateEngine::new(SR);
                e.targets_always = always;
                e.set_params(&p);
                let mut y = Vec::new();
                for c in x.chunks(512) {
                    let (mut l, mut r) = (c.to_vec(), c.to_vec());
                    e.process(&mut l, &mut r, None, &[]);
                    y.extend(l);
                }
                y
            };
            let (a, b) = (render(true), render(false));
            let (mut mx, mut ss, mut sy) = (0.0f64, 0.0f64, 0.0f64);
            for (u, v) in a.iter().zip(b.iter()) {
                let d = (*u - *v) as f64;
                mx = mx.max(d.abs());
                ss += d * d;
                sy += (*u as f64) * (*u as f64);
            }
            let rel = 10.0 * (ss / sy).log10();
            // (-34 dB / 0.15 here; the engine before target resting, which rewarmed every target on one sample at each hit,
            // scored -18 dB / 0.52)
            assert!(rel < -30.0 && mx < 0.25, "os {os}: rms {rel:.1} dB re the output, max {mx}");
        }
    }
}
