//! SatFilt (pre-alpha lab build): filter (ladder / SVF / warp / K35) with a saturation stage. nih-plug shell around
//! `satfilt_dsp::Engine`; every audit control is exposed. Spec: docs/internal/SatFilt_spec.md.

mod gui;
mod params;
mod presets;

use nih_plug::prelude::*;
use params::SatFiltParams;
use satcomp_dsp::TapRing;
use satfilt_dsp::Engine;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    pub tap_out: Arc<TapRing>,
    /// the input lined up with the output (gain-difference shading)
    pub tap_dry: Arc<TapRing>,
    pub tap_out_s: Arc<TapRing>,
    pub tap_dry_s: Arc<TapRing>,
    /// input peaks (L, R), like `opk`
    pub ipk: [AtomicF32; 2],
    /// scene A's cutoff modulation per channel, octaves (the viewport's underlay)
    pub lfo: [AtomicF32; 2],
    /// scene B's LFO, the same
    pub lfo_b: [AtomicF32; 2],
    /// each scene's input peak since the editor last took it (the saturator view's signal marker)
    pub sat_pk: [AtomicF32; 2],
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    /// output peaks (L, R), accumulated with fetch_max and consumed with swap(0)
    pub opk: [AtomicF32; 2],
    pub clip: AtomicBool,
    /// deepest limiter gain reduction (dB) since the editor last took it
    pub gr: AtomicF32,
    /// output level against input level (dB, slow), the IN>OUT readout
    pub io_db: AtomicF32,
    /// last time (ms since epoch + 1000) the spectrum view drew; the audio thread only feeds the tap while this is fresh
    pub spec_vis_ms: AtomicU64,
    /// samples processed so far (the editor's audio-time counter for pending writes: stands still while the host bypasses us)
    pub audio_samples: AtomicU64,
    /// the COLOR tab's view: the edited scene's colour output as mid / side, fed while `fx_vis_ms` is fresh, from scene `fx_sc`
    pub tap_fx_m: Arc<TapRing>,
    pub tap_fx_s: Arc<TapRing>,
    pub fx_vis_ms: AtomicU64,
    pub fx_sc: AtomicU64,
    /// per scene: each modulation target's live value (NaN = unmodulated), each modulator slot's position and output
    pub mod_live: [[AtomicF32; 9]; 2],
    pub mod_ph: [[AtomicF32; 4]; 2],
    pub mod_val: [[AtomicF32; 4]; 2],
    /// each slot's read position in cycles (f64 bits): the random shapes' window shows the values that play
    pub mod_pos: [[AtomicU64; 4]; 2],
    /// each slot's detector gain reduction (dB), the GR meter
    pub mod_gr: [[AtomicF32; 4]; 2],
}

impl Shared {
    pub fn new() -> Self {
        Self {
            tap_out: Arc::new(TapRing::new()),
            tap_dry: Arc::new(TapRing::new()),
            tap_out_s: Arc::new(TapRing::new()),
            tap_dry_s: Arc::new(TapRing::new()),
            ipk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            lfo: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            lfo_b: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            sat_pk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            clip: AtomicBool::new(false),
            gr: AtomicF32::new(0.0),
            io_db: AtomicF32::new(0.0),
            spec_vis_ms: AtomicU64::new(0),
            audio_samples: AtomicU64::new(0),
            tap_fx_m: Arc::new(TapRing::new()),
            tap_fx_s: Arc::new(TapRing::new()),
            fx_vis_ms: AtomicU64::new(0),
            fx_sc: AtomicU64::new(0),
            mod_live: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(f32::NAN))),
            mod_ph: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))),
            mod_val: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))),
            mod_pos: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            mod_gr: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))),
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

pub struct SatFilt {
    params: Arc<SatFiltParams>,
    shared: Arc<Shared>,
    engine: Engine,
    last_latency: u32,
    /// everything drawn as the audio thread last saw it (a locked one keeps the previous)
    last_curve: satfilt_dsp::Drawn,
}

impl SatFilt {
    fn new_engine(&self, sr: f64) -> Engine {
        let mut e = Engine::new(sr, self.params.to_dsp());
        e.tap_out = self.shared.tap_out.clone();
        e.tap_dry = self.shared.tap_dry.clone();
        e.tap_out_s = self.shared.tap_out_s.clone();
        e.tap_dry_s = self.shared.tap_dry_s.clone();
        e.tap_fx_m = self.shared.tap_fx_m.clone();
        e.tap_fx_s = self.shared.tap_fx_s.clone();
        e
    }
}

