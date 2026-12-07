//! SatEQ (pre-alpha): 7-band EQ with per-band saturation (DELTA-H / DELTA / RESID), SUM + SIDE sets.
//! nih-plug shell around `sateq_dsp::Engine`. Spec: docs/internal/SatEQ_spec.md.

mod gui;
mod params;
mod presets;

use nih_plug::prelude::*;
use params::SatEqParams;
use sateq_dsp::Engine;
use satcomp_dsp::TapRing;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    pub tap_out: Arc<TapRing>,
    /// the input lined up with the output (gain-difference shading)
    pub tap_dry: Arc<TapRing>,
    /// the same two for the side signal
    pub tap_s_out: Arc<TapRing>,
    pub tap_s_dry: Arc<TapRing>,
    /// output level against input level, dB
    pub io_db: AtomicF32,
    /// output RMS, dB
    pub rms_db: AtomicF32,
    /// per band (set * 7 + band): the dynamics' gain move at the end of the last block, dB
    pub dyn_db: [AtomicF32; 2 * sateq_dsp::NB],
    /// per band: peak into the shaper, accumulated with fetch_max and consumed with swap(0)
    pub sat_pk: [AtomicF32; 2 * sateq_dsp::NB],
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    /// output peaks (L, R), accumulated with fetch_max and consumed with swap(0)
    pub opk: [AtomicF32; 2],
    pub clip: AtomicBool,
    /// last time (ms since epoch + 1000) a spectrum view drew; the audio thread only feeds the tap while this is fresh
    pub spec_vis_ms: AtomicU64,
    /// samples processed so far (the editor's audio-time counter for pending writes: stands still while the host bypasses us)
    pub audio_samples: AtomicU64,
    /// the host connected a sidechain bus
    pub sc_bus: AtomicBool,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            tap_out: Arc::new(TapRing::new()),
            tap_dry: Arc::new(TapRing::new()),
            tap_s_out: Arc::new(TapRing::new()),
            tap_s_dry: Arc::new(TapRing::new()),
            io_db: AtomicF32::new(0.0),
            rms_db: AtomicF32::new(-120.0),
            dyn_db: std::array::from_fn(|_| AtomicF32::new(0.0)),
            sat_pk: std::array::from_fn(|_| AtomicF32::new(0.0)),
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            clip: AtomicBool::new(false),
            spec_vis_ms: AtomicU64::new(0),
            audio_samples: AtomicU64::new(0),
            sc_bus: AtomicBool::new(false),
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

pub struct SatEq {
    params: Arc<SatEqParams>,
    shared: Arc<Shared>,
    engine: Engine,
    last_latency: u32,
    /// the drawn curves as last read (the audio thread never waits for the UI's lock)
    curves: [satcomp_dsp::shapers::Curve; 2 * sateq_dsp::NB],
}

impl SatEq {
    fn new_engine(&self, sr: f64) -> Engine {
        let mut e = Engine::new(sr);
        e.tap_out = self.shared.tap_out.clone();
        e.tap_dry = self.shared.tap_dry.clone();
        e.tap_s_out = self.shared.tap_s_out.clone();
        e.tap_s_dry = self.shared.tap_s_dry.clone();
        e
    }
}

impl Default for SatEq {
    fn default() -> Self {
        let shared = Arc::new(Shared::new());
        let mut engine = Engine::new(48000.0);
        engine.tap_out = shared.tap_out.clone();
        engine.tap_dry = shared.tap_dry.clone();
        engine.tap_s_out = shared.tap_s_out.clone();
        engine.tap_s_dry = shared.tap_s_dry.clone();
        Self { params: Arc::new(SatEqParams::default()), shared, engine, last_latency: u32::MAX, curves: [satcomp_dsp::shapers::Curve::linear(); 2 * sateq_dsp::NB] }
    }
}

