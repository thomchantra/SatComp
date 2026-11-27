//! DSP for SatXComp, the 4-band multiband version of SatComp, built from the shared `satcomp-dsp` blocks.

pub mod confine;
pub mod engine;
pub mod params;
pub mod preset;
pub mod spec;
pub mod strip;
pub mod xover;

pub use engine::XEngine;
pub use xover::NB;
pub use params::{eq_kind, BandParams, EqBandParams, EqParams, XParams, EQ_DEFAULT_FREQ, EQ_DEFAULT_ON, EQ_DEFAULT_TYPE, EQ_KINDS};

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
