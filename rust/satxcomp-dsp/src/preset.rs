//! SatXComp presets (the plug-in's and the CLI's shared format): JSON files of parameter values keyed by parameter id.
//! Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT). User presets = `*.satxcomp` files in
//! `user_dir()`: the plug-in lists them, the CLI loads them by name.

use crate::spec::TABLE;
use satcomp_dsp::shapers::Curve;
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "satxcomp";
/// Never stored in a preset: Bypass is a performance switch, Gain Match is a level-dependent measurement.
pub const EXCLUDED: [&str; 2] = ["bypass", "gain_match"];
/// Stored when a preset is saved, but only applied when the preset has it: the sidechain switch belongs to a sidechain
/// preset (a kick-keyed one must come back keyed), yet older presets and INIT never carry it and leave the switch alone
/// (it depends on the track's routing, so INIT must not switch it off either).
pub const OPTIONAL: [&str; 1] = ["sc_on"];

/// The value a preset gives parameter `id`: its stored one, else the default; `None` = leave the live value alone
/// (an optional id the preset does not carry, or an excluded one).
pub fn value_for(p: &Preset, id: &str, default: f32) -> Option<f32> {
    if EXCLUDED.contains(&id) {
        return None;
    }
    match p.params.get(id) {
        Some(v) => Some(*v),
        None if OPTIONAL.contains(&id) => None,
        None => Some(default),
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub params: BTreeMap<String, f32>,
    /// Custom waveshaper curve points of the low, mid and high band (absent / empty = all linear).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<Vec<(f32, f32)>>,
    /// Legacy (0.1.x): ASYM per waveshaper of each band. Read only: `from_json` moves each band's value for its own shaper
    /// into that band's `asym` parameter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asym: Vec<Vec<f32>>,
}

impl Preset {
    /// A preset of the current settings (the editor's SAVE, the CLI's --save-preset): every parameter presets keep, read
    /// through `get(slot)`, and the drawn curves when any is not the plain line.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32, curves: &[Curve; crate::NB]) -> Self {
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
    pub fn drawn(&self) -> [Curve; crate::NB] {
        std::array::from_fn(|b| Curve::from_points(self.curve(b)))
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self { format: "satxcomp-preset".into(), version: 1, name: name.into(), params, curves: Vec::new(), asym: Vec::new() }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1) && !OPTIONAL.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let mut p: Preset = serde_json::from_str(s).ok()?;
        if p.format != "satxcomp-preset" {
            return None;
        }
        // ASYM used to be one value per shaper and band: each band's value for its own shaper becomes its ASYM parameter
        for (b, bid) in ["lo", "mid", "mh", "hi"].iter().enumerate() {
            let key = format!("{bid}_asym");
            if p.params.contains_key(&key) {
                continue;
            }
            let shape = p.params.get(&format!("{bid}_shape")).copied().unwrap_or(0.0).round().max(0.0) as usize;
            if let Some(v) = p.asym.get(b).and_then(|l| l.get(shape)).filter(|v| v.is_finite()) {
                p.params.insert(key, v.clamp(0.0, 100.0));
            }
        }
        p.asym.clear();
        Some(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Curve points of band `b` (empty slice = linear).
    pub fn curve(&self, b: usize) -> &[(f32, f32)] {
        self.curves.get(b).map(|v| &v[..]).unwrap_or(&[])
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

/// ~/Library/Application Support/SatXComp/Presets (macOS), %APPDATA%\SatXComp\Presets (Windows), ~/.config/SatXComp/Presets
pub fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatXComp").join("Presets"))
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
    fn the_sidechain_switch_is_applied_only_when_the_preset_carries_it() {
        let mut p = Preset::init();
        assert_eq!(value_for(&p, "sc_on", 0.0), None, "INIT / old presets leave the switch alone");
        assert_eq!(value_for(&p, "bypass", 0.0), None);
        assert_eq!(value_for(&p, "lo_drive", 7.0), Some(0.0));
        p.params.remove("lo_drive");
        assert_eq!(value_for(&p, "lo_drive", 7.0), Some(7.0), "ordinary ids fall back to the default");
        p.params.insert("sc_on".into(), 1.0);
        assert_eq!(value_for(&p, "sc_on", 0.0), Some(1.0));
        assert!(Preset::from_json(&p.to_json()).unwrap().params.contains_key("sc_on"), "it roundtrips");
    }

    #[test]
    fn init_is_all_defaults_roundtrips_and_excludes_performance_switches() {
        let p = Preset::init();
        for id in EXCLUDED {
            assert!(!p.params.contains_key(id), "{id} must not be stored");
        }
        assert_eq!(p.params["lo_drive"], 0.0, "init drive is 0");
        assert_eq!(p.params["mid_thresh"], 0.0, "init threshold is 0");
        for id in OPTIONAL {
            assert!(!p.params.contains_key(id), "{id} is optional: INIT does not carry it");
        }
        assert_eq!(p.params.len(), TABLE.len() - EXCLUDED.len() - OPTIONAL.len());
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"satcomp-preset\"}").is_none(), "a SatComp preset is not a SatXComp preset");
    }

    #[test]
    fn curves_roundtrip_and_old_presets_load_without_them() {
        let mut p = Preset::init();
        assert!(!p.to_json().contains("curves"), "not written when unused");
        p.curves = vec![vec![(-1.0, -1.0), (0.0, 0.3), (1.0, 1.0)], vec![], vec![(-1.0, 0.0), (1.0, 0.5)]];
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.curves, p.curves);
        assert_eq!(q.curve(0).len(), 3);
        assert!(q.curve(1).is_empty() && q.curve(7).is_empty());
        let old = r#"{"format":"satxcomp-preset","version":1,"name":"x","params":{}}"#;
        assert!(Preset::from_json(old).unwrap().curves.is_empty());
    }

    #[test]
    fn legacy_asym_lists_become_each_bands_asym_parameter() {
        assert_eq!(Preset::init().params["lo_asym"], 100.0);
        // 0.1.x: one list per band; each band's value for its own shaper becomes that band's parameter
        let old = r#"{"format":"satxcomp-preset","version":1,"name":"x","params":{"mid_shape":1.0},"asym":[[40.0],[100.0,35.0],[],[0.0]]}"#;
        let o = Preset::from_json(old).unwrap();
        assert_eq!((o.params["lo_asym"], o.params["mid_asym"], o.params["hi_asym"]), (40.0, 35.0, 0.0));
        assert!(!o.params.contains_key("mh_asym"), "an empty list leaves the band at its default");
        assert!(o.asym.is_empty() && !o.to_json().contains("[["));
        let both = r#"{"format":"satxcomp-preset","version":1,"name":"x","params":{"lo_asym":60.0},"asym":[[10.0]]}"#;
        assert_eq!(Preset::from_json(both).unwrap().params["lo_asym"], 60.0);
    }

    #[test]
    fn the_factory_bank_has_the_four_presets_with_known_ids_and_values_in_range() {
        let f = factory();
        for want in ["DRUMS_Smiley", "DRUMS_UTubes", "Deep n Bright", "Mildly Cooked"] {
            assert!(f.iter().any(|p| p.name == want), "missing factory preset {want}");
        }
        for p in &f {
            for (k, v) in &p.params {
                let e = TABLE.iter().find(|e| e.1 == k).unwrap_or_else(|| panic!("{}: unknown id {k}", p.name));
                assert!(*v >= e.2 - 1e-3 && *v <= e.3 + 1e-3, "{}: {k} = {v} outside {}..{}", p.name, e.2, e.3);
                assert!(!EXCLUDED.contains(&k.as_str()), "{}: stores {k}", p.name);
            }
        }
        let mc = f.iter().find(|p| p.name == "Mildly Cooked").unwrap();
        assert!(!mc.curves.is_empty(), "Mildly Cooked carries its custom curves");
    }

    #[test]
    fn factory_starts_with_init() {
        assert_eq!(factory()[0].name, "INIT");
    }
}