impl Plugin for SatEq {
    const NAME: &'static str = "SatEQ";
    const VENDOR: &'static str = "thomchantra";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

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
        // the audio thread may call this: never wait on the curve lock
        engine.set_params(&self.params.to_dsp_rt(&mut self.curves));
        self.engine = engine;
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sh = &self.shared;
        sh.audio_samples.fetch_add(buffer.samples() as u64, Ordering::Relaxed);
        self.engine.set_params(&self.params.to_dsp_rt(&mut self.curves));
        let lat = self.engine.latency();
        if lat != self.last_latency {
            self.last_latency = lat;
            context.set_latency_samples(lat);
        }
        self.engine.tap_on = sh.now_ms().saturating_sub(sh.spec_vis_ms.load(Ordering::Relaxed)) < 300;
        let sc_pair = match aux.inputs.first_mut().map(|b| b.as_slice_immutable()) {
            Some([a, b]) => Some((&a[..], &b[..])),
            _ => None,
        };
        sh.sc_bus.store(sc_pair.is_some(), Ordering::Relaxed);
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
        sh.io_db.store(e.io_db, Ordering::Relaxed);
        sh.rms_db.store(e.rms_db, Ordering::Relaxed);
        for s in 0..2 {
            for b in 0..sateq_dsp::NB {
                sh.dyn_db[s * sateq_dsp::NB + b].store(e.dyn_db[s][b], Ordering::Relaxed);
                sh.sat_pk[s * sateq_dsp::NB + b].fetch_max(std::mem::take(&mut e.sat_pk[s][b]), Ordering::Relaxed);
            }
        }
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatEq {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatEQ";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatEq {
    const CLAP_ID: &'static str = "com.thomchantra.sateq";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("7-band EQ with per-band saturation");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatEq);
nih_export_clap!(SatEq);

#[cfg(test)]
mod tests {
    use super::*;
    use sateq_dsp::EqParams;

    #[test]
    fn generated_defaults_match_engine_defaults() {
        let p = SatEqParams::from_defaults(None).to_dsp();
        let mut want = EqParams::default();
        // plug-in parameters are f32, the engine's f64: compare the way the plug-in stores them
        for s in want.sets.iter_mut() {
            for b in s.iter_mut() {
                b.freq = b.freq as f32 as f64;
                b.q = b.q as f32 as f64;
                b.drive = b.drive as f32 as f64;
                b.shape = 1;
            }
        }
        assert_eq!(p, want);
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatEqParams::from_defaults(None);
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
        assert_eq!(<SatEq as Vst3Plugin>::VST3_CLASS_ID.len(), 16);
        assert!(<SatEq as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
    }
}

/// The shared parameter layer (sateq_dsp::spec, also used by the CLI) against the plug-in's own parameters.
#[cfg(test)]
mod shared_layer_tests {
    use crate::params::{SatEqParams, TABLE};
    use nih_plug::prelude::{Param, ParamPtr};

    fn held(p: &SatEqParams, n: usize, norm: f32) -> Option<f32> {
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
        let p = SatEqParams::from_defaults(None);
        for &(n, id, mn, mx, _) in TABLE {
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let v = mn + (mx - mn) * t;
                let got = held(&p, n, (v - mn) / (mx - mn)).unwrap();
                let step = sateq_dsp::spec::SPECS.iter().find(|s| s.slot == n).unwrap().step;
                assert!((got - v).abs() <= step.max(1e-4) * 0.51 + 1e-4, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// `Values::set` (the CLI's and presets' path) stores exactly what the plug-in holds after the editor or a preset writes the
    /// same value: on and off the step grid, inside and past the range. The CLI's parity rests on it.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        let p = SatEqParams::from_defaults(None);
        let mut v = sateq_dsp::spec::Values::default();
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
        assert_eq!(SatEqParams::from_defaults(None).values(), sateq_dsp::spec::Values::default());
        assert_eq!(TABLE.len(), sateq_dsp::spec::SPECS.len());
        for (e, s) in TABLE.iter().zip(sateq_dsp::spec::SPECS) {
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
                let p = <super::SatEq as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
