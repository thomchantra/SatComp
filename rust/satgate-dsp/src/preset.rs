//! SatGate presets (the plug-in's and the CLI's shared format): JSON files of parameter values keyed by parameter id, plus the
//! drawn envelope. Fields of older drafts (the scenes' curves, retired ids) are ignored on load. Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT).
//! User presets = `*.satgate` files in `user_dir()`.

use crate::env_shapes::{EnvBank, EnvEdit, ENV_CUSTOM};
use crate::params::default_env_curve;
use crate::spec::TABLE;
use include_dir::{include_dir, Dir};
use satcomp_dsp::shapers::Curve;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "satgate";
/// Never stored in a preset: Bypass is a performance switch.
pub const EXCLUDED: [&str; 1] = ["bypass"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub params: BTreeMap<String, f32>,
    /// The drawn envelope (absent = the default envelope) and its handles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<(f32, f32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_ext: Vec<f32>,
    /// The ENV SHAPE the envelope belongs to (absent = CUSTOM) and the other shapes' edits (absent = factory forms).
    #[serde(default = "custom_shape", skip_serializing_if = "is_custom")]
    pub env_shape: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_bank: Vec<EnvEdit>,
}

fn custom_shape() -> i32 {
    ENV_CUSTOM
}

fn is_custom(k: &i32) -> bool {
    *k == ENV_CUSTOM
}

impl Preset {
    /// A preset of the current settings: every parameter presets keep, read through `get(slot)`, and the drawn envelope when
    /// it is not the default.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32, env: &Curve) -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), get(e.0))).collect();
        let mut p = Self::new(name, params);
        if *env != default_env_curve() {
            p.env = env.pts().to_vec();
            p.env_ext = env.ext();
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

    /// Adds the ENV shape bank to a captured preset.
    pub fn with_env_bank(mut self, b: &EnvBank) -> Self {
        self.env_shape = b.shape;
        self.env_bank = b.parts();
        self
    }

    /// The ENV shape bank a load stores.
    pub fn env_bank(&self) -> EnvBank {
        EnvBank::from_parts(self.env_shape, &self.env_bank)
    }

    /// The drawn envelope a load stores (absent = the default; a load never keeps the previous preset's).
    pub fn drawn(&self) -> Curve {
        if self.env.is_empty() {
            default_env_curve()
        } else {
            Curve::from_parts(&self.env, &self.env_ext)
        }
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self {
            format: "satgate-preset".into(),
            version: 1,
            name: name.into(),
            params,
            env: Vec::new(),
            env_ext: Vec::new(),
            env_shape: ENV_CUSTOM,
            env_bank: Vec::new(),
        }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let p: Preset = serde_json::from_str(s).ok()?;
        if p.format != "satgate-preset" {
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

/// ~/Library/Application Support/SatGate/Presets (macOS), %APPDATA%\SatGate\Presets (Windows), ~/.config/SatGate/Presets
pub fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatGate").join("Presets"))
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
    fn init_roundtrips_and_excludes_bypass() {
        let p = Preset::init();
        assert!(!p.params.contains_key("bypass"));
        assert_eq!(p.params["thresh"], -40.0);
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"satdiff-preset\",\"version\":1,\"name\":\"x\",\"params\":{}}").is_none());
    }

    #[test]
    fn the_envelope_roundtrips_and_an_absent_one_loads_as_the_default() {
        let p = Preset::init();
        assert!(!p.to_json().contains("\"env\""));
        assert_eq!(p.drawn(), default_env_curve());
        let env = Curve::from_points_bends(&[(-1.0, 1.0), (1.0, -1.0)], &[0.5], true);
        let c = Preset::capture("x", |_| 0.0, &env);
        assert_eq!(Preset::from_json(&c.to_json()).unwrap().drawn(), env);
    }

    #[test]
    fn a_draft_3_preset_loads_without_its_retired_fields() {
        let old = r#"{"format":"satgate-preset","version":1,"name":"old","params":{"thresh":-30.0,"morph":40.0,"shape_b":5.0},
            "curve":[[-1.0,-1.0],[1.0,1.0]],"curve_b":[[-1.0,-1.0],[1.0,1.0]]}"#;
        let p = Preset::from_json(old).unwrap();
        let w = p.writes();
        assert!(w.iter().any(|&(n, v)| n == 10 && v == -30.0));
        assert_eq!(w.len(), TABLE.len() - EXCLUDED.len());
    }

    #[test]
    fn the_env_shape_bank_roundtrips_and_old_presets_load_as_custom() {
        let p = Preset::init();
        assert!(!p.to_json().contains("env_shape") && !p.to_json().contains("env_bank"));
        assert_eq!(p.env_bank(), EnvBank::default());
        let mut bank = EnvBank::default();
        let edited = Curve::from_points_bends(&[(-1.0, -1.0), (1.0, 0.25)], &[], true);
        bank.select(0, default_env_curve());
        bank.select(3, edited);
        let c = Preset::capture("x", |_| 0.0, &crate::env_shapes::template(3)).with_env_bank(&bank);
        let r = Preset::from_json(&c.to_json()).unwrap();
        assert_eq!(r.env_bank(), bank);
        assert_eq!(r.env_bank().stored(0), edited);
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
