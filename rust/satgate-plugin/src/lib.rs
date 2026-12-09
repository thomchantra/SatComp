//! SatGate: a gate / envelope shaper (keyed by the input, a sidechain, MIDI notes or its own ARP square) with a saturator
//! the envelope pushes, a one-knob compressor and a drawn envelope. nih-plug shell around `satgate_dsp::GateEngine`.
//! Design: docs/internal/SatGate_spec.md (section 14, draft 4).

mod gui;
mod params;
#[allow(dead_code)] // used by the editor
mod presets;

use nih_plug::prelude::*;
use params::SatGateParams;
use satcomp_dsp::shapers::Curve;
use satcomp_dsp::{MeterRing, ScopeRing, TapRing};
use satgate_dsp::GateEngine;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// MIDI notes kept per block (more are dropped: the gate only needs on / off edges).
const MAX_EVENTS: usize = 1024;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    /// per 2 ms bucket: the gated peak and the peak before the gate (pre - out = what the gate removed)
    pub scope: Arc<ScopeRing>,
    /// per 2 ms bucket: the key level as the detector reads it (the scope's key underlay)
    pub kscope: Arc<ScopeRing>,
    /// animation values per 2 ms bucket: 0 gate gain, 1 the push, 2 key peak, 3 gate open, 4 threshold (linear), 5 the drawn
    /// envelope's playhead (-1 at rest)
    pub meter: Arc<MeterRing>,
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    // audio -> UI. Peaks accumulate with fetch_max and are consumed with swap(0).
    pub ipk: [AtomicF32; 2],
    pub opk: [AtomicF32; 2],
    /// key peak after the key filters
    pub kpk: AtomicF32,
    pub clip: AtomicBool,
    /// lowest gate gain since the UI last read it (swap(1))
    pub g_min: AtomicF32,
    /// the host connected a sidechain bus in the last block
    pub sc_present: AtomicBool,
    /// host tempo, BPM, and the drawn envelope's length in seconds (FREE: LENGTH, SYNC: the division at the tempo)
    pub tempo: AtomicF32,
    pub env_len_s: AtomicF32,
    /// I>O: the output level against the input level, 0.3 s mean square, dB (held while the input is silent)
    pub io_db: AtomicF32,
    /// COMP's most gain reduction (dB) since the editor last read it
    pub comp_gr: AtomicF32,
    /// the last MIDI note event (the MIDI monitor, the CH cell's velocity bar): bit 30 on, bits 24-28 channel (1-16), 8-14
    /// note, 0-6 velocity; and a counter
    pub midi_last: AtomicU32,
    pub midi_seq: AtomicU32,
    /// the key (DRY / EXT) as mono samples for the key filter view's spectrum; fed only while it is drawn
    pub key_tap: Arc<TapRing>,
    pub key_vis_ms: AtomicU64,
    /// the sidechain bus's peak per side (the EXT level)
    pub scpk: [AtomicF32; 2],
}

