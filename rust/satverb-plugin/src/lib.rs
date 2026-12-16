//! SatVerb: DELAY, REVERB and TEXTURE (granular VAPORIZE, SHIMMER, RESONATOR) in series in any order, a family sat strip on
//! each, three freezes, a gate / ducker on the wet. nih-plug shell around `satverb_dsp::chain::Chain`. Design:
//! docs/internal/SatVerb_spec.md section 19.

mod gui;
mod params;
#[allow(dead_code)] // used by the editor
mod presets;

use nih_plug::prelude::*;
use params::SatVerbParams;
use satcomp_dsp::{MeterRing, ScopeRing, TapRing};
use satverb_dsp::chain::Chain;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Stereo points for the goniometer: the output decimated, newest at `head - 1` (lock-free, overwritten in a ring).
pub struct XyRing {
    buf: Vec<AtomicU32>,
    head: AtomicUsize,
}

impl XyRing {
    /// 4096 points = 0.68 s at 48 kHz: room for the drawn 384 plus a ScrollClock lag over bursty host blocks
    pub const LEN: usize = 4096;

    pub fn new() -> Self {
        Self { buf: (0..2 * Self::LEN).map(|_| AtomicU32::new(0)).collect(), head: AtomicUsize::new(0) }
    }

    pub fn push(&self, l: f32, r: f32) {
        let h = self.head.load(Ordering::Relaxed);
        let i = (h % Self::LEN) * 2;
        self.buf[i].store(l.to_bits(), Ordering::Relaxed);
        self.buf[i + 1].store(r.to_bits(), Ordering::Relaxed);
        self.head.store(h + 1, Ordering::Release);
    }

    pub fn head(&self) -> usize {
        self.head.load(Ordering::Acquire)
    }

    pub fn get(&self, i: usize) -> (f32, f32) {
        let k = (i % Self::LEN) * 2;
        (f32::from_bits(self.buf[k].load(Ordering::Relaxed)), f32::from_bits(self.buf[k + 1].load(Ordering::Relaxed)))
    }
}

impl Default for XyRing {
    fn default() -> Self {
        Self::new()
    }
}

/// Grains the editor draws (VAPORIZE).
pub const GRAINS: usize = satverb_dsp::grains::VOICES;

/// VAPORIZE's grain snapshots in a ring, one every `GRAIN_EVERY` scope buckets, so the editor replays them in audio time on a
/// ScrollClock (a single latest snapshot freezes and jumps when the host delivers blocks in bursts: Linux + PulseAudio).
pub struct GrainRing {
    buf: Vec<AtomicF32>,
    n: Vec<AtomicUsize>,
    head: AtomicUsize,
}

/// scope buckets (2 ms) per grain snapshot
pub const GRAIN_EVERY: usize = 16;

impl GrainRing {
    /// 64 snapshots = 2 s at 32 ms each
    pub const SLOTS: usize = 64;

    pub fn new() -> Self {
        Self {
            buf: (0..Self::SLOTS * GRAINS * 3).map(|_| AtomicF32::new(0.0)).collect(),
            n: (0..Self::SLOTS).map(|_| AtomicUsize::new(0)).collect(),
            head: AtomicUsize::new(0),
        }
    }

    pub fn push(&self, grains: &[[f32; 3]]) {
        let h = self.head.load(Ordering::Relaxed);
        let s = h % Self::SLOTS;
        let n = grains.len().min(GRAINS);
        for (i, g) in grains[..n].iter().enumerate() {
            for k in 0..3 {
                self.buf[(s * GRAINS + i) * 3 + k].store(g[k], Ordering::Relaxed);
            }
        }
        self.n[s].store(n, Ordering::Relaxed);
        self.head.store(h + 1, Ordering::Release);
    }

    pub fn head(&self) -> usize {
        self.head.load(Ordering::Acquire)
    }

    /// Snapshot `i` (below `head`): its grain count and grain `g` as (position, age, pan).
    pub fn count(&self, i: usize) -> usize {
        self.n[i % Self::SLOTS].load(Ordering::Relaxed).min(GRAINS)
    }

