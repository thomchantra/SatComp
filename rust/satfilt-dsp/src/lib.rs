//! SatFilt DSP (pre-alpha): one filter (SVF, WARP, custom LADDER, K35) with a saturation stage (OFF / PRE / POST / LOOP /
//! DELTA / DELTA-H / RESID). CLI validation turn: see `examples/filtaudit.rs`. Spec: `docs/internal/SatFilt_spec.md`.

pub mod core;
pub mod engine;
pub mod filter;

pub use engine::{response, Engine, EngineParams};
pub use filter::{flavor, Family, Filter, FilterParams, Flavor, Resp, Stage};
