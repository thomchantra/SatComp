//! Stereo engine for the plug-in: two filters (L, R share one parameter set), cutoff ramped inside the block, output gain,
//! dry / wet mix against the delay-matched input, bypass, the spectrum taps, plus the small-signal response probe the viewport draws.

use crate::filter::{Filter, FilterParams, Stage};
use crate::lfo::{Lfo, LfoParams, Transport};
use sateq_dsp::analysis::fft;
use satcomp_dsp::delay::StereoDelay;
use satcomp_dsp::TapRing;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct EngineParams {
    pub f: FilterParams,
    pub out_gain_db: f64,
    /// 0..100 %
    pub mix: f64,
    pub bypass: bool,
    /// zero-latency safety limiter on the output (a buffer safety net, not a mastering limiter)
    pub limit: bool,
    /// the cutoff LFO
    pub lfo: LfoParams,
}

/// Output ceiling of the safety limiter (linear): 0 dBFS.
const CEIL: f64 = 1.0;

/// The cutoff and the smoothed gains move in chunks of this many samples.
const CHUNK: usize = 32;

pub struct Engine {
    sr: f64,
    filt: [Filter; 2],
    dly: StereoDelay<256>,
    p: EngineParams,
    cut: f64,
    gain: f64,
    mixv: f64,
    first: bool,
    pub tap_out: Arc<TapRing>,
    pub tap_dry: Arc<TapRing>,
    /// the side signal (L - R) / 2 of the output and of the aligned input, for the viewport's SIDE view
    pub tap_out_s: Arc<TapRing>,
    pub tap_dry_s: Arc<TapRing>,
    pub tap_on: bool,
    /// input peaks per channel since the owner last reset them
    pub ipk: [f64; 2],
    /// the LFO's last value (-1..1) per channel, for the viewport's modulation underlay
    pub lfo_now: [f64; 2],
    /// output peaks per channel since the last time the owner reset them
    pub opk: [f64; 2],
    /// deepest gain reduction (dB, positive) of the limiter since the owner last reset it
    pub gr_max: f64,
    lim_g: f64,
    lim_rel: f64,
    lfo: Lfo,
    tr: Transport,
}

impl Engine {
    pub fn new(sr: f64, p: EngineParams) -> Self {
        Self {
            sr,
            filt: [Filter::new(sr, p.f), Filter::new(sr, p.f)],
            dly: StereoDelay::new(),
            p,
            cut: p.f.cutoff,
            gain: 10f64.powf(p.out_gain_db / 20.0),
            mixv: p.mix * 0.01,
            first: true,
            tap_out: Arc::new(TapRing::new()),
            tap_dry: Arc::new(TapRing::new()),
            tap_out_s: Arc::new(TapRing::new()),
            tap_dry_s: Arc::new(TapRing::new()),
            tap_on: false,
            ipk: [0.0; 2],
            lfo_now: [0.0; 2],
            opk: [0.0; 2],
            gr_max: 0.0,
            lim_g: 1.0,
            lim_rel: (-1.0 / (0.08 * sr)).exp(),
            lfo: Lfo::new(sr),
            tr: Transport::default(),
        }
    }

    /// The host's time at the start of the next block (SYNC takes its phase from it).
    pub fn set_transport(&mut self, t: Transport) {
        self.tr = t;
    }

    pub fn sample_rate(&self) -> f64 {
        self.sr
    }

    /// PDC latency (samples): the oversampler's, fixed by the filter type and the dropdown.
    pub fn latency(&self) -> u32 {
        self.filt[0].latency() as u32
    }

