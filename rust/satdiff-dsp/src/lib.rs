//! DSP for SatDiff: the SatComp saturator (no compressor, no EQ) plus, in later steps, a phase rotator and a colour-fx slot
//! (Diffusor first). Built from the shared `satcomp-dsp` blocks. Design: docs/internal/SatDiff_spec.md.

pub mod color;
pub mod diffuse;
pub mod engine;
pub mod filters;
pub mod follower;
pub mod params;
pub mod preset;
pub mod spec;
pub mod phase;

pub use engine::DiffEngine;
pub use params::DiffParams;

/// samples between two steps of the shaper crossfade (the shared `satcomp_dsp::shapers::FADE_EVERY`)
pub const MORPH_EVERY: u32 = satcomp_dsp::shapers::FADE_EVERY;

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
