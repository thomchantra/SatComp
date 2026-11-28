//! SatLim presets: JSON files of parameter values keyed by parameter id (the plug-in's and the CLI's shared format).
//! Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT).
//! User presets = `*.satlim` files in `user_dir()`; the plug-in lists them, the CLI loads them by name.

use crate::spec::TABLE;
use satcomp_dsp::shapers::Curve;
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "satlim";
/// Never stored in a preset: Bypass is a performance switch.
pub const EXCLUDED: [&str; 1] = ["bypass"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub params: BTreeMap<String, f32>,
    /// Custom waveshaper curve points (absent in older presets = linear). Backward compatible: version stays 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve: Vec<(f32, f32)>,
    /// Legacy (0.1): ASYM per waveshaper. Read only: `from_json` moves the preset shaper's value into the `asym` parameter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asym: Vec<f32>,
}

impl Preset {
    /// A preset of the current settings (the editor's SAVE, the CLI's --save-preset): every parameter presets keep, read
    /// through `get(slot)`, and the drawn curves when any is not the plain line.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32, curve: &Curve) -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), get(e.0))).collect();
        let mut p = Self::new(name, params);
        if *curve != Curve::linear() {
            p.curve = curve.pts().to_vec();
        }
        p
    }

    /// What loading this preset writes, as (slot, plain value) per parameter it sets (clamped to the range; a parameter it
    /// leaves alone is absent). The editor sends each one like a click; the CLI stores them with `spec::Values::set`.
    pub fn writes(&self) -> Vec<(usize, f32)> {
        TABLE
            .iter()
            .filter(|e| !EXCLUDED.contains(&e.1))
            .map(|&(n, id, mn, mx, df)| (n, self.params.get(id).copied().unwrap_or(df).clamp(mn, mx)))
            .collect()
    }

    /// The drawn curves a load stores (the editor keeps their points; the engine gets these).
    pub fn drawn(&self) -> Curve {
        // absent curve = linear (a load never keeps the previous preset's curve)
        Curve::from_points(&self.curve)
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self { format: "satlim-preset".into(), version: 1, name: name.into(), params, curve: Vec::new(), asym: Vec::new() }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let mut p: Preset = serde_json::from_str(s).ok()?;
        if p.format != "satlim-preset" {
            return None;
        }
        // 0.1 kept ASYM per shaper: the value of the preset's own shaper becomes the single ASYM parameter
        if !p.asym.is_empty() {
            if !p.params.contains_key("asym") {
                let shape = p.params.get("shape").copied().unwrap_or(0.0).round().max(0.0) as usize;
                if let Some(v) = p.asym.get(shape).filter(|v| v.is_finite()) {
                    p.params.insert("asym".into(), v.clamp(0.0, 100.0));
                }
            }
            p.asym.clear();
        }
        Some(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

pub fn factory() -> Vec<Preset> {
    let mut v = vec![Preset::init()];
    let mut files: Vec<_> = FACTORY_DIR
        .files()
        .filter(|f| f.path().extension().map(|e| e == "json").unwrap_or(false))
        .collect();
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

/// ~/Library/Application Support/SatLim/Presets (macOS), %APPDATA%\SatLim\Presets (Windows), ~/.config/SatLim/Presets
pub fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatLim").join("Presets"))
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
    fn init_roundtrips_and_excludes_the_performance_switch() {
        let p = Preset::init();
        assert!(!p.params.contains_key("bypass"));
        assert_eq!(p.params["drive"], 0.0);
        assert_eq!(p.params["lookahead"], 1.0);
        assert_eq!(p.params["release"], 80.0);
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"nope\"}").is_none());
        assert!(Preset::from_json("{\"format\":\"satcomp-preset\",\"version\":1,\"name\":\"x\",\"params\":{}}").is_none());
    }

    #[test]
    fn the_curve_roundtrips_and_a_legacy_asym_list_becomes_the_asym_parameter() {
        let mut p = Preset::init();
        assert!(!p.to_json().contains("curve") && p.params["asym"] == 100.0);
        p.curve = vec![(-1.0, -1.0), (0.0, 0.3), (1.0, 1.0)];
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.curve, p.curve);
        // a 0.1 preset: ASYM per shaper, shaper 1 -> its value is the parameter, the list is gone (and never written again)
        let old = r#"{"format":"satlim-preset","version":1,"name":"x","params":{"shape":1.0},"asym":[100.0,35.0]}"#;
        let o = Preset::from_json(old).unwrap();
        assert_eq!(o.params["asym"], 35.0);
        assert!(o.asym.is_empty() && o.curve.is_empty() && !o.to_json().contains("[100"));
        // an explicit parameter wins over a stray list
        let both = r#"{"format":"satlim-preset","version":1,"name":"x","params":{"asym":60.0},"asym":[10.0]}"#;
        assert_eq!(Preset::from_json(both).unwrap().params["asym"], 60.0);
    }

    #[test]
    fn the_factory_bank_has_the_six_presets_and_every_value_is_in_range() {
        let f = factory();
        for want in ["Baked", "Drums_Crunch", "Faulty Gate", "Master_Clean", "Master_Loud", "Peak Limiter"] {
            assert!(f.iter().any(|p| p.name == want), "missing factory preset {want}");
        }
        for p in &f {
            for (k, v) in &p.params {
                let e = TABLE.iter().find(|e| e.1 == k).unwrap();
                assert!(*v >= e.2 - 1e-3 && *v <= e.3 + 1e-3, "{}: {k} = {v} outside {}..{}", p.name, e.2, e.3);
            }
        }
        let fg = f.iter().find(|p| p.name == "Faulty Gate").unwrap();
        assert_eq!(fg.curve.len(), 4, "Faulty Gate carries its custom curve");
    }

    #[test]
    fn factory_starts_with_init_and_every_preset_uses_known_ids() {
        let f = factory();
        assert_eq!(f[0].name, "INIT");
        for p in &f {
            for k in p.params.keys() {
                assert!(TABLE.iter().any(|e| e.1 == k), "{}: unknown id {k}", p.name);
            }
        }
    }
}
