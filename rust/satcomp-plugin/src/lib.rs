mod gui;
mod params;
mod presets;

use nih_plug::prelude::*;
use params::SatCompParams;
use satcomp_dsp::{Engine, ScopeRing, TapRing};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// State shared between the audio thread and the editor (all lock-free).
pub struct Shared {
    pub tap: Arc<TapRing>,
    pub scope: Arc<ScopeRing>,
    /// animation values per 2 ms bucket (live dots, level dots, gain-difference bar): replayed in audio time by the editor
    pub meter: Arc<satcomp_dsp::MeterRing>,
    pub epoch: Instant,
    pub sample_rate: AtomicF32,
    // audio -> UI. Peaks accumulate with fetch_max and are consumed with swap(0).
    pub opk: [AtomicF32; 2],
    pub clip: AtomicBool,
    pub gr_pk: AtomicF32,
    /// upward compressor lift (dB, positive), accumulated like `gr_pk`
    pub gl_pk: AtomicF32,
    /// peak limiter gain reduction (dB, positive), accumulated like `gr_pk`
    pub lim_gr_pk: AtomicF32,
    /// post-saturator peak (linear), accumulated and consumed like `opk`
    pub sat_pk: AtomicF32,
    pub fms: AtomicF32,
    pub vz_lv: AtomicF32,
    pub sat_vz: AtomicF32,
    pub diff_disp: AtomicF32,
    pub sat_db: AtomicF32,
    pub out_meas: AtomicBool,
    pub out_mt: AtomicF32,
    pub sat_meas: AtomicBool,
    pub sat_mt: AtomicF32,
    pub sat_result: AtomicF32,
    pub sat_result_new: AtomicBool,
    // UI -> audio
    pub match_req: AtomicBool,
    pub sat_req: AtomicBool,
    pub delta_on: AtomicBool,
    pub eq_vis_ms: AtomicU64,
    pub eq_vs: AtomicUsize,
    /// UI -> audio: solo the sidechain signal (monitor only, never stored).
    pub sc_solo: AtomicBool,
    /// audio -> UI: the host gave us a sidechain bus (so the SC switch can take effect) and main level at the comp input.
    pub sc_bus: AtomicBool,
    pub mn_lv: AtomicF32,
}

impl Shared {
    fn new() -> Self {
        Self {
            tap: Arc::new(TapRing::new()),
            scope: Arc::new(ScopeRing::new()),
            meter: Arc::new(satcomp_dsp::MeterRing::new()),
            epoch: Instant::now(),
            sample_rate: AtomicF32::new(48000.0),
            opk: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
            clip: AtomicBool::new(false),
            gr_pk: AtomicF32::new(0.0),
            gl_pk: AtomicF32::new(0.0),
            lim_gr_pk: AtomicF32::new(0.0),
            sat_pk: AtomicF32::new(0.0),
            fms: AtomicF32::new(1e-9),
            vz_lv: AtomicF32::new(0.0),
            sat_vz: AtomicF32::new(0.0),
            diff_disp: AtomicF32::new(0.0),
            sat_db: AtomicF32::new(0.0),
            out_meas: AtomicBool::new(false),
            out_mt: AtomicF32::new(0.0),
            sat_meas: AtomicBool::new(false),
            sat_mt: AtomicF32::new(0.0),
            sat_result: AtomicF32::new(0.0),
            sat_result_new: AtomicBool::new(false),
            match_req: AtomicBool::new(false),
            sat_req: AtomicBool::new(false),
            delta_on: AtomicBool::new(false),
            eq_vis_ms: AtomicU64::new(0),
            eq_vs: AtomicUsize::new(0),
            sc_solo: AtomicBool::new(false),
            sc_bus: AtomicBool::new(true),
            mn_lv: AtomicF32::new(0.0),
        }
    }
    pub fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64 + 1000
    }
}

pub struct SatComp {
    params: Arc<SatCompParams>,
    shared: Arc<Shared>,
    engine: Engine,
    last_latency: u32,
    /// last custom curve read on the audio thread (reused while the UI holds the curve lock)
    last_curve: satcomp_dsp::shapers::Curve,
}

impl Default for SatComp {
    fn default() -> Self {
        let shared = Arc::new(Shared::new());
        let mut engine = Engine::new(48000.0);
        engine.tap = shared.tap.clone();
        engine.scope = shared.scope.clone();
        engine.meter = shared.meter.clone();
        Self { params: Arc::new(SatCompParams::default()), shared, engine, last_latency: u32::MAX, last_curve: satcomp_dsp::shapers::Curve::linear() }
    }
}

