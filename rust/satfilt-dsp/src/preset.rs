//! SatFilt presets (the plug-in's and the CLI's shared format): JSON files of parameter values keyed by parameter id.
//! Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT). User presets = `*.satfilt` files in
//! `user_dir()`: the plug-in lists them, the CLI loads them by name.

use crate::lfo::ModCurve;
use crate::spec::TABLE;
use crate::Drawn;
use satcomp_dsp::shapers::Curve;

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

/// Preset format version: 2 = the saturator DRIVE in percent (version 1 files are converted on load).
pub const VERSION: u32 = 2;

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
    /// The modulator slots' drawn cycles (stage 6): scene A slots 1..4 then scene B's, each (points, `Curve::ext`, base shape;
    /// -1 = none). Absent / empty = none drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mod_curves: Vec<(Vec<(f32, f32)>, Vec<f32>, i32)>,
}

impl Preset {
    /// A preset of the current settings (the editor's SAVE, the CLI's --save-preset): every parameter presets keep, read
    /// through `get(slot)`, and the drawn curves when any is not the plain line.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32, drawn: &Drawn) -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), get(e.0))).collect();
        let mut p = Self::new(name, params);
        let curves = &drawn.shaper;
        if curves.iter().any(|c| *c != Curve::linear()) {
            p.curves = curves.iter().map(|c| c.pts().to_vec()).collect();
            p.curve_ext = curves.iter().map(|c| c.ext()).collect();
        }
        if drawn.mods.iter().flatten().any(|m| m.base >= 0) {
            p.mod_curves = drawn.mods.iter().flatten().map(|m| (m.curve.pts().to_vec(), m.curve.ext(), m.base)).collect();
        }
        p
    }

    /// What loading this preset writes, as (slot, plain value) per parameter it sets (clamped to the range; a parameter it
    /// leaves alone is absent). The editor sends each one like a click; the CLI stores them with `spec::Values::set`.
    pub fn writes(&self) -> Vec<(usize, f32)> {
        TABLE.iter().filter_map(|&(n, id, mn, mx, df)| value_for(self, id, df).map(|v| (n, v.clamp(mn, mx)))).collect()
    }

    /// Everything drawn a load stores: the waveshapes and the modulator cycles (the editor keeps them; the engine gets these).
    pub fn drawn(&self) -> Drawn {
        Drawn {
            shaper: std::array::from_fn(|sc| Curve::from_parts(self.curve(sc), self.curve_ext(sc))),
            mods: std::array::from_fn(|sc| std::array::from_fn(|k| match self.mod_curves.get(sc * 4 + k) {
                Some((p, e, b)) if *b >= 0 => ModCurve { curve: Curve::from_parts(p, e), base: (*b).min(6) },
                _ => ModCurve::default(),
            })),
        }
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self { format: "satfilt-preset".into(), version: VERSION, name: name.into(), params, curves: Vec::new(), curve_ext: Vec::new(), mod_curves: Vec::new() }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let mut p: Preset = serde_json::from_str(s).ok()?;
        if p.format != "satfilt-preset" {
            return None;
        }
        // version 1 stored the saturator DRIVE in dB (0..36); from version 2 it is the family's percent (100 % = 36 dB)
        if p.version < 2 {
            for id in ["sat_drive", "b_sat_drive"] {
                if let Some(v) = p.params.get_mut(id) {
                    *v = (*v / 0.36).clamp(0.0, 100.0);
                }
            }
            p.version = 2;
        }
        Some(p)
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
    fn version_1_drive_in_db_loads_as_percent_and_factory_presets_are_current() {
        let v1 = r#"{"format":"satfilt-preset","version":1,"name":"old","params":{"sat_drive":9.0,"b_sat_drive":36.0,"mix":50.0}}"#;
        let p = Preset::from_json(v1).unwrap();
        assert_eq!(p.version, VERSION);
        assert!((p.params["sat_drive"] - 25.0).abs() < 1e-4, "9 dB = 25 %");
        assert!((p.params["b_sat_drive"] - 100.0).abs() < 1e-4, "36 dB = 100 %");
        assert_eq!(p.params["mix"], 50.0, "other values untouched");
        // a current file is read as it is (no second conversion), and a save round trips
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        for f in FACTORY_DIR.files().filter(|f| f.path().extension().map(|e| e == "json").unwrap_or(false)) {
            let raw: serde_json::Value = serde_json::from_str(f.contents_utf8().unwrap()).unwrap();
            assert_eq!(raw["version"], VERSION, "{:?} is stored in the current version", f.path());
        }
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

    /// Draft 4 (spec section 18.8): a preset saved before the EQ / colour / modulator ids existed loads with every new id at
    /// its neutral default, so it plays as it was saved. There is no migration code: the defaults are the migration. The old
    /// LFO is modulator slot 1 (`lfo_*`), its SYNC switch (`lfo_sync` 0 / 1) is the cycle FREE / SYNC, saw up stays saw up.
    #[test]
    fn a_preset_from_before_draft_4_loads_neutral() {
        use crate::spec::{Values, S_LFO_SHAPE, S_LFO_SYNC};
        let old_ids: Vec<&str> = TABLE.iter().take(59).map(|e| e.1).collect();
        assert_eq!(old_ids.last(), Some(&"b_p4"), "the first 59 ids are the pre-draft-4 table");
        let mut p = Preset::init();
        p.params.retain(|id, _| old_ids.contains(&id.as_str()));
        p.params.insert("lfo_on".into(), 1.0);
        p.params.insert("lfo_sync".into(), 1.0);
        p.params.insert("lfo_shape".into(), 3.0); // saw up
        let p = Preset::from_json(&p.to_json()).unwrap();
        let mut v = Values::default();
        for (n, x) in p.writes() {
            assert!(v.set(n, x));
        }
        assert_eq!(v.get(S_LFO_SYNC), Some(1.0), "SYNC = cycle 1");
        assert_eq!(v.get(S_LFO_SHAPE), Some(3.0), "saw up kept");
        let d = Values::default();
        for e in TABLE.iter().skip(59) {
            assert_eq!(v.get(e.0), d.get(e.0), "{} not at its default", e.1);
        }
        // the defaults that keep the sound: EQ off, colour off, saturation filters open, slot 1 = the old LFO, slots 2..4 off
        for (id, want) in [
            ("eq_module_bypass", 1.0),
            ("fx_on", 0.0),
            ("sat_hp", 20.0),
            ("sat_lp", 20000.0),
            ("sat_mix", 100.0),
            ("tile", 0.0),
            ("rot", 0.0),
            ("mod_on", 1.0),
            ("m1_src", 0.0),
            ("m1_dest", 0.0),
            ("m1_dir", 1.0),
            ("m1_round", 0.0),
            ("m2_on", 0.0),
            ("m3_on", 0.0),
            ("m4_on", 0.0),
        ] {
            for sc in ["", "b_"] {
                if sc == "b_" && id.starts_with("eq_") {
                    continue; // the EQ is global
                }
                let id = format!("{sc}{id}");
                let n = Values::slot_of(&id).unwrap_or_else(|| panic!("no id {id}"));
                assert_eq!(v.get(n), Some(want), "{id}");
            }
        }
    }

    /// Stage 6: the modulator cycles ride in the preset (absent when none is drawn, so older presets load with none).
    #[test]
    fn mod_curves_roundtrip_and_stay_out_when_none_is_drawn() {
        let mut d = Drawn::plain();
        assert!(Preset::capture("x", |_| 0.0, &d).mod_curves.is_empty());
        assert!(!Preset::capture("x", |_| 0.0, &d).to_json().contains("mod_curves"));
        d.mods[1][2] = ModCurve { curve: Curve::from_points_bends(&[(-1.0, 0.5), (0.3, -0.7), (1.0, 0.5)], &[0.2, 0.0], false), base: 6 };
        let p = Preset::capture("x", |_| 0.0, &d);
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.drawn().mods, d.mods);
        assert_eq!(Preset::init().drawn(), Drawn::plain());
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
