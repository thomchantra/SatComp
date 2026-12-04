//! SatVerb presets (the plug-in's and the CLI's shared format): JSON files of parameter values keyed by parameter id, plus the
//! drawn curves (scene A, scene B). Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT).
//! User presets = `*.satverb` files in `user_dir()`.

use crate::spec::TABLE;
use include_dir::{include_dir, Dir};
use satcomp_dsp::shapers::Curve;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "satverb";
/// Never stored in a preset: Bypass and Freeze are performance switches, A / B is only the scene being edited.
pub const EXCLUDED: [&str; 3] = ["bypass", "ab", "freeze"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub params: BTreeMap<String, f32>,
    /// Scene A's drawn waveshaper curve (absent = linear) and its handles (`Curve::ext`; absent = plain).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve: Vec<(f32, f32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve_ext: Vec<f32>,
    /// Scene B's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve_b: Vec<(f32, f32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve_ext_b: Vec<f32>,
}

impl Preset {
    /// A preset of the current settings: every parameter presets keep, read through `get(slot)`, and the drawn curves that are
    /// not at their defaults.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32, curves: &[Curve; 2]) -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), get(e.0))).collect();
        let mut p = Self::new(name, params);
        if curves[0] != Curve::linear() {
            p.curve = curves[0].pts().to_vec();
            p.curve_ext = curves[0].ext();
        }
        if curves[1] != Curve::linear() {
            p.curve_b = curves[1].pts().to_vec();
            p.curve_ext_b = curves[1].ext();
        }
        p
    }

    /// What loading this preset writes, as (slot, plain value) per parameter (clamped to the range; missing = default).
    pub fn writes(&self) -> Vec<(usize, f32)> {
        TABLE
            .iter()
            .filter(|e| !EXCLUDED.contains(&e.1))
            .map(|&(n, id, mn, mx, df)| (n, self.params.get(id).copied().unwrap_or(df).clamp(mn, mx)))
            .collect()
    }

    /// The drawn curves a load stores (absent = the default; a load never keeps the previous preset's curves).
    pub fn drawn(&self) -> [Curve; 2] {
        [Curve::from_parts(&self.curve, &self.curve_ext), Curve::from_parts(&self.curve_b, &self.curve_ext_b)]
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self {
            format: "satverb-preset".into(),
            version: 1,
            name: name.into(),
            params,
            curve: Vec::new(),
            curve_ext: Vec::new(),
            curve_b: Vec::new(),
            curve_ext_b: Vec::new(),
        }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let p: Preset = serde_json::from_str(s).ok()?;
        if p.format != "satverb-preset" {
            return None;
        }
        Some(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

pub fn factory() -> Vec<Preset> {
    let mut v = vec![Preset::init()];
    let mut files: Vec<_> = FACTORY_DIR.files().filter(|f| f.path().extension().map(|e| e == "json").unwrap_or(false)).collect();
    files.sort_by_key(|f| f.path().to_path_buf());
    for f in files {
        if let Some(mut p) = f.contents_utf8().and_then(Preset::from_json) {
            if p.name.is_empty() {
                p.name = f.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            }
            v.push(p);
        }
    }
    v
}

/// ~/Library/Application Support/SatVerb/Presets (macOS), %APPDATA%\SatVerb\Presets (Windows), ~/.config/SatVerb/Presets
pub fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatVerb").join("Presets"))
}

/// (display name, path) of the user presets, sorted case-insensitively.
pub fn scan_user() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    if let Some(d) = user_dir() {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == EXT).unwrap_or(false) {
                    if let Some(stem) = p.file_stem() {
                        v.push((stem.to_string_lossy().into_owned(), p));
                    }
                }
            }
        }
    }
    v.sort_by_key(|a| a.0.to_lowercase());
    v
}

pub fn load_file(path: &Path) -> Option<Preset> {
    Preset::from_json(&std::fs::read_to_string(path).ok()?)
}

pub fn save_file(path: &Path, p: &Preset) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, p.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_roundtrips_and_excludes_the_performance_switches() {
        let p = Preset::init();
        assert!(!p.params.contains_key("bypass") && !p.params.contains_key("ab") && !p.params.contains_key("freeze"));
        assert_eq!(p.params["algo"], 5.0);
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"satgate-preset\",\"version\":1,\"name\":\"x\",\"params\":{}}").is_none());
    }

    #[test]
    fn the_curves_roundtrip_and_absent_ones_load_linear() {
        let p = Preset::init();
        assert!(!p.to_json().contains("curve"));
        assert_eq!(p.drawn(), [Curve::linear(), Curve::linear()]);
        let b = Curve::from_points(&[(-1.0, -1.0), (0.2, 0.6), (1.0, 1.0)]);
        let c = Preset::capture("x", |_| 0.0, &[Curve::linear(), b]);
        assert_eq!(Preset::from_json(&c.to_json()).unwrap().drawn()[1], b);
    }

    #[test]
    fn the_factory_bank_starts_with_init_and_every_value_is_known_and_in_range() {
        let f = factory();
        assert_eq!(f[0].name, "INIT");
        assert!(f.len() > 1);
        for p in &f {
            for (k, v) in &p.params {
                let e = TABLE.iter().find(|e| e.1 == k).unwrap_or_else(|| panic!("{}: unknown id {k}", p.name));
                assert!(*v >= e.2 - 1e-3 && *v <= e.3 + 1e-3, "{}: {k} = {v} outside {}..{}", p.name, e.2, e.3);
            }
        }
    }
}
