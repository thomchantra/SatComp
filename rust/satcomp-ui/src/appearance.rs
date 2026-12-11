//! Colour themes and the About / Appearance / Changelog pages, shared by the plug-ins.
//!
//! * `AppState`: scheme list (built-in `PALETTES` + user themes from `themes.json`), the theme-editor state and the
//!   About-page scroll state. Plug-ins keep one in their GUI state.
//! * `AppearanceUi`: a trait over `Widgets` whose provided methods draw the pages and run the editor (swatches, colour
//!   picker, on-screen keyboard). The plug-in supplies the few things that are its own: where the scheme / light flag /
//!   font are stored, the page rectangles, the About copy and the signal-flow drawing.
//!
//! Themes live in one file (`SatComp/themes.json` beside the preset folders), so a theme made in one plug-in shows in all.

use crate::canvas::{font_pack, font_unpack, is_sans, num_faces, FONT_NAMES, PALETTES, SANS_START};

/// Row height of the font lists.
const FONT_ROW_H: f32 = 15.0;

/// The rows of a font list as (face, label); `None` = a group header. Mono mode: the mono faces. Sans mode: list 1 = the sans UI
/// faces, list 2 = the faces that can set numbers, grouped.
fn font_list_items(sans: bool, list: u8) -> Vec<(Option<usize>, &'static str)> {
    if list == 3 {
        // the STARTUP SCALE list: 0 = off (factory sizes), k = START_SCALES[k - 1]
        return ["OFF (FACTORY)", "75%", "100%", "125%", "150%", "175%", "200%", "250%"].iter().enumerate().map(|(k, l)| (Some(k), *l)).collect();
    }
    if !sans {
        return (0..SANS_START).map(|f| (Some(f), FONT_NAMES[f])).collect();
    }
    if list != 2 {
        return (SANS_START..FONT_NAMES.len()).map(|f| (Some(f), FONT_NAMES[f])).collect();
    }
    let mut v = vec![(None, "SANS-SERIF")];
    v.extend(crate::canvas::NUM_SANS.iter().map(|&f| (Some(f), FONT_NAMES[f])));
    v.push((None, "MONOSPACE"));
    v.extend((0..SANS_START).map(|f| (Some(f), FONT_NAMES[f])));
    v
}
use crate::kit::{KeyIn, Widgets};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// [BG rgb, UI rgb, ACCENT rgb] per mode, same layout as `PALETTES`.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct UserTheme {
    pub name: String,
    pub dark: [f32; 9],
    pub light: [f32; 9],
}

const SLOT_NAMES: [&str; 6] = ["DARK BG", "DARK UI", "DARK ACCENT", "LIGHT BG", "LIGHT UI", "LIGHT ACCENT"];
const SLOT_SHORT: [&str; 6] = ["DARK BG", "DARK UI", "DARK ACC", "LIGHT BG", "LIGHT UI", "LIGHT ACC"];

/// The folder that holds `themes.json`, `defaults.json` and the preset folders.
fn data_dir() -> Option<PathBuf> {
    // test / portable override
    if let Some(d) = std::env::var_os("SATCOMP_DATA_DIR") {
        return Some(PathBuf::from(d));
    }
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    base.map(|b| b.join("SatComp"))
}

fn themes_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("themes.json"))
}

fn defaults_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("defaults.json"))
}

/// One plug-in's own default (`defaults-<key>.json`), which wins over the global `defaults.json` for that plug-in.
fn plugin_defaults_path(key: &str) -> Option<PathBuf> {
    data_dir().map(|d| d.join(format!("defaults-{key}.json")))
}

/// The look a NEW plug-in instance starts with, shared by all the plug-ins (`SatComp/defaults.json`). A saved project keeps
/// its own look; this only seeds fresh instances. Absent file = factory look.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Defaults {
    /// scheme index (`PALETTES.len()` = a user theme, given by `theme`)
    pub pal: i32,
    /// `encode`d user theme when `pal` is a user theme, else empty
    pub theme: String,
    pub light: bool,
    pub face: i32,
    /// spectrum / scope fill (plug-ins without the switch ignore it)
    pub fill_solid: bool,
    // (files written before 0.5.4 also hold a `scale`: ignored, the start-up scale is its own global setting, `prefs.json`)
}

impl Defaults {
    /// Scheme index as stored in `palette-v2`, kept inside the table.
    pub fn pal_index(&self) -> i32 {
        self.pal.clamp(0, PALETTES.len() as i32)
    }

    /// The persisted font value (UI face, and the numerals face in the sans mode), made valid.
    pub fn face_index(&self) -> i32 {
        crate::canvas::font_sanitize(self.face) as i32
    }
}

fn read_defaults(p: Option<PathBuf>) -> Option<Defaults> {
    p.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok())
}

fn write_defaults(p: Option<PathBuf>, d: &Defaults) {
    if let Some(p) = p {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(d) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn prefs_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("prefs.json"))
}

/// Settings that are not part of a look (`SatComp/prefs.json`, shared by every plug-in).
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
struct Prefs {
    /// the window scale every NEW instance of every plug-in opens at; `None` = each plug-in's factory size
    #[serde(default)]
    start_scale: Option<f32>,
    /// DICE RANGE: how far the dice's random schemes leave the legibility gate (0 = safe, 1 = true random), see `randtheme`
    #[serde(default)]
    dice_range: f32,
}

/// The choices of the START SCALE row (the same steps as the window scale menus).
pub const START_SCALES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

/// `act` of the About page's and the theme list's scrollbar drags. Every plug-in reads an `act` below its VIEW_ACT (100 or
/// 1000) as a slot number, and SatEQ / SatXComp / SatFilt have more than 140 slots, so these sit above any slot count.
pub const ACT_ABOUT_SCROLL: i32 = 9140;
pub const ACT_THEME_SCROLL: i32 = 9141;
pub const ACT_DICE_RANGE: i32 = 9142;

fn read_prefs() -> Prefs {
    prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// The global start-up scale, if one is set.
pub fn load_start_scale() -> Option<f32> {
    read_prefs().start_scale.map(|s| s.clamp(0.75, 2.5))
}

/// Set (or clear, `None`) the global start-up scale. Takes effect the next time a plug-in instance is created; open instances
/// and saved projects keep their own size.
pub fn save_start_scale(scale: Option<f32>) {
    let Some(p) = prefs_path() else { return };
    let mut prefs = read_prefs();
    prefs.start_scale = scale;
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(&prefs) {
        let _ = std::fs::write(p, s);
    }
}

/// The global DICE RANGE (0..1).
pub fn load_dice_range() -> f32 {
    read_prefs().dice_range.clamp(0.0, 1.0)
}

pub fn save_dice_range(v: f32) {
    let Some(p) = prefs_path() else { return };
    let mut prefs = read_prefs();
    prefs.dice_range = v.clamp(0.0, 1.0);
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(&prefs) {
        let _ = std::fs::write(p, s);
    }
}

/// The window size (logical pixels) a NEW instance opens at, for a plug-in with base size `base` whose factory scale is
/// `factory`: the global start-up scale when one is set, else the factory scale. A project restores its own size over this.
pub fn start_size(base: (f32, f32), factory: f32) -> (u32, u32) {
    let s = load_start_scale().unwrap_or(factory);
    ((base.0 * s).round() as u32, (base.1 * s).round() as u32)
}

/// The GLOBAL default (all plug-ins).
pub fn load_defaults() -> Option<Defaults> {
    read_defaults(defaults_path())
}

pub fn save_defaults(d: &Defaults) {
    write_defaults(defaults_path(), d);
}

/// What a new instance of plug-in `key` ("satcomp", "satxcomp", "satlim") starts with: its own default if it has one, else
/// the global default, else `None` (the factory look).
pub fn load_defaults_for(key: &str) -> Option<Defaults> {
    read_defaults(plugin_defaults_path(key)).or_else(load_defaults)
}

pub fn save_defaults_for(key: &str, d: &Defaults) {
    write_defaults(plugin_defaults_path(key), d);
}

pub fn clear_defaults_for(key: &str) {
    if let Some(p) = plugin_defaults_path(key) {
        let _ = std::fs::remove_file(p);
    }
}

/// Write an embedded manual to the temp folder (`SatComp/<name>`, rewritten when its size differs) and open it with the
/// default PDF viewer. If the file cannot be written the online manual folder is opened instead.
pub fn open_manual(name: &str, bytes: &[u8]) {
    let dir = std::env::temp_dir().join("SatComp");
    let path = dir.join(name);
    let ok = std::fs::create_dir_all(&dir).is_ok()
        && (std::fs::metadata(&path).map(|m| m.len() == bytes.len() as u64).unwrap_or(false) || std::fs::write(&path, bytes).is_ok());
    open_target(&if ok { path.to_string_lossy().into_owned() } else { MANUAL_URL.to_string() });
}

/// Where the manuals live online (fallback of `open_manual`).
pub const MANUAL_URL: &str = "https://github.com/thomchantra/SatComp/tree/main/docs/manual";

/// Open a file or URL with the system's default application.
fn open_target(t: &str) {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(not(any(target_os = "macos", windows)))]
    let opener = "xdg-open";
    let _ = std::process::Command::new(opener).arg(t).spawn();
}

/// Show a folder in the system file browser (created first, so a fresh install opens somewhere).
pub fn open_folder(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(not(any(target_os = "macos", windows)))]
    let opener = "xdg-open";
    let _ = std::process::Command::new(opener).arg(&dir).spawn();
}

/// The folder with `themes.json` and `defaults.json` (shared by the three plug-ins).
pub fn settings_dir() -> Option<PathBuf> {
    data_dir()
}

/// Remove the global default.
pub fn clear_defaults() {
    if let Some(p) = defaults_path() {
        let _ = std::fs::remove_file(p);
    }
}

/// A quick pseudo-random number from the clock (xorshift over the nanoseconds): good enough to roll a die.
fn rand_u32(salt: f64) -> u32 {
    let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ d.as_secs()).unwrap_or(1);
    let mut x = ns ^ salt.to_bits() ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x >> 16) as u32
}

/// Index of the built-in scheme called `name` (case-insensitive).
pub fn builtin_by_name(name: &str) -> Option<usize> {
    PALETTES.iter().position(|p| p.0.eq_ignore_ascii_case(name.trim()))
}

pub fn load_themes() -> Vec<UserTheme> {
    themes_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Vec<UserTheme>>(&s).ok())
        .unwrap_or_default()
}

/// Name of the dice's throwaway scheme: listed with the user themes, carried by a project that uses it, never written to the
/// themes file (saving it from the theme editor stores it under a "Random N" name).
pub const RANDOM_NAME: &str = "RANDOM";

fn save_themes(v: &[UserTheme]) {
    let v: Vec<&UserTheme> = v.iter().filter(|t| t.name != RANDOM_NAME).collect();
    if let Some(p) = themes_path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(s) = serde_json::to_string_pretty(&v) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn hex6(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!("{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
}

fn parse6(s: &str) -> Option<[f32; 3]> {
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0])
}

