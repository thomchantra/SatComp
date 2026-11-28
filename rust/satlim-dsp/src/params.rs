//! SatLim parameter set (plain f64 values; the plug-in shell maps its nih-plug parameters onto this).

use satcomp_dsp::shapers::Curve;
use satcomp_dsp::SatParams;

/// The slow end of the auto release, ms (the old default of the release range).
pub const AUTO_RELEASE_MS: f64 = 80.0;

/// Clip curve names, indexed by `LimParams::clip_type`.
pub const CLIP_TYPES: [&str; 4] = ["Hard", "Soft", "2:1", "4:1"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LimParams {
    // SAT (the SatComp saturator module, verbatim)
    pub shape: i32,
    pub curve: Curve,
    /// ASYM, 0..100 %: one value for every shaper (100 = the shaper as drawn, lower = the even part around the bias
    /// point removed, below 25 % plus the polarity balancer; see `satcomp_dsp::Saturator`)
    pub asym: f64,
    pub drive: f64,
    pub bias: f64,
    pub sat_hp: f64,
    pub sat_lp: f64,
    pub tone: f64,
    pub sat_mix: f64,
    /// dB after the saturator (SAT GAIN)
    pub sat_gain: f64,
    /// oversampling of the saturator and the clipper: 0 x1, 1 x2, 2 x4, 3 x8
    pub os: i32,
    // LIMITER
    /// lookahead + true-peak detection on (latency) or off (zero latency, sample peak, instant attack)
    pub lookahead: bool,
    /// dBTP the output is held under (before OUT GAIN)
    pub ceiling: f64,
    /// dB: the input level that is mapped onto the ceiling, so the signal is lifted by `ceiling - threshold`
    pub threshold: f64,
    /// ms: the fixed release time constant (ignored while `release_auto` is on)
    pub release: f64,
    /// program-dependent release (15 ms for isolated peaks up to `AUTO_RELEASE_MS` under sustained reduction)
    pub release_auto: bool,
    // TOPOLOGY: either stage can be on or off (both off = the shaper output, lifted by `ceiling - threshold`)
    /// the oversampled clipper
    pub clip_on: bool,
    /// the true-peak limiter after it
    pub lim_on: bool,
    /// clip curve: 0 hard, 1 soft, 2 ratio 2:1, 3 ratio 4:1 (see `CLIP_TYPES`)
    pub clip_type: i32,
    /// dB (-24..0): where the soft / ratio curves leave the straight line, input relative to the clip point (the top of
    /// every curve stays pinned to the clip point, so a lower knee pushes the signal under it up). 0 = hard clip
    pub knee: f64,
    /// dB (-6..+6): the clip point relative to the ceiling while the limiter is on. Above it the limiter takes what is
    /// between the two; below it the clipped wave (and most of its inter-sample overshoot) stays under the ceiling, so the
    /// limiter is left only a safety net. With the limiter off the clipper always sits at the ceiling.
    pub clip_level: f64,
    /// dB after the limiter: free by design, the way StandardClip's output gain is
    pub out_gain: f64,
    pub bypass: bool,
}

impl Default for LimParams {
    fn default() -> Self {
        Self {
            shape: 0,
            curve: Curve::linear(),
            asym: 100.0,
            drive: 0.0,
            bias: 0.0,
            sat_hp: 20.0,
            sat_lp: 20000.0,
            tone: 20000.0,
            sat_mix: 100.0,
            sat_gain: 0.0,
            os: 2,
            lookahead: true,
            ceiling: -0.3,
            threshold: 0.0,
            release: 80.0,
            release_auto: true,
            clip_on: true,
            lim_on: true,
            clip_type: 0,
            knee: 0.0,
            clip_level: 0.0,
            out_gain: 0.0,
            bypass: false,
        }
    }
}

impl LimParams {
    pub fn sat(&self) -> SatParams {
        SatParams {
            shape: self.shape,
            curve: self.curve,
            drive: self.drive,
            bias: self.bias,
            hp: self.sat_hp,
            lp: self.sat_lp,
            tone: self.tone,
            os: self.os,
            mix: self.sat_mix,
            out_db: self.sat_gain,
            asym: Some(self.asym.clamp(0.0, 100.0)),
            steep: false,
        }
    }
}
