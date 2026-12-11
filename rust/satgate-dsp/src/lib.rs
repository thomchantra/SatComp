//! DSP for SatGate: a gate / envelope shaper with the family saturator (two scenes, A / B blend moved by the gate), built from
//! the shared `satcomp-dsp` blocks. Design: docs/internal/SatGate_spec.md.

pub mod engine;
pub mod env;
pub mod env_shapes;
pub mod gate;
pub mod midiout;
pub mod params;
pub mod preset;
pub mod spec;

pub use engine::{GateEngine, NoteEvent};
pub use midiout::{MidiMsg, MidiOut};
pub use params::GateParams;

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