    pub fn set_params(&mut self, p: &EngineParams) {
        let q = &self.p.f;
        if !self.first && (q.family != p.f.family || q.stage != p.f.stage || q.eff_os() != p.f.eff_os() || q.shape != p.f.shape) {
            // a different structure: start its state clean (a click once, not a hang-over of the old loop)
            for f in self.filt.iter_mut() {
                f.reset();
            }
        }
        if self.first {
            self.cut = p.f.cutoff;
            self.gain = 10f64.powf(p.out_gain_db / 20.0);
            self.mixv = p.mix * 0.01;
        }
        self.first = false;
        self.p = *p;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let lat = self.latency() as usize;
        let (gt, mt) = (10f64.powf(self.p.out_gain_db / 20.0), self.p.mix * 0.01);
        self.lfo.begin_block(&self.tr);
        let mut i = 0;
        while i < n {
            let m = CHUNK.min(n - i);
            // cutoff: exponential ramp over the chunk towards the target (a block-wide jump would step)
            let target = self.p.f.cutoff;
            self.cut *= (target / self.cut).powf((m as f64 / (self.sr * 0.004)).min(1.0));
            // the LFO moves the cutoff in octaves, per channel (WIDTH offsets R); the filters take it every chunk
            let lv = if self.p.lfo.on { self.lfo.step(&self.p.lfo, m) } else { [0.0; 2] };
            self.lfo_now = lv;
            let top = (self.sr * 0.45).min(20000.0);
            for c in 0..2 {
                let mut fp = self.p.f;
                fp.cutoff = (self.cut * (lv[c] * self.p.lfo.depth_oct).exp2()).clamp(20.0, top);
                fp.ch = c as u8;
                self.filt[c].set(&fp);
            }
            let k = 1.0 - (-(m as f64) / (0.01 * self.sr)).exp();
            self.gain += (gt - self.gain) * k;
            self.mixv += (mt - self.mixv) * k;
            for j in i..i + m {
                let x = [l[j] as f64, r[j] as f64];
                self.ipk[0] = self.ipk[0].max(x[0].abs());
                self.ipk[1] = self.ipk[1].max(x[1].abs());
                self.dly.advance();
                self.dly.put(x);
                let d = self.dly.tap(lat);
                let w = [self.filt[0].tick(x[0]), self.filt[1].tick(x[1])];
                let mut o = [0.0; 2];
                for c in 0..2 {
                    let wet = if self.p.bypass { d[c] } else { d[c] + (w[c] - d[c]) * self.mixv };
                    o[c] = wet * if self.p.bypass { 1.0 } else { self.gain };
                }
                if self.p.limit && !self.p.bypass {
                    // instant attack on the linked peak (no lookahead, no latency: the output never exceeds the ceiling),
                    // 80 ms release; unity and bit-exact while the signal stays under the ceiling
                    let pk = o[0].abs().max(o[1].abs());
                    let need = if pk > CEIL { CEIL / pk } else { 1.0 };
                    self.lim_g = if need < self.lim_g { need } else { 1.0 - (1.0 - self.lim_g) * self.lim_rel };
                    let g = self.lim_g.min(need);
                    o[0] *= g;
                    o[1] *= g;
                    if g < 1.0 {
                        self.gr_max = self.gr_max.max(-20.0 * g.log10());
                    }
                } else {
                    self.lim_g = 1.0;
                }
                for c in 0..2 {
                    self.opk[c] = self.opk[c].max(o[c].abs());
                }
                if self.tap_on {
                    self.tap_out.push(((o[0] + o[1]) * 0.5) as f32);
                    self.tap_dry.push(((d[0] + d[1]) * 0.5) as f32);
                    self.tap_out_s.push(((o[0] - o[1]) * 0.5) as f32);
                    self.tap_dry_s.push(((d[0] - d[1]) * 0.5) as f32);
                }
                l[j] = o[0] as f32;
                r[j] = o[1] as f32;
            }
            i += m;
        }
    }
}

