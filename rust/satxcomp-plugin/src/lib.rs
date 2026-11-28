//! SatXComp: 4-band multiband saturator + compressor with a post EQ. nih-plug shell around `satxcomp_dsp::XEngine`.

mod gui;
mod params;
mod presets;

use nih_plug::prelude::*;
use params::SatXCompParams;
use satcomp_dsp::shapers::Curve;
use satcomp_dsp::{ScopeRing, TapRing};
use satxcomp_dsp::XEngine;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    pub tap_out: Arc<TapRing>,
    pub tap_dry: Arc<TapRing>,
    /// per 2 ms bucket: output peak and the same with the gain reduction added back (waveform scope)
    pub scope: Arc<ScopeRing>,
    /// animation values per 2 ms bucket (live dots, level dots, gain-difference bar): replayed in audio time by the editor
    pub meter: Arc<satcomp_dsp::MeterRing>,
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    // audio -> UI. Peaks accumulate with fetch_max and are consumed with swap(0).
    pub opk: [AtomicF32; 2],
    pub clip: AtomicBool,
    pub gr_pk: [AtomicF32; 4],
    /// per band: gain lift of the upward compressor (dB, >= 0), accumulated like `gr_pk`
    pub gl_pk: [AtomicF32; 4],
    /// per band: level change across the strip, dB
    pub band_diff: [AtomicF32; 4],
    /// output limiter gain reduction (dB, positive), accumulated like `gr_pk`
    pub lim_gr_pk: AtomicF32,
    /// per band: decaying peak of the saturator input
    pub sat_vz: [AtomicF32; 4],
    /// per band: post-saturator peak since the UI last took it (fetch_max / swap(0))
    pub sat_out_pk: [AtomicF32; 4],
    pub fms: AtomicF32,
    pub diff_disp: AtomicF32,
    /// level change across the EQ stage, dB
    pub eq_diff: AtomicF32,
    pub out_meas: AtomicBool,
    pub out_mt: AtomicF32,
    // UI -> audio
    pub match_req: AtomicBool,
    /// per band: SAT GAIN level match request (UI -> audio), live loudness change across the saturator (dB), measurement
    /// state and progress, and the finished result the UI writes to the band's SAT GAIN (audio -> UI)
    pub sat_req: [AtomicBool; 4],
    pub sat_db: [AtomicF32; 4],
    pub sat_meas: [AtomicBool; 4],
    pub sat_mt: [AtomicF32; 4],
    pub sat_result: [AtomicF32; 4],
    pub sat_result_new: [AtomicBool; 4],
    pub delta_on: AtomicBool,
    /// monitor the conditioned sidechain key instead of the output (UI -> audio)
    pub sc_solo: AtomicBool,
    /// the host provided a sidechain bus in the last block (audio -> UI)
    pub sc_bus: AtomicBool,
    /// last time (ms since epoch + 1000) a spectrum view drew; the audio thread only feeds the taps while this is fresh
    pub spec_vis_ms: AtomicU64,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            tap_out: Arc::new(TapRing::new()),
            tap_dry: Arc::new(TapRing::new()),
            scope: Arc::new(ScopeRing::new()),
            meter: Arc::new(satcomp_dsp::MeterRing::new()),
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            clip: AtomicBool::new(false),
            gr_pk: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
            gl_pk: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
            band_diff: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
            lim_gr_pk: AtomicF32::new(0.0),
            sat_vz: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
            sat_out_pk: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
            fms: AtomicF32::new(1e-9),
            diff_disp: AtomicF32::new(0.0),
            eq_diff: AtomicF32::new(0.0),
            out_meas: AtomicBool::new(false),
            out_mt: AtomicF32::new(0.0),
            match_req: AtomicBool::new(false),
            sat_req: std::array::from_fn(|_| AtomicBool::new(false)),
            sat_db: std::array::from_fn(|_| AtomicF32::new(0.0)),
            sat_meas: std::array::from_fn(|_| AtomicBool::new(false)),
            sat_mt: std::array::from_fn(|_| AtomicF32::new(0.0)),
            sat_result: std::array::from_fn(|_| AtomicF32::new(0.0)),
            sat_result_new: std::array::from_fn(|_| AtomicBool::new(false)),
            delta_on: AtomicBool::new(false),
            sc_solo: AtomicBool::new(false),
            sc_bus: AtomicBool::new(true),
            spec_vis_ms: AtomicU64::new(0),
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

