//! Presets: JSON files of parameter values keyed by parameter id, plus the drawn waveshaper curves (one per band and set).
//! Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT). User presets = `*.satfilt` files; the dropdown
//! lists the user folder, "Load preset..." opens any file.

use crate::params::TABLE;

/// Drawn waveshapes in a preset: scene A and scene B.
const NB_CURVES: usize = 2;
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "satfilt";
/// Never stored in a preset: the bypass switch and the oversampling choice, which belongs to the machine and the project rather than to a sound.
pub const EXCLUDED: [&str; 2] = ["bypass", "os"];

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
    /// Drawn waveshape points per scene (A, B); absent / empty = linear.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<Vec<(f32, f32)>>,
    /// Their handles and LINEAR flag (`Curve::ext`), per scene.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve_ext: Vec<Vec<f32>>,
}

impl Preset {
    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self { format: "satfilt-preset".into(), version: 1, name: name.into(), params, curves: Vec::new(), curve_ext: Vec::new() }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let p: Preset = serde_json::from_str(s).ok()?;
        (p.format == "satfilt-preset").then_some(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Curve points of scene `i` (empty slice = linear).
    pub fn curve(&self, i: usize) -> &[(f32, f32)] {
        if i >= NB_CURVES {
            return &[];
        }
        self.curves.get(i).map(|v| &v[..]).unwrap_or(&[])
    }

    /// Handles of scene `i`'s curve (empty slice = none).
    pub fn curve_ext(&self, i: usize) -> &[f32] {
        if i >= NB_CURVES {
            return &[];
        }
        self.curve_ext.get(i).map(|v| &v[..]).unwrap_or(&[])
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

/// ~/Library/Application Support/SatFilt/Presets (macOS), %APPDATA%\SatFilt\Presets (Windows), ~/.config/SatFilt/Presets
pub fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatFilt").join("Presets"))
}

/// (display name, path) of the user presets, sorted case-insensitively.
pub fn scan_user() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    // tests are hermetic: the machine's own user presets must not change what the editor lists
    if cfg!(test) {
        return v;
    }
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

#[cfg(any(target_os = "macos", windows))]
pub fn open_dialog() -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().add_filter("SatFilt preset", &[EXT, "json"]).set_title("Load preset");
    if let Some(u) = user_dir().filter(|u| u.exists()) {
        d = d.set_directory(u);
    }
    d.pick_file()
}

#[cfg(any(target_os = "macos", windows))]
pub fn save_dialog(default_name: &str) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().add_filter("SatFilt preset", &[EXT]).set_title("Save preset").set_file_name(format!("{default_name}.{EXT}"));
    if let Some(u) = user_dir() {
        let _ = std::fs::create_dir_all(&u);
        d = d.set_directory(u);
    }
    d.save_file().map(|p| if p.extension().is_none() { p.with_extension(EXT) } else { p })
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn open_dialog() -> Option<PathBuf> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn save_dialog(_default_name: &str) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_is_all_defaults_roundtrips_and_excludes_the_machine_switches() {
        let p = Preset::init();
        for id in EXCLUDED {
            assert!(!p.params.contains_key(id), "{id} must not be stored");
        }
        assert_eq!(p.params.len(), TABLE.len() - EXCLUDED.len());
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"sateq-preset\"}").is_none(), "another plug-in's preset is not ours");
    }

    #[test]
    fn value_for_falls_back_to_the_default_and_skips_excluded_ids() {
        let mut p = Preset::init();
        assert_eq!(value_for(&p, "bypass", 0.0), None);
        assert_eq!(value_for(&p, "mix", 7.0), Some(100.0));
        p.params.remove("mix");
        assert_eq!(value_for(&p, "mix", 7.0), Some(7.0));
    }

    #[test]
    fn curves_roundtrip_and_old_presets_load_without_them() {
        let mut p = Preset::init();
        assert!(p.curve(0).is_empty() && p.curve_ext(1).is_empty());
        let json = p.to_json();
        assert!(!json.contains("curves"), "an absent curve is not written");
        p.curves = vec![vec![(-1.0, -1.0), (0.0, 0.3), (1.0, 1.0)], vec![]];
        p.curve_ext = vec![vec![1.0, 0.2, 0.0], vec![]];
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.curve(0), &[(-1.0, -1.0), (0.0, 0.3), (1.0, 1.0)]);
        assert_eq!(q.curve_ext(0), &[1.0, 0.2, 0.0]);
        assert!(q.curve(1).is_empty() && q.curve(5).is_empty());
        assert!(Preset::from_json(&json).unwrap().curves.is_empty());
    }

    #[test]
    fn every_factory_preset_parses_and_names_only_known_ids() {
        for p in factory() {
            for id in p.params.keys() {
                assert!(TABLE.iter().any(|e| e.1 == id), "{}: unknown id {id}", p.name);
            }
        }
    }
}