/// `name|` + 36 hex digits (dark BG UI ACCENT, light BG UI ACCENT)
pub fn encode(t: &UserTheme) -> String {
    let mut s = format!("{}|", t.name);
    for a in [&t.dark, &t.light] {
        for k in 0..3 {
            s.push_str(&hex6([a[k * 3], a[k * 3 + 1], a[k * 3 + 2]]));
        }
    }
    s
}

pub fn decode(s: &str) -> Option<UserTheme> {
    let (name, hex) = s.rsplit_once('|')?;
    if hex.len() != 36 || name.is_empty() {
        return None;
    }
    let mut c = [[0.0f32; 3]; 6];
    for (i, slot) in c.iter_mut().enumerate() {
        *slot = parse6(&hex[i * 6..i * 6 + 6])?;
    }
    Some(UserTheme { name: name.to_string(), dark: flat(&c[0..3]), light: flat(&c[3..6]) })
}

fn flat(c: &[[f32; 3]]) -> [f32; 9] {
    let mut a = [0.0; 9];
    for k in 0..3 {
        a[k * 3..k * 3 + 3].copy_from_slice(&c[k]);
    }
    a
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let (i, f) = (h.floor() as i32, h - h.floor());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

pub fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    let h = if d < 1e-6 {
        0.0
    } else if mx == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0) / 6.0
    } else if mx == c[1] {
        ((c[2] - c[0]) / d + 2.0) / 6.0
    } else {
        ((c[0] - c[1]) / d + 4.0) / 6.0
    };
    (h, if mx <= 0.0 { 0.0 } else { d / mx }, mx)
}

/// black or white, whichever reads on `c`
fn contrast(c: [f32; 3]) -> [f32; 3] {
    if 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] > 0.5 {
        [0.0; 3]
    } else {
        [1.0; 3]
    }
}

/// The on-screen keyboard's least size (logical units), and `r` grown to it around its centre.
pub const OSK_MIN: (f32, f32) = (10.0 * 26.0 - 2.0 + 16.0, 34.0 + 5.0 * 17.0 + 4.0);

pub fn osk_rect(r: Rect) -> Rect {
    let (w, h) = (r.w.max(OSK_MIN.0), r.h.max(OSK_MIN.1));
    Rect::new((r.x - ((w - r.w) * 0.5).floor()).max(0.0), (r.y - ((h - r.h) * 0.5).floor()).max(0.0), w, h)
}

/// The colour picker's own size: SV square, hue strip, OLD / NEW, hex, RGB and the buttons with an 8-unit margin.
pub const PICK_SIZE: (f32, f32) = (8.0 + 120.0 + 8.0 + 14.0 + 8.0 + 106.0 + 8.0, 20.0 + 100.0 + 8.0);

/// The picker's plate inside the area `r` a plug-in offers: exactly the picker's size, centred on the area (so it neither
/// leaves an empty plate nor spills past a narrow area), kept inside the window.
pub fn picker_rect(r: Rect) -> Rect {
    let (w, h) = PICK_SIZE;
    Rect::new((r.x + ((r.w - w) * 0.5).floor()).max(0.0), (r.y + ((r.h - h) * 0.5).floor()).max(0.0), w, h)
}

/// Text cursor blink.
pub fn blink(t: f64) -> bool {
    ((t * 4.0).floor() as i64) & 1 == 1
}

pub struct Picker {
    slot: usize,
    old: [f32; 3],
    h: f32,
    s: f32,
    v: f32,
    /// 0 none, 1 dragging the SV square, 2 dragging the hue strip
    drag: u8,
}

/// On-screen keyboard state: 0 = theme name, 1 = hex colour.
pub struct Osk {
    kind: u8,
    text: String,
}

pub struct ThemeEdit {
    name: String,
    /// dark BG, UI, ACCENT, then light BG, UI, ACCENT
    col: [[f32; 3]; 6],
    preview_light: bool,
    /// user theme being edited (None = new)
    index: Option<usize>,
    picker: Option<Picker>,
    pub osk: Option<Osk>,
}

impl ThemeEdit {
    /// A new blank theme (black on white, red accent) for tests that open the editor without going through the pages.
    pub fn blank() -> Self {
        Self { name: String::new(), col: [[0.0; 3], [1.0; 3], [1.0, 0.0, 0.0], [1.0; 3], [0.0; 3], [1.0, 0.0, 0.0]], preview_light: false, index: None, picker: None, osk: None }
    }

    /// The name typed so far (empty = "Custom").
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// One line of the scrolling About / Changelog text. Head = version title (+ rule), takes the next Pad row too.
/// The About page's shared Misc Controls block (every plug-in; its own `about_misc` lines follow).
pub const MISC_CONTROLS: &[&str] = &[
    "== Misc Controls ==",
    "[Click] [?] at the end of the preset bar to toggle help, then point at any control to see what it does",
    "[Double-click] a slider to reset it to its default value",
    "[Click] the logo to cycle the color scheme",
    "[Right-click] the logo for the color scheme list",
    "[Double-click] the logo to switch between dark and light mode",
    "[Shift-click] the logo to roll a random color scheme and font",
    "[Click] the title to open or close this page",
];

/// The About page's closing credits (the footer names the font in use and the author).
pub const CREDITS: &[&str] = &[
    "== Credits ==",
    "GPL-3.0-or-later. Built with nih-plug and egui.",
    "Typefaces under the SIL Open Font License 1.1.",
];

pub enum Row {
    Text(f32, String),
    Head(String),
    Pad,
}

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

/// Where the theme-editor cells go: a 4 x 3 grid of `cw` x `ch` cells, `px` / `py` apart, from (`x0`, `y0`).
#[derive(Clone, Copy)]
pub struct CellGrid {
    pub x0: f32,
    pub y0: f32,
    pub cw: f32,
    pub ch: f32,
    pub px: f32,
    pub py: f32,
    /// three columns by four rows (dark row, light row, PREVIEW | AUTO | save, name | cancel) for a narrow area; else four
    /// columns by three
    pub rows4: bool,
}

/// Input captured before the theme editor masks it, restored for the editor's own widgets.
pub type RealInput = (bool, bool, bool, i32, f32, f32);

pub struct AppState {
    /// About page: 0 closed, 1 about, 2 changelog, 3 appearance
    pub about: u8,
    /// the tab the page was last left on (1 about, 2 changelog, 3 preferences): clicking the title again returns to it. Lives for
    /// the editor session only
    pub about_last: u8,
    /// first visible row of the About / Changelog text box
    pub about_scroll: usize,
    /// first visible scheme row in the Appearance list
    pub ap_scroll: usize,
    del_arm: f64,
    /// feedback line on the Preferences page: (time it was set, text)
    pub note: (f64, &'static str),
    /// a font dropdown on the Preferences page is open
    pub font_open: bool,
    /// which one: 1 = the font (mono mode) or the UI font (sans mode), 2 = the numerals font
    pub font_list: u8,
    /// the little menu under a chevron on the Preferences page: 0 closed, 1 SET AS GLOBAL DEFAULT, 2 RESET GLOBAL DEFAULT
    pub def_menu: u8,
    /// a global default exists (cached: read when the page opens and after a save / reset; labels the reset button)
    pub has_global: bool,
    /// the global start-up scale (cached like `has_global`)
    pub start_scale: Option<f32>,
    /// the global DICE RANGE as shown (cached like `start_scale`); `dice_dirty` = dragged, saved on release
    pub dice_range: f32,
    pub dice_dirty: bool,
    pub themes: Vec<UserTheme>,
    pub edit: Option<ThemeEdit>,
    pub real_in: RealInput,
}

impl AppState {
    /// Click on the plug-in title: close the page, or open it on the tab it was left on (About the first time). `pal` is the
    /// current scheme, which the Preferences list scrolls to.
    pub fn toggle_about(&mut self, pal: usize) {
        if self.about != 0 {
            self.about_last = self.about;
            self.about = 0;
        } else {
            self.about = self.about_last.clamp(1, 3);
            if self.about == 3 {
                self.ap_scroll = pal.saturating_sub(2);
                self.has_global = load_defaults().is_some();
                self.start_scale = load_start_scale();
                self.dice_range = load_dice_range();
            }
        }
        self.about_scroll = 0;
    }

    pub fn new() -> Self {
        Self { about: 0, about_last: 1, about_scroll: 0, ap_scroll: 0, del_arm: -10.0, note: (-10.0, ""), font_open: false, font_list: 1, def_menu: 0, has_global: load_defaults().is_some(), start_scale: load_start_scale(), dice_range: load_dice_range(), dice_dirty: false, themes: load_themes().into_iter().filter(|t| builtin_by_name(&t.name).is_none()).collect(), edit: None, real_in: (false, false, false, 0, -1000.0, -1000.0) }
    }

    /// The egui clock restarted (editor reopened): re-base stored timestamps.
    pub fn rebase(&mut self) {
        self.del_arm = -10.0;
    }

    pub fn n_schemes(&self) -> usize {
        PALETTES.len() + self.themes.len()
    }

    pub fn scheme_name(&self, i: usize) -> String {
        match i.checked_sub(PALETTES.len()) {
            Some(u) => self.themes.get(u).map(|t| t.name.clone()).unwrap_or_default(),
            None => PALETTES[i].0.to_string(),
        }
    }

    pub fn scheme_cols(&self, i: usize, light: bool) -> [f32; 9] {
        match i.checked_sub(PALETTES.len()) {
            Some(u) => self.themes.get(u).map(|t| if light { t.light } else { t.dark }).unwrap_or(PALETTES[0].1),
            None => {
                let e = &PALETTES[i.min(PALETTES.len() - 1)];
                if light { e.2 } else { e.1 }
            }
        }
    }

    /// Colours the canvas draws with: the editor preview while editing, else the active scheme.
    pub fn colors(&self, pal: usize, light: bool) -> [f32; 9] {
        match &self.edit {
            Some(e) => {
                let o = if e.preview_light { 3 } else { 0 };
                flat(&e.col[o..o + 3])
            }
            None => self.scheme_cols(pal, light),
        }
    }