pub struct SatXComp {
    params: Arc<SatXCompParams>,
    shared: Arc<Shared>,
    engine: XEngine,
    last_latency: u32,
    last_curves: [Curve; 4],
}

impl SatXComp {
    fn new_engine(&self, sr: f64) -> XEngine {
        let mut e = XEngine::new(sr);
        e.tap_out = self.shared.tap_out.clone();
        e.tap_dry = self.shared.tap_dry.clone();
        e.scope = self.shared.scope.clone();
        e.meter = self.shared.meter.clone();
        e.match_trim = self.params.match_trim.load(Ordering::Relaxed) as f64;
        e
    }
}

impl Default for SatXComp {
    fn default() -> Self {
        let shared = Arc::new(Shared::new());
        let mut engine = XEngine::new(48000.0);
        engine.tap_out = shared.tap_out.clone();
        engine.tap_dry = shared.tap_dry.clone();
        engine.scope = shared.scope.clone();
        engine.meter = shared.meter.clone();
        Self { params: Arc::new(SatXCompParams::default()), shared, engine, last_latency: u32::MAX, last_curves: [Curve::linear(); 4] }
    }
}

impl Plugin for SatXComp {
    const NAME: &'static str = "SatXComp";
    const VENDOR: &'static str = "thomchantra";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // First layout = stereo + stereo sidechain; hosts without sidechain support fall back to the second.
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
        engine.set_params(&self.params.to_dsp_rt(&mut self.last_curves));
        self.engine = engine;
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sh = &self.shared;
        self.engine.set_params(&self.params.to_dsp_rt(&mut self.last_curves));
        let lat = self.engine.latency();
        if lat != self.last_latency {
            self.last_latency = lat;
            context.set_latency_samples(lat);
        }
        for b in 0..4 {
            if sh.sat_req[b].swap(false, Ordering::Relaxed) {
                self.engine.request_sat_match(b);
            }
        }
        if sh.match_req.swap(false, Ordering::Relaxed) {
            self.engine.request_match();
        }
        self.engine.delta_on = sh.delta_on.load(Ordering::Relaxed);
        self.engine.tap_on = sh.now_ms().saturating_sub(sh.spec_vis_ms.load(Ordering::Relaxed)) < 300;
        self.engine.sc_solo = sh.sc_solo.load(Ordering::Relaxed);
        let ch = buffer.as_slice();
        let sc_in = aux.inputs.first_mut().map(|b| b.as_slice_immutable());
        let sc_pair = match sc_in {
            Some([a, b]) => Some((&a[..], &b[..])),
            _ => None,
        };
        sh.sc_bus.store(sc_pair.is_some(), Ordering::Relaxed);
        if let [l, r] = ch {
            self.engine.process_sc(l, r, sc_pair);
        }
        let e = &mut self.engine;
        sh.opk[0].fetch_max(e.opk[0] as f32, Ordering::Relaxed);
        sh.opk[1].fetch_max(e.opk[1] as f32, Ordering::Relaxed);
        e.opk = [0.0; 2];
        if e.clip_f {
            sh.clip.store(true, Ordering::Relaxed);
            e.clip_f = false;
        }
        sh.lim_gr_pk.fetch_max(e.lim_gr_pk as f32, Ordering::Relaxed);
        e.lim_gr_pk = 0.0;
        for b in 0..4 {
            sh.gr_pk[b].fetch_max(e.gr_pk[b] as f32, Ordering::Relaxed);
            e.gr_pk[b] = 0.0;
            sh.gl_pk[b].fetch_max(e.gl_pk[b] as f32, Ordering::Relaxed);
            e.gl_pk[b] = 0.0;
            sh.band_diff[b].store(e.band_diff[b] as f32, Ordering::Relaxed);
        }
        for b in 0..4 {
            sh.sat_vz[b].store(e.sat_vz[b] as f32, Ordering::Relaxed);
            sh.sat_out_pk[b].fetch_max(e.sat_out[b] as f32, Ordering::Relaxed);
            e.sat_out[b] = 0.0;
            sh.sat_db[b].store(e.sat_db[b] as f32, Ordering::Relaxed);
            sh.sat_meas[b].store(e.sat_matching(b), Ordering::Relaxed);
            sh.sat_mt[b].store(e.sat_match_progress(b) as f32, Ordering::Relaxed);
            if let Some(v) = e.take_sat_result(b) {
                sh.sat_result[b].store(v as f32, Ordering::Relaxed);
                sh.sat_result_new[b].store(true, Ordering::Release);
            }
        }
        sh.fms.store(e.fms as f32, Ordering::Relaxed);
        sh.diff_disp.store(e.diff_disp as f32, Ordering::Relaxed);
        sh.eq_diff.store(e.eq_diff as f32, Ordering::Relaxed);
        sh.out_meas.store(e.out_matching(), Ordering::Relaxed);
        sh.out_mt.store(e.out_match_progress() as f32, Ordering::Relaxed);
        self.params.match_trim.store(e.match_trim as f32, Ordering::Relaxed);
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatXComp {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"thomchantraSatXC";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatXComp {
    const CLAP_ID: &'static str = "com.thomchantra.satxcomp";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("4-band saturator + compressor with EQ");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatXComp);
nih_export_clap!(SatXComp);

#[cfg(test)]
mod tests {
    use super::*;
    use satxcomp_dsp::XParams;

    #[test]
    fn generated_defaults_match_engine_defaults() {
        let p = SatXCompParams::default();
        // plug-in parameters are f32, the engine's are f64: compare the EQ Q the way the plug-in stores it
        let mut want = XParams::default();
        for b in want.eq.bands.iter_mut() {
            b.q = b.q as f32 as f64;
        }
        assert_eq!(p.to_dsp(), want);
    }

    #[test]
    fn every_table_slot_resolves_and_is_unique() {
        let p = SatXCompParams::default();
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
        assert_eq!(<SatXComp as Vst3Plugin>::VST3_CLASS_ID.len(), 16);
        assert!(<SatXComp as ClapPlugin>::CLAP_ID.starts_with("com.thomchantra."));
    }
}

#[cfg(test)]
mod shadow_tests {
    use crate::params::SatXCompParams;

    #[test]
    fn the_viewport_snapshot_takes_pending_writes_and_otherwise_equals_the_plain_one() {
        let p = SatXCompParams::from_defaults(None);
        let plain = p.to_dsp();
        let same = p.to_dsp_over(&|_| None);
        assert_eq!((same.x1, same.bands[0].drive, same.eq.tilt, same.bypass), (plain.x1, plain.bands[0].drive, plain.eq.tilt, plain.bypass));
        // the first crossover (slot 1), the low band's drive (14), the EQ tilt (145) and BYPASS (8), written but not yet applied
        let d = p.to_dsp_over(&|n| match n { 1 => Some(321.0), 14 => Some(37.0), 145 => Some(2.5), 8 => Some(1.0), _ => None });
        assert_eq!(d.x1, 321.0);
        assert_eq!(d.bands[0].drive, 37.0);
        assert_eq!(d.eq.tilt, 2.5);
        assert!(d.bypass);
        assert_eq!(d.x2, plain.x2, "the rest stays as it is");
        assert_eq!(p.to_dsp().x1, plain.x1, "the real parameters are untouched");
    }
}

/// The shared parameter layer (satxcomp_dsp::spec, also used by the CLI) against the plug-in's own parameters.
#[cfg(test)]
mod shared_layer_tests {
    use crate::params::{SatXCompParams, TABLE};
    use nih_plug::prelude::{Param, ParamPtr};

    fn held(p: &SatXCompParams, n: usize, norm: f32) -> Option<f32> {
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
        let p = SatXCompParams::from_defaults(None);
        for &(n, id, mn, mx, _) in TABLE {
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let v = mn + (mx - mn) * t;
                let got = held(&p, n, (v - mn) / (mx - mn)).unwrap();
                let step = satxcomp_dsp::spec::SPECS.iter().find(|s| s.slot == n).unwrap().step;
                assert!((got - v).abs() <= step.max(1e-4) * 0.51 + 1e-4, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// `Values::set` (the CLI's and presets' path) stores exactly what the plug-in holds after the editor or a preset writes the
    /// same value: on and off the step grid, inside and past the range. The CLI's parity rests on it.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        let p = SatXCompParams::from_defaults(None);
        let mut v = satxcomp_dsp::spec::Values::default();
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
        assert_eq!(SatXCompParams::from_defaults(None).values(), satxcomp_dsp::spec::Values::default());
        assert_eq!(TABLE.len(), satxcomp_dsp::spec::SPECS.len());
        for (e, s) in TABLE.iter().zip(satxcomp_dsp::spec::SPECS) {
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
                let p = <super::SatXComp as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
