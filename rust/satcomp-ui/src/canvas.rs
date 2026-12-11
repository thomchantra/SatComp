//! Drawing primitives on the 560x336 logical canvas (port of the JSFX Rfill/Rbox/Rtext/Rline helpers).
//! Edges are snapped to whole device pixels so borders stay uniform, like the JSFX.

use nih_plug_egui::egui::{self, Align2, Color32, FontFamily, FontId, Painter, Pos2, Shape, Stroke};

pub const W: f32 = 560.0;
pub const H: f32 = 336.0;

/// egui puts glyphs lower in the line box than REAPER's text does (JSFX `gfx_y` is close to the cap top).
/// Fraction of the font size to lift text by; tune against a JSFX screenshot.
pub const TEXT_LIFT_EM: f32 = 0.28;

/// The JSFX font sizes (12/14/18 px) render about 14% smaller in REAPER than the same em size in egui
/// (measured from side-by-side screenshots), so scale to match and keep the labels inside their cells.
pub const FONT_SCALE: f32 = 0.86;

/// Colour schemes: (name, dark [BG rgb, UI rgb, ACCENT rgb], light [same]). Generated from docs/colorscheme.md (itself from
/// docs/colorthemesV2.svg). The index is persisted (`palette-v2`): append new schemes, do not reorder.
pub const PALETTES: [(&str, [f32; 9], [f32; 9]); 30] = [
    ("Mono", [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
    ("Furnace", [0.2549, 0.0275, 0.0275, 1.0, 0.0, 0.251, 1.0, 0.4, 0.0], [1.0, 0.0, 0.251, 0.2549, 0.0275, 0.0275, 1.0, 0.4, 0.0]),
    ("Barracuda", [0.0784, 0.2196, 0.1961, 0.6431, 1.0, 0.9647, 0.0, 1.0, 0.898], [0.6431, 1.0, 0.9647, 0.0784, 0.2196, 0.1961, 0.0, 0.4745, 0.4275]),
    ("Cadmium", [0.3137, 0.3137, 0.3137, 1.0, 1.0, 1.0, 1.0, 0.451, 0.0], [1.0, 1.0, 1.0, 0.3137, 0.3137, 0.3137, 1.0, 0.451, 0.0]),
    ("Ultramarine", [0.0, 0.102, 0.549, 1.0, 1.0, 1.0, 0.4667, 0.5529, 0.9294], [1.0, 1.0, 1.0, 0.0, 0.102, 0.549, 0.4667, 0.5529, 0.9294]),
    ("Azure", [0.1686, 0.1961, 0.2353, 0.8157, 0.8588, 0.8941, 0.0, 0.8, 1.0], [0.8157, 0.8588, 0.8941, 0.1686, 0.1961, 0.2353, 0.0, 0.8, 1.0]),
    ("Magenta", [0.3098, 0.0, 0.4314, 1.0, 0.4196, 0.8471, 1.0, 0.0, 0.6824], [1.0, 0.4196, 0.8471, 0.3098, 0.0, 0.4314, 1.0, 0.0, 0.6824]),
    ("Bananas", [0.0, 0.0, 0.0, 1.0, 0.851, 0.0, 0.0, 0.5843, 1.0], [1.0, 0.851, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5843, 1.0]),
    ("Genesis", [0.1961, 0.0, 0.6588, 0.8353, 1.0, 0.0, 1.0, 0.298, 0.298], [0.8353, 1.0, 0.0, 0.298, 0.0, 1.0, 1.0, 0.298, 0.298]),
    ("Uranium", [0.0235, 0.2314, 0.0275, 0.7216, 0.9647, 0.5059, 0.5255, 0.9882, 0.1216], [0.7216, 0.9647, 0.5059, 0.0235, 0.2314, 0.0275, 0.3765, 0.7647, 0.0353]),
    ("Midnight", [0.1412, 0.0039, 0.1961, 0.9255, 0.2471, 1.0, 0.9647, 1.0, 0.0], [0.9255, 0.2471, 1.0, 0.1412, 0.0039, 0.1961, 0.9647, 1.0, 0.0]),
    ("Crimson", [0.0, 0.0, 0.0, 0.8471, 0.0, 0.0, 0.0, 1.0, 1.0], [0.8471, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0]),
    ("Cyberware", [0.0, 0.0, 0.0, 0.0, 1.0, 0.8157, 0.9176, 0.0, 1.0], [0.0, 1.0, 0.8157, 0.0, 0.0, 0.0, 0.9176, 0.0, 1.0]),
    ("Ashen", [0.1804, 0.1804, 0.1804, 0.6431, 0.6431, 0.6431, 0.8196, 0.8196, 0.8196], [0.6431, 0.6431, 0.6431, 0.1804, 0.1804, 0.1804, 0.8196, 0.8196, 0.8196]),
    ("Sailor", [0.0667, 0.1843, 0.4549, 0.7059, 0.8314, 1.0, 0.6706, 0.1961, 0.2039], [0.7059, 0.8314, 1.0, 0.0667, 0.1843, 0.4549, 0.6706, 0.1961, 0.2039]),
    ("Sonar", [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
    ("Apricot", [0.2902, 0.2392, 0.2, 1.0, 0.7961, 0.5765, 1.0, 0.451, 0.0], [1.0, 0.7961, 0.5765, 0.2902, 0.2392, 0.2, 1.0, 0.451, 0.0]),
    ("Berry", [0.4627, 0.1176, 0.2745, 1.0, 0.5961, 0.8196, 1.0, 0.298, 0.298], [1.0, 0.5961, 0.8196, 0.4627, 0.1176, 0.2745, 1.0, 0.298, 0.298]),
    ("Night Rider", [0.0392, 0.0, 0.2706, 1.0, 0.2627, 0.7529, 0.298, 0.9529, 1.0], [1.0, 0.2627, 0.7529, 0.0392, 0.0, 0.2706, 0.298, 0.9529, 1.0]),
    ("Suika", [0.6588, 0.0157, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.4275], [1.0, 1.0, 1.0, 0.6588, 0.0157, 0.0, 0.298, 1.0, 0.3882]),
    ("Brick", [0.5098, 0.0039, 0.0039, 1.0, 0.9059, 0.7882, 1.0, 0.1922, 0.1922], [1.0, 0.9059, 0.7882, 0.5098, 0.0039, 0.0039, 0.9608, 0.3961, 0.3961]),
    ("Bob", [0.0, 0.2392, 0.549, 1.0, 1.0, 1.0, 1.0, 0.3882, 0.1294], [1.0, 1.0, 1.0, 0.0, 0.2392, 0.549, 1.0, 0.3882, 0.1294]),
    ("Carbon", [0.1216, 0.1216, 0.1216, 0.8667, 0.8784, 0.9333, 0.8745, 0.2, 0.2], [0.8667, 0.8784, 0.9333, 0.1216, 0.1216, 0.1216, 0.8745, 0.2, 0.2]),
    ("Olive", [0.2, 0.1608, 0.0549, 0.8196, 0.8549, 0.7765, 0.7216, 0.4471, 0.4471], [0.8196, 0.8549, 0.7765, 0.2, 0.1608, 0.0549, 0.7216, 0.4471, 0.4471]),
    ("Jade", [0.0235, 0.2353, 0.298, 0.0, 1.0, 0.498, 1.0, 0.051, 0.0], [0.0, 1.0, 0.498, 0.0235, 0.2353, 0.298, 1.0, 0.051, 0.0]),
    ("Honey", [0.2039, 0.1725, 0.098, 1.0, 0.8235, 0.0, 1.0, 0.3255, 0.051], [1.0, 0.8235, 0.0, 0.2039, 0.1725, 0.098, 1.0, 0.3255, 0.051]),
    ("Stealth", [0.1294, 0.1294, 0.1294, 0.302, 0.302, 0.302, 0.5608, 0.051, 0.051], [0.302, 0.302, 0.302, 0.1294, 0.1294, 0.1294, 0.5608, 0.051, 0.051]),
    ("Canary", [0.102, 0.1333, 0.2, 1.0, 0.9451, 0.4627, 1.0, 0.4784, 0.349], [1.0, 0.9451, 0.4627, 0.102, 0.1333, 0.2, 0.8784, 0.2824, 0.1686]),
    ("Drabberry", [0.2078, 0.2, 0.1647, 0.8471, 0.8235, 0.7059, 0.8471, 0.1059, 0.3765], [0.8471, 0.8235, 0.7059, 0.2078, 0.2, 0.1647, 0.6392, 0.0706, 0.2902]),
    ("Citrus Mint", [0.0627, 0.1882, 0.1686, 0.6588, 1.0, 0.8471, 1.0, 0.651, 0.1255], [0.6588, 1.0, 0.8471, 0.0627, 0.1882, 0.1686, 0.8784, 0.4706, 0.0]),
];

/// Selectable UI fonts (index persisted as `ui-font`: append, do not reorder). All are SIL OFL 1.1.
/// 0..SANS_START are monospace, the rest sans-serif (the UI font of the sans mode, see `font_pack`).
pub const FONT_NAMES: [&str; 18] = [
    "Fira Code", "JetBrains Mono", "Geist Mono", "Roboto Mono", "Oxygen Mono", "Doto", "DM Mono", "Victor Mono", "Anonymous Pro", "Inconsolata", "Courier Prime",
    "Hanken Grotesk", "Overpass", "Questrial", "DM Sans", "Figtree", "Lexend", "Fira Sans",
];

/// First sans-serif face in `FONT_NAMES`.
pub const SANS_START: usize = 11;
/// The sans faces whose default figures are tabular (equal width), so they can set numbers: Hanken Grotesk, Questrial. (egui
/// cannot switch on the `tnum` feature, so only fonts whose plain digits are already tabular qualify.)
pub const NUM_SANS: [usize; 2] = [11, 13];

pub fn is_sans(face: usize) -> bool {
    face >= SANS_START && face < FONT_NAMES.len()
}

/// Faces that may set numbers in the sans mode: the two tabular sans faces, then every monospace face.
pub fn num_faces() -> Vec<usize> {
    NUM_SANS.iter().copied().chain(0..SANS_START).collect()
}

/// The persisted font value (`ui-font`): the UI face in the low byte; in the sans mode the numerals face + 1 in the next byte
/// (0 = none: the mono mode, one face for everything). Values written before the sans mode (0..10) read as the mono mode.
pub fn font_pack(ui: usize, num: usize) -> usize {
    if is_sans(ui) {
        ui | ((num + 1) << 8)
    } else {
        ui.min(SANS_START - 1)
    }
}

/// (UI face, numerals face) of a persisted font value, made valid: the mono mode sets numbers in the UI face; a sans UI face
/// with no or an unusable numerals face falls back to Fira Code.
pub fn font_unpack(v: i64) -> (usize, usize) {
    let v = v.max(0) as usize;
    let ui = (v & 0xff).min(FONT_NAMES.len() - 1);
    if !is_sans(ui) {
        return (ui, ui);
    }
    let n = (v >> 8) & 0xff;
    let num = if n >= 1 && num_faces().contains(&(n - 1)) { n - 1 } else { 0 };
    (ui, num)
}

/// A persisted font value made valid and canonical (what the plug-ins keep in their state).
pub fn font_sanitize(v: i32) -> usize {
    let (ui, num) = font_unpack(v as i64);
    font_pack(ui, num)
}

/// Per-typeface tuning, SAME ORDER as `FONT_NAMES`: `(size multiplier, vertical shift)`.
/// * size multiplier: 1.0 = unchanged. Fonts differ in cap height (Victor Mono is tall, Anonymous Pro small), so each is
///   scaled to land near Fira Code's cap height (about 0.71 em). Raise it if a font looks small, lower it if it looks big.
/// * vertical shift: in em of the scaled font; positive moves the text DOWN, negative UP (1 unit of the shift is the font
///   size, so 0.05 is about half a pixel at 100%).
pub const FONT_TUNE: [(f32, f32); 18] = [
    (1.00, 0.0), // Fira Code
    (0.97, 0.0), // JetBrains Mono
    (1.00, 0.0), // Geist Mono
    (1.00, 0.0), // Roboto Mono
    (0.97, 0.0), // Oxygen Mono
    (1.00, 0.0), // Doto
    (1.01, 0.0), // DM Mono
    (0.89, 0.0), // Victor Mono
    (1.11, 0.0), // Anonymous Pro
    (1.14, 0.0), // Inconsolata (small capitals, narrow: scaled up to Fira's cap height)
    (1.15, 0.0), // Courier Prime (smaller still, but wide: held at 1.15 so labels keep fitting their boxes)
    // sans faces: matched to Fira Code's cap height (OS/2 capHeight), then held down where a label would outgrow Fira Code's width
    // (see `sans_labels_fit_where_fira_code_fits`)
    (1.013, 0.0), // Hanken Grotesk
    (1.009, 0.0), // Overpass
    (1.0, 0.0),   // Questrial (cap-height match 1.067; held down so its values are no wider than Fira Code's)
    (1.009, 0.0), // DM Sans
    (1.009, 0.0), // Figtree
    (0.975, 0.0), // Lexend (cap-height match 1.009; held down to fit SatComp's RNGE row)
    (1.025, 0.0), // Fira Sans
];

pub fn font_family(i: usize) -> FontFamily {
    FontFamily::Name(format!("f{i}").into())
}

/// `s` split into runs of digits and of everything else: (is digits, run).
fn digit_runs(s: &str) -> Vec<(bool, &str)> {
    let mut v = Vec::new();
    let mut start = 0;
    let mut cur: Option<bool> = None;
    for (i, ch) in s.char_indices() {
        let d = ch.is_ascii_digit();
        if cur.is_some_and(|c| c != d) {
            v.push((cur.unwrap(), &s[start..i]));
            start = i;
        }
        cur = Some(d);
    }
    if let Some(c) = cur {
        v.push((c, &s[start..]));
    }
    v
}

pub struct Canvas<'a> {
    pub p: &'a Painter,
    /// pixels_per_point
    pub ppp: f32,
    /// origin and scale: logical unit -> points
    pub ox: f32,
    pub oy: f32,
    pub s: f32,
    pub bk: [f32; 3],
    pub fg: [f32; 3],
    pub ac: [f32; 3],
    /// 1 = normal, 0.5 = dimmed (modules dimmed while Bypass is on)
    pub dk: f32,
    pub col: Color32,
    pub font: u8,
    /// index into FONT_NAMES: the UI face (labels, buttons, titles)
    pub face: usize,
    /// the face numbers are set in (`text_n` and friends): the UI face in the mono mode, the numerals face in the sans mode
    pub num_face: usize,
}

fn lum(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn hue_sat(c: [f32; 3]) -> (f32, f32) {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    if d <= 0.0 {
        return (0.0, 0.0);
    }
    let h = if mx == c[0] { ((c[1] - c[2]) / d).rem_euclid(6.0) } else if mx == c[1] { (c[2] - c[0]) / d + 2.0 } else { (c[0] - c[1]) / d + 4.0 };
    (h * 60.0, d / mx)
}

/// True when a scheme is neutral on all three swatches (background, UI colour and accent all have almost no saturation):
/// there is no hue to invert. One tinted swatch, or a theme whose swatches all lean into the same hue, still counts as colour.
pub fn is_grey_scheme(bk: [f32; 3], fg: [f32; 3], ac: [f32; 3]) -> bool {
    [bk, fg, ac].iter().all(|&c| hue_sat(c).1 < 0.15)
}

/// Colour of gain that is ADDED (spectrum gain area, upward-compressor lift): the inverse of the accent, kept readable on the background.
/// A dark inverse is lightened toward white (a light scheme: darkened toward black) until it stands off the background; neutral
/// schemes (see `is_grey_scheme`) and inverses that cannot be made to stand off use white, or black on a light scheme.
pub fn gain_colour(bk: [f32; 3], fg: [f32; 3], ac: [f32; 3]) -> [f32; 3] {
    let dark_bg = lum(bk) < 0.5;
    let plain = if dark_bg { [1.0; 3] } else { [0.0; 3] };
    if is_grey_scheme(bk, fg, ac) {
        return plain;
    }
    let mut inv = [1.0 - ac[0], 1.0 - ac[1], 1.0 - ac[2]];
    for _ in 0..8 {
        if (lum(inv) - lum(bk)).abs() >= 0.3 {
            break;
        }
        for k in 0..3 {
            inv[k] += (plain[k] - inv[k]) * 0.15;
        }
    }
    let dist = (0..3).map(|k| (inv[k] - bk[k]).powi(2)).sum::<f32>().sqrt();
    if dist < 0.4 {
        plain
    } else {
        inv
    }
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0 + 0.5) as u8, (c[1] * 255.0 + 0.5) as u8, (c[2] * 255.0 + 0.5) as u8)
}

impl<'a> Canvas<'a> {
    /// `font` is the persisted font value (see `font_pack`).
    pub fn new(p: &'a Painter, ppp: f32, ox: f32, oy: f32, s: f32, a: [f32; 9], font: usize) -> Self {
        let (face, num_face) = font_unpack(font as i64);
        let mut c = Self {
            p,
            ppp,
            ox,
            oy,
            s,
            bk: [a[0], a[1], a[2]],
            fg: [a[3], a[4], a[5]],
            ac: [a[6], a[7], a[8]],
            dk: 1.0,
            col: Color32::WHITE,
            font: 1,
            face,
            num_face,
        };
        c.setc(false);
        c
    }

    pub fn bg_color(&self) -> Color32 {
        rgb(self.bk)
    }

    /// Foreground (red = accent) at the current dim level.
    pub fn setc(&mut self, red: bool) {
        let t = if red { self.ac } else { self.fg };
        let d = self.dk;
        self.col = rgb([
            self.bk[0] + (t[0] - self.bk[0]) * d,
            self.bk[1] + (t[1] - self.bk[1]) * d,
            self.bk[2] + (t[2] - self.bk[2]) * d,
        ]);
    }

    /// Set the drawing colour from a palette entry (r, g, b in 0..1), ignoring the dim level.
    pub fn setrgb(&mut self, c: [f32; 3]) {
        self.col = rgb(c);
    }

    /// Text colour on filled (lit) widgets = background colour.
    pub fn setbg(&mut self) {
        self.col = rgb(self.bk);
    }

    fn snap(&self, v: f32) -> f32 {
        (v * self.ppp).round() / self.ppp
    }

    /// The width of a 1-unit stroke, in points: a whole number of physical pixels, 1 below a 1.5x device scale (window scale
    /// times display density) and 2 from there up. Snapping each end on its own let a 1-unit stroke come out 1 px here and 2 px
    /// there at 125 %; a hard 1 | 2 keeps every outline and rule the same weight (owner, 2026-12-10).
    pub fn stroke_w(&self) -> f32 {
        stroke_px(self.s * self.ppp) / self.ppp
    }

    /// A filled rectangle. A side exactly 1 unit long is a stroke: it takes `stroke_w`, from the snapped start.
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32) {
        let x0 = self.snap(self.ox + x * self.s);
        let y0 = self.snap(self.oy + y * self.s);
        let x1 = if w == 1.0 { x0 + self.stroke_w() } else { self.snap(self.ox + (x + w) * self.s).max(x0 + 1.0 / self.ppp) };
        let y1 = if h == 1.0 { y0 + self.stroke_w() } else { self.snap(self.oy + (y + h) * self.s).max(y0 + 1.0 / self.ppp) };
        self.p.rect_filled(egui::Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)), 0.0, self.col);
    }

    /// A data cell (a scope / spectrum / IR column, a goniometer dot): both ends snapped on their own, at least 1 physical px,
    /// so cells one unit apart tile with no gap at any scale. `fill`'s 1-unit stroke rule is for rules and outlines: a fixed
    /// 1 | 2 px column on a 1.25 or 2.5 px pitch left a gap between columns at 125 % (owner, 2026-12-11).
    pub fn plot(&self, x: f32, y: f32, w: f32, h: f32) {
        let x0 = self.snap(self.ox + x * self.s);
        let y0 = self.snap(self.oy + y * self.s);
        let x1 = self.snap(self.ox + (x + w) * self.s).max(x0 + 1.0 / self.ppp);
        let y1 = self.snap(self.oy + (y + h) * self.s).max(y0 + 1.0 / self.ppp);
        self.p.rect_filled(egui::Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)), 0.0, self.col);
    }

    /// Fill with the background colour at opacity `a` (0..1): a translucent plate behind text drawn over a busy viewport.
    pub fn fill_bg_alpha(&self, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let c = rgb(self.bk);
        let col = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8);
        let x0 = self.snap(self.ox + x * self.s);
        let y0 = self.snap(self.oy + y * self.s);
        let x1 = self.snap(self.ox + (x + w) * self.s).max(x0 + 1.0 / self.ppp);
        let y1 = self.snap(self.oy + (y + h) * self.s).max(y0 + 1.0 / self.ppp);
        self.p.rect_filled(egui::Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)), 0.0, col);
    }

    /// An outline: four `stroke_w` edges inside the snapped outer rectangle (the right and bottom edges anchored to its far
    /// sides, so the corners close at any scale).
    pub fn boxr(&self, x: f32, y: f32, w: f32, h: f32) {
        let x0 = self.snap(self.ox + x * self.s);
        let y0 = self.snap(self.oy + y * self.s);
        let t = self.stroke_w();
        let x1 = self.snap(self.ox + (x + w) * self.s).max(x0 + t);
        let y1 = self.snap(self.oy + (y + h) * self.s).max(y0 + t);
        let r = |a: f32, b: f32, c: f32, d: f32| egui::Rect::from_min_max(Pos2::new(a, b), Pos2::new(c, d));
        for e in [r(x0, y0, x1, y0 + t), r(x0, y1 - t, x1, y1), r(x0, y0, x0 + t, y1), r(x1 - t, y0, x1, y1)] {
            self.p.rect_filled(e, 0.0, self.col);
        }
    }

    /// Switch to the persisted font value `font` (see `font_pack`).
    pub fn set_face(&mut self, font: usize) {
        let (f, n) = font_unpack(font as i64);
        self.face = f;
        self.num_face = n;
    }

    fn fid(&self) -> FontId {
        self.fid_of(self.face)
    }

    fn fid_of(&self, face: usize) -> FontId {
        let sz = match self.font {
            1 => 12.0,
            2 => 14.0,
            4 => 18.5, // header title (cap height 11.3 units: 17 px at 150 %)
            5 => 10.0, // header version (digits 6 units high)
            _ => 18.0,
        } * self.s * FONT_SCALE * FONT_TUNE[face].0;
        FontId::new(sz.max(5.0), font_family(face))
    }

    pub fn set_font(&mut self, f: u8) {
        self.font = f;
    }

    pub fn text_w(&self, s: &str) -> f32 {
        self.text_w_of(self.face, s)
    }

    fn text_w_of(&self, face: usize, s: &str) -> f32 {
        let g = self.p.layout_no_wrap(s.to_string(), self.fid_of(face), self.col);
        g.size().x / self.s
    }

    pub fn text(&self, x: f32, y: f32, s: &str) {
        self.text_of(self.face, x, y, s);
    }

    fn text_of(&self, face: usize, x: f32, y: f32, s: &str) {
        let fid = self.fid_of(face);
        let lift = (TEXT_LIFT_EM - FONT_TUNE[face].1) * fid.size;
        self.p.text(Pos2::new(self.snap(self.ox + x * self.s), self.snap(self.oy + y * self.s - lift)), Align2::LEFT_TOP, s, fid, self.col);
    }

    /// A number (a value, a readout, a scale mark): set in the numerals face, the same as `text` in the mono mode. A sans
    /// numerals face has tabular digits but not tabular signs, dots or units (+ and - differ in width, so a value would jump as
    /// its sign flips): with one, only the digits take it, everything else stays in Fira Code.
    pub fn text_n(&self, x: f32, y: f32, s: &str) {
        if !is_sans(self.num_face) {
            return self.text_of(self.num_face, x, y, s);
        }
        let mut cx = x;
        for (digits, run) in digit_runs(s) {
            let f = if digits { self.num_face } else { 0 };
            self.text_of(f, cx, y, run);
            cx += self.text_w_of(f, run);
        }
    }

    pub fn text_w_n(&self, s: &str) -> f32 {
        if !is_sans(self.num_face) {
            return self.text_w_of(self.num_face, s);
        }
        digit_runs(s).iter().map(|&(digits, run)| self.text_w_of(if digits { self.num_face } else { 0 }, run)).sum()
    }

    pub fn textc_n(&self, x: f32, y: f32, w: f32, s: &str) {
        let tw = self.text_w_n(s);
        self.text_n(x + (w - tw) * 0.5, y, s);
    }

    pub fn textr_n(&self, x: f32, y: f32, w: f32, s: &str) {
        let tw = self.text_w_n(s);
        self.text_n(x + w - tw, y, s);
    }

    /// Vertical extent of the ink of `ch` in the current font, in units relative to the `y` that `text` is given (so the y that
    /// puts a flat-topped capital's middle on a line is `line - (top + bottom) / 2`). Every font has its own ascent and cap
    /// height, so the header measures instead of assuming.
    pub fn ink_span(&self, ch: char) -> (f32, f32) {
        let g = self.p.layout_no_wrap(ch.to_string(), self.fid(), self.col);
        let lift = (TEXT_LIFT_EM - FONT_TUNE[self.face].1) * self.fid().size;
        match g.rows.first().and_then(|r| r.glyphs.first()) {
            Some(gl) if !gl.uv_rect.is_nothing() => {
                let top = gl.pos.y + gl.uv_rect.offset.y - lift;
                (top / self.s, (top + gl.uv_rect.size.y) / self.s)
            }
            _ => (0.0, 8.0),
        }
    }

    /// Header lockup text: the plug-in name in the title font with the middle of its capitals on `yc`, then the version in the
    /// small font, dimmed, its digits standing on the title's baseline. `hover` draws it inverted on a plate `plate_h` high
    /// (the plate starts at `x - 3`). The version is left out when name and version together would be wider than `max_w`
    /// (the widest fonts next to a neighbouring button). Returns the lockup's width without the plate's margins.
    pub fn header_title(&mut self, x: f32, yc: f32, plate_h: f32, name: &str, version: &str, max_w: f32, hover: bool) -> f32 {
        let keep = self.font;
        let version = if self.header_title_w(name, version, max_w) > self.header_title_w(name, "", max_w) { version } else { "" };
        self.font = 4;
        let nw = self.text_w(name);
        let (t, b) = self.ink_span('T');
        let ny = yc - (t + b) * 0.5;
        let base = ny + b; // the title's baseline
        self.font = 5;
        let gap = 4.0;
        let vw = if version.is_empty() { 0.0 } else { self.text_w(version) };
        let (_, vb) = self.ink_span('1');
        let vy = base - vb;
        let total = nw + if version.is_empty() { 0.0 } else { gap + vw };
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| rgb([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]);
        if hover {
            self.setc(false);
            self.fill(x - 3.0, yc - plate_h * 0.5, total + 6.0, plate_h);
        }
        self.font = 4;
        if hover { self.setbg() } else { self.setc(false) }
        self.text(x, ny, name);
        if !version.is_empty() {
            self.font = 5;
            // dimmed: halfway between the text colour and the plate behind it
            self.col = if hover { mix(self.bk, self.fg, 0.4) } else { mix(self.bk, self.fg, 0.5) };
            self.text(x + nw + gap, vy, version);
        }
        self.font = keep;
        self.setc(false);
        total
    }

    /// Width `header_title` takes (for the hit area): the version only counts when it fits in `max_w` next to the name.
    pub fn header_title_w(&mut self, name: &str, version: &str, max_w: f32) -> f32 {
        let keep = self.font;
        self.font = 4;
        let nw = self.text_w(name);
        self.font = 5;
        let vw = if version.is_empty() { 0.0 } else { 4.0 + self.text_w(version) };
        self.font = keep;
        if nw + vw > max_w { nw } else { nw + vw }
    }

    /// The plug-in icon, drawn in the current colour inside the 20 x 20 plate whose top left is (x, y) (0 SatComp, 1 SatXComp,
    /// 2 SatLim, 3 SatDiff, 4 SatEQ, 5 SatFilt). The shapes are the filled paths of the logo SVGs (see `logo_art`, generated by tools/gen_logo.py),
    /// scaled from the SVG's 30 units to the plate, so the icon scales cleanly with the window.
    pub fn logo_art(&self, kind: u8, x: f32, y: f32) {
        let quads: &[[f32; 8]] = match kind {
            0 => &crate::logo_art::LOGO_COMP,
            1 => &crate::logo_art::LOGO_XCOMP,
            2 => &crate::logo_art::LOGO_LIM,
            4 => &crate::logo_art::LOGO_EQ,
            5 => &crate::logo_art::LOGO_FILT,
            6 => &crate::logo_art::LOGO_GATE,
            7 => &crate::logo_art::LOGO_VERB,
            _ => &crate::logo_art::LOGO_DIFF,
        };
        let k = 20.0 / 30.0;
        for q in quads {
            let pt = |i: usize| Pos2::new(self.ox + (x + q[i] * k) * self.s, self.oy + (y + q[i + 1] * k) * self.s);
            self.p.add(Shape::convex_polygon(vec![pt(0), pt(2), pt(4), pt(6)], self.col, Stroke::NONE));
        }
    }

    /// The dice (shown in place of the plug-in icon while shift is held: a click rolls colour and font): the five pips of a die in
    /// the 20 x 20 plate, in the current colour.
    pub fn dice_art(&self, x: f32, y: f32) {
        for (px, py) in [(0.0, 0.0), (2.0, 0.0), (1.0, 1.0), (0.0, 2.0), (2.0, 2.0)] {
            self.fill(x + 3.0 + px * 5.0, y + 3.0 + py * 5.0, 4.0, 4.0);
        }
    }

    pub fn textc(&self, x: f32, y: f32, w: f32, s: &str) {
        let tw = self.text_w(s);
        self.text(x + (w - tw) * 0.5, y, s);
    }

    pub fn textr(&self, x: f32, y: f32, w: f32, s: &str) {
        let tw = self.text_w(s);
        self.text(x + w - tw, y, s);
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        let a = Pos2::new(self.ox + x1 * self.s, self.oy + y1 * self.s);
        let b = Pos2::new(self.ox + x2 * self.s, self.oy + y2 * self.s);
        self.p.line_segment([a, b], Stroke::new(self.stroke_w(), self.col));
    }

    pub fn tri(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32)) {
        let pt = |p: (f32, f32)| Pos2::new(self.ox + p.0 * self.s, self.oy + p.1 * self.s);
        self.p.add(Shape::convex_polygon(vec![pt(a), pt(b), pt(c)], self.col, Stroke::NONE));
    }

    pub fn disc(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(Pos2::new(self.ox + x * self.s, self.oy + y * self.s), r * self.s, self.col);
    }
}