impl Plugin for SatComp {
    const NAME: &'static str = "SatComp";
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

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        let sr = buffer_config.sample_rate as f64;
        self.shared.sample_rate.store(sr as f32, Ordering::Relaxed);
        let mut engine = Engine::new(sr);
        engine.tap = self.shared.tap.clone();
        engine.scope = self.shared.scope.clone();
        engine.meter = self.shared.meter.clone();
        engine.match_trim = self.params.match_trim.load(Ordering::Relaxed) as f64;
        engine.set_params(&self.params.to_dsp());
        self.engine = engine;
        self.last_latency = self.engine.latency();
        context.set_latency_samples(self.last_latency);
        true
    }

    fn reset(&mut self) {
        let sr = self.engine.sample_rate();
        let mut engine = Engine::new(sr);
        engine.tap = self.shared.tap.clone();
        engine.scope = self.shared.scope.clone();
        engine.meter = self.shared.meter.clone();
        engine.match_trim = self.params.match_trim.load(Ordering::Relaxed) as f64;
        engine.set_params(&self.params.to_dsp_rt(&mut self.last_curve));
        self.engine = engine;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let sh = &self.shared;
        self.engine.set_params(&self.params.to_dsp_rt(&mut self.last_curve));
        let lat = self.engine.latency();
        if lat != self.last_latency {
            self.last_latency = lat;
            context.set_latency_samples(lat);
        }
        if sh.match_req.swap(false, Ordering::Relaxed) {
            self.engine.request_match();
        }
        if sh.sat_req.swap(false, Ordering::Relaxed) {
            self.engine.request_sat_match();
        }
        self.engine.delta_on = sh.delta_on.load(Ordering::Relaxed);
        self.engine.eq_tap_on = sh.now_ms().saturating_sub(sh.eq_vis_ms.load(Ordering::Relaxed)) < 300;
        self.engine.eq_vs = sh.eq_vs.load(Ordering::Relaxed);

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
        sh.gr_pk.fetch_max(e.gr_pk as f32, Ordering::Relaxed);
        e.gr_pk = 0.0;
        sh.gl_pk.fetch_max(e.gl_pk as f32, Ordering::Relaxed);
        e.gl_pk = 0.0;
        sh.lim_gr_pk.fetch_max(e.lim_gr_pk as f32, Ordering::Relaxed);
        e.lim_gr_pk = 0.0;
        sh.sat_pk.fetch_max(e.sat_pk as f32, Ordering::Relaxed);
        e.sat_pk = 0.0;
        sh.fms.store(e.fms as f32, Ordering::Relaxed);
        sh.vz_lv.store(e.vz_lv as f32, Ordering::Relaxed);
        sh.mn_lv.store(e.mn_lv as f32, Ordering::Relaxed);
        sh.sat_vz.store(e.sat_vz as f32, Ordering::Relaxed);
        sh.diff_disp.store(e.diff_disp as f32, Ordering::Relaxed);
        sh.sat_db.store(e.sat_db as f32, Ordering::Relaxed);
        sh.out_meas.store(e.out_matching(), Ordering::Relaxed);
        sh.out_mt.store(e.out_match_progress() as f32, Ordering::Relaxed);
        sh.sat_meas.store(e.sat_matching(), Ordering::Relaxed);
        sh.sat_mt.store(e.sat_match_progress() as f32, Ordering::Relaxed);
        self.params.match_trim.store(e.match_trim as f32, Ordering::Relaxed);
        if let Some(v) = e.take_sat_result() {
            sh.sat_result.store(v as f32, Ordering::Relaxed);
            sh.sat_result_new.store(true, Ordering::Release);
        }
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for SatComp {
    // 16 bytes, must stay stable forever once released (plug-in identity).
    const VST3_CLASS_ID: [u8; 16] = *b"TrtSatCompPlugin";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Distortion];
}

impl ClapPlugin for SatComp {
    const CLAP_ID: &'static str = "com.trirat.satcomp";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Saturator + compressor + EQ");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Distortion, ClapFeature::Stereo];
}

nih_export_vst3!(SatComp);
nih_export_clap!(SatComp);

#[cfg(test)]
mod shadow_tests {
    use crate::params::SatCompParams;

    #[test]
    fn the_viewport_snapshot_takes_pending_writes_and_otherwise_equals_the_plain_one() {
        let p = SatCompParams::from_defaults(None);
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

/// The shared parameter layer (satcomp_dsp::spec, also used by the CLI) against the plug-in's own parameters.
#[cfg(test)]
mod shared_layer_tests {
    use crate::params::{SatCompParams, TABLE};
    use nih_plug::prelude::{Param, ParamPtr};

    fn held(p: &SatCompParams, n: usize, norm: f32) -> Option<f32> {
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
        let p = SatCompParams::from_defaults(None);
        for &(n, id, mn, mx, _) in TABLE {
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let v = mn + (mx - mn) * t;
                let got = held(&p, n, (v - mn) / (mx - mn)).unwrap();
                let step = satcomp_dsp::spec::SPECS.iter().find(|s| s.slot == n).unwrap().step;
                assert!((got - v).abs() <= step.max(1e-4) * 0.51 + 1e-4, "{id}: the editor writes {v}, the plug-in holds {got}");
            }
        }
    }

    /// `Values::set` (the CLI's and presets' path) stores exactly what the plug-in holds after the editor or a preset writes the
    /// same value: on and off the step grid, inside and past the range. The CLI's parity rests on it.
    #[test]
    fn the_shared_values_store_what_the_plug_in_holds() {
        let p = SatCompParams::from_defaults(None);
        let mut v = satcomp_dsp::spec::Values::default();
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
        assert_eq!(SatCompParams::from_defaults(None).values(), satcomp_dsp::spec::Values::default());
        assert_eq!(TABLE.len(), satcomp_dsp::spec::SPECS.len());
        for (e, s) in TABLE.iter().zip(satcomp_dsp::spec::SPECS) {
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
                let p = <super::SatComp as Default>::default();
                std::hint::black_box(&p);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