    /// A project that used a user theme: find it in the themes file by name, or restore it from the project copy.
    /// `saved` is the project's `custom-theme` string. Returns the scheme index to use.
    pub fn restore_custom(&mut self, pal: usize, saved: &str) -> usize {
        // A saved user theme (the project carries a copy: `saved`) wins over the stored index: the built-in table has grown
        // since projects were saved, so an old "user theme" index (>= 20) can now be a built-in one. A user theme that has
        // since become a built-in (same name) resolves to the built-in.
        match decode(saved) {
            Some(t) => {
                if let Some(i) = builtin_by_name(&t.name) {
                    return i;
                }
                match self.themes.iter().position(|u| u.name == t.name) {
                    // the dice's scheme is throwaway: the project's own copy is the one it was saved with
                    Some(i) if t.name == RANDOM_NAME => {
                        self.themes[i] = t;
                        PALETTES.len() + i
                    }
                    Some(i) => PALETTES.len() + i,
                    None => {
                        self.themes.push(t);
                        PALETTES.len() + self.themes.len() - 1
                    }
                }
            }
            None => {
                if pal < PALETTES.len() {
                    pal
                } else {
                    0
                }
            }
        }
    }

    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub fn osk_open(&self) -> bool {
        self.edit.as_ref().map(|e| e.osk.is_some()).unwrap_or(false)
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// Everything the pages need from the plug-in. Implemented on the plug-in's per-frame GUI type next to `Widgets`.
pub trait AppearanceUi<'c>: Widgets<'c> {
    fn app(&mut self) -> &mut AppState;
    fn app_ref(&self) -> &AppState;
    fn pal(&self) -> usize;
    fn light(&self) -> bool;
    fn face(&self) -> usize;
    /// Store the scheme (state, `palette-v2` and, for a user theme, the project copy `encoded`), then re-colour the canvas.
    fn commit_scheme(&mut self, pal: usize, encoded: String);
    fn commit_light(&mut self, light: bool);
    fn commit_face(&mut self, face: usize);
    /// This plug-in's key in the defaults files ("satcomp", "satxcomp", "satlim").
    fn plugin_key(&self) -> &'static str;
    /// This plug-in's user preset folder.
    fn presets_dir(&self) -> Option<PathBuf>;
    /// Factory spectrum / scope fill (for plug-ins that have the switch).
    fn factory_fill_solid(&self) -> bool {
        false
    }
    /// Spectrum fill style (`Some(solid)`), for plug-ins that draw a spectrum; `None` hides the switch on the Appearance page.
    fn fft_solid(&self) -> Option<bool> {
        None
    }
    fn commit_fft_solid(&mut self, _solid: bool) {}
    /// Label of that switch (plug-ins that draw a scope rather than a spectrum can say so).
    fn fill_label(&self) -> &'static str {
        "SPECTRUM FILL"
    }
    /// Names of its two states (false, true).
    fn fill_choices(&self) -> [&'static str; 2] {
        ["OUTLINE", "SOLID"]
    }

    /// About page copy: paragraphs of source lines. A line `== Title ==` is a section heading.
    fn about_paras(&self) -> &'static [&'static [&'static str]];
    /// The plug-in's own lines under the shared Misc Controls block (its meters).
    fn about_misc(&self) -> &'static [&'static str] {
        &[]
    }
    /// Changelog, newest first.
    fn changelog(&self) -> &'static [(&'static str, &'static [&'static str])];
    /// The plug-in's manual: (file name, PDF bytes embedded in the binary). Shown as an OPEN MANUAL button on the About tab.
    fn manual_pdf(&self) -> Option<(&'static str, &'static [u8])> {
        None
    }
    /// The signal-flow diagram at the top of the About tab (height `flow_h`).
    fn draw_flow(&mut self, r: Rect, byp: bool);
    fn flow_h(&self) -> f32 {
        114.0
    }

    // ------------------------------------------------------------------ small helpers
    fn set_pal(&mut self, p: usize) {
        let p = p.min(self.app_ref().n_schemes() - 1);
        let enc = match p.checked_sub(PALETTES.len()) {
            Some(i) => encode(&self.app_ref().themes[i]),
            None => String::new(),
        };
        self.commit_scheme(p, enc);
    }

    fn set_light(&mut self, l: bool) {
        self.commit_light(l);
    }

    /// Shift + click on the logo: a freshly generated colour scheme (the throwaway RANDOM entry of the user list, replaced on
    /// every roll and checked for legibility, see `randtheme`) and a random font, never the current one.
    fn roll_dice(&mut self) {
        self.roll_colour();
        let now = self.kit_ref().now;
        let cur = self.face();
        // the mode is part of the roll: mono (one face) or sans (a sans UI face with a face for the numbers); never the same font
        for t in 0..8 {
            let r = |k: f64| rand_u32(now + 1.7 + k + t as f64 * 0.37) as usize;
            let packed = if r(0.0) % 2 == 0 {
                let f = r(0.1) % SANS_START;
                font_pack(f, f)
            } else {
                let nf = num_faces();
                font_pack(SANS_START + r(0.2) % (FONT_NAMES.len() - SANS_START), nf[r(0.3) % nf.len()])
            };
            if packed != cur {
                self.commit_face(packed);
                break;
            }
        }
    }

    /// The colour half of the dice (also the Preferences page's dice): generate a scheme into the RANDOM entry and select it.
    /// It is legible unless DICE RANGE opens the gate.
    fn roll_colour(&mut self) {
        let now = self.kit_ref().now;
        let seed = ((rand_u32(now + 3.1) as u64) << 32) | rand_u32(now + 5.9) as u64;
        // DICE RANGE is read from prefs.json on every roll, so a change on one instance's page applies to all of them
        let (dark, light) = crate::randtheme::random_scheme_w(seed, load_dice_range());
        let t = UserTheme { name: RANDOM_NAME.to_string(), dark, light };
        let a = self.app();
        let idx = match a.themes.iter().position(|u| u.name == RANDOM_NAME) {
            Some(i) => {
                a.themes[i] = t;
                i
            }
            None => {
                a.themes.push(t);
                a.themes.len() - 1
            }
        };
        self.set_pal(PALETTES.len() + idx);
        self.app().ap_scroll = (PALETTES.len() + idx).saturating_sub(2);
    }

    /// Save this instance's look (scheme, mode, font, fill) as the default for new instances: of THIS plug-in
    /// (`global` = false), or of every plug-in that has none of its own (`global` = true).
    fn save_as_default(&mut self, global: bool) {
        let pal = self.pal();
        let user = pal >= PALETTES.len();
        let theme = if user { self.app_ref().themes.get(pal - PALETTES.len()).map(encode).unwrap_or_default() } else { String::new() };
        let d = Defaults {
            pal: if user && theme.is_empty() { 0 } else { pal.min(PALETTES.len()) as i32 },
            theme,
            light: self.light(),
            face: self.face() as i32,
            fill_solid: self.fft_solid().unwrap_or_else(|| self.factory_fill_solid()),
        };
        if global {
            save_defaults(&d);
        } else {
            save_defaults_for(self.plugin_key(), &d);
        }
        self.app().has_global = load_defaults().is_some();
        let now = self.kit_ref().now;
        self.app().note = (now, if global { "Saved as the global default" } else { "Saved as the default for this plug-in" });
    }

    /// The one item of the chevron menus: 1 = save as the global default, 2 = clear the global default.
    fn reset_or_save_global(&mut self, menu: u8) {
        if menu == 1 {
            self.save_as_default(true);
        } else {
            self.reset_defaults(true);
        }
    }

    /// Give this instance a look: `None` = the factory look.
    fn apply_defaults(&mut self, d: Option<&Defaults>) {
        match d {
            Some(d) => {
                let pal = self.app().restore_custom(d.pal.max(0) as usize, &d.theme);
                self.set_pal(pal);
                self.set_light(d.light);
                self.commit_face(d.face_index() as usize);
                if self.fft_solid().is_some() {
                    self.commit_fft_solid(d.fill_solid);
                }
            }
            None => {
                self.set_pal(0);
                self.set_light(false);
                self.commit_face(0);
                if self.fft_solid().is_some() {
                    let f = self.factory_fill_solid();
                    self.commit_fft_solid(f);
                }
            }
        }
    }

    /// Clear this plug-in's own default (`global` = false) or the global one, then put this instance on the look a new
    /// instance would get now: the plug-in's default, else the global one, else the factory look.
    fn reset_defaults(&mut self, global: bool) {
        if global {
            clear_defaults();
        } else {
            clear_defaults_for(self.plugin_key());
        }
        let d = load_defaults_for(self.plugin_key());
        self.app().has_global = load_defaults().is_some();
        self.apply_defaults(d.as_ref());
        let note = match (global, d.is_some(), load_defaults().is_some()) {
            (true, _, _) => "Global default cleared",
            (false, _, true) => "Back to the global default",
            (false, _, false) => "Back to the factory look",
        };
        let now = self.kit_ref().now;
        self.app().note = (now, note);
    }

    fn mask_in(&mut self) {
        let k = self.kit();
        k.press = false;
        k.down = false;
        k.rpress = false;
        k.wheel = 0;
        k.mx = -1000.0;
        k.my = -1000.0;
    }

    fn unmask_in(&mut self) {
        let r = self.app_ref().real_in;
        let k = self.kit();
        k.press = r.0;
        k.down = r.1;
        k.rpress = r.2;
        k.wheel = r.3;
        k.mx = r.4;
        k.my = r.5;
    }

    /// Call at the start of every frame: while the editor is open the real input is saved and masked.
    fn begin_frame_editing(&mut self) {
        let k = self.kit_ref();
        let r = (k.press, k.down, k.rpress, k.wheel, k.mx, k.my);
        self.app().real_in = r;
        if self.app_ref().editing() {
            self.mask_in();
            self.kit().act = 0;
            self.app().about = 0;
        }
    }

