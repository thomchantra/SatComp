//! SatEQ presets (the plug-in's and the CLI's shared format): JSON files of parameter values keyed by parameter id.
//! Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT). User presets = `*.sateq` files in
//! `user_dir()`: the plug-in lists them, the CLI loads them by name.

use crate::spec::TABLE;
use satcomp_dsp::shapers::Curve;

const NB_CURVES: usize = 2 * crate::NB;
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "sateq";
/// Never stored in a preset: performance and monitoring switches (bypass, gain match, band solo, GR delta) and the oversampling
/// choice, which belongs to the machine and the project rather than to a sound.
pub const EXCLUDED: [&str; 5] = ["bypass", "gain_match", "solo", "gr_delta", "os"];

/// The value a preset gives parameter `id`: its stored one, else the default; `None` = leave the live value alone.
pub fn value_for(p: &Preset, id: &str, default: f32) -> Option<f32> {
    if EXCLUDED.contains(&id) {
        return None;
    }
    Some(p.params.get(id).copied().unwrap_or(default))
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub params: BTreeMap<String, f32>,
    /// Drawn curve points per band (index set * 7 + band); absent / empty = all linear.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<Vec<(f32, f32)>>,
}

impl Preset {
    /// A preset of the current settings (the editor's SAVE, the CLI's --save-preset): every parameter presets keep, read
    /// through `get(slot)`, and the drawn curves when any is not the plain line.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32, curves: &[Curve; 2 * crate::NB]) -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), get(e.0))).collect();
        let mut p = Self::new(name, params);
        if curves.iter().any(|c| *c != Curve::linear()) {
            p.curves = curves.iter().map(|c| c.pts().to_vec()).collect();
        }
        p
    }

    /// What loading this preset writes, as (slot, plain value) per parameter it sets (clamped to the range; a parameter it
    /// leaves alone is absent). The editor sends each one like a click; the CLI stores them with `spec::Values::set`.
    pub fn writes(&self) -> Vec<(usize, f32)> {
        TABLE.iter().filter_map(|&(n, id, mn, mx, df)| value_for(self, id, df).map(|v| (n, v.clamp(mn, mx)))).collect()
    }

    /// The drawn curves a load stores (the editor keeps their points; the engine gets these).
    pub fn drawn(&self) -> [Curve; 2 * crate::NB] {
        std::array::from_fn(|i| Curve::from_points(self.curve(i)))
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self { format: "sateq-preset".into(), version: 1, name: name.into(), params, curves: Vec::new() }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let p: Preset = serde_json::from_str(s).ok()?;
        (p.format == "sateq-preset").then_some(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Curve points of slot `i` (empty slice = linear).
    pub fn curve(&self, i: usize) -> &[(f32, f32)] {
        if i >= NB_CURVES {
            return &[];
        }
        self.curves.get(i).map(|v| &v[..]).unwrap_or(&[])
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

/// ~/Library/Application Support/SatEQ/Presets (macOS), %APPDATA%\SatEQ\Presets (Windows), ~/.config/SatEQ/Presets
pub fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatEQ").join("Presets"))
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
    fn init_is_all_defaults_roundtrips_and_excludes_performance_switches() {
        let p = Preset::init();
        for id in EXCLUDED {
            assert!(!p.params.contains_key(id), "{id} must not be stored");
        }
        assert_eq!(p.params.len(), TABLE.len() - EXCLUDED.len());
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"satxcomp-preset\"}").is_none(), "another plug-in's preset is not ours");
    }

    #[test]
    fn value_for_falls_back_to_the_default_and_skips_excluded_ids() {
        let mut p = Preset::init();
        assert_eq!(value_for(&p, "bypass", 0.0), None);
        assert_eq!(value_for(&p, "out_mix", 7.0), Some(100.0));
        p.params.remove("out_mix");
        assert_eq!(value_for(&p, "out_mix", 7.0), Some(7.0));
    }

    /// INIT's bands: low shelf, five bells, high shelf, the parameter table agreeing with the engine's own defaults.
    #[test]
    fn the_outer_bands_default_to_shelves_in_the_table_and_the_engine() {
        let p = Preset::init();
        for s in 1..=2 {
            for b in 1..=crate::NB {
                let d = crate::default_band(b - 1);
                let want = match b {
                    1 => 2.0,
                    7 => 3.0,
                    _ => 4.0,
                };
                assert_eq!(p.params[&format!("s{s}_b{b}_type")], want, "set {s} band {b} type");
                assert_eq!(d.kind as f32, want, "engine band {b} kind");
                assert!((p.params[&format!("s{s}_b{b}_q")] - d.q as f32).abs() < 1e-6, "set {s} band {b} Q");
            }
        }
    }

    #[test]
    fn curves_roundtrip_and_old_presets_load_without_them() {
        let mut p = Preset::init();
        assert!(!p.to_json().contains("curves"), "not written when unused");
        p.curves = vec![vec![(-1.0, -1.0), (0.0, 0.3), (1.0, 1.0)], vec![]];
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.curves, p.curves);
        assert_eq!(q.curve(0).len(), 3);
        assert!(q.curve(1).is_empty() && q.curve(99).is_empty());
    }

    #[test]
    fn the_factory_bank_starts_with_init_and_every_id_is_known_and_in_range() {
        let f = factory();
        assert_eq!(f[0].name, "INIT");
        for p in &f {
            for (k, v) in &p.params {
                let e = TABLE.iter().find(|e| e.1 == k).unwrap_or_else(|| panic!("{}: unknown id {k}", p.name));
                assert!(*v >= e.2 - 1e-3 && *v <= e.3 + 1e-3, "{}: {k} = {v} outside {}..{}", p.name, e.2, e.3);
                assert!(!EXCLUDED.contains(&k.as_str()), "{}: stores {k}", p.name);
            }
        }
    }
}