impl Default for SatFilt {
    fn default() -> Self {
        let params = Arc::new(SatFiltParams::default());
        let shared = Arc::new(Shared::new());
        let mut engine = Engine::new(48000.0, params.to_dsp());
        engine.tap_out = shared.tap_out.clone();
        engine.tap_dry = shared.tap_dry.clone();
        engine.tap_out_s = shared.tap_out_s.clone();
        engine.tap_dry_s = shared.tap_dry_s.clone();
        engine.tap_fx_m = shared.tap_fx_m.clone();
        engine.tap_fx_s = shared.tap_fx_s.clone();
        Self { params, shared, engine, last_latency: u32::MAX, last_curve: satfilt_dsp::Drawn::plain() }
    }
}

impl Plugin for SatFilt {
    const NAME: &'static str = "SatFilt";
    const VENDOR: &'static str = "thomchantra";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // First layout = stereo + stereo sidechain (the modulators' SC EXT key); hosts without sidechain support fall back to the second.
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
    /// Note-ons trigger the modulators whose source is MIDI.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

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
        self.engine = self.new_engine(sr);
        self.last_latency = self.engine.latency();
        context.set_latency_samples(self.last_latency);
        true
    }

    fn reset(&mut self) {
        let sr = self.engine.sample_rate();
        self.engine = self.new_engine(sr);
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sh = &self.shared;
        sh.audio_samples.fetch_add(buffer.samples() as u64, Ordering::Relaxed);
        self.engine.set_params(&self.params.to_dsp_rt(&mut self.last_curve));
        let t = context.transport();
        self.engine.set_transport(satfilt_dsp::Transport { playing: t.playing, tempo: t.tempo, beats: t.pos_beats() });
        let lat = self.engine.latency();
        if lat != self.last_latency {
            self.last_latency = lat;
            context.set_latency_samples(lat);
        }
        self.engine.tap_on = sh.now_ms().saturating_sub(sh.spec_vis_ms.load(Ordering::Relaxed)) < 300;
        self.engine.fx_tap_on = sh.now_ms().saturating_sub(sh.fx_vis_ms.load(Ordering::Relaxed)) < 300;
        self.engine.fx_tap_sc = sh.fx_sc.load(Ordering::Relaxed) as usize;
        while let Some(ev) = context.next_event() {
            if let NoteEvent::NoteOn { timing, .. } = ev {
                self.engine.note_on(timing);
            }
        }
        let sc_in = aux.inputs.first_mut().map(|b| b.as_slice_immutable());
        let sc_pair = match sc_in {
            Some([a, b]) => Some((&a[..], &b[..])),
            _ => None,
        };
        if let [l, r] = buffer.as_slice() {
            self.engine.process_sc(l, r, sc_pair);
        }
        let e = &mut self.engine;
        sh.opk[0].fetch_max(e.opk[0] as f32, Ordering::Relaxed);
        sh.opk[1].fetch_max(e.opk[1] as f32, Ordering::Relaxed);
        if e.opk[0].max(e.opk[1]) > 1.0 {
            sh.clip.store(true, Ordering::Relaxed);
        }
        e.opk = [0.0; 2];
        sh.ipk[0].fetch_max(e.ipk[0] as f32, Ordering::Relaxed);
        sh.ipk[1].fetch_max(e.ipk[1] as f32, Ordering::Relaxed);
        e.ipk = [0.0; 2];
        sh.lfo[0].store(e.lfo_now[0] as f32, Ordering::Relaxed);
        sh.lfo[1].store(e.lfo_now[1] as f32, Ordering::Relaxed);
        sh.lfo_b[0].store(e.lfo_now_b[0] as f32, Ordering::Relaxed);
        sh.lfo_b[1].store(e.lfo_now_b[1] as f32, Ordering::Relaxed);
        for sc in 0..2 {
            for d in 0..9 {
                sh.mod_live[sc][d].store(e.mod_live[sc][d], Ordering::Relaxed);
            }
            for k in 0..4 {
                sh.mod_ph[sc][k].store(e.mod_ph[sc][k], Ordering::Relaxed);
                sh.mod_val[sc][k].store(e.mod_val[sc][k], Ordering::Relaxed);
                sh.mod_pos[sc][k].store(e.mod_pos[sc][k].to_bits(), Ordering::Relaxed);
                sh.mod_gr[sc][k].store(e.mod_gr[sc][k], Ordering::Relaxed);
            }
        }
        let pk = e.take_sat_pk();
        sh.sat_pk[0].fetch_max(pk[0] as f32, Ordering::Relaxed);
        sh.sat_pk[1].fetch_max(pk[1] as f32, Ordering::Relaxed);
        sh.gr.fetch_max(e.gr_max as f32, Ordering::Relaxed);
        e.gr_max = 0.0;
        sh.io_db.store(e.io_db, Ordering::Relaxed);
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatFilt {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatFl";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Filter, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatFilt {
    const CLAP_ID: &'static str = "com.thomchantra.satfilt";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Ladder / SVF filter with a saturation stage");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Filter, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatFilt);
nih_export_clap!(SatFilt);

#[cfg(test)]
mod tests {
    use super::*;
    use satfilt_dsp::filter::{Family, Stage};

    #[test]
    fn defaults_map_to_the_lab_start_state() {
        let p = SatFiltParams::from_defaults(None).to_dsp();
        assert_eq!(p.f.family, Family::Ladder);
        assert_eq!(p.f.stage, Stage::Loop);
        assert_eq!(p.f.slope, 24);
        assert_eq!(p.f.fbtap, -4);
        assert_eq!(p.f.rescomp, 1.0); // baked (audit)
        assert_eq!(p.f.osc_pct, 5.0);
        assert_eq!(p.f.qmax, 10.0);
        assert!(!p.bypass && p.mix == 100.0);
    }

    #[test]
    fn slope_above_the_family_maximum_plays_as_the_maximum() {
        // the ladder is four poles: 36 / 48 dB (indices 4, 5) used to be offered and silently ran as 24 dB
        let at = |fam: f32, sl: f32| {
            params::engine_params(|n| match n {
                params::S_FAMILY => fam,
                params::S_SLOPE => sl,
                _ => params::TABLE.iter().find(|t| t.0 == n).map(|t| t.4).unwrap_or(0.0),
            })
            .f
            .slope
        };
        assert_eq!(at(0.0, 5.0), 24);
        assert_eq!(at(0.0, 3.0), 24);
        assert_eq!(at(1.0, 5.0), 48);
        assert_eq!(at(1.0, 4.0), 36);
    }

    #[test]
    fn scene_b_reads_its_own_slots_and_the_defaults_park_it() {
        let d = |n: usize| params::TABLE.iter().find(|t| t.0 == n).map(|t| t.4).unwrap_or(0.0);
        let p = params::engine_params(d);
        assert_eq!(p.route, satfilt_dsp::ROUTE_A);
        assert_eq!((p.wet_a, p.wet_b), (100.0, 100.0));
        assert_eq!(p.fb.family, p.f.family);
        // every B parameter is the A one's twin: same range and default, a distinct slot, and B writes reach scene B only
        for &(n, id, mn, mx, df) in params::TABLE {
            if let Some(&(bn, bid, bmn, bmx, bdf)) = params::TABLE.iter().find(|t| t.1 == format!("b_{id}")) {
                assert_eq!(params::bslot(n), bn, "{id}");
                assert_eq!((mn, mx, df), (bmn, bmx, bdf), "{bid}");
            }
        }
        let q = params::engine_params(|n| match n {
            params::S_ROUTE => 1.0,
            n if n == params::bslot(params::S_CUTOFF) => 3000.0,
            n if n == params::bslot(params::S_FAMILY) => 4.0,
            _ => d(n),
        });
        assert_eq!((q.route, q.fb.cutoff, q.f.cutoff), (1, 3000.0, 1000.0));
        assert_eq!(q.fb.family, Family::Dual);
        assert_eq!(q.f.family, Family::Ladder);
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatFiltParams::from_defaults(None);
        let mut seen = std::collections::HashSet::new();
        for &(n, id, mn, mx, df) in params::TABLE {
            assert!(n < params::SLOTS, "{id}");
            assert!(seen.insert(n), "slot {n} used twice");
            assert!(p.ptr(n).is_some(), "{id}");
            assert!(mn < mx && df >= mn && df <= mx, "{id} range");
        }
    }

    #[test]
    fn ids_are_unique_and_identity_is_thomchantra() {
        let mut ids = std::collections::HashSet::new();
        for &(_, id, ..) in params::TABLE {
            assert!(ids.insert(id), "{id}");
        }
        assert_eq!(<SatFilt as Vst3Plugin>::VST3_CLASS_ID.len(), 16);
        assert!(<SatFilt as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
    }

    #[test]
    fn the_kit_mapping_plain_to_normalized_is_what_the_host_parameter_uses() {
        // the widgets write `(v - min) / (max - min)` and read `min + (max - min) * normalized`: a skewed range breaks both
        // (the cutoff once jumped to 20 Hz and swept only above 3 kHz)
        let p = SatFiltParams::from_defaults(None);
        for &(n, id, mn, mx, _) in params::TABLE {
            let ptr = p.ptr(n).unwrap();
            for t in [0.0f32, 0.1, 0.37, 0.5, 0.9, 1.0] {
                let want = mn + (mx - mn) * t;
                let got = unsafe { ptr.preview_plain(t) };
                let tol = (mx - mn) * 0.002 + 0.5; // integer parameters round to a step
                assert!((got - want).abs() <= tol, "{id}: normalized {t} gives {got}, the kit expects {want}");
            }
        }
    }
}

/// The shared parameter layer (satfilt_dsp::spec, also used by the CLI) against the plug-in's own parameters.
#[cfg(test)]
mod shared_layer_tests {
    use crate::params::{SatFiltParams, TABLE};
    use nih_plug::prelude::{Param, ParamPtr};

    fn held(p: &SatFiltParams, n: usize, norm: f32) -> Option<f32> {
        Some(match p.ptr(n)? {
            ParamPtr::FloatParam(f) => unsafe { (*f).preview_plain(norm) },
            ParamPtr::IntParam(i) => unsafe { (*i).preview_plain(norm) as f32 },
            ParamPtr::BoolParam(b) => unsafe { (*b).preview_plain(norm) as i32 as f32 },
            _ => return None,
        })
    }

    /// The editor writes `(v - min) / (max - min)` and reads it back the same way (satcomp-ui kit), so every range must be
    /// linear: the plug-in holds the value the editor shows.
    #[test]
    fn every_parameter_holds_the_value_the_editor_writes() {
        let p = SatFiltParams::from_defaults(None);
        for &(n, id, mn, mx, _) in TABLE {
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let v = mn + (mx - mn) * t;
                let got = held(&p, n, (v - mn) / (mx - mn)).unwrap();
                let step = satfilt_dsp::spec::SPECS.iter().find(|s| s.slot == n).unwrap().step;
                assert!((got - v).abs() <= step.max(1e-4) * 0.51 + 1e-4, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// `Values::set` (the CLI's and presets' path) stores exactly what the plug-in holds after the editor or a preset writes the
    /// same value: on and off the step grid, inside and past the range. The CLI's parity rests on it.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        let p = SatFiltParams::from_defaults(None);
        let mut v = satfilt_dsp::spec::Values::default();
        for &(n, id, mn, mx, _) in TABLE {
            for t in [-0.1f32, 0.0, 0.013, 0.25, 0.4999, 0.5, 0.731, 1.0, 1.2] {
                let want = mn + (mx - mn) * t;
                let h = held(&p, n, ((want - mn) / (mx - mn)).clamp(0.0, 1.0)).unwrap();
                assert!(v.set(n, want), "{id}");
                assert_eq!(v.get(n).unwrap().to_bits(), h.to_bits(), "{id} = {want}: shared {} vs plug-in {h}", v.get(n).unwrap());
            }
        }
    }

    /// The plug-in's defaults read through the shared layer are the shared layer's own defaults, and the tables agree.
    #[test]
    fn the_plug_in_defaults_are_the_shared_defaults() {
        assert_eq!(SatFiltParams::from_defaults(None).values(), satfilt_dsp::spec::Values::default());
        assert_eq!(TABLE.len(), satfilt_dsp::spec::SPECS.len());
        for (e, s) in TABLE.iter().zip(satfilt_dsp::spec::SPECS) {
            assert_eq!((e.0, e.1, e.2, e.3, e.4), (s.slot, s.id, s.min, s.max, s.default));
        }
    }
}

/// Windows gives a host's thread 1 MB of stack (REAPER scans plug-ins on it); macOS gives 8 MB, so an oversized stack
/// temporary only shows up there. SatEQ 0.1.0 failed to load on Windows that way (its engine built ~225 KB of bands on the
/// stack, several times over). Built on a 1 MB thread here: an overflow aborts the test run.
#[cfg(test)]
mod stack_budget_tests {
    #[test]
    fn the_plugin_builds_within_a_windows_thread_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let p = <super::SatFilt as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
