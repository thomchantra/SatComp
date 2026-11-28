//! SatFilt DSP (pre-alpha): one filter (SVF, WARP, custom LADDER, K35) with a saturation stage (OFF / PRE / POST / LOOP /
//! DELTA / DELTA-H / RESID). CLI validation turn: see `examples/filtaudit.rs`. Spec: `docs/internal/SatFilt_spec.md`.

pub mod core;
pub mod engine;
pub mod filter;
pub mod fx;
pub mod lfo;
pub mod preset;
pub mod spec;

pub use engine::{apply_mod_curves, response, DiffParams, Drawn, Engine, EngineParams, ROUTE_A, ROUTE_AB, ROUTE_BA, ROUTE_PAR};
pub use lfo::{Lfo, LfoParams, ModCurve, ModParams, Transport};
pub use filter::{flavor, Family, Filter, FilterParams, Flavor, Resp, Stage};

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
