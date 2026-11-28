//! SatEQ DSP (pre-alpha). Step 1 is the saturation-stage audit: one EQ band with a saturator in four arrangements
//! (see `band::Stage`), plus offline analysis helpers. The full 7-band, two-set engine comes after the audit.
//! Spec: `docs/internal/SatEQ_spec.md`.

pub mod analysis;
pub mod band;
pub mod engine;
pub mod preset;
pub mod spec;

pub use engine::{curve_db, default_band, Engine, EqParams, NB};

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