    pub fn grain(&self, i: usize, g: usize) -> [f32; 3] {
        let b = ((i % Self::SLOTS) * GRAINS + g) * 3;
        [self.buf[b].load(Ordering::Relaxed), self.buf[b + 1].load(Ordering::Relaxed), self.buf[b + 2].load(Ordering::Relaxed)]
    }
}

impl Default for GrainRing {
    fn default() -> Self {
        Self::new()
    }
}

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    /// per 2 ms bucket: the DELAY module's wet peak and the input peak, for the delay's transient scope
    pub dscope: Arc<ScopeRing>,
    /// the output, every 8th sample, for the goniometer
    pub gonio: Arc<XyRing>,
    /// VAPORIZE's live grains (position 0..1 back in its buffer, negative when reversed; age 0..1; pan -1..1) and how many, about 30 times a second
    pub grains: Arc<GrainRing>,
    /// per 2 ms bucket: the wet after GATE / DUCK and before it (pre - out = what the gate took), for the GATE scope
    pub scope: Arc<ScopeRing>,
    /// the gate's key level as its detector reads it (after KEY HP / LP and RMS), bucket for bucket with `scope`: the GATE
    /// scope's key underlay (spec 23 pass-6 notes)
    pub kscope: Arc<ScopeRing>,
    /// animation values per 2 ms bucket: 0 output correlation (-1..1), 1 gate envelope (1 = open), 2 key peak, 3 wet peak,
    /// 4 LOOP freeze position (-1 while it does not play), 5 the freeze level (TAIL or LOOP, 0..1)
    pub meter: Arc<MeterRing>,
    /// a second animation ring, the same cadence: [0] the envelope's playhead along its drawing (-1 = at rest)
    pub meter2: Arc<MeterRing>,
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    // audio -> UI. Peaks accumulate with fetch_max and are consumed with swap(0).
    pub ipk: [AtomicF32; 2],
    pub opk: [AtomicF32; 2],
    pub clip: AtomicBool,
    /// a preset was loaded from the editor: the audio thread fades the old tails out (CLEAR) instead of carrying them over
    pub wipe: AtomicBool,
    /// the host connected a sidechain bus in the last block
    pub sc_present: AtomicBool,
    /// host tempo, BPM (the SYNC times)
    pub tempo: AtomicF32,
    /// I>O: the output level against the input level, 0.3 s mean square, dB (held while the input is silent)
    pub io_db: AtomicF32,
    /// each module's on / off fade 0..1 (DLY, RVB, TXT: the router chips)
    pub activity: [AtomicF32; 3],
    /// RESONATOR's lowest mode now, as a note (TRACK moves it), once a block
    pub reso_root: AtomicF32,
    /// each module's output peaks per side (DLY, RVB, TXT: their meters), fetch_max / swap(0)
    pub mpk: [[AtomicF32; 2]; 3],
    /// each slot's sat-strip input peak (the curve animations), fetch_max / swap(0)
    pub spk: [AtomicF32; 3],
    /// each slot's output as mid and side ((L+R)/2, (L-R)/2), for the band graphs' spectra
    pub slot_mid: [Arc<TapRing>; 3],
    pub slot_side: [Arc<TapRing>; 3],
    /// the output and the input as mid and side, for the output column's spectrum view (fed only while it is drawn: see
    /// `spec_vis_ms`)
    pub out_mid: Arc<TapRing>,
    pub out_side: Arc<TapRing>,
    pub dry_mid: Arc<TapRing>,
    pub dry_side: Arc<TapRing>,
    /// `now_ms` when the editor last drew the spectrum view
    pub spec_vis_ms: AtomicU64,
    /// OUT COMP's most gain reduction (dB) since the editor last read it
    pub comp_gr: AtomicF32,
    /// the delay's PUNCH GR (dB, max since the editor last read it): its button turns accent while it works
    pub punch_gr: AtomicF32,
    /// the GATE page's meters: the peak going into the gate (fetch_max / swap(0)) and the external sidechain's per side
    pub gate_in: AtomicF32,
    /// the last MIDI note event (the GATE page's monitor): bit 30 on, bits 24-28 channel (1-16), 8-14 note, 0-6 velocity; and a counter
    pub midi_last: AtomicU32,
    pub midi_seq: AtomicU32,
    /// the gate's key (DRY / EXT) as mono samples for the key filter view's spectrum; fed only while it is drawn
    pub key_tap: Arc<TapRing>,
    pub key_vis_ms: AtomicU64,
    pub scpk: [AtomicF32; 2],
}