impl Shared {
    pub fn new() -> Self {
        Self {
            scope: Arc::new(ScopeRing::new()),
            kscope: Arc::new(ScopeRing::new()),
            meter: Arc::new(MeterRing::new()),
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            ipk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            kpk: AtomicF32::new(0.0),
            clip: AtomicBool::new(false),
            g_min: AtomicF32::new(1.0),
            sc_present: AtomicBool::new(false),
            tempo: AtomicF32::new(120.0),
            env_len_s: AtomicF32::new(0.25),
            io_db: AtomicF32::new(0.0),
            comp_gr: AtomicF32::new(0.0),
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

pub struct SatGate {
    params: Arc<SatGateParams>,
    shared: Arc<Shared>,
    engine: GateEngine,
    last_latency: u32,
    last_env: Curve,
    events: Vec<satgate_dsp::NoteEvent>,
    was_playing: bool,
}

impl SatGate {
    fn new_engine(&self, sr: f64) -> GateEngine {
        let mut e = GateEngine::new(sr);
        e.scope = self.shared.scope.clone();
        e.kscope = self.shared.kscope.clone();
        e.meter = self.shared.meter.clone();
        e
    }
}

impl Default for SatGate {
    fn default() -> Self {
        let shared = Arc::new(Shared::new());
        let mut engine = GateEngine::new(48000.0);
        engine.scope = shared.scope.clone();
        engine.kscope = shared.kscope.clone();
        engine.meter = shared.meter.clone();
        let params = Arc::new(SatGateParams::default());
        let last_env = params.env();
        Self { params, shared, engine, last_latency: u32::MAX, last_env, events: Vec::with_capacity(MAX_EVENTS), was_playing: false }
    }
}

impl Plugin for SatGate {
    const NAME: &'static str = "SatGate";
    const VENDOR: &'static str = "thomchantra";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // First layout = stereo + stereo sidechain (SOURCE EXT); hosts without sidechain support fall back to the second.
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
    /// SOURCE MIDI: held notes open the gate; ARP RETRIG: a note restarts the square.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    /// MIDI out (OUTPUT MIDI / BOTH): a note per gate opening; MAPPED CC / AT / PB need the controller messages.
    const MIDI_OUTPUT: MidiConfig = MidiConfig::MidiCCs;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        gui::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        let sr = buffer_config.sample_rate as f64;
        self.shared.sample_rate.store(sr as f32, Ordering::Relaxed);
        let mut engine = self.new_engine(sr);
        engine.set_params(&self.params.to_dsp());
        self.engine = engine;
        self.last_latency = self.engine.latency();
        context.set_latency_samples(self.last_latency);
        true
    }

    fn reset(&mut self) {
        let sr = self.engine.sample_rate();
        let mut engine = self.new_engine(sr);
        engine.set_params(&self.params.to_dsp_rt(&mut self.last_env));
        self.engine = engine;
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sh = &self.shared;
        let p = self.params.to_dsp_rt(&mut self.last_env);
        self.engine.set_params(&p);
        let t = context.transport();
        if let Some(bpm) = t.tempo {
            self.engine.set_tempo(bpm);
        }
        self.engine.set_transport(t.playing, t.pos_beats());
        if self.was_playing && !t.playing {
            self.engine.all_notes_off(); // a stopped transport never leaves the gate held open
        }
        self.was_playing = t.playing;
        let lat = self.engine.latency();
        if lat != self.last_latency {
            self.last_latency = lat;
            context.set_latency_samples(lat);
        }
        self.events.clear();
        while let Some(ev) = context.next_event() {
            match ev {
                NoteEvent::NoteOn { timing, channel, note, velocity, .. } => {
                    let vel = (velocity * 127.0).round().clamp(1.0, 127.0) as u8;
                    sh.midi_last.store((1 << 30) | ((channel as u32 + 1) << 24) | ((note as u32) << 8) | vel as u32, Ordering::Relaxed);
                    sh.midi_seq.fetch_add(1, Ordering::Relaxed);
                    if self.events.len() < MAX_EVENTS {
                        self.events.push(satgate_dsp::NoteEvent::On { at: timing as usize, note, ch: channel + 1, vel });
                    }
                }
                NoteEvent::NoteOff { timing, channel, note, .. } => {
                    sh.midi_last.store(((channel as u32 + 1) << 24) | ((note as u32) << 8), Ordering::Relaxed);
                    sh.midi_seq.fetch_add(1, Ordering::Relaxed);
                    if self.events.len() < MAX_EVENTS {
                        self.events.push(satgate_dsp::NoteEvent::Off { at: timing as usize, note, ch: channel + 1 });
                    }
                }
                _ => {}
            }
        }
        let sc_in = aux.inputs.first_mut().map(|b| b.as_slice_immutable());
        let sc_pair = match sc_in {
            Some([a, b]) => Some((&a[..], &b[..])),
            _ => None,
        };
        sh.sc_present.store(sc_pair.is_some(), Ordering::Relaxed);
        if let Some((a, b)) = sc_pair {
            for c in 0..2 {
                let k = if c == 0 { a } else { b };
                sh.scpk[c].fetch_max(k.iter().fold(0.0f32, |m, v| m.max(v.abs())), Ordering::Relaxed);
            }
        }
        if let [l, r] = buffer.as_slice() {
            // the key filter view's spectrum: the raw key (before IN GAIN and the filters), only while the view is drawn
            let key_on = sh.now_ms().saturating_sub(sh.key_vis_ms.load(Ordering::Relaxed)) < 300;
            if key_on && (p.source == satgate_dsp::params::SRC_DRY || p.source == satgate_dsp::params::SRC_EXT) {
                for i in 0..l.len().min(r.len()) {
                    let m = match (p.source == satgate_dsp::params::SRC_EXT, sc_pair) {
                        (true, Some((a, b))) => 0.5 * (a.get(i).copied().unwrap_or(0.0) + b.get(i).copied().unwrap_or(0.0)),
                        (true, None) => 0.0,
                        _ => 0.5 * (l[i] + r[i]),
                    };
                    sh.key_tap.push(m);
                }
            }
            self.engine.process(l, r, sc_pair, &self.events);
        }
        for m in self.engine.midi.out.iter() {
            use satgate_dsp::MidiMsg;
            let timing = m.at as u32;
            let ev = match m.msg {
                MidiMsg::On { note, ch, vel } => NoteEvent::NoteOn { timing, voice_id: None, channel: ch - 1, note, velocity: vel as f32 / 127.0 },
                MidiMsg::Off { note, ch } => NoteEvent::NoteOff { timing, voice_id: None, channel: ch - 1, note, velocity: 0.0 },
                MidiMsg::Cc { ch, cc, val } => NoteEvent::MidiCC { timing, channel: ch - 1, cc, value: val as f32 / 127.0 },
                MidiMsg::At { ch, val } => NoteEvent::MidiChannelPressure { timing, channel: ch - 1, pressure: val as f32 / 127.0 },
                MidiMsg::Pb { ch, val } => NoteEvent::MidiPitchBend { timing, channel: ch - 1, value: val as f32 / 16383.0 },
            };
            context.send_event(ev);
        }
        let e = &mut self.engine;
        for c in 0..2 {
            sh.opk[c].fetch_max(e.opk[c] as f32, Ordering::Relaxed);
            sh.ipk[c].fetch_max(e.ipk[c] as f32, Ordering::Relaxed);
        }
        if e.opk[0].max(e.opk[1]) > 1.0 {
            sh.clip.store(true, Ordering::Relaxed);
        }
        e.opk = [0.0; 2];
        e.ipk = [0.0; 2];
        sh.kpk.fetch_max(e.kpk as f32, Ordering::Relaxed);
        e.kpk = 0.0;
        sh.g_min.fetch_min(e.g_min as f32, Ordering::Relaxed);
        e.g_min = 1.0;
        e.trig = false;
        sh.comp_gr.fetch_max(e.take_comp_gr() as f32, Ordering::Relaxed);
        sh.tempo.store(e.tempo as f32, Ordering::Relaxed);
        sh.env_len_s.store(e.env_len_s() as f32, Ordering::Relaxed);
        if let Some(io) = e.io_db() {
            sh.io_db.store(io as f32, Ordering::Relaxed);
        }
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatGate {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatGt";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatGate {
    const CLAP_ID: &'static str = "com.thomchantra.satgate";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Gate / envelope shaper with a saturator the envelope pushes");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Gate, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatGate);
nih_export_clap!(SatGate);

#[cfg(test)]
mod tests {
    use super::*;
    use satgate_dsp::GateParams;

    #[test]
    fn generated_defaults_match_engine_defaults() {
        assert_eq!(SatGateParams::default().to_dsp(), GateParams::default());
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatGateParams::default();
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
        let p = SatGateParams::default();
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

    /// The shared layer's `Values::set` (what the CLI and presets use) stores exactly what the plug-in holds after the editor
    /// or a preset writes the same value.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        use nih_plug::prelude::Param;
        let p = SatGateParams::default();
        let mut v = satgate_dsp::spec::Values::default();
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
        assert_eq!(SatGateParams::from_defaults(None).values(), satgate_dsp::spec::Values::default());
    }

    #[test]
    fn ids_are_unique_and_identity_is_thomchantra() {
        let mut ids = std::collections::HashSet::new();
        for &(_, id, ..) in params::TABLE {
            assert!(ids.insert(id), "{id}");
        }
        assert_eq!(<SatGate as Vst3Plugin>::VST3_CLASS_ID.len(), 16);
        assert!(<SatGate as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
        for other in [b"thomchantraSatXC", b"thomchantraSatLm", b"thomchantraSatFl"] {
            assert_ne!(&<SatGate as Vst3Plugin>::VST3_CLASS_ID, other);
        }
    }
}

#[cfg(test)]
mod shadow_tests {
    use crate::params::SatGateParams;

    #[test]
    fn the_viewport_snapshot_takes_pending_writes_and_otherwise_equals_the_plain_one() {
        let p = SatGateParams::from_defaults(None);
        let plain = p.to_dsp();
        assert_eq!(p.to_dsp_over(&|_| None), plain);
        let d = p.to_dsp_over(&|n| match n { 2 => Some(37.0), 1 => Some(5.0), 26 => Some(1.0), _ => None });
        assert_eq!(d.drive, 37.0);
        assert_eq!(d.shape, 5);
        assert!(d.bypass);
        assert_eq!(p.to_dsp().drive, plain.drive, "the real parameters are untouched");
    }
}

/// Windows gives a host's thread 1 MB of stack (REAPER scans plug-ins on it); macOS gives 8 MB, so an oversized stack
/// temporary only shows up there. Built on a 1 MB thread here: an overflow aborts the test run.
#[cfg(test)]
mod stack_budget_tests {
    #[test]
    fn the_plugin_builds_within_a_windows_thread_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let p = <super::SatGate as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
