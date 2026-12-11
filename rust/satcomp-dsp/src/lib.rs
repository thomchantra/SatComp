//! Pure DSP for SatComp: a line-by-line port of `SatComp.jsfx` (v0.3).
//! No plugin or GUI dependencies. All maths in f64 so it can be null-tested
//! against JSFX renders (EEL2 is f64 as well).

pub mod biquad;
pub mod compressor;
pub mod delay;
pub mod engine;
pub mod eq;
pub mod halfband;
pub mod keyinput;
pub mod level;
pub mod onecomp;
pub mod punch;
pub mod limiter;
pub mod params;
pub mod preset;
pub mod paramspec;
pub mod saturator;
pub mod shapers;
pub mod spec;

pub use compressor::{CompParams, Compressor, GainComputer};
pub use engine::{Engine, MeterRing, ScopeRing, TapRing};
pub use limiter::{Limiter, TruePeak};
pub use saturator::{SatParams, Saturator};
pub use params::{EqBandParams, EqStageParams, Params};

/// dB (amplitude) to linear gain, same constant as the JSFX (`exp(db*0.11512925)`).
pub fn db_to_gain(db: f64) -> f64 {
    (db * 0.11512925).exp()
}

/// Tiny offset the JSFX adds to recursive stages to avoid denormals.
pub const DENORM: f64 = 1e-30;

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