impl Shared {
    pub fn new() -> Self {
        Self {
            dscope: Arc::new(ScopeRing::new()),
            gonio: Arc::new(XyRing::new()),
            grains: Arc::new(GrainRing::new()),
            scope: Arc::new(ScopeRing::new()),
            kscope: Arc::new(ScopeRing::new()),
            meter: Arc::new(MeterRing::new()),
            meter2: Arc::new(MeterRing::new()),
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            ipk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            clip: AtomicBool::new(false),
            wipe: AtomicBool::new(false),
            sc_present: AtomicBool::new(false),
            tempo: AtomicF32::new(120.0),
            io_db: AtomicF32::new(0.0),
            activity: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
            reso_root: AtomicF32::new(48.0),
            mpk: std::array::from_fn(|_| [AtomicF32::new(0.0), AtomicF32::new(0.0)]),
            spk: std::array::from_fn(|_| AtomicF32::new(0.0)),
            slot_mid: std::array::from_fn(|_| Arc::new(TapRing::new())),
            slot_side: std::array::from_fn(|_| Arc::new(TapRing::new())),
            out_mid: Arc::new(TapRing::new()),
            out_side: Arc::new(TapRing::new()),
            dry_mid: Arc::new(TapRing::new()),
            dry_side: Arc::new(TapRing::new()),
            spec_vis_ms: AtomicU64::new(0),
            comp_gr: AtomicF32::new(0.0),
            punch_gr: AtomicF32::new(0.0),
            gate_in: AtomicF32::new(0.0),
            midi_last: AtomicU32::new(0),
            midi_seq: AtomicU32::new(0),
            key_tap: Arc::new(TapRing::new()),
            key_vis_ms: AtomicU64::new(0),
            scpk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64 + 1000
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

/// The per-bucket taps (meters, scope) and the I>O follower.
struct Taps {
    len: usize,
    n: usize,
    /// buckets since the grains were last published, samples since the last goniometer point
    gn: usize,
    xy: usize,
    grains: [[f32; 3]; GRAINS],
    ipk: [f32; 2],
    opk: [f32; 2],
    scpk: [f32; 2],
    ms_in: f64,
    ms_out: f64,
    ms_c: f64,
}

impl Taps {
    fn new(sr: f64) -> Self {
        Self {
            len: ((sr * ScopeRing::BUCKET_S).round() as usize).max(1),
            n: 0,
            gn: 0,
            xy: 0,
            grains: [[0.0; 3]; GRAINS],
            ipk: [0.0; 2],
            opk: [0.0; 2],
            scpk: [0.0; 2],
            ms_in: 0.0,
            ms_out: 0.0,
            ms_c: 1.0 - (-1.0 / (0.3 * sr)).exp(),
        }
    }
}

pub struct SatVerb {
    params: Arc<SatVerbParams>,
    shared: Arc<Shared>,
    chain: Box<Chain>,
    taps: Taps,
    was_playing: bool,
    /// CLEAR is momentary: a rising edge of the parameter wipes the tails
    was_clear: bool,
    /// the drawn curves last read (the audio thread keeps them when the editor holds the lock)
    last_curves: [satcomp_dsp::shapers::Curve; satverb_dsp::chain::MEMBERS],
    last_env: satcomp_dsp::shapers::Curve,
    /// samples since the output last carried sound (above QUIET_LEVEL): drives the tail reported to the host
    quiet: u64,
    sr: f64,
}

/// Output below this (-140 dBFS) counts as silent for the tail report.
const QUIET_LEVEL: f32 = 1e-7;
/// The longest silent stretch a chain can still hold sound through (DELAY 4 s + GRAIN DELAY 3.5 s + pre-delay, in
/// series), plus a margin: the host is told the tail runs this long past the last sound out.
const TAIL_HOLD_S: f64 = 10.0;

impl Default for SatVerb {
    fn default() -> Self {
        let params = Arc::new(SatVerbParams::default());
        Self { params, shared: Arc::new(Shared::new()), chain: Box::new(Chain::new(48000.0)), taps: Taps::new(48000.0), was_playing: false, was_clear: false, last_curves: [satcomp_dsp::shapers::Curve::linear(); satverb_dsp::chain::MEMBERS], last_env: satverb_dsp::chain::default_env_curve(), quiet: 0, sr: 48000.0 }
    }
}

impl Plugin for SatVerb {
    const NAME: &'static str = "SatVerb";
    const VENDOR: &'static str = "thomchantra";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // First layout = stereo + stereo sidechain (GATE SOURCE EXT); hosts without sidechain support fall back to the second.
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Sidechain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];
    /// GATE SOURCE MIDI: held notes open the gate (filtered by NOTE / CH).
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        gui::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        let sr = buffer_config.sample_rate as f64;
        self.shared.sample_rate.store(sr as f32, Ordering::Relaxed);
        let mut c = Box::new(Chain::new(sr));
        c.set(&self.params.to_dsp());
        c.reset();
        self.chain = c;
        self.taps = Taps::new(sr);
        self.sr = sr;
        self.quiet = 0;
        true
    }

    fn reset(&mut self) {
        self.chain.reset();
        self.quiet = 0;
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sh = self.shared.clone();
        let t = context.transport();
        if let Some(bpm) = t.tempo {
            self.chain.set_tempo(bpm);
        }
        let playing = t.playing;
        let mut cp = self.params.to_dsp_rt(&mut self.last_curves, &mut self.last_env);
        // SOLO is saved with the project, not a parameter (spec 22.3)
        cp.solo = (self.params.solo.load(Ordering::Relaxed) & 7) as u8;
        self.chain.set(&cp);
        // SYNC ARP locks to the beat position (spec 23.2a)
        self.chain.set_transport(playing, t.pos_beats());
        let clear = self.params.clear.value();
        if clear && !self.was_clear {
            self.chain.clear();
        }
        self.was_clear = clear;
        if sh.wipe.swap(false, Ordering::Relaxed) {
            self.chain.clear();
        }
        let bypass = self.params.bypass.value();
        let key_on = sh.now_ms().saturating_sub(sh.key_vis_ms.load(Ordering::Relaxed)) < 300 && cp.gate_on;
        let ext_key = cp.gate_src == satverb_dsp::chain::SRC_EXT;
        let spec_on = sh.now_ms().saturating_sub(sh.spec_vis_ms.load(Ordering::Relaxed)) < 300;
        let sc = aux.inputs.first_mut().map(|b| b.as_slice_immutable());
        let sc_pair: Option<(&[f32], &[f32])> = match sc {
            Some([a, b]) => Some((&a[..], &b[..])),
            _ => None,
        };
        sh.sc_present.store(sc_pair.is_some(), Ordering::Relaxed);
        let Some([l, r]) = (match buffer.as_slice() {
            [l, r] => Some([l, r]),
            _ => None,
        }) else {
            return ProcessStatus::Normal;
        };
        let n = l.len();
        let e = &mut self.chain;
        if self.was_playing && !playing {
            e.notes_off();
        }
        self.was_playing = playing;
        e.begin_block(n);
        let tp = &mut self.taps;
        let mut next = context.next_event();
        for i in 0..n {
            while let Some(ev) = next {
                if ev.timing() as usize > i {
                    break;
                }
                // nih-plug's channel is 0..15, the gate's CH filter 1..16
                match ev {
                    NoteEvent::NoteOn { note, channel, velocity, .. } => {
                        e.note(true, note, channel + 1);
                        sh.midi_last.store((1 << 30) | ((channel as u32 + 1) << 24) | ((note as u32) << 8) | ((velocity * 127.0).round().clamp(1.0, 127.0) as u32), Ordering::Relaxed);
                        sh.midi_seq.fetch_add(1, Ordering::Relaxed);
                    }
                    NoteEvent::NoteOff { note, channel, velocity, .. } => {
                        e.note(false, note, channel + 1);
                        sh.midi_last.store(((channel as u32 + 1) << 24) | ((note as u32) << 8) | ((velocity * 127.0).round().clamp(0.0, 127.0) as u32), Ordering::Relaxed);
                        sh.midi_seq.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => {}
                }
                next = context.next_event();
            }
            let x = [l[i] as f64, r[i] as f64];
            let key = sc_pair.map(|(a, b)| [a[i] as f64, b[i] as f64]);
            if key_on && cp.gate_src != satverb_dsp::chain::SRC_MIDI && cp.gate_src != satverb_dsp::chain::SRC_ARP {
                let m = match (ext_key, key) {
                    (true, Some(k)) => 0.5 * (k[0] + k[1]),
                    (true, None) => 0.0,
                    _ => 0.5 * (x[0] + x[1]),
                };
                sh.key_tap.push(m as f32);
            }
            if let Some(k) = key {
                tp.scpk[0] = tp.scpk[0].max(k[0].abs() as f32);
                tp.scpk[1] = tp.scpk[1].max(k[1].abs() as f32);
            }
            let y = e.tick_key(x, key);
            let y = if bypass { x } else { y };
            l[i] = y[0] as f32;
            r[i] = y[1] as f32;
            if spec_on {
                sh.out_mid.push((0.5 * (y[0] + y[1])) as f32);
                sh.out_side.push((0.5 * (y[0] - y[1])) as f32);
                sh.dry_mid.push((0.5 * (x[0] + x[1])) as f32);
                sh.dry_side.push((0.5 * (x[0] - x[1])) as f32);
            }
            for (k, o) in e.slot_y.iter().enumerate() {
                sh.slot_mid[k].push((0.5 * (o[0] + o[1])) as f32);
                sh.slot_side[k].push((0.5 * (o[0] - o[1])) as f32);
            }
            for c in 0..2 {
                tp.ipk[c] = tp.ipk[c].max(x[c].abs() as f32);
                tp.opk[c] = tp.opk[c].max(y[c].abs() as f32);
            }
            tp.ms_in += (0.5 * (x[0] * x[0] + x[1] * x[1]) - tp.ms_in) * tp.ms_c;
            tp.ms_out += (0.5 * (y[0] * y[0] + y[1] * y[1]) - tp.ms_out) * tp.ms_c;
            tp.xy += 1;
            if tp.xy >= 8 {
                tp.xy = 0;
                sh.gonio.push(y[0] as f32, y[1] as f32);
            }
            tp.n += 1;
            if tp.n >= tp.len {
                tp.n = 0;
                let pk = e.take_peaks();
                sh.scope.push(pk[2] as f32, pk[1] as f32);
                sh.kscope.push(pk[3] as f32, pk[3] as f32);
                sh.gate_in.fetch_max(pk[1] as f32, Ordering::Relaxed);
                let dpk = std::mem::take(&mut e.delay.pk);
                sh.dscope.push(dpk as f32, pk[0] as f32);
                tp.gn += 1;
                if tp.gn >= GRAIN_EVERY {
                    tp.gn = 0;
                    let n = e.grains(&mut tp.grains);
                    sh.grains.push(&tp.grains[..n]);
                }
                let frz = e.tail_frozen().max(e.loop_level());
                let lp = e.loop_pos().map(|p| p as f32).unwrap_or(-1.0);
                let gate = if e.params().gate_on { e.gate_env() as f32 } else { 1.0 };
                sh.meter.push([e.correlation() as f32, gate, pk[3] as f32, pk[2] as f32, lp, frz as f32]);
                sh.meter2.push([e.env_playhead().map(|p| p as f32).unwrap_or(-1.0), 0.0, 0.0, 0.0, 0.0, 0.0]);
            }
        }
        // drain events past the block end
        while next.is_some() {
            next = context.next_event();
        }
        for c in 0..2 {
            sh.ipk[c].fetch_max(tp.ipk[c], Ordering::Relaxed);
            sh.opk[c].fetch_max(tp.opk[c], Ordering::Relaxed);
        }
        // Tail report: a reverb rings on after its input stops, so the host must keep calling process. With the plain
        // Normal status the VST3 wrapper answers getTailSamples() = 0 (kNoTail) and REAPER thins out / stops the
        // calls once the input is silent, which chopped SHIMMER / VAST tails mid-decay. Keep alive while sound comes
        // out, then count down TAIL_HOLD_S of silence before letting the host sleep the plug-in.
        if tp.opk[0].max(tp.opk[1]) > QUIET_LEVEL {
            self.quiet = 0;
        } else {
            self.quiet = self.quiet.saturating_add(n as u64);
        }
        let hold = (TAIL_HOLD_S * self.sr) as u64;
        let status = if self.quiet == 0 {
            ProcessStatus::KeepAlive
        } else if self.quiet < hold {
            ProcessStatus::Tail((hold - self.quiet) as u32)
        } else {
            ProcessStatus::Normal
        };
        if tp.opk[0].max(tp.opk[1]) > 1.0 {
            sh.clip.store(true, Ordering::Relaxed);
        }
        for c in 0..2 {
            sh.scpk[c].fetch_max(tp.scpk[c], Ordering::Relaxed);
        }
        tp.ipk = [0.0; 2];
        tp.opk = [0.0; 2];
        tp.scpk = [0.0; 2];
        sh.tempo.store(e.tempo() as f32, Ordering::Relaxed);
        sh.reso_root.store(e.reso_root() as f32, Ordering::Relaxed);
        for (a, v) in sh.activity.iter().zip(e.activity()) {
            a.store(v as f32, Ordering::Relaxed);
        }
        for (dst, src) in sh.mpk.iter().zip(e.take_module_peaks()) {
            dst[0].fetch_max(src[0] as f32, Ordering::Relaxed);
            dst[1].fetch_max(src[1] as f32, Ordering::Relaxed);
        }
        sh.comp_gr.fetch_max(e.take_comp_gr() as f32, Ordering::Relaxed);
        sh.punch_gr.fetch_max(e.take_punch_gr() as f32, Ordering::Relaxed);
        for (dst, src) in sh.spk.iter().zip(e.take_sat_peaks()) {
            dst.fetch_max(src as f32, Ordering::Relaxed);
        }
        if tp.ms_in > 1e-9 {
            sh.io_db.store((10.0 * (tp.ms_out.max(1e-12) / tp.ms_in).log10()) as f32, Ordering::Relaxed);
        }
        status
    }
}

impl Vst3Plugin for SatVerb {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatVb";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb, Vst3SubCategory::Delay];
}

impl ClapPlugin for SatVerb {
    const CLAP_ID: &'static str = "com.thomchantra.satverb";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Delay, reverb and texture in any order, a saturator on each, three freezes");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Reverb, ClapFeature::Delay, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatVerb);
nih_export_clap!(SatVerb);

#[cfg(test)]
mod tests {
    use super::*;
    use satverb_dsp::chain::ChainParams;

    #[test]
    fn generated_defaults_match_engine_defaults() {
        assert_eq!(SatVerbParams::default().to_dsp(), ChainParams::default());
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatVerbParams::default();
        let mut seen = std::collections::HashSet::new();
        for &(n, id, mn, mx, df) in params::TABLE {
            assert!(n < params::SLOTS, "{id}");
            assert!(seen.insert(n), "slot {n} used twice");
            assert!(p.ptr(n).is_some(), "{id}");
            assert!(mn < mx && df >= mn && df <= mx, "{id} range");
        }
    }

    /// The editor writes a value as `(v - min) / (max - min)` and reads it back the same way (satcomp-ui kit), so every
    /// parameter's range must be linear: the plug-in must hold the value the editor shows.
    #[test]
    fn every_parameter_holds_the_value_the_editor_writes() {
        use nih_plug::prelude::Param;
        let p = SatVerbParams::default();
        for &(n, id, mn, mx, _) in params::TABLE {
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let v = mn + (mx - mn) * t;
                let norm = (v - mn) / (mx - mn);
                let got = match p.ptr(n).unwrap() {
                    ParamPtr::FloatParam(f) => unsafe { (*f).preview_plain(norm) },
                    ParamPtr::IntParam(i) => unsafe { (*i).preview_plain(norm) as f32 },
                    ParamPtr::BoolParam(b) => unsafe { (*b).preview_plain(norm) as i32 as f32 },
                    _ => continue,
                };
                assert!((got - v).abs() <= 0.51, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// The shared layer's `Values::set` (what the CLI and presets use) stores exactly what the plug-in holds.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        use nih_plug::prelude::Param;
        let p = SatVerbParams::default();
        let mut v = satverb_dsp::spec::Values::default();
        for &(n, id, mn, mx, _) in params::TABLE {
            for t in [-0.1f32, 0.0, 0.013, 0.25, 0.4999, 0.5, 0.731, 1.0, 1.2] {
                let want = mn + (mx - mn) * t;
                let norm = ((want - mn) / (mx - mn)).clamp(0.0, 1.0);
                let held = match p.ptr(n).unwrap() {
                    ParamPtr::FloatParam(f) => unsafe { (*f).preview_plain(norm) },
                    ParamPtr::IntParam(i) => unsafe { (*i).preview_plain(norm) as f32 },
                    ParamPtr::BoolParam(b) => unsafe { (*b).preview_plain(norm) as i32 as f32 },
                    _ => continue,
                };
                assert!(v.set(n, want), "{id}");
                assert_eq!(v.get(n).unwrap().to_bits(), held.to_bits(), "{id} = {want}: shared {} vs plug-in {held}", v.get(n).unwrap());
            }
        }
        assert!(!v.set(0, 1.0) && v.get(0).is_none(), "slot 0 is not a parameter");
    }

    #[test]
    fn the_plug_in_defaults_are_the_shared_defaults() {
        assert_eq!(SatVerbParams::from_defaults(None).values(), satverb_dsp::spec::Values::default());
    }

    #[test]
    fn ids_are_unique_and_identity_is_thomchantra() {
        let mut ids = std::collections::HashSet::new();
        for &(_, id, ..) in params::TABLE {
            assert!(ids.insert(id), "{id}");
        }
        assert!(<SatVerb as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
        for other in [b"thomchantraSatGt", b"thomchantraSatXC", b"thomchantraSatLm", b"thomchantraSatFl"] {
            assert_ne!(&<SatVerb as Vst3Plugin>::VST3_CLASS_ID, other);
        }
    }
}

#[cfg(test)]
mod shadow_tests {
    use crate::params::SatVerbParams;

    #[test]
    fn the_viewport_snapshot_takes_pending_writes_and_otherwise_equals_the_plain_one() {
        let p = SatVerbParams::from_defaults(None);
        let plain = p.to_dsp();
        assert_eq!(p.to_dsp_over(&|_| None), plain);
        // CLOUD's DRIVE (its bank starts at 290: strip at + 11, DRIVE + 2) and SLOT 2
        let d = p.to_dsp_over(&|n| match n { 303 => Some(37.0), 4 => Some(6.0), _ => None });
        assert_eq!(d.reverbs[3].sat.drive, 0.37);
        assert_eq!(d.slots[1], 6);
        assert_eq!(p.to_dsp().reverbs[3].sat.drive, plain.reverbs[3].sat.drive, "the real parameters are untouched");
    }
}

/// Windows gives a host's thread 1 MB of stack (REAPER scans plug-ins on it): the plug-in must build within it.
#[cfg(test)]
mod stack_budget_tests {
    #[test]
    fn the_plugin_builds_within_a_windows_thread_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let p = <super::SatVerb as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
