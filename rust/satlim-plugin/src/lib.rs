//! SatLim: the SatComp saturator into an oversampled clipper and a true-peak brickwall limiter. nih-plug shell around
//! `satlim_dsp::LimEngine`.

mod gui;
mod params;
#[allow(dead_code)] // used by the editor
mod presets;

use nih_plug::prelude::*;
use params::SatLimParams;
use satcomp_dsp::shapers::Curve;
use satcomp_dsp::ScopeRing;
use satlim_dsp::LimEngine;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    /// per 2 ms bucket: output peak and the same with what the clipper + limiter removed added back
    pub scope: Arc<ScopeRing>,
    /// animation values per 2 ms bucket (live dots, level dots, gain-difference bar): replayed in audio time by the editor
    pub meter: Arc<satcomp_dsp::MeterRing>,
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    // audio -> UI. Peaks accumulate with fetch_max and are consumed with swap(0).
    pub opk: [AtomicF32; 2],
    /// output true peak (also while the lookahead is off), linear
    pub tpk: AtomicF32,
    pub clip: AtomicBool,
    /// limiter gain reduction, dB positive
    pub gr_pk: AtomicF32,
    /// what the clipper took off, dB positive, accumulated like `gr_pk`
    pub clip_gr_pk: AtomicF32,
    /// post-saturator peak (after SAT GAIN), linear
    pub sat_pk: AtomicF32,
    /// decaying peak of the saturator input (live dot on the plot)
    pub sat_vz: AtomicF32,
    /// smoothed output mean-square (RMS readout)
    pub fms: AtomicF32,
    /// loudness change across the saturator (before SAT GAIN), dB
    pub sat_db: AtomicF32,
    /// sat level match: measuring (audio -> UI), progress seconds, finished result (set once, UI writes SAT GAIN)
    pub sat_meas: AtomicBool,
    pub sat_mt: AtomicF32,
    pub sat_result: AtomicF32,
    pub sat_result_new: AtomicBool,
    // UI -> audio
    pub delta_on: AtomicBool,
    /// EQUAL LOUDNESS MATCH on (a monitor like DELTA, not saved)
    pub el_on: AtomicBool,
    pub sat_req: AtomicBool,
    // audio -> UI
    /// EL MATCH: the gain it applies, dB
    pub el_db: AtomicF32,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            scope: Arc::new(ScopeRing::new()),
            meter: Arc::new(satcomp_dsp::MeterRing::new()),
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            tpk: AtomicF32::new(0.0),
            clip: AtomicBool::new(false),
            gr_pk: AtomicF32::new(0.0),
            clip_gr_pk: AtomicF32::new(0.0),
            sat_pk: AtomicF32::new(0.0),
            sat_vz: AtomicF32::new(0.0),
            fms: AtomicF32::new(1e-9),
            sat_db: AtomicF32::new(0.0),
            sat_meas: AtomicBool::new(false),
            sat_mt: AtomicF32::new(0.0),
            sat_result: AtomicF32::new(0.0),
            sat_result_new: AtomicBool::new(false),
            delta_on: AtomicBool::new(false),
            el_on: AtomicBool::new(false),
            sat_req: AtomicBool::new(false),
            el_db: AtomicF32::new(0.0),
        }
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

pub struct SatLim {
    params: Arc<SatLimParams>,
    shared: Arc<Shared>,
    engine: LimEngine,
    last_latency: u32,
    last_curve: Curve,
}

impl SatLim {
    fn new_engine(&self, sr: f64) -> LimEngine {
        let mut e = LimEngine::new(sr);
        e.scope = self.shared.scope.clone();
        e.meter = self.shared.meter.clone();
        e
    }
}

impl Default for SatLim {
    fn default() -> Self {
        let shared = Arc::new(Shared::new());
        let mut engine = LimEngine::new(48000.0);
        engine.scope = shared.scope.clone();
        engine.meter = shared.meter.clone();
        Self {
            params: Arc::new(SatLimParams::default()),
            shared,
            engine,
            last_latency: u32::MAX,
            last_curve: Curve::linear(),
        }
    }
}