/// Physical pixels of a 1-unit stroke at `dev` = window scale x display density: 1 or 2, never a fraction.
pub fn stroke_px(dev: f32) -> f32 {
    if dev < 1.5 { 1.0 } else { 2.0 }
}

#[cfg(test)]
mod stroke_tests {
    use super::stroke_px;

    #[test]
    fn a_stroke_is_one_or_two_whole_pixels() {
        assert_eq!(stroke_px(1.0), 1.0); // 100 %
        assert_eq!(stroke_px(1.25), 1.0); // 125 %: was 1 or 2 px depending on position
        assert_eq!(stroke_px(1.5), 2.0); // 150 %
        assert_eq!(stroke_px(2.0), 2.0); // 100 % on Retina
        assert_eq!(stroke_px(4.0), 2.0); // 200 % on Retina
    }
}

#[cfg(test)]
mod gain_colour_tests {
    use super::*;

    #[test]
    fn gain_colour_keeps_its_hue_except_on_grey_schemes() {
        for (name, d, l) in PALETTES.iter() {
            for (mode, a) in [("dark", d), ("light", l)] {
                let (bk, fg, ac) = ([a[0], a[1], a[2]], [a[3], a[4], a[5]], [a[6], a[7], a[8]]);
                let g = gain_colour(bk, fg, ac);
                let plain = g == [1.0; 3] || g == [0.0; 3];
                if is_grey_scheme(bk, fg, ac) {
                    assert!(plain, "{name} {mode}");
                } else {
                    assert!(!plain, "{name} {mode}: gain colour fell back to plain {g:?}");
                }
            }
        }
        let a = &PALETTES[13]; // Ashen
        assert!(is_grey_scheme([a.1[0]; 3], [a.1[3]; 3], [a.1[6]; 3]));
    }
}

