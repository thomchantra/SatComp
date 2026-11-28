//! DSP for SatLim: the SatComp saturator module into an oversampled clipper and a true-peak brickwall limiter, built from
//! the shared `satcomp-dsp` blocks.

pub mod engine;
pub mod params;
pub mod preset;
pub mod spec;

pub use engine::LimEngine;
pub use params::LimParams;

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
