//! Parameter metadata shared by the family's generated `spec` modules (`<plug-in>-dsp/src/spec.rs`, written by the
//! tools/gen_*params.py generators). The plug-ins and the CLI read the same tables: id, range, default, unit and choices, plus
//! a plain `Values` struct per plug-in and the one `to_dsp` that turns it into the engine's settings.

/// How a parameter's value is stored and read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Float,
    /// stored as a whole number in `min..=max` (choices, counts)
    Int,
    /// 0 = off, 1 = on
    Bool,
}

/// One parameter. Values are plain (in the parameter's unit), never normalised.
#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    /// the UI's slot number (also the index into `Values::get` / `set`)
    pub slot: usize,
    /// permanent id: host automation, presets and the CLI all address the parameter by it
    pub id: &'static str,
    /// display name (the host's parameter name)
    pub name: &'static str,
    pub kind: Kind,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// display / entry resolution (0 = none)
    pub step: f32,
    /// unit as displayed, without the leading space (`dB`, `Hz`, `ms`, `%`; empty = none)
    pub unit: &'static str,
    /// names of an `Int` parameter's values from `min` up (empty = addressed by number only)
    pub choices: &'static [&'static str],
}

/// The parameter with `id` in a plug-in's table.
pub fn find<'a>(specs: &'a [ParamSpec], id: &str) -> Option<&'a ParamSpec> {
    specs.iter().find(|s| s.id == id)
}

/// The parameter at UI slot `slot`.
pub fn at_slot(specs: &[ParamSpec], slot: usize) -> Option<&ParamSpec> {
    specs.iter().find(|s| s.slot == slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &[ParamSpec] = &[
        ParamSpec { slot: 3, id: "drive", name: "Drive", kind: Kind::Float, min: 0.0, max: 100.0, default: 20.0, step: 0.1, unit: "%", choices: &[] },
        ParamSpec { slot: 7, id: "os", name: "Oversampling", kind: Kind::Int, min: 0.0, max: 3.0, default: 2.0, step: 1.0, unit: "", choices: &["x1", "x2", "x4", "x8"] },
    ];

    #[test]
    fn lookups_by_id_and_slot() {
        assert_eq!(find(T, "os").unwrap().slot, 7);
        assert_eq!(at_slot(T, 3).unwrap().id, "drive");
        assert!(find(T, "nope").is_none() && at_slot(T, 4).is_none());
    }
}