    fn wrap(&mut self, s: &str, w: f32) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        for word in s.split(' ') {
            let t = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if !cur.is_empty() && self.cv().text_w(&t) > w {
                out.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = t;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    // ------------------------------------------------------------------ pages
    /// About / Appearance / Changelog inside `r` (tab row 22 units above it).
    fn draw_about(&mut self, r: Rect, byp: bool) {
        // the About / Preferences / Changelog pages are not part of the processing: never dimmed by BYPASS
        self.set_dk(1.0);
        let ty = r.y - 22.0;
        // a narrow page (SatLim) fits three abutting tabs and a single cross icon, with no spacing; wider pages keep the labelled button
        let narrow = r.w < 360.0;
        let tw = ((r.w - 16.0) / 3.0).floor();
        for (i, (l, id)) in [("ABOUT", 1u8), ("PREFERENCES", 3u8), ("CHANGELOG", 2u8)].into_iter().enumerate() {
            let (dx, w) = if narrow { (i as f32 * tw, tw + 1.0) } else { (i as f32 * 115.0, 114.0) };
            if self.btn_sel(r.x + dx, ty, w, 16.0, l, (self.app_ref().about == id) as u8) {
                let pal = self.pal();
                let a = self.app();
                a.about = id;
                a.about_scroll = 0;
                if id == 3 {
                    a.ap_scroll = pal.saturating_sub(2);
                    a.has_global = load_defaults().is_some();
                    a.start_scale = load_start_scale();
                    a.dice_range = load_dice_range();
                }
            }
        }
        let (cx0, cw0) = if narrow { (r.x + 3.0 * tw, r.w - 3.0 * tw) } else { (r.x + r.w - 62.0, 62.0) };
        if self.btn(cx0, ty, cw0, 16.0, if narrow { "" } else { "X CLOSE" }, 0) {
            let a = self.app();
            a.about_last = a.about.max(1);
            a.about = 0;
            a.about_scroll = 0;
        }
        if narrow {
            self.setc(false);
            let (mx, my) = (cx0 + (cw0 * 0.5).floor(), ty + 8.0);
            self.cv().line(mx - 3.0, my - 3.0, mx + 3.0, my + 3.0);
            self.cv().line(mx - 3.0, my + 3.0, mx + 3.0, my - 3.0);
        }
        self.setc(false);
        self.cv().set_font(1);
        let page = self.app_ref().about;
        if page == 3 {
            self.draw_appearance(r);
            return;
        }
        if page == 2 {
            self.cv().boxr(r.x, r.y, r.w, r.h);
            let mut rows = Vec::new();
            for (ver, lines) in self.changelog() {
                rows.push(Row::Head(ver.to_string()));
                rows.push(Row::Pad);
                for l in *lines {
                    for (i, t) in self.wrap(l, r.w - 30.0).into_iter().enumerate() {
                        rows.push(Row::Text(if i == 0 { 0.0 } else { 10.0 }, if i == 0 { format!("- {t}") } else { t }));
                    }
                }
                rows.push(Row::Pad);
            }
            self.scroll_rows(r, &rows);
            return;
        }
        let fh = self.flow_h();
        self.draw_flow(Rect::new(r.x, r.y, r.w, fh), byp);
        self.setc(false);
        let (by, bh) = (r.y + fh + 6.0, r.h - fh - 6.0);
        self.cv().boxr(r.x, by, r.w, bh);
        // OPEN MANUAL: the PDF is embedded in the plug-in, written to the temp folder and opened with the default viewer
        let off = if let Some((name, bytes)) = self.manual_pdf() {
            if self.btn(r.x + 4.0, by + 4.0, r.w - 8.0, 16.0, "OPEN MANUAL (PDF)", 0) {
                open_manual(name, bytes);
            }
            self.setc(false);
            22.0
        } else {
            0.0
        };
        let (by, bh) = (by + off, bh - off);
        let mut rows = Vec::new();
        let misc: [&[&str]; 2] = [MISC_CONTROLS, self.about_misc()];
        let tail: [&[&str]; 2] = [&misc.concat(), CREDITS];
        for para in self.about_paras().iter().copied().chain(tail.iter().copied()) {
            for l in para {
                if let Some(h) = l.strip_prefix("== ").and_then(|l| l.strip_suffix(" ==")) {
                    rows.push(Row::Head(h.to_string()));
                    rows.push(Row::Pad);
                    continue;
                }
                if l.is_empty() {
                    rows.push(Row::Pad);
                    continue;
                }
                // leading spaces indent the line; a "- " item hangs its wrapped rows under its text
                let body = l.trim_start_matches(' ');
                let ind = (l.len() - body.len()) as f32 * 5.0;
                let hang = if body.starts_with("- ") { 10.0 } else { 0.0 };
                for (i, t) in self.wrap(body, r.w - 30.0 - ind - hang).into_iter().enumerate() {
                    rows.push(Row::Text(if i == 0 { ind } else { ind + hang }, t));
                }
            }
            rows.push(Row::Pad);
        }
        self.scroll_rows(Rect::new(r.x, by, r.w, bh - 17.0), &rows);
        self.setc(false);
        let (ui, num) = font_unpack(self.face() as i64);
        let names = if ui == num { FONT_NAMES[ui].to_string() } else { format!("{} + {}", FONT_NAMES[ui], FONT_NAMES[num]) };
        self.cv().text(r.x + 6.0, r.y + r.h - 17.0, &format!("Font: {names} (SIL OFL 1.1)"));
        self.cv().textr(r.x, r.y + r.h - 17.0, r.w - 6.0, "thomchantra");
    }

    /// Appearance tab: colour mode switch, scrollable scheme list with swatches, font choice. Everything applies at once.
    fn draw_appearance(&mut self, r: Rect) {
        const RH: f32 = 20.0;
        // a narrow page puts the fill switch on a row of its own under COLOR MODE (everything below moves down)
        let narrow = r.w < 460.0 && self.fft_solid().is_some();
        let hx = if narrow { 22.0 } else { 0.0 };
        // the DICE RANGE row under the font rows (the scheme list gives up a row for it)
        let sx_row = 22.0;
        // the font takes two rows (FONT MONO | SANS, then its dropdown or the UI | NUM pair)
        // the scheme list takes what the rest leaves (at least 3 rows: a short page such as SatEQ's scrolls a shorter list)
        let rows = ((r.h - 154.0 - hx - sx_row) / RH).floor().max(3.0) as usize;
        let extra = rows as f32 * RH - 100.0;
        let (lx, ly, lw) = (r.x + 8.0, r.y + 42.0 + hx, r.w - 16.0);
        // Font dropdowns: their list opens upwards over the page. The press is taken here, before anything under the list sees
        // it, and the list itself is drawn last (end of this function).
        let fy = r.y + 152.0 + extra + hx;
        let fy2 = fy + 22.0;
        let (ui_face, num_face) = font_unpack(self.face() as i64);
        let sans = is_sans(ui_face);
        let dx = lx + 44.0;
        let right = lx + lw;
        // the dropdowns of row 2: one (mono) or UI | NUM (sans)
        let half = ((right - dx - 34.0) * 0.5).floor();
        // STARTUP SCALE: label and dropdown at the right end of the FONT row; the MONO | SANS buttons narrow if the label needs it
        let (sw_dd, label_w) = (52.0, 92.0);
        let mw = if right - sw_dd - 6.0 - label_w >= dx + 2.0 * 48.0 + 8.0 { 48.0 } else { 40.0 };
        let dd = |k: u8| -> Rect {
            if k == 3 {
                return Rect::new(right - sw_dd, fy - 4.0, sw_dd, 18.0);
            }
            match (sans, k) {
                (false, _) => Rect::new(dx, fy2 - 4.0, right - dx, 18.0),
                (true, 1) => Rect::new(dx, fy2 - 4.0, half, 18.0),
                _ => Rect::new(dx + half + 34.0, fy2 - 4.0, right - dx - half - 34.0, 18.0),
            }
        };
        let list_kind = self.app_ref().font_list;
        let items = font_list_items(sans, list_kind);
        let list_r = {
            let d = dd(list_kind.max(1));
            let h = items.len() as f32 * FONT_ROW_H + 2.0;
            let w = d.w.max(124.0).min(right - lx);
            let x = d.x.min(right - w);
            Rect::new(x, (d.y - h).max(r.y + 2.0), w, h)
        };
        let bw = ((lw - 8.0) * 0.5).floor();
        let by = fy + 42.0 + sx_row;
        let menu = self.app_ref().def_menu;
        // the chevron menu's single item sits right under its button (over the OPEN row)
        let item = Rect::new(if menu == 2 { lx + bw + 8.0 } else { lx }, by + 14.0, bw, 15.0);
        let was_open = self.app_ref().font_open;
        let real = {
            let k = self.kit_ref();
            (k.press, k.down, k.rpress, k.wheel, k.mx, k.my)
        };
        if was_open {
            if real.0 && self.kit_ref().act == 0 {
                if real.4 >= list_r.x && real.4 < list_r.x + list_r.w && real.5 >= list_r.y && real.5 < list_r.y + list_r.h {
                    let i = (((real.5 - list_r.y - 1.0) / FONT_ROW_H).floor().max(0.0) as usize).min(items.len() - 1);
                    if list_kind == 3 {
                        if let Some(k) = items[i].0 {
                            let next = if k == 0 { None } else { Some(START_SCALES[k - 1]) };
                            save_start_scale(next);
                            self.app().start_scale = next;
                            let now = self.kit_ref().now;
                            self.app().note = (now, if next.is_some() { "Startup scale saved: new instances open at it" } else { "Startup scale off: factory sizes" });
                        }
                    } else if let Some(f) = items[i].0 {
                        let packed = match (sans, list_kind) {
                            (false, _) => font_pack(f, f),
                            (true, 1) => font_pack(f, num_face),
                            _ => font_pack(ui_face, f),
                        };
                        self.commit_face(packed);
                    }
                }
                self.app().font_open = false;
            }
            self.mask_in(); // the page underneath is inert while the list is open
        }
        if menu != 0 {
            if real.0 && self.kit_ref().act == 0 {
                if real.4 >= item.x && real.4 < item.x + item.w && real.5 >= item.y && real.5 < item.y + item.h {
                    self.reset_or_save_global(menu);
                }
                self.app().def_menu = 0;
            }
            self.mask_in(); // the page underneath is inert while the menu is open
        }
        self.cv().boxr(r.x, r.y, r.w, r.h);
        self.setc(false);
        self.cv().set_font(1);
        self.cv().text(lx, r.y + 8.0, "COLOR MODE");
        let light = self.light();
        for (dx, l, lt) in [(100.0, "DARK", false), (166.0, "LIGHT", true)] {
            if self.btn_sel(r.x + dx, r.y + 4.0, 64.0, 16.0, l, (light == lt) as u8) {
                self.set_light(lt);
            }
        }
        if let Some(solid) = self.fft_solid() {
            self.setc(false);
            let (ly0, lx0, bx0) = if narrow { (r.y + 26.0, lx, r.x + 100.0) } else { (r.y + 4.0, r.x + 240.0, r.x + 330.0) };
            let label = self.fill_label();
            self.cv().text(lx0, ly0 + 4.0, label);
            let ch = self.fill_choices();
            for (dx, l, sd) in [(0.0, ch[0], false), (74.0, ch[1], true)] {
                if self.btn_sel(bx0 + dx, ly0, if sd { 56.0 } else { 72.0 }, 16.0, l, (solid == sd) as u8) {
                    self.commit_fft_solid(sd);
                }
            }
        }

        // ---- scheme list
        self.setc(false);
        self.cv().text(lx, r.y + 30.0 + hx, "COLOR SCHEME");
        let pal = self.pal();
        let user_sel = pal >= PALETTES.len();
        let bx = r.x + r.w - 170.0;
        // dice: a freshly generated scheme (the RANDOM entry); click = colour only, shift + click = colour and font (the
        // logo's dice). Like the logo it inverts while shift is held, and the pointer over it inverts it again.
        let tw = self.cv().text_w("COLOR SCHEME");
        let dx0 = lx + tw + 8.0;
        let dy0 = r.y + 26.0 + hx;
        if dx0 + 18.0 < bx - 4.0 {
            let (hv, shift) = (self.hit(dx0, dy0, 18.0, 14.0), self.kit_ref().shift);
            if hv && self.kit_ref().press && self.kit_ref().act == 0 {
                if shift {
                    self.roll_dice();
                } else {
                    self.roll_colour();
                }
                self.kit().press = false;
            }
            let inv = hv != shift;
            self.setc(false);
            if inv {
                self.cv().fill(dx0, dy0, 18.0, 14.0);
                self.cv().setbg();
            } else {
                self.cv().boxr(dx0, dy0, 18.0, 14.0);
            }
            self.cv().boxr(dx0 + 4.0, dy0 + 2.0, 10.0, 10.0);
            for (px, py) in [(2.0, 2.0), (6.0, 2.0), (4.0, 4.0), (2.0, 6.0), (6.0, 6.0)] {
                self.cv().fill(dx0 + 4.0 + px, dy0 + 2.0 + py, 2.0, 2.0);
            }
            self.setc(false);
        }
        if self.btn(bx, r.y + 26.0 + hx, 82.0, 14.0, "NEW THEME", 0) {
            self.begin_edit(None);
            return;
        }
        let prev_dk = self.kit_ref().dk;
        if !user_sel {
            self.set_dk(0.5); // EDIT / DELETE only apply to a user theme
        }
        let now = self.kit_ref().now;
        let armed = now - self.app_ref().del_arm < 3.0;
        let edit_hit = self.btn(bx + 84.0, r.y + 26.0 + hx, 38.0, 14.0, "EDIT", 0);
        let del_hit = self.btn(bx + 124.0, r.y + 26.0 + hx, 38.0, 14.0, if armed && user_sel { "SURE?" } else { "DEL" }, (armed && user_sel) as u8 * 2);
        self.set_dk(prev_dk);
        if user_sel {
            if edit_hit {
                self.begin_edit(Some(pal - PALETTES.len()));
                return;
            }
            if del_hit {
                if armed {
                    self.delete_user(pal - PALETTES.len());
                    self.app().del_arm = -10.0;
                } else {
                    self.app().del_arm = now;
                }
            }
        }
        let lh = rows as f32 * RH + 2.0;
        let n = self.app_ref().n_schemes();
        let max = n.saturating_sub(rows);
        let wheel = self.kit_ref().wheel;
        if self.hit(lx, ly, lw, lh) && wheel != 0 {
            let a = self.app();
            a.ap_scroll = (a.ap_scroll as i32 - wheel).clamp(0, max as i32) as usize;
        }
        let (tx, ty, th) = (lx + lw - 9.0, ly + 3.0, lh - 6.0);
        let thumb = (th * rows as f32 / n as f32).floor().max(14.0).min(th);
        if self.hit(tx - 3.0, ty, 11.0, th) && self.kit_ref().press && self.kit_ref().act == 0 {
            let k = self.kit();
            k.act = ACT_THEME_SCROLL;
            k.press = false;
        }
        if self.kit_ref().act == ACT_THEME_SCROLL && self.kit_ref().down {
            let f = ((self.kit_ref().my - ty - thumb * 0.5) / (th - thumb).max(1.0)).clamp(0.0, 1.0);
            self.app().ap_scroll = (f * max as f32 + 0.5).floor() as usize;
        }
        let a = self.app();
        a.ap_scroll = a.ap_scroll.min(max);
        let scroll = a.ap_scroll;
        self.setc(false);
        self.cv().boxr(lx, ly, lw, lh);
        let rw = lw - 2.0 - 11.0;
        for i in 0..rows.min(n) {
            let idx = scroll + i;
            let y = ly + 1.0 + i as f32 * RH;
            let sel = idx == self.pal(); // re-read: a click earlier in this list changes it for the rows below
            if self.hit(lx + 1.0, y, rw, RH) && self.kit_ref().press && self.kit_ref().act == 0 {
                self.set_pal(idx);
                self.kit().press = false;
            }
            if sel {
                self.setc(false);
                self.cv().fill(lx + 1.0, y, rw, RH);
                self.cv().setbg();
            } else {
                self.setc(false);
            }
            let nm = self.app_ref().scheme_name(idx);
            self.cv().text(lx + 9.0, y + 6.0, &nm);
            let a = self.app_ref().scheme_cols(idx, light);
            for k in 0..3 {
                let (cx, cy) = (lx + rw - 3.0 - (3 - k) as f32 * 22.0 + 4.0, y + 3.0);
                if sel {
                    self.cv().setbg();
                } else {
                    self.setc(false);
                }
                self.cv().fill(cx, cy, 20.0, RH - 6.0);
                self.cv().setrgb([a[k * 3], a[k * 3 + 1], a[k * 3 + 2]]);
                self.cv().fill(cx + 1.0, cy + 1.0, 18.0, RH - 8.0);
            }
        }
        self.setc(false);
        self.cv().fill(tx + 3.0, ty, 1.0, th); // track
        let top = ty + (th - thumb) * scroll as f32 / max.max(1) as f32;
        let act141 = self.kit_ref().act == ACT_THEME_SCROLL;
        self.setc(act141);
        self.cv().fill(tx + 1.0, top.floor(), 5.0, thumb);
        self.setc(false);

        // ---- font: the mode (MONO = one face for everything, SANS = a sans UI face with a face for numbers), then its dropdowns
        self.setc(false);
        self.cv().text(lx, fy, "FONT");
        for (k, l) in ["MONO", "SANS"].iter().enumerate() {
            let on = sans == (k == 1);
            if self.btn_sel(dx + k as f32 * (mw - 1.0), fy - 4.0, mw, 18.0, l, on as u8) && !on {
                let packed = if k == 1 {
                    // into the sans mode: Hanken Grotesk for the UI, the mono face for the numbers
                    font_pack(SANS_START, ui_face)
                } else {
                    // back to the mono mode: the numbers' face if it is a mono one
                    let f = if is_sans(num_face) { 0 } else { num_face };
                    font_pack(f, f)
                };
                self.commit_face(packed);
            }
        }
        let (ui_face, num_face) = font_unpack(self.face() as i64);
        let sans = is_sans(ui_face);
        if sans {
            self.setc(false);
            self.cv().text(lx, fy2, "UI");
            self.cv().text(dd(2).x - 28.0, fy2, "NUM");
        }
        for k in if sans { 1u8..=2 } else { 1u8..=1 } {
            let d = dd(k);
            if !was_open && menu == 0 && self.hit(d.x, d.y, d.w, d.h) && self.kit_ref().press && self.kit_ref().act == 0 {
                let a = self.app();
                a.font_open = true;
                a.font_list = k;
                self.kit().press = false;
            }
            let f = if k == 2 { num_face } else { ui_face };
            self.setc(false);
            self.cv().boxr(d.x, d.y, d.w, d.h);
            let keep = self.cv().face;
            self.cv().face = f; // the name is drawn in its own typeface
            let mut name = FONT_NAMES[f].to_string();
            while self.cv().text_w(&name) > d.w - 20.0 && name.chars().count() > 3 {
                name.pop();
            }
            self.cv().text(d.x + 6.0, fy2, &name);
            self.cv().face = keep;
            let (ax, ay) = (d.x + d.w - 10.0, fy2 + 3.0);
            self.cv().line(ax - 3.0, ay - 1.0, ax, ay + 2.0);
            self.cv().line(ax, ay + 2.0, ax + 3.0, ay - 1.0);
        }

        // STARTUP SCALE: the window scale every new instance of every plug-in opens at (prefs.json); OFF = each plug-in's factory
        // size. Open instances and saved projects keep their own size.
        {
            let d = dd(3);
            self.setc(false);
            self.cv().textr(d.x - 6.0 - label_w, fy, label_w, "STARTUP SCALE");
            if !was_open && menu == 0 && self.hit(d.x, d.y, d.w, d.h) && self.kit_ref().press && self.kit_ref().act == 0 {
                let a = self.app();
                a.font_open = true;
                a.font_list = 3;
                self.kit().press = false;
            }
            self.cv().boxr(d.x, d.y, d.w, d.h);
            let cur = self.app_ref().start_scale.map(|s| format!("{:.0}%", s * 100.0)).unwrap_or_else(|| "OFF".into());
            self.cv().text_n(d.x + 5.0, fy, &cur);
            let (ax, ay) = (d.x + d.w - 9.0, fy + 3.0);
            self.cv().line(ax - 3.0, ay - 1.0, ax, ay + 2.0);
            self.cv().line(ax, ay + 2.0, ax + 3.0, ay - 1.0);
            self.setc(false);
        }

        // DICE RANGE (prefs.json, every plug-in): how far the dice's random schemes may leave the legibility gate. SAFE = the
        // contrast-checked palette, WILD = true random. Drag across, wheel steps 5 %, double-click = SAFE; saved on release.
        {
            let fy3 = fy2 + 22.0;
            let d = Rect::new(dx, fy3 - 4.0, right - dx, 18.0);
            self.setc(false);
            self.cv().text(lx, fy3, "DICE");
            let busy = was_open || menu != 0;
            let hv = !busy && self.hit(d.x, d.y, d.w, d.h);
            if hv && self.kit_ref().press && self.kit_ref().act == 0 {
                if self.dbl(ACT_DICE_RANGE) {
                    let a = self.app();
                    a.dice_range = 0.0;
                    save_dice_range(0.0);
                } else {
                    self.kit().act = ACT_DICE_RANGE;
                }
                self.kit().press = false;
            }
            let wheel = self.kit_ref().wheel;
            if hv && wheel != 0 {
                let a = self.app();
                a.dice_range = ((a.dice_range * 20.0).round() + wheel.signum() as f32).clamp(0.0, 20.0) / 20.0;
                save_dice_range(a.dice_range);
            }
            let dragging = self.kit_ref().act == ACT_DICE_RANGE;
            if dragging && self.kit_ref().down {
                let f = ((self.kit_ref().mx - d.x - 2.0) / (d.w - 4.0)).clamp(0.0, 1.0);
                let a = self.app();
                a.dice_range = (f * 100.0).round() / 100.0;
                a.dice_dirty = true;
            }
            if self.app_ref().dice_dirty && !self.kit_ref().down {
                let a = self.app();
                a.dice_dirty = false;
                save_dice_range(a.dice_range);
            }
            let v = self.app_ref().dice_range;
            self.setc(dragging);
            self.cv().boxr(d.x, d.y, d.w, d.h);
            self.cv().text(d.x + 5.0, fy3, "RANGE");
            let val = if v <= 0.0 { "SAFE".to_string() } else if v >= 1.0 { "WILD".to_string() } else { format!("{:.0}%", v * 100.0) };
            self.cv().textr_n(d.x, fy3, d.w - 5.0, &val);
            self.cv().fill(d.x + 2.0, d.y + d.h - 3.0, ((v * (d.w - 4.0)).floor()).max(1.0), 1.0);
            self.setc(false);
        }

        // SET AS DEFAULT / RESET: the main part acts on THIS plug-in, the chevron opens a one-item menu for the global default
        let rx = lx + bw + 8.0;
        if self.btn(lx, by, bw - 14.0, 14.0, "SET AS DEFAULT", 0) {
            self.save_as_default(false);
        }
        let reset_label = if self.app_ref().has_global { "RESET TO GLOBAL" } else { "RESET TO FACTORY" };
        if self.btn(rx, by, bw - 14.0, 14.0, reset_label, 0) {
            self.reset_defaults(false);
        }
        for (cx, id) in [(lx + bw - 15.0, 1u8), (rx + bw - 15.0, 2u8)] {
            if self.btn(cx, by, 15.0, 14.0, "", (menu == id) as u8) {
                if menu == 0 {
                    self.app().def_menu = id;
                    self.app().font_open = false;
                }
            }
            self.setc(menu == id);
            if menu == id {
                self.cv().setbg();
            }
            let (ax, ay) = (cx + 7.0, by + 6.0);
            self.cv().line(ax - 3.0, ay - 1.0, ax, ay + 2.0);
            self.cv().line(ax, ay + 2.0, ax + 3.0, ay - 1.0);
            self.setc(false);
        }
        if self.btn(lx, by + 18.0, bw, 14.0, "OPEN PRESETS", 0) {
            open_folder(self.presets_dir());
        }
        if self.btn(rx, by + 18.0, bw, 14.0, "OPEN SETTINGS", 0) {
            open_folder(settings_dir());
        }
        self.setc(false);
        let (t0, note) = self.app_ref().note;
        if self.kit_ref().now - t0 < 4.0 {
            self.cv().text(lx, by + 38.0, note);
        } else {
            self.cv().text(lx, by + 38.0, "Fonts: SIL OFL 1.1. Saved with the project.");
        }

        // ---- the open font list, on top of everything
        if was_open {
            let k = self.kit();
            k.press = real.0;
            k.down = real.1;
            k.rpress = real.2;
            k.wheel = real.3;
            k.mx = real.4;
            k.my = real.5;
            self.cv().setbg();
            self.cv().fill(list_r.x, list_r.y, list_r.w, list_r.h);
            self.setc(false);
            self.cv().boxr(list_r.x, list_r.y, list_r.w, list_r.h);
            let cur = if list_kind == 3 {
                self.app_ref().start_scale.and_then(|s| START_SCALES.iter().position(|&v| (v - s).abs() < 0.01)).map_or(0, |k| k + 1)
            } else if sans && list_kind == 2 {
                num_face
            } else {
                ui_face
            };
            for (i, (f, label)) in items.iter().enumerate() {
                let y = list_r.y + 1.0 + i as f32 * FONT_ROW_H;
                let Some(f) = *f else {
                    // a group header (the numerals list): dim, not selectable
                    let dk = self.kit_ref().dk;
                    self.set_dk(dk * 0.5);
                    self.setc(false);
                    self.cv().text(list_r.x + 6.0, y + 4.0, label);
                    self.set_dk(dk);
                    continue;
                };
                let hov = real.4 >= list_r.x && real.4 < list_r.x + list_r.w && real.5 >= y && real.5 < y + FONT_ROW_H;
                self.setc(false);
                if f == cur {
                    self.cv().fill(list_r.x + 1.0, y, list_r.w - 2.0, FONT_ROW_H);
                    self.cv().setbg();
                } else if hov {
                    self.cv().boxr(list_r.x + 2.0, y + 1.0, list_r.w - 4.0, FONT_ROW_H - 2.0);
                }
                if list_kind == 3 {
                    self.cv().text(list_r.x + 6.0, y + 4.0, label);
                } else {
                    let keep = self.cv().face;
                    self.cv().face = f;
                    self.cv().text(list_r.x + 6.0, y + 4.0, label);
                    self.cv().face = keep;
                }
            }
            self.setc(false);
        }

        // ---- the open chevron menu (one item), on top of everything
        if menu != 0 {
            let k = self.kit();
            k.press = real.0;
            k.down = real.1;
            k.rpress = real.2;
            k.wheel = real.3;
            k.mx = real.4;
            k.my = real.5;
            let hov = real.4 >= item.x && real.4 < item.x + item.w && real.5 >= item.y && real.5 < item.y + item.h;
            self.setc(false);
            if hov {
                self.cv().fill(item.x, item.y, item.w, item.h);
                self.cv().setbg();
            } else {
                self.cv().setbg();
                self.cv().fill(item.x, item.y, item.w, item.h);
                self.setc(false);
                self.cv().boxr(item.x, item.y, item.w, item.h);
            }
            self.cv().textc(item.x, item.y + 4.0, item.w, if menu == 1 { "SET AS GLOBAL DEFAULT" } else { "RESET GLOBAL DEFAULT" });
            self.setc(false);
        }
    }

    /// Text rows (11 units each) in a box whose frame the caller has drawn. Mouse wheel scrolls 3 rows per notch; when the
    /// text overflows a thumb on the right edge shows the position and can be dragged. Rows are culled whole (no clipping).
    fn scroll_rows(&mut self, r: Rect, rows: &[Row]) {
        let Rect { x, y, w, h } = r;
        let vis = (((h - 10.0) / 11.0).floor() as usize).max(1);
        let max = rows.len().saturating_sub(vis);
        let wheel = self.kit_ref().wheel;
        if self.hit(x, y, w, h) && wheel != 0 {
            let a = self.app();
            a.about_scroll = (a.about_scroll as i32 - wheel * 3).clamp(0, max as i32) as usize;
        }
        let (tx, ty, th) = (x + w - 8.0, y + 4.0, h - 8.0);
        let thumb = (th * vis as f32 / rows.len().max(1) as f32).floor().max(14.0).min(th);
        if max > 0 {
            if self.hit(tx - 3.0, ty, 10.0, th) && self.kit_ref().press && self.kit_ref().act == 0 {
                let k = self.kit();
                k.act = ACT_ABOUT_SCROLL;
                k.press = false;
                self.about_scroll_drag_start();
            }
            if self.kit_ref().act == ACT_ABOUT_SCROLL && self.kit_ref().down {
                let f = ((self.kit_ref().my - ty - thumb * 0.5) / (th - thumb).max(1.0)).clamp(0.0, 1.0);
                self.app().about_scroll = (f * max as f32 + 0.5).floor() as usize;
            }
        }
        let a = self.app();
        a.about_scroll = a.about_scroll.min(max);
        let scroll = a.about_scroll;
        self.setc(false);
        for (i, row) in rows.iter().skip(scroll).take(vis).enumerate() {
            let yy = y + 7.0 + i as f32 * 11.0;
            match row {
                Row::Text(ind, t) => self.cv().text(x + 8.0 + ind, yy, t),
                Row::Head(t) => {
                    self.cv().text(x + 8.0, yy, t);
                    if i + 1 < vis {
                        self.cv().fill(x + 8.0, yy + 13.0, w - 16.0 - if max > 0 { 8.0 } else { 0.0 }, 1.0);
                    }
                }
                Row::Pad => {}
            }
        }
        if max > 0 {
            self.cv().fill(tx + 3.0, ty, 1.0, th); // track
            let top = ty + (th - thumb) * scroll as f32 / max as f32;
            let act140 = self.kit_ref().act == ACT_ABOUT_SCROLL;
            self.setc(act140);
            self.cv().fill(tx + 1.0, top.floor(), 5.0, thumb);
            self.setc(false);
        }
    }

    /// Hook: a scrollbar drag started (plug-ins that track other viewport drags clear them here).
    fn about_scroll_drag_start(&mut self) {}

    // ------------------------------------------------------------------ theme editor
    fn begin_edit(&mut self, index: Option<usize>) {
        let (pal, light) = (self.pal(), self.light());
        let (name, d, l) = match index.and_then(|i| self.app_ref().themes.get(i)) {
            Some(t) => (t.name.clone(), t.dark, t.light),
            None => (String::new(), self.app_ref().scheme_cols(pal, false), self.app_ref().scheme_cols(pal, true)),
        };
        let tri = |a: [f32; 9], k: usize| [a[k * 3], a[k * 3 + 1], a[k * 3 + 2]];
        let a = self.app();
        a.edit = Some(ThemeEdit {
            name,
            col: [tri(d, 0), tri(d, 1), tri(d, 2), tri(l, 0), tri(l, 1), tri(l, 2)],
            preview_light: light,
            index,
            picker: None,
            osk: None,
        });
        a.about = 0;
    }

    fn delete_user(&mut self, i: usize) {
        if i >= self.app_ref().themes.len() {
            return;
        }
        let cur = self.pal();
        let a = self.app();
        a.themes.remove(i);
        save_themes(&a.themes);
        let gone = PALETTES.len() + i;
        self.set_pal(if cur == gone { 0 } else if cur > gone { cur - 1 } else { cur });
    }

    fn save_edit(&mut self) {
        let Some(e) = self.app().edit.take() else { return };
        let mut name = e.name.trim().to_string();
        if name.is_empty() {
            name = format!("Custom {}", self.app_ref().themes.len() + 1);
        }
        // saving the dice's throwaway scheme keeps it: under a numbered name (RANDOM itself is never written to the file)
        if name.eq_ignore_ascii_case(RANDOM_NAME) {
            let mut k = 1;
            while self.app_ref().themes.iter().any(|u| u.name.eq_ignore_ascii_case(&format!("Random {k}"))) {
                k += 1;
            }
            name = format!("Random {k}");
        }
        let taken = |a: &AppState, n: &str, skip: Option<usize>| {
            PALETTES.iter().any(|p| p.0.eq_ignore_ascii_case(n))
                || a.themes.iter().enumerate().any(|(i, u)| Some(i) != skip && u.name.eq_ignore_ascii_case(n))
        };
        let base = name.clone();
        let mut k = 2;
        while taken(self.app_ref(), &name, e.index) {
            name = format!("{base} {k}");
            k += 1;
        }
        let t = UserTheme { name, dark: flat(&e.col[0..3]), light: flat(&e.col[3..6]) };
        let a = self.app();
        let idx = match e.index.filter(|&i| i < a.themes.len()) {
            Some(i) => {
                a.themes[i] = t;
                i
            }
            None => {
                a.themes.push(t);
                a.themes.len() - 1
            }
        };
        save_themes(&a.themes);
        self.set_pal(PALETTES.len() + idx);
        let a = self.app();
        a.about = 3;
        a.ap_scroll = (PALETTES.len() + idx).saturating_sub(4);
    }

    fn cancel_edit(&mut self) {
        let a = self.app();
        a.edit = None;
        a.about = 3;
    }

    /// One editor cell: label top left, centred value. Returns true when clicked.
    fn tc_box(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, val: &str, lit: bool, hot: bool) -> bool {
        let clicked = self.hit(x, y, w, h) && self.kit_ref().press;
        self.setc(hot);
        if lit {
            self.cv().fill(x, y, w, h);
            self.cv().setbg();
        } else {
            self.cv().boxr(x, y, w, h);
        }
        self.cv().set_font(1);
        self.cv().text(x + 3.0, y + 3.0, lbl);
        self.cv().set_font(2);
        self.cv().textc_n(x, y + (h * 0.4 + 1.0).floor(), w, val);
        self.setc(false);
        clicked
    }

    /// Large check mark (save) or X (cancel) button.
    fn tc_icon(&mut self, x: f32, y: f32, w: f32, h: f32, check: bool, lit: bool) -> bool {
        let clicked = self.hit(x, y, w, h) && self.kit_ref().press;
        self.setc(false);
        if lit {
            self.cv().fill(x, y, w, h);
            self.cv().setbg();
        } else {
            self.cv().boxr(x, y, w, h);
        }
        let (cx, cy) = ((x + w * 0.5).floor(), (y + h * 0.5).floor());
        for d in 0..4 {
            let o = d as f32 - 1.5;
            if check {
                self.cv().line(cx - 11.0 + o, cy + 1.0, cx - 4.0 + o, cy + 8.0);
                self.cv().line(cx - 4.0 + o, cy + 8.0, cx + 11.0 + o, cy - 9.0);
            } else {
                self.cv().line(cx - 9.0 + o, cy - 9.0, cx + 9.0 + o, cy + 9.0);
                self.cv().line(cx - 9.0 + o, cy + 9.0, cx + 9.0 + o, cy - 9.0);
            }
        }
        self.setc(false);
        clicked
    }

    fn tc_swatch(&mut self, x: f32, y: f32, w: f32, h: f32, slot: usize, interactive: bool) {
        let Some(e) = &self.app_ref().edit else { return };
        let col = e.col[slot];
        let hot = e.picker.as_ref().map(|p| p.slot == slot).unwrap_or(false);
        let clicked = interactive && self.hit(x, y, w, h) && self.kit_ref().press;
        self.setc(hot);
        self.cv().boxr(x, y, w, h);
        self.cv().set_font(1);
        self.cv().text(x + 3.0, y + 3.0, SLOT_SHORT[slot]);
        self.setc(false);
        self.cv().boxr(x + 3.0, y + 15.0, w - 6.0, h - 18.0);
        self.cv().setrgb(col);
        self.cv().fill(x + 4.0, y + 16.0, w - 8.0, h - 20.0);
        self.cv().setrgb(contrast(col));
        self.cv().textc_n(x + 3.0, y + 20.0, w - 6.0, &format!("#{}", hex6(col)));
        self.setc(false);
        if clicked {
            self.kit().press = false;
            let (h_, s_, v_) = rgb_to_hsv(col);
            if let Some(e) = &mut self.app().edit {
                e.preview_light = slot >= 3;
                e.picker = Some(Picker { slot, old: col, h: h_, s: s_, v: v_, drag: 0 });
            }
        }
    }

    /// The editor's cell group on the dummy page: theme name, dark and light swatches, preview switch, save / cancel.
    fn theme_cells(&mut self, g: CellGrid) {
        let interactive = self.app_ref().edit.as_ref().map(|e| e.picker.is_none() && e.osk.is_none()).unwrap_or(false);
        let keep = self.app_ref().real_in;
        if interactive {
            self.unmask_in();
        }
        let xs = [g.x0, g.x0 + g.px, g.x0 + 2.0 * g.px, g.x0 + 3.0 * g.px];
        let ys = [g.y0, g.y0 + g.py, g.y0 + 2.0 * g.py, g.y0 + 3.0 * g.py];
        // (x, y) of PREVIEW, AUTO, the name field, save and cancel
        let (pv, au, nm, sv, cn) = if g.rows4 {
            ((xs[0], ys[2]), (xs[1], ys[2]), (xs[0], ys[3]), (xs[2], ys[2]), (xs[2], ys[3]))
        } else {
            ((xs[3], ys[0]), (xs[3], ys[1]), (xs[0], ys[2]), (xs[2], ys[2]), (xs[3], ys[2]))
        };
        for k in 0..3 {
            self.tc_swatch(xs[k], ys[0], g.cw, g.ch, k, interactive);
            self.tc_swatch(xs[k], ys[1], g.cw, g.ch, 3 + k, interactive);
        }
        let Some(e) = &self.app_ref().edit else { return };
        let pl = e.preview_light;
        let name = e.name.clone();

        if self.tc_box(pv.0, pv.1, g.cw, g.ch, "PREVIEW", if pl { "LIGHT" } else { "DARK" }, false, false) && interactive {
            self.kit().press = false;
            if let Some(e) = &mut self.app().edit {
                e.preview_light = !e.preview_light;
            }
        }
        if self.tc_box(au.0, au.1, g.cw, g.ch, "AUTO", "LIGHT", false, false) && interactive {
            self.kit().press = false;
            if let Some(e) = &mut self.app().edit {
                // light = dark with BG and UI swapped, same accent
                e.col[3] = e.col[1];
                e.col[4] = e.col[0];
                e.col[5] = e.col[2];
            }
        }

        // name field (two cells wide)
        let shown = if name.is_empty() { "Custom".to_string() } else { name.clone() };
        if self.tc_box(nm.0, nm.1, g.px + g.cw, g.ch, "THEME NAME", &shown, false, false) && interactive {
            self.kit().press = false;
            if let Some(e) = &mut self.app().edit {
                e.osk = Some(Osk { kind: 0, text: name.clone() });
            }
        }
        if self.tc_icon(sv.0, sv.1, g.cw, g.ch, true, true) && interactive {
            self.kit().press = false;
            self.save_edit();
        } else if self.app_ref().edit.is_some() && self.tc_icon(cn.0, cn.1, g.cw, g.ch, false, false) && interactive {
            self.kit().press = false;
            self.cancel_edit();
        }
        if interactive {
            self.app().real_in = keep;
            self.mask_in();
        }
    }

    /// On-screen keyboard over `r` (REAPER swallows typing in plug-in windows as hotkeys). Capital letters and digits only;
    /// in hex mode just 0-9 and A-F are enabled.
    fn theme_osk(&mut self, r: Rect) {
        let Some(e) = &self.app_ref().edit else { return };
        let Some(o) = &e.osk else { return };
        let (kind, mut text) = (o.kind, o.text.clone());
        // never smaller than the keys need (10 keys at 26 + margins, 5 rows under the field): a narrower area (SatVerb's module
        // column) gets the popup grown around its centre instead of keys spilling past its frame
        let r = osk_rect(r);
        let Rect { x, y, w, h } = r;
        let max = if kind == 0 { 16 } else { 6 };
        self.setc(false);
        self.cv().setbg();
        self.cv().fill(x, y, w, h);
        self.setc(false);
        self.cv().boxr(x, y, w, h);
        self.cv().set_font(1);
        self.cv().text(x + 8.0, y + 5.0, if kind == 0 { "THEME NAME" } else { "HEX COLOUR" });
        self.cv().boxr(x + 8.0, y + 16.0, w - 16.0, 14.0);
        let caret = if blink(self.kit_ref().now) { "_" } else { " " };
        let shown = if kind == 1 { format!("#{text}{caret}") } else { format!("{text}{caret}") };
        self.cv().text(x + 12.0, y + 19.0, &shown);
        let (pitch, kh) = (26.0, 15.0);
        let x0 = x + ((w - (10.0 * pitch - 2.0)) * 0.5).floor();
        let prev_dk = self.kit_ref().dk;
        let mut close = false;
        let mut accept = false;
        // the physical keyboard types too (letters as capitals, the hex field takes hex digits only; paste arrives as text)
        for k in std::mem::take(&mut self.kit().keys) {
            match k {
                KeyIn::Char(c) => {
                    let c = c.to_ascii_uppercase();
                    let ok = if kind == 0 { c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_' } else { c.is_ascii_hexdigit() };
                    if ok && text.chars().count() < max {
                        text.push(c);
                    }
                }
                KeyIn::Back => {
                    text.pop();
                }
                KeyIn::Enter => accept = true,
                KeyIn::Esc => close = true,
            }
        }
        let rows = ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
        let offs = [0.0, 0.0, 0.5, 1.0];
        for (ri, row) in rows.iter().enumerate() {
            let ky = y + 34.0 + ri as f32 * 17.0;
            for (i, c) in row.chars().enumerate() {
                let kx = x0 + (offs[ri] + i as f32) * pitch;
                let ok = kind == 0 || c.is_ascii_hexdigit();
                self.set_dk(if ok { prev_dk } else { 0.35 });
                let s = c.to_string();
                if self.btn(kx, ky, pitch - 2.0, kh, &s, 0) && ok && text.chars().count() < max {
                    text.push(c);
                }
            }
        }
        self.set_dk(prev_dk);
        let ky = y + 34.0 + 4.0 * 17.0;
        if self.btn(x0 + 8.0 * pitch, y + 34.0 + 3.0 * 17.0, 2.0 * pitch - 2.0, kh, "DEL", 0) {
            text.pop();
        }
        self.set_dk(if kind == 0 { prev_dk } else { 0.35 });
        if self.btn(x0, ky, 4.0 * pitch - 2.0, kh, "SPACE", 0) && kind == 0 && text.chars().count() < max {
            text.push(' ');
        }
        self.set_dk(prev_dk);
        if self.btn(x0 + 4.0 * pitch, ky, 3.0 * pitch - 2.0, kh, "OK", 1) {
            accept = true;
        }
        if self.btn(x0 + 7.0 * pitch, ky, 3.0 * pitch - 2.0, kh, "CANCEL", 0) {
            close = true;
        }
        if accept {
            if kind == 0 {
                if let Some(e) = &mut self.app().edit {
                    e.name = text.trim().to_string();
                    e.osk = None;
                }
                return;
            }
            if let (Some(c), Some(e)) = (parse6(&text), self.app().edit.as_mut()) {
                if let Some(p) = e.picker.as_mut() {
                    let (h_, s_, v_) = rgb_to_hsv(c);
                    p.h = if s_ > 0.0 { h_ } else { p.h };
                    p.s = s_;
                    p.v = v_;
                }
                e.osk = None;
            }
            return;
        }
        if let Some(e) = &mut self.app().edit {
            if close {
                e.osk = None;
            } else if let Some(o) = &mut e.osk {
                o.text = text;
            }
        }
    }

    /// Colour picker overlay over `r` (266 x 128): saturation / value square, hue strip, hex field, OK / CANCEL. Edits the
    /// slot live, so the whole dummy page re-colours while you drag.
    fn theme_picker(&mut self, r: Rect) {
        let Some(e) = &self.app_ref().edit else { return };
        let Some(p) = &e.picker else { return };
        let slot = p.slot;
        let Rect { x, y, w, h } = picker_rect(r);
        self.setc(false);
        self.cv().setbg();
        self.cv().fill(x, y, w, h);
        self.setc(false);
        self.cv().boxr(x, y, w, h);
        self.cv().set_font(1);
        self.cv().text(x + 8.0, y + 6.0, &format!("{}  (live preview)", SLOT_NAMES[slot]));

        let (sx, sy, sw, sh_) = (x + 8.0, y + 20.0, 120.0, 100.0);
        let (hx, hw) = (sx + sw + 8.0, 14.0);
        let (mx, my, down, press) = (self.kit_ref().mx, self.kit_ref().my, self.kit_ref().down, self.kit_ref().press);
        let mut close_ok = false;
        let mut close_cancel = false;
        let hit = |ax: f32, ay: f32, aw: f32, ah: f32| mx >= ax && mx < ax + aw && my >= ay && my < ay + ah;
        let mut ask_hex = false;

        let Some(e) = &mut self.app().edit else { return };
        let Some(p) = &mut e.picker else { return };
        if press {
            if hit(sx, sy, sw, sh_) {
                p.drag = 1;
            } else if hit(hx, sy, hw, sh_) {
                p.drag = 2;
            } else if hit(hx + hw + 8.0, sy + 42.0, 106.0, 16.0) {
                ask_hex = true;
            }
        }
        if !down {
            p.drag = 0;
        }
        if p.drag == 1 {
            p.s = ((mx - sx) / (sw - 1.0)).clamp(0.0, 1.0);
            p.v = (1.0 - (my - sy) / (sh_ - 1.0)).clamp(0.0, 1.0);
        } else if p.drag == 2 {
            p.h = ((my - sy) / (sh_ - 1.0)).clamp(0.0, 1.0);
        }
        let cur = hsv_to_rgb(p.h, p.s, p.v);
        let ph = p.h;
        let (ps, pv) = (p.s, p.v);
        let old = p.old;
        let hexshow = hex6(cur);
        e.col[slot] = cur;

        // SV square (4 px cells) and hue strip
        let cell = 4.0;
        for iy in 0..(sh_ / cell) as i32 {
            for ix in 0..(sw / cell) as i32 {
                let s_ = (ix as f32 + 0.5) * cell / sw;
                let v_ = 1.0 - (iy as f32 + 0.5) * cell / sh_;
                self.cv().setrgb(hsv_to_rgb(ph, s_, v_));
                self.cv().fill(sx + ix as f32 * cell, sy + iy as f32 * cell, cell, cell);
            }
        }
        for iy in 0..(sh_ / cell) as i32 {
            self.cv().setrgb(hsv_to_rgb((iy as f32 + 0.5) * cell / sh_, 1.0, 1.0));
            self.cv().fill(hx, sy + iy as f32 * cell, hw, cell);
        }
        self.setc(false);
        self.cv().boxr(sx - 1.0, sy - 1.0, sw + 2.0, sh_ + 2.0);
        self.cv().boxr(hx - 1.0, sy - 1.0, hw + 2.0, sh_ + 2.0);
        // markers: a ring on the square, a bar on the strip (contrast against what is under them)
        let (cx, cy) = (sx + ps * (sw - 1.0), sy + (1.0 - pv) * (sh_ - 1.0));
        self.cv().setrgb(contrast(cur));
        self.cv().boxr((cx - 3.0).floor(), (cy - 3.0).floor(), 7.0, 7.0);
        self.cv().setrgb(contrast(hsv_to_rgb(ph, 1.0, 1.0)));
        self.cv().fill(hx, (sy + ph * (sh_ - 1.0)).floor() - 1.0, hw, 3.0);

        // old / new, hex, RGB, buttons
        let rx = hx + hw + 8.0;
        self.setc(false);
        self.cv().text(rx, sy, "OLD");
        self.cv().text(rx + 56.0, sy, "NEW");
        self.cv().setrgb(old);
        self.cv().fill(rx, sy + 10.0, 50.0, 22.0);
        self.cv().setrgb(cur);
        self.cv().fill(rx + 56.0, sy + 10.0, 50.0, 22.0);
        self.setc(false);
        self.cv().boxr(rx - 1.0, sy + 9.0, 52.0, 24.0);
        self.cv().boxr(rx + 55.0, sy + 9.0, 52.0, 24.0);
        self.setc(false);
        self.cv().boxr(rx, sy + 42.0, 106.0, 16.0);
        self.cv().text(rx + 4.0, sy + 46.0, &format!("#{hexshow}  EDIT"));
        self.setc(false);
        let b = |v: f32| (v * 255.0 + 0.5) as u8;
        self.cv().text_n(rx, sy + 66.0, &format!("R{:03} G{:03} B{:03}", b(cur[0]), b(cur[1]), b(cur[2])));
        let ok = self.btn(rx, sy + 84.0, 50.0, 16.0, "OK", 1);
        let cn = self.btn(rx + 56.0, sy + 84.0, 50.0, 16.0, "CANCEL", 0);
        if ask_hex {
            if let Some(e) = &mut self.app().edit {
                e.osk = Some(Osk { kind: 1, text: hexshow.clone() });
            }
        }
        if ok && press {
            close_ok = true;
        }
        if cn && press {
            close_cancel = true;
        }
        if close_cancel {
            if let Some(e) = &mut self.app().edit {
                e.col[slot] = old;
                e.picker = None;
            }
        } else if close_ok {
            if let Some(e) = &mut self.app().edit {
                e.picker = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_keyboard_popup_grows_to_fit_its_keys_around_the_area_centre() {
        // SatVerb's module column (narrower than the keys): grown, centred, inside the window
        let r = osk_rect(Rect::new(200.0, 56.0, 190.0, 100.0));
        assert_eq!((r.w, r.h), OSK_MIN);
        assert_eq!(r.x, 200.0 - ((OSK_MIN.0 - 190.0) * 0.5).floor());
        // an area already big enough stays as it is
        let big = Rect::new(10.0, 98.0, 296.0, 226.0);
        let g = osk_rect(big);
        assert_eq!((g.x, g.y, g.w, g.h), (big.x, big.y, big.w, big.h));
    }

    #[test]
    fn the_picker_plate_is_the_picker_size_centred_on_the_area() {
        use super::{picker_rect, Rect, PICK_SIZE};
        let r = picker_rect(Rect::new(10.0, 98.0, 296.0, 226.0));
        assert_eq!((r.w, r.h), PICK_SIZE);
        assert_eq!((r.x, r.y), (10.0 + ((296.0 - PICK_SIZE.0) * 0.5).floor(), 98.0 + ((226.0 - PICK_SIZE.1) * 0.5).floor()));
        // narrower than the picker: grown around the centre, never off the window's left edge
        let n = picker_rect(Rect::new(4.0, 0.0, 120.0, 60.0));
        assert_eq!((n.x, n.y, n.w), (0.0, 0.0, PICK_SIZE.0));
    }

    /// START SCALE: unset = each plug-in's factory size; set = every plug-in's new instances open at it; cleared again = factory.
    /// A look default written before it existed (with its own `scale`) still loads, and its scale plays no part.
    #[test]
    fn the_start_scale_sizes_new_instances_and_old_defaults_still_load() {
        let dir = std::env::temp_dir().join(format!("satcomp-prefs-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var("SATCOMP_DATA_DIR", &dir);
        save_start_scale(None);
        assert_eq!(load_start_scale(), None);
        assert_eq!(start_size((560.0, 336.0), 1.25), (700, 420), "factory size while unset");
        assert_eq!(start_size((316.0, 578.0), 1.0), (316, 578));
        save_start_scale(Some(1.5));
        assert_eq!(load_start_scale(), Some(1.5));
        assert_eq!(start_size((560.0, 336.0), 1.25), (840, 504), "one scale for every plug-in");
        assert_eq!(start_size((316.0, 578.0), 1.0), (474, 867));
        save_start_scale(None);
        assert_eq!(start_size((316.0, 578.0), 1.0), (316, 578), "cleared: factory again");
        let old = r#"{"pal": 3, "theme": "", "light": true, "face": 2, "fill_solid": false, "scale": 2.0}"#;
        std::fs::write(dir.join("defaults.json"), old).unwrap();
        let d = load_defaults().expect("an old defaults file still loads");
        assert_eq!((d.pal, d.light, d.face), (3, true, 2));
        assert_eq!(start_size((560.0, 336.0), 1.25), (700, 420), "its scale is ignored");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_projects_random_scheme_wins_over_the_sessions_and_is_never_saved() {
        let mut a = AppState { themes: Vec::new(), ..AppState::new() };
        let mine = UserTheme { name: RANDOM_NAME.into(), dark: [0.1; 9], light: [0.9; 9] };
        a.themes.push(UserTheme { name: RANDOM_NAME.into(), dark: [0.5; 9], light: [0.5; 9] }); // rolled in this session
        let i = a.restore_custom(0, &encode(&mine));
        assert_eq!(i, PALETTES.len());
        assert_eq!(a.themes.len(), 1);
        assert_eq!(a.themes[0].dark[0], decode(&encode(&mine)).unwrap().dark[0], "the project's copy replaces the session's");
        // the filter the themes file goes through drops it
        let kept: Vec<&UserTheme> = a.themes.iter().filter(|t| t.name != RANDOM_NAME).collect();
        assert!(kept.is_empty());
    }

    use super::*;

    #[test]
    fn a_saved_user_theme_keeps_its_look_after_the_builtin_table_grew() {
        let mut a = AppState { themes: Vec::new(), ..AppState::new() };
        let t = UserTheme { name: "Mine".into(), dark: [0.1; 9], light: [0.9; 9] };
        // an old project: user themes were indices 20, 21, ... (the table had 20 entries then), the project carries the theme
        let i = a.restore_custom(20, &encode(&t));
        assert_eq!(i, PALETTES.len(), "the user theme, not whatever built-in now sits at index 20");
        assert_eq!(a.themes.len(), 1);
        assert_eq!(a.restore_custom(20, &encode(&t)), i, "restoring twice does not add a second copy");
        // a built-in index with no theme string stays itself, a stale out-of-range index falls back to Mono
        assert_eq!(a.restore_custom(5, ""), 5);
        assert_eq!(a.restore_custom(200, ""), 0);
        // a user theme that is a built-in now (same name, any case) resolves to the built-in
        let b = UserTheme { name: "BRICK".into(), dark: [0.3; 9], light: [0.7; 9] };
        assert_eq!(a.restore_custom(21, &encode(&b)), builtin_by_name("brick").unwrap());
    }

    #[test]
    fn the_new_schemes_are_in_the_table_and_ultramarine_has_the_lighter_accent() {
        for n in ["Brick", "Bob", "Carbon", "Olive", "Jade", "Honey", "Stealth", "Canary", "Drabberry", "Citrus Mint"] {
            assert!(builtin_by_name(n).is_some(), "{n}");
        }
        assert_eq!(PALETTES.len(), 30);
        let u = &PALETTES[builtin_by_name("Ultramarine").unwrap()];
        assert!((u.1[6] - 0x77 as f32 / 255.0).abs() < 0.001, "ultramarine accent {:?}", u.1);
        // names are unique, ignoring case
        let mut names: Vec<String> = PALETTES.iter().map(|p| p.0.to_ascii_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), PALETTES.len());
    }

    #[test]
    fn theme_encoding_roundtrips_and_hsv_inverts() {
        let t = UserTheme { name: "Test|odd".into(), dark: [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0], light: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0] };
        let d = decode(&encode(&t)).unwrap();
        assert_eq!(d.name, "Test|odd");
        for k in 0..9 {
            assert!((d.dark[k] - t.dark[k]).abs() < 1.0 / 255.0 && (d.light[k] - t.light[k]).abs() < 1.0 / 255.0);
        }
        for c in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.0], [0.3, 0.3, 0.3]] {
            let (h, s, v) = rgb_to_hsv(c);
            let r = hsv_to_rgb(h, s, v);
            for k in 0..3 {
                assert!((r[k] - c[k]).abs() < 1e-4);
            }
        }
        assert!(decode("nobar").is_none() && decode("x|123").is_none());
    }
}