/// The sans mode against the layouts, which were drawn for monospace faces. Overall the sans faces are narrower than Fira Code,
/// but capitals like D, W and M are wider, so the check is made where it matters: the tightest real cases of the six plug-ins,
/// each a label in its box (the box width less its padding, less the value sharing the row, measured in Fira Code). Every case
/// must fit in every sans UI face at its `FONT_TUNE` size, and the tabular numerals faces must set values no wider than Fira
/// Code. The test prints each face's tightest case; a face that does not fit is held down in `FONT_TUNE`.
#[cfg(test)]
mod font_fit_tests {
    use super::*;
    use nih_plug_egui::egui;

    /// (label, box width, value in the same row ("" = none), centred button). Widths in logical units at font 1 (12 px).
    const CASES: &[(&str, f32, &str, bool)] = &[
        // SatComp: 62-wide cells, buttons, the KNEE / SHPE / RNGE rows, the sidechain row
        ("RELEASE", 62.0, "", false), ("PEAK>RMS", 62.0, "", false), ("SAT GAIN", 62.0, "", false), ("OUT GAIN", 62.0, "", false),
        ("L.AHEAD", 62.0, "", false), ("GR DIST", 62.0, "", false), ("LOW CUT", 62.0, "", false), ("SAT MIX", 62.0, "", false),
        ("SIDECHAIN", 76.0, "", true), ("DWNWARD", 62.0, "", true), ("UP/DWN", 62.0, "", true), ("GAIN MATCH", 86.0, "", true),
        ("KNEE", 62.0, "24.0", false), ("SHPE", 62.0, "100%", false), ("RNGE", 62.0, "24.0", false), ("SC", 71.0, "+24.0dB", false),
        ("POST-COMP", 132.0, "", true), ("MAKEUP", 86.0, "", false),
        // SatXComp: 74-wide cells and rows, the crossover rows (the slope button takes 34)
        ("COMP MIX", 74.0, "", false), ("CMP GAIN", 74.0, "", false), ("K.SHAPE", 74.0, "0%", false), ("RANGE", 74.0, "12.0", false),
        ("ASYM", 74.0, "100%", false), ("XOV1", 87.0, "20000Hz", false), ("L.AHEAD", 120.0, "10.0ms", false), ("EQ GAIN", 80.0, "", false),
        // SatLim: the 98-wide limiter column
        ("LOOKAHEAD OFF", 98.0, "", true), ("CLIP", 98.0, "+6.0dB", false), ("RELEASE", 64.0, "", false), ("OVERSAMPLE", 78.0, "", true),
        ("CEIL", 98.0, "-24.0dB", false), ("THRESH", 98.0, "-30.0dB", false), ("HARD CLIP", 86.0, "", false), ("KNEE", 98.0, "-24.0dB", false),
        // SatDiff: 72-wide cells, 62-wide right column
        ("COLOR MIX", 72.0, "", false), ("POST-SAT", 72.0, "", true), ("IN GAIN", 62.0, "", false), ("OUT GAIN", 62.0, "", false),
        ("INIT B", 60.0, "", true), ("STAGES", 72.0, "", false), ("PHASE", 72.0, "-180", false), ("FREQ SHIFT", 112.0, "", false),
        ("HPF", 72.0, "2000Hz", false), ("SPEED", 62.0, "", false), ("DEPTH", 62.0, "", false),
        // SatEQ: the 108-wide sidebar, the 116-wide right column, the header row
        ("EQ7 SATURATE", 89.0, "", true), ("EQ7 BANDPASS", 89.0, "", true), ("EQ7 DYNAMIC", 89.0, "", true), ("SIDECHAIN SRC", 108.0, "", true),
        ("DYNAMIC MODE", 108.0, "", true), ("DOWNWARD", 80.0, "", true), ("THRES", 91.0, "-60.0dB", false), ("SAT Q", 108.0, "-4.0", false),
        ("OVRDRV", 108.0, "36.0dB", false), ("DRVE", 69.0, "100%", false), ("OD", 69.0, "36.0dB", false), ("SLP", 55.0, "48dB", false),
        ("SIDE GAIN", 116.0, "", false), ("OUT MIX", 116.0, "100%", false), ("B.SOLO", 59.0, "", true), ("RESET A", 74.0, "", true),
        ("LO-SHELF", 80.0, "", true),
        // SatFilt: 79.5-wide cells, the 93-wide LFO rows, the 62-wide strip
        ("DIFFUSION", 79.5, "", false), ("POLARITY", 79.5, "", false), ("HOLD-DIFF-GLIDE", 163.0, "100", false), ("MODE LP-BP-HP", 163.0, "100", false),
        ("PHASE", 93.0, "360", false), ("WIDTH", 93.0, "100%", false), ("LFO MOD", 66.0, "", true), ("PARALLEL", 62.0, "", true),
        ("FB TAP", 79.5, "", false), ("2 BARS", 65.0, "", true),
    ];

