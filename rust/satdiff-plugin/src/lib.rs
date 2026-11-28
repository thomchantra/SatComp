//! SatDiff: the SatComp saturator (no compressor, no EQ) plus a phase section (rotator, colour fx; later steps). nih-plug shell around
//! `satdiff_dsp::DiffEngine`.

mod gui;
mod params;
#[allow(dead_code)] // used by the editor
mod presets;

use nih_plug::prelude::*;
use params::SatDiffParams;
use satcomp_dsp::shapers::Curve;
use satcomp_dsp::{ScopeRing, TapRing};
use satdiff_dsp::DiffEngine;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    /// per 2 ms bucket: output peak and the peak ahead of the limiter
    pub scope: Arc<ScopeRing>,
    /// animation values per 2 ms bucket (live dots, level dots, gain-difference bar): replayed in audio time by the editor
    pub meter: Arc<satcomp_dsp::MeterRing>,
    /// mono output samples (spectrum / oscilloscope)
    pub tap: Arc<TapRing>,
    /// colour-fx output as mid / side (the fx viewport's stereo-field underlay)
    pub fx_mid: Arc<TapRing>,
    pub fx_side: Arc<TapRing>,
    /// input peak per channel, linear (accumulates like `opk`)
    pub ipk: [AtomicF32; 2],
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    // audio -> UI. Peaks accumulate with fetch_max and are consumed with swap(0).
    pub opk: [AtomicF32; 2],
    pub clip: AtomicBool,
    /// limiter gain reduction, dB positive
    pub gr_pk: AtomicF32,
    /// post-saturator peak (after SAT GAIN), linear
    pub sat_pk: AtomicF32,
    /// decaying peak of the saturator input (live dot on the plot)
    pub sat_vz: AtomicF32,
    /// where the MORPH blend sits right now, 0 (scene A) .. 1 (scene B)
    pub morph_pos: AtomicF32,
    /// smoothed output mean-square (RMS readout)
    pub fms: AtomicF32,
    /// loudness change across the saturator (before SAT GAIN), dB
    pub sat_db: AtomicF32,
    /// output (after OUT GAIN, before the limiter) against the dry input, 0.3 s mean square, dB (the I>O readout)
    pub io_db: AtomicF32,
    /// sat level match: measuring (audio -> UI), progress seconds, finished result (set once, UI writes SAT GAIN)
    pub sat_meas: AtomicBool,
    pub sat_mt: AtomicF32,
    pub sat_result: AtomicF32,
    pub sat_result_new: AtomicBool,
    // UI -> audio
    pub delta_on: AtomicBool,
    pub sat_req: AtomicBool,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            scope: Arc::new(ScopeRing::new()),
            meter: Arc::new(satcomp_dsp::MeterRing::new()),
            tap: Arc::new(TapRing::new()),
            fx_mid: Arc::new(TapRing::new()),
            fx_side: Arc::new(TapRing::new()),
            ipk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            clip: AtomicBool::new(false),
            gr_pk: AtomicF32::new(0.0),
            sat_pk: AtomicF32::new(0.0),
            sat_vz: AtomicF32::new(0.0),
            morph_pos: AtomicF32::new(0.0),
            fms: AtomicF32::new(1e-9),
            sat_db: AtomicF32::new(0.0),
            io_db: AtomicF32::new(0.0),
            sat_meas: AtomicBool::new(false),
            sat_mt: AtomicF32::new(0.0),
            sat_result: AtomicF32::new(0.0),
            sat_result_new: AtomicBool::new(false),
            delta_on: AtomicBool::new(false),
            sat_req: AtomicBool::new(false),
        }
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

pub struct SatDiff {
    params: Arc<SatDiffParams>,
    shared: Arc<Shared>,
    engine: DiffEngine,
    last_latency: u32,
    last_curve: [Curve; 2],
}

impl SatDiff {
    fn new_engine(&self, sr: f64) -> DiffEngine {
        let mut e = DiffEngine::new(sr);
        e.scope = self.shared.scope.clone();
        e.meter = self.shared.meter.clone();
        e.tap = self.shared.tap.clone();
        e.fx_mid = self.shared.fx_mid.clone();
        e.fx_side = self.shared.fx_side.clone();
        e
    }
}

impl Default for SatDiff {
    fn default() -> Self {
        let shared = Arc::new(Shared::new());
        let mut engine = DiffEngine::new(48000.0);
        engine.scope = shared.scope.clone();
        engine.meter = shared.meter.clone();
        engine.tap = shared.tap.clone();
        engine.fx_mid = shared.fx_mid.clone();
        engine.fx_side = shared.fx_side.clone();
        Self {
            params: Arc::new(SatDiffParams::default()),
            shared,
            engine,
            last_latency: u32::MAX,
            last_curve: [Curve::linear(); 2],
        }
    }
}