impl Plugin for SatLim {
    const NAME: &'static str = "SatLim";
    const VENDOR: &'static str = "thomchantra";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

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
        engine.set_params(&self.params.to_dsp_rt(&mut self.last_curve));
        self.engine = engine;
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sh = &self.shared;
        self.engine.set_params(&self.params.to_dsp_rt(&mut self.last_curve));
        let lat = self.engine.latency();
        if lat != self.last_latency {
            self.last_latency = lat;
            context.set_latency_samples(lat);
        }
        self.engine.delta_on = sh.delta_on.load(Ordering::Relaxed);
        self.engine.el_on = sh.el_on.load(Ordering::Relaxed);
        if sh.sat_req.swap(false, Ordering::Relaxed) {
            self.engine.request_sat_match();
        }
        if let [l, r] = buffer.as_slice() {
            self.engine.process(l, r);
        }
        let e = &mut self.engine;
        sh.opk[0].fetch_max(e.opk[0] as f32, Ordering::Relaxed);
        sh.opk[1].fetch_max(e.opk[1] as f32, Ordering::Relaxed);
        e.opk = [0.0; 2];
        sh.tpk.fetch_max(e.tpk as f32, Ordering::Relaxed);
        e.tpk = 0.0;
        if e.clip_f {
            sh.clip.store(true, Ordering::Relaxed);
            e.clip_f = false;
        }
        sh.gr_pk.fetch_max(e.gr_pk as f32, Ordering::Relaxed);
        e.gr_pk = 0.0;
        sh.clip_gr_pk.fetch_max(e.clip_gr_pk as f32, Ordering::Relaxed);
        e.clip_gr_pk = 0.0;
        sh.sat_pk.fetch_max(e.sat_out as f32, Ordering::Relaxed);
        e.sat_out = 0.0;
        sh.sat_vz.store(e.sat_vz as f32, Ordering::Relaxed);
        sh.fms.store(e.fms as f32, Ordering::Relaxed);
        sh.sat_db.store(e.sat_db as f32, Ordering::Relaxed);
        sh.el_db.store(e.el_db() as f32, Ordering::Relaxed);
        sh.sat_meas.store(e.sat_matching(), Ordering::Relaxed);
        sh.sat_mt.store(e.sat_match_progress() as f32, Ordering::Relaxed);
        if let Some(v) = e.take_sat_result() {
            sh.sat_result.store(v as f32, Ordering::Relaxed);
            sh.sat_result_new.store(true, Ordering::Release);
        }
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatLim {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatLm";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatLim {
    const CLAP_ID: &'static str = "com.thomchantra.satlim";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Saturator into a clipper and a true-peak limiter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Limiter, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatLim);
nih_export_clap!(SatLim);

#[cfg(test)]
mod tests {
    use super::*;
    use satlim_dsp::LimParams;

    #[test]
    fn generated_defaults_match_engine_defaults() {
        let p = SatLimParams::default();
        // plug-in parameters are f32, the engine's are f64: compare the way the plug-in stores them
        let want = LimParams { ceiling: -0.3f32 as f64, ..LimParams::default() };
        assert_eq!(p.to_dsp(), want);
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatLimParams::default();
        let mut seen = std::collections::HashSet::new();
        for &(n, id, mn, mx, df) in params::TABLE {
            assert!(n < params::SLOTS, "{id}");
            assert!(seen.insert(n), "slot {n} used twice");
            assert!(p.ptr(n).is_some(), "{id}");
            assert!(mn < mx && df >= mn && df <= mx, "{id} range");
        }
    }

    /// The editor writes a value as `(v - min) / (max - min)` and reads it back the same way (satcomp-ui kit), so every
    /// parameter's range must be linear: the plug-in must hold the value the editor shows. (A skewed Release made 80 ms 5 ms.)
    #[test]
    fn every_parameter_holds_the_value_the_editor_writes() {
        use nih_plug::prelude::Param;
        let p = SatLimParams::default();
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
                // floats snap to their step (0.1 or 1 here), ints and switches to whole numbers
                assert!((got - v).abs() <= 0.51, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// The shared layer's `Values::set` (what the CLI and presets use) stores exactly what the plug-in holds after the editor
    /// or a preset writes the same value: on and off the step grid, inside and past the range. The CLI's parity rests on it.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        use nih_plug::prelude::Param;
        let p = SatLimParams::default();
        let mut v = satlim_dsp::spec::Values::default();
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

    /// The plug-in's defaults read through the shared layer are the shared layer's own defaults.
    #[test]
    fn the_plug_in_defaults_are_the_shared_defaults() {
        assert_eq!(SatLimParams::from_defaults(None).values(), satlim_dsp::spec::Values::default());
    }

    #[test]
    fn ids_are_unique_and_identity_is_thomchantra() {
        let mut ids = std::collections::HashSet::new();
        for &(_, id, ..) in params::TABLE {
            assert!(ids.insert(id), "{id}");
        }
        assert_eq!(<SatLim as Vst3Plugin>::VST3_CLASS_ID.len(), 16);
        assert!(<SatLim as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
        // distinct from the other plug-ins' identities
        assert_ne!(&<SatLim as Vst3Plugin>::VST3_CLASS_ID, b"thomchantraSatXC");
    }
}

#[cfg(test)]
mod shadow_tests {
    use crate::params::SatLimParams;

    #[test]
    fn the_viewport_snapshot_takes_pending_writes_and_otherwise_equals_the_plain_one() {
        let p = SatLimParams::from_defaults(None);
        let plain = p.to_dsp();
        let same = p.to_dsp_over(&|_| None);
        assert_eq!((same.drive, same.shape, same.bypass), (plain.drive, plain.shape, plain.bypass));
        let d = p.to_dsp_over(&|n| match n { 2 => Some(37.0), 1 => Some(5.0), 26 => Some(1.0), _ => None });
        assert_eq!(d.drive, 37.0);
        assert_eq!(d.shape, 5);
        assert!(d.bypass);
        assert_eq!(p.to_dsp().drive, plain.drive, "the real parameters are untouched");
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
                let p = <super::SatLim as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