    const VALUES: [&str; 12] = ["+00.0dB", "-----dB", "-24.0dB", "20.0k", "20000Hz", "2000ms", "100%", "4.0:1", "-0.00", "1/32T", "8/20 PTS", "+12"];

    /// Width in logical units, measured at 4x (egui rounds advances to whole pixels: at 1x, ~10 px text, that is too coarse; the
    /// editor draws at the window scale times the display density, so 4x is close to what it shows at 200 % on a Retina screen).
    fn w(ctx: &egui::Context, face: usize, t: &str) -> f32 {
        const K: f32 = 4.0;
        let id = FontId::new(12.0 * FONT_SCALE * FONT_TUNE[face].0 * K, font_family(face));
        ctx.fonts(|f| f.layout_no_wrap(t.to_string(), id, Color32::WHITE).size().x) / K
    }

    /// Room for the label of a case, measured with Fira Code's value width.
    fn room(ctx: &egui::Context, (_, bw, val, centred): (&str, f32, &str, bool)) -> f32 {
        let pad = if centred { 4.0 } else { 6.0 };
        bw - pad - if val.is_empty() { 0.0 } else { w(ctx, 0, val) + 1.0 }
    }

    #[test]
    fn sans_labels_fit_their_boxes_and_numerals_fit_like_fira_code() {
        let ctx = egui::Context::default();
        crate::init_ctx(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let mut bad = Vec::new();
        let off: Vec<String> = CASES.iter().filter(|&&c| w(&ctx, 0, c.0) > room(&ctx, c)).map(|&c| format!("{:?} {:.1} in {:.1}", c.0, w(&ctx, 0, c.0), room(&ctx, c))).collect();
        assert!(off.is_empty(), "the case list is off (these do not fit in Fira Code): {off:?}");
        for face in SANS_START..FONT_NAMES.len() {
            // the tightest case: the largest share of its room the label takes
            let (fill, l) = CASES.iter().map(|&c| (w(&ctx, face, c.0) / room(&ctx, c), c.0)).fold((0.0, ""), |m, x| if x.0 > m.0 { x } else { m });
            eprintln!("UI   {:<15} size x{:.3}  tightest {:>5.1} % of its room ({l:?})", FONT_NAMES[face], FONT_TUNE[face].0, fill * 100.0);
            if fill > 1.0 {
                bad.push(format!("{} overflows on {l:?} ({:.1} %)", FONT_NAMES[face], fill * 100.0));
            }
        }
        for face in NUM_SANS {
            let r = VALUES.iter().map(|v| w(&ctx, face, v) / w(&ctx, 0, v)).fold(0.0f32, f32::max);
            eprintln!("NUM  {:<15} widest value {:.3} x Fira Code", FONT_NAMES[face], r);
            // (1 % of slack: short values like "+12" land on the pixel grid even at 4x, a size step below that does not move them)
            if r > 1.01 {
                bad.push(format!("{} values {:.3} x Fira Code", FONT_NAMES[face], r));
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
}

#[cfg(test)]
mod font_pack_tests {
    use super::*;

    #[test]
    fn the_font_value_packs_both_faces_and_old_values_read_as_mono() {
        // a value saved before the sans mode: one face for everything
        for f in 0..SANS_START {
            assert_eq!(font_unpack(f as i64), (f, f));
            assert_eq!(font_sanitize(f as i32), f);
        }
        // sans: UI face + numerals face
        let v = font_pack(13, 7);
        assert_eq!(font_unpack(v as i64), (13, 7));
        assert_eq!(font_unpack(font_pack(11, 13) as i64), (11, 13), "a tabular sans face can set the numbers");
        // a sans UI face cannot set numbers that are not tabular: back to Fira Code; nor can a missing one
        assert_eq!(font_unpack((11 | ((14 + 1) << 8)) as i64), (11, 0), "DM Sans digits are proportional");
        assert_eq!(font_unpack(12), (12, 0));
        // a mono UI face ignores a numerals byte; junk is clamped
        assert_eq!(font_unpack((3 | (5 << 8)) as i64), (3, 3));
        assert_eq!(font_unpack(-4), (0, 0));
        assert_eq!(font_unpack(0xff), (FONT_NAMES.len() - 1, 0));
        assert_eq!(font_pack(3, 9), 3, "the mono mode stores the UI face alone");
        assert!(num_faces().iter().all(|&f| !is_sans(f) || NUM_SANS.contains(&f)));
    }

    #[test]
    fn a_value_splits_into_digit_runs_and_the_rest() {
        assert_eq!(digit_runs("+12.5dB"), vec![(false, "+"), (true, "12"), (false, "."), (true, "5"), (false, "dB")]);
        assert_eq!(digit_runs("-----dB"), vec![(false, "-----dB")]);
        assert_eq!(digit_runs("100"), vec![(true, "100")]);
        assert!(digit_runs("").is_empty());
    }
}