impl Plugin for SatDiff {
    const NAME: &'static str = "SatDiff";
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
        sh.ipk[0].fetch_max(e.ipk[0] as f32, Ordering::Relaxed);
        sh.ipk[1].fetch_max(e.ipk[1] as f32, Ordering::Relaxed);
        e.ipk = [0.0; 2];
        if e.clip_f {
            sh.clip.store(true, Ordering::Relaxed);
            e.clip_f = false;
        }
        sh.gr_pk.fetch_max(e.gr_pk as f32, Ordering::Relaxed);
        e.gr_pk = 0.0;
        sh.sat_pk.fetch_max(e.sat_out as f32, Ordering::Relaxed);
        e.sat_out = 0.0;
        sh.sat_vz.store(e.sat_vz as f32, Ordering::Relaxed);
        sh.morph_pos.store(e.morph_pos() as f32, Ordering::Relaxed);
        sh.fms.store(e.fms as f32, Ordering::Relaxed);
        sh.sat_db.store(e.sat_db as f32, Ordering::Relaxed);
        sh.io_db.store(e.diff_disp as f32, Ordering::Relaxed);
        sh.sat_meas.store(e.sat_matching(), Ordering::Relaxed);
        sh.sat_mt.store(e.sat_match_progress() as f32, Ordering::Relaxed);
        if let Some(v) = e.take_sat_result() {
            sh.sat_result.store(v as f32, Ordering::Relaxed);
            sh.sat_result_new.store(true, Ordering::Release);
        }
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatDiff {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatDf";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatDiff {
    const CLAP_ID: &'static str = "com.thomchantra.satdiff";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Saturator with a drawable shaper and phase tools");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatDiff);
nih_export_clap!(SatDiff);

#[cfg(test)]
mod tests {
    use super::*;
    use satdiff_dsp::DiffParams;

    #[test]
    fn generated_defaults_match_engine_defaults() {
        let p = SatDiffParams::default();
        // plug-in parameters are f32, the engine's are f64: compare the way the plug-in stores them
        // the plug-in's limiter defaults to on, the bare engine's to off
        // the plug-in starts the diffusor at 20 % STAGES (21 stages) and 50 % SPREAD, the bare engine at a plain 4-stage stack
        let want = DiffParams { lim_on: true, fx_q: 0.7f32 as f64, fx_stages: satdiff_dsp::diffuse::stages_from_pct(20.0), fx_spread: 50.0, ..DiffParams::default() };
        assert_eq!(p.to_dsp(), want);
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatDiffParams::default();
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
        assert_eq!(<SatDiff as Vst3Plugin>::VST3_CLASS_ID.len(), 16);
        assert!(<SatDiff as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
        // distinct from the other plug-ins' identities
        assert_ne!(&<SatDiff as Vst3Plugin>::VST3_CLASS_ID, b"thomchantraSatXC");
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::*;
    use crate::params::SatDiffParams;

    #[test]
    fn the_viewport_snapshot_takes_pending_writes_and_otherwise_equals_the_plain_one() {
        let p = SatDiffParams::from_defaults(None);
        let plain = p.to_dsp();
        // nothing pending: the same numbers
        let same = p.to_dsp_over(&|_| None);
        assert_eq!((same.drive, same.bias, same.shape, same.bypass), (plain.drive, plain.bias, plain.shape, plain.bypass));
        // a float (DRIVE, slot 2), an int (SHAPE, slot 1) and a bool (BYPASS, slot 26) written but not yet applied by the host
        let d = p.to_dsp_over(&|n| match n { 2 => Some(37.0), 1 => Some(5.0), 26 => Some(1.0), _ => None });
        assert_eq!(d.drive, 37.0);
        assert_eq!(d.shape, 5);
        assert!(d.bypass);
        assert_eq!(d.bias, plain.bias, "the rest stays as it is");
        assert_eq!(p.to_dsp().drive, plain.drive, "the real parameters are untouched");
    }
}

/// The shared parameter layer (satdiff_dsp::spec, also used by the CLI) against the plug-in's own parameters.
#[cfg(test)]
mod shared_layer_tests {
    use crate::params::{SatDiffParams, TABLE};
    use nih_plug::prelude::{Param, ParamPtr};

    fn held(p: &SatDiffParams, n: usize, norm: f32) -> Option<f32> {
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
        let p = SatDiffParams::from_defaults(None);
        for &(n, id, mn, mx, _) in TABLE {
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let v = mn + (mx - mn) * t;
                let got = held(&p, n, (v - mn) / (mx - mn)).unwrap();
                let step = satdiff_dsp::spec::SPECS.iter().find(|s| s.slot == n).unwrap().step;
                assert!((got - v).abs() <= step.max(1e-4) * 0.51 + 1e-4, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// `Values::set` (the CLI's and presets' path) stores exactly what the plug-in holds after the editor or a preset writes the
    /// same value: on and off the step grid, inside and past the range. The CLI's parity rests on it.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        let p = SatDiffParams::from_defaults(None);
        let mut v = satdiff_dsp::spec::Values::default();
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
        assert_eq!(SatDiffParams::from_defaults(None).values(), satdiff_dsp::spec::Values::default());
        assert_eq!(TABLE.len(), satdiff_dsp::spec::SPECS.len());
        for (e, s) in TABLE.iter().zip(satdiff_dsp::spec::SPECS) {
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
                let p = <super::SatDiff as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
