//! SatVerb DSP: a delay and a reverb in one unit, saturation inside the loop. Twelve algos in three categories (shown as
//! CAT:NAME), each a core in `cores`, all sharing the engine's pre-delay, loop shaper, freeze, width, wet filters and mix.
//! Spec: docs/internal/SatVerb_spec.md (draft 2).

pub mod blocks;
pub mod bounce;
pub mod chain;
pub mod cores;
pub mod delay;
pub mod drops;
pub mod engine;
pub mod filter;
pub mod freeze;
pub mod graindelay;
pub mod grains;
pub mod modfx;
pub mod module;
pub mod params;
pub mod preset;
pub mod rain;
pub mod resonator;
pub mod reverb;
pub mod spec;
pub mod strip;
pub mod texture;
pub mod vast;
pub mod wav;

pub use engine::{Engine, VerbParams};

/// Which core an algo runs, with its sub-mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Algo {
    Echo(u8),
    Fdn(u8),
    Plate,
    Grain,
    Metal,
    Spring,
}

pub struct AlgoInfo {
    pub cat: &'static str,
    pub name: &'static str,
    pub core: Algo,
    /// the character cells' labels ("" = unused) and defaults
    pub cells: [&'static str; 3],
    pub defaults: [f64; 3],
    /// wet trim so the algos sit near each other in level (verbbench: wet RMS against noise at the defaults, to -4 dB)
    pub gain: f64,
}

const fn a(cat: &'static str, name: &'static str, core: Algo, cells: [&'static str; 3], defaults: [f64; 3], gain: f64) -> AlgoInfo {
    AlgoInfo { cat, name, core, cells, defaults, gain }
}

pub const ECHO: usize = 0;
pub const PING: usize = 1;
pub const SMEAR: usize = 2;
pub const ROOM: usize = 3;
pub const PLATE: usize = 4;
pub const HALL: usize = 5;
pub const CLOUD: usize = 6;
pub const TANK: usize = 7;
pub const SHIMMER: usize = 8;
pub const GRAIN: usize = 9;
pub const METAL: usize = 10;
pub const SPRING: usize = 11;

/// By stored index (permanent once released: append only).
pub const ALGOS: [AlgoInfo; 12] = [
    a("DLY", "ECHO", Algo::Echo(cores::ECHO), ["OFFSET", "TAPE", ""], [0.5, 0.0, 0.0], 0.741),
    a("DLY", "PING", Algo::Echo(cores::PING), ["OFFSET", "TAPE", ""], [0.5, 0.0, 0.0], 0.912),
    a("DLY", "SMEAR", Algo::Echo(cores::SMEAR), ["OFFSET", "TAPE", ""], [0.5, 0.0, 0.0], 0.653),
    a("VRB", "ROOM", Algo::Fdn(cores::ROOM), ["EARLY", "", ""], [0.5, 0.0, 0.0], 0.923),
    a("VRB", "PLATE", Algo::Plate, ["BANDWIDTH", "", ""], [0.7, 0.0, 0.0], 1.135),
    a("VRB", "HALL", Algo::Fdn(cores::HALL), ["", "", ""], [0.0, 0.0, 0.0], 1.288),
    a("VRB", "CLOUD", Algo::Fdn(cores::CLOUD), ["SPREAD", "BLOOM", ""], [0.5, 0.5, 0.0], 1.462),
    a("VRB", "TANK", Algo::Fdn(cores::TANK), ["", "", ""], [0.0, 0.0, 0.0], 1.288),
    a("FX", "SHIMMER", Algo::Fdn(cores::SHIMMER), ["PITCH", "SHIFT MIX", ""], [0.75, 0.4, 0.0], 1.660),
    a("FX", "GRAIN", Algo::Grain, ["SIZE", "DENSITY", "SCATTER"], [0.5, 0.6, 0.3], 1.230),
    a("FX", "METAL", Algo::Metal, ["CLANG", "TUNE", "SPREAD"], [0.3, 0.4, 0.3], 0.543),
    a("FX", "SPRING", Algo::Spring, ["CHIRP", "TENSION", ""], [0.6, 0.4, 0.0], 0.944),
];

/// "CAT:NAME" as the ALGO field shows it.
pub fn algo_label(i: usize) -> String {
    let a = &ALGOS[i.min(ALGOS.len() - 1)];
    format!("{}:{}", a.cat, a.name)
}

/// This crate's version, the same as the plug-in's (reported by the CLI).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