/// Small-signal magnitude response in dB at the `n / 2 + 1` bins of an `n`-point FFT at `sr`: the linear filter (stage OFF, no
/// drive, no oversampling) driven by an impulse. A nonlinear core shows what it does at low level.
pub fn response(p: &FilterParams, sr: f64, n: usize) -> Vec<f32> {
    let mut q = *p;
    q.stage = Stage::Off;
    q.drive_db = 0.0;
    q.os = 0;
    let mut f = Filter::new(sr, q);
    let lat = f.latency();
    let mut re: Vec<f64> = (0..n + lat).map(|i| f.tick(if i == 0 { 1.0 } else { 0.0 })).skip(lat).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..=n / 2).map(|k| (10.0 * (re[k] * re[k] + im[k] * im[k] + 1e-20).log10()) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{Family, Resp};

    fn params(f: FilterParams) -> EngineParams {
        EngineParams { f, out_gain_db: 0.0, mix: 100.0, bypass: false, limit: false, lfo: LfoParams::default() }
    }

    #[test]
    fn response_matches_the_analytic_lowpass() {
        // LP12 Butterworth at 1 kHz: -3 dB at the cutoff, -12 dB per octave above
        let p = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.0);
        let r = response(&p, 48000.0, 16384);
        let at = |f: f64| r[(f / 48000.0 * 16384.0).round() as usize];
        assert!((at(1000.0) + 3.0).abs() < 0.3, "{}", at(1000.0));
        assert!(at(100.0).abs() < 0.2);
        assert!((at(4000.0) - at(8000.0) - 12.0).abs() < 2.5);
    }

    #[test]
    fn mix_zero_and_bypass_are_the_delay_matched_input_and_latency_is_reported() {
        let x: Vec<f32> = (0..4096).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect();
        for (mix, byp) in [(0.0, false), (100.0, true)] {
            let fp = FilterParams::new(Family::Ladder, Resp::Lp, 500.0, 0.5).stage(Stage::Loop).drive(12.0);
            let mut p = params(fp);
            p.mix = mix;
            p.bypass = byp;
            let mut e = Engine::new(48000.0, p);
            let lat = e.latency() as usize;
            assert!(lat > 0);
            let (mut l, mut r) = (x.clone(), x.clone());
            for (a, b) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
                e.process(a, b);
            }
            for i in lat..x.len() {
                assert!((l[i] - x[i - lat]).abs() < 1e-6, "mix {mix} byp {byp} @ {i}");
            }
        }
    }

    #[test]
    fn the_safety_limiter_holds_the_ceiling_and_is_transparent_below_it() {
        let loud: Vec<f32> = (0..8192).map(|i| ((i as f32) * 0.02).sin() * if (3000..3400).contains(&i) { 6.0 } else { 0.5 }).collect();
        let run = |lim: bool, x: &[f32]| {
            let fp = FilterParams::new(Family::Svf, Resp::Lp, 20000.0, 0.0);
            let mut p = params(fp);
            p.limit = lim;
            let mut e = Engine::new(48000.0, p);
            let (mut l, mut r) = (x.to_vec(), x.to_vec());
            for (a, b) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
                e.process(a, b);
            }
            (l, e.gr_max)
        };
        let (y, gr) = run(true, &loud);
        assert!(y.iter().all(|v| v.abs() <= 1.0 + 1e-6), "over the ceiling");
        assert!(gr > 10.0, "gr {gr}");
        let quiet: Vec<f32> = loud.iter().map(|v| v.clamp(-0.5, 0.5)).collect();
        let (a, g0) = run(true, &quiet);
        let (b, _) = run(false, &quiet);
        assert_eq!(a, b);
        assert_eq!(g0, 0.0);
    }

    #[test]
    fn the_lfo_sweeps_the_cutoff_and_off_is_the_static_filter() {
        let x: Vec<f32> = (0..24000).map(|i| ((i as f32) * 0.7).sin() * 0.3).collect(); // a tone far above the cutoff
        let run = |on: bool| {
            let fp = FilterParams::new(Family::Svf, Resp::Lp, 500.0, 0.0);
            let mut p = params(fp);
            p.lfo = LfoParams { on, hz: 4.0, depth_oct: 3.0, shape: 0, ..LfoParams::default() };
            let mut e = Engine::new(48000.0, p);
            let (mut l, mut r) = (x.clone(), x.clone());
            for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                e.process(a, b);
            }
            l
        };
        let (off, on) = (run(false), run(true));
        let rms = |v: &[f32]| (v.iter().map(|a| a * a).sum::<f32>() / v.len() as f32).sqrt();
        // the 0.7 rad / sample tone (5.3 kHz) is attenuated by a 500 Hz low-pass; a cutoff swept up to 4 kHz lets it through
        let wins: Vec<f32> = on.chunks(2400).map(rms).collect();
        let (lo, hi) = (wins.iter().cloned().fold(f32::MAX, f32::min), wins.iter().cloned().fold(0.0f32, f32::max));
        assert!(hi > 4.0 * lo, "no sweep: {lo} {hi}");
        assert!(rms(&on) > 2.0 * rms(&off));
    }

    #[test]
    fn engine_with_a_static_cutoff_equals_the_filter() {
        let fp = FilterParams::new(Family::Svf, Resp::Lp, 800.0, 0.3).stage(Stage::Pre).drive(6.0);
        let x: Vec<f32> = (0..2048).map(|i| ((i as f32) * 0.11).sin() * 0.3).collect();
        let mut e = Engine::new(48000.0, params(fp));
        let (mut l, mut r) = (x.clone(), x.clone());
        e.process(&mut l, &mut r);
        let mut f = Filter::new(48000.0, fp);
        for (i, v) in x.iter().enumerate() {
            let want = f.tick(*v as f64) as f32;
            assert!((l[i] - want).abs() < 1e-6, "{i}");
        }
        assert_eq!(l, r);
    }
}
