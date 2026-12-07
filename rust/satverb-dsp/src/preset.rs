//! SatVerb presets (the plug-in's and the CLI's shared format): JSON files of parameter values keyed by parameter id (version 2
//! = the pass-2 chain's ids, pass 3 added to them; a missing id loads its default) and the strips' drawn curves when any is not
//! the plain line. Factory bank = every `presets/*.json` embedded at build time (+ built-in INIT).
//! User presets = `*.satverb` files in `user_dir()`.

use crate::spec::TABLE;
use satcomp_dsp::shapers::Curve;
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

static FACTORY_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/presets");

pub const EXT: &str = "satverb";
/// Never stored in a preset: Bypass, Freeze and Clear are performance switches.
pub const EXCLUDED: [&str; 3] = ["bypass", "freeze", "clear"];
/// The format version this build writes (1 = pass 1's engine ids, no longer read).
pub const VERSION: u32 = 2;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub params: BTreeMap<String, f32>,
    /// The strips' drawn curves (DLY, RVB, TXT) as (points, `Curve::ext`); absent = all plain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<(Vec<(f32, f32)>, Vec<f32>)>,
}

impl Preset {
    /// A preset of the current settings: every parameter presets keep, read through `get(slot)`.
    pub fn capture(name: &str, get: impl Fn(usize) -> f32) -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), get(e.0))).collect();
        Self::new(name, params)
    }

    /// The same, with the strips' drawn curves (kept only when one is not the plain line).
    pub fn capture_with(name: &str, get: impl Fn(usize) -> f32, curves: &[Curve; 3]) -> Self {
        let mut p = Self::capture(name, get);
        if curves.iter().any(|c| *c != Curve::linear()) {
            p.curves = curves.iter().map(|c| (c.pts().to_vec(), c.ext())).collect();
        }
        p
    }

    /// The drawn curves a load stores (absent = plain: a load never keeps the previous preset's curves).
    pub fn strip_curves(&self) -> [Curve; 3] {
        std::array::from_fn(|i| self.curves.get(i).map(|(p, e)| Curve::from_parts(p, e)).unwrap_or_else(Curve::linear))
    }

    /// What loading this preset writes, as (slot, plain value) per parameter (clamped to the range; missing = default).
    pub fn writes(&self) -> Vec<(usize, f32)> {
        TABLE
            .iter()
            .filter(|e| !EXCLUDED.contains(&e.1))
            .map(|&(n, id, mn, mx, df)| (n, self.params.get(id).copied().unwrap_or(df).clamp(mn, mx)))
            .collect()
    }

    pub fn new(name: &str, params: BTreeMap<String, f32>) -> Self {
        Self {
            format: "satverb-preset".into(),
            version: VERSION,
            name: name.into(),
            params,
            curves: Vec::new(),
        }
    }

    /// All defaults.
    pub fn init() -> Self {
        let params = TABLE.iter().filter(|e| !EXCLUDED.contains(&e.1)).map(|e| (e.1.to_string(), e.4)).collect();
        Self::new("INIT", params)
    }

    pub fn from_json(s: &str) -> Option<Self> {
        let p: Preset = serde_json::from_str(s).ok()?;
        if p.format != "satverb-preset" || p.version != VERSION {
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
        for k in EXCLUDED {
            assert!(!p.params.contains_key(k), "{k}");
        }
        assert_eq!(p.params["rvb_algo"], 3.0);
        let q = Preset::from_json(&p.to_json()).unwrap();
        assert_eq!(q.params, p.params);
        assert!(Preset::from_json("{\"format\":\"satgate-preset\",\"version\":2,\"name\":\"x\",\"params\":{}}").is_none());
        assert!(Preset::from_json("{\"format\":\"satverb-preset\",\"version\":1,\"name\":\"x\",\"params\":{}}").is_none(), "pass 1's ids");
    }

    #[test]
    fn drawn_curves_roundtrip_and_plain_ones_are_not_written() {
        let plain = [Curve::linear(); 3];
        let p = Preset::capture_with("x", |_| 0.0, &plain);
        assert!(p.curves.is_empty() && !p.to_json().contains("curves"));
        let mut c = plain;
        c[1] = Curve::from_points(&[(-1.0, -0.4), (0.0, 0.1), (1.0, 0.7)]);
        let q = Preset::from_json(&Preset::capture_with("x", |_| 0.0, &c).to_json()).unwrap();
        assert_eq!(q.strip_curves(), c);
        assert_eq!(Preset::init().strip_curves(), plain);
    }

    #[test]
    fn the_factory_bank_starts_with_init_and_every_value_is_known_and_in_range() {
        let f = factory();
        assert_eq!(f[0].name, "INIT");
        assert!(f.len() > 20);
        for p in &f {
            for (k, v) in &p.params {
                let e = TABLE.iter().find(|e| e.1 == k).unwrap_or_else(|| panic!("{}: unknown id {k}", p.name));
                assert!(*v >= e.2 - 1e-3 && *v <= e.3 + 1e-3, "{}: {k} = {v} outside {}..{}", p.name, e.2, e.3);
            }
        }
    }

    /// Every factory preset renders: finite, bounded, and not silent on noise (the chain at its settings, 2 s).
    #[test]
    fn every_factory_preset_plays() {
        use crate::chain::Chain;
        use crate::spec::{to_dsp, Values};
        for p in factory() {
            let mut v = Values::default();
            for (n, x) in p.writes() {
                v.set(n, x);
            }
            let mut c = Chain::new(48000.0);
            c.set(&to_dsp(&v));
            c.reset();
            let mut r = crate::blocks::Rng::new(3);
            let (mut e, mut pk) = (0.0, 0.0f64);
            for i in 0..96000 {
                if i % 512 == 0 {
                    c.begin_block(512);
                }
                let x = if i < 48000 { r.next() * 0.3 } else { 0.0 };
                let y = c.tick([x, x]);
                assert!(y[0].is_finite() && y[1].is_finite(), "{}", p.name);
                pk = pk.max(y[0].abs()).max(y[1].abs());
                e += y[0] * y[0];
            }
            assert!(e > 1.0 && pk < 8.0, "{}: energy {e}, peak {pk}", p.name);
        }
    }
}
