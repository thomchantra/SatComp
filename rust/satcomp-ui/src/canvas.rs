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
pub const FONT_NAMES: [&str; 11] = ["Fira Code", "JetBrains Mono", "Geist Mono", "Roboto Mono", "Oxygen Mono", "Doto", "DM Mono", "Victor Mono", "Anonymous Pro", "Inconsolata", "Courier Prime"];

/// Per-typeface tuning, SAME ORDER as `FONT_NAMES`: `(size multiplier, vertical shift)`.
/// * size multiplier: 1.0 = unchanged. Fonts differ in cap height (Victor Mono is tall, Anonymous Pro small), so each is
///   scaled to land near Fira Code's cap height (about 0.71 em). Raise it if a font looks small, lower it if it looks big.
/// * vertical shift: in em of the scaled font; positive moves the text DOWN, negative UP (1 unit of the shift is the font
///   size, so 0.05 is about half a pixel at 100%).
pub const FONT_TUNE: [(f32, f32); 11] = [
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
];

pub fn font_family(i: usize) -> FontFamily {
    FontFamily::Name(format!("f{i}").into())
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
    /// index into FONT_NAMES
    pub face: usize,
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
    pub fn new(p: &'a Painter, ppp: f32, ox: f32, oy: f32, s: f32, a: [f32; 9], face: usize) -> Self {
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
            face: face.min(FONT_NAMES.len() - 1),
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

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32) {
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

    pub fn boxr(&self, x: f32, y: f32, w: f32, h: f32) {
        self.fill(x, y, w, 1.0);
        self.fill(x, y + h - 1.0, w, 1.0);
        self.fill(x, y, 1.0, h);
        self.fill(x + w - 1.0, y, 1.0, h);
    }

    fn fid(&self) -> FontId {
        let sz = match self.font {
            1 => 12.0,
            2 => 14.0,
            4 => 18.5, // header title (cap height 11.3 units: 17 px at 150 %)
            5 => 10.0, // header version (digits 6 units high)
            _ => 18.0,
        } * self.s * FONT_SCALE * FONT_TUNE[self.face].0;
        FontId::new(sz.max(5.0), font_family(self.face))
    }

    pub fn set_font(&mut self, f: u8) {
        self.font = f;
    }

    pub fn text_w(&self, s: &str) -> f32 {
        let g = self.p.layout_no_wrap(s.to_string(), self.fid(), self.col);
        g.size().x / self.s
    }

    pub fn text(&self, x: f32, y: f32, s: &str) {
        let lift = (TEXT_LIFT_EM - FONT_TUNE[self.face].1) * self.fid().size;
        self.p.text(
            Pos2::new(self.snap(self.ox + x * self.s), self.snap(self.oy + y * self.s - lift)),
            Align2::LEFT_TOP,
            s,
            self.fid(),
            self.col,
        );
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
        self.p.line_segment([a, b], Stroke::new(self.s.max(1.0 / self.ppp), self.col));
    }

    pub fn tri(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32)) {
        let pt = |p: (f32, f32)| Pos2::new(self.ox + p.0 * self.s, self.oy + p.1 * self.s);
        self.p.add(Shape::convex_polygon(vec![pt(a), pt(b), pt(c)], self.col, Stroke::NONE));
    }

    pub fn disc(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(Pos2::new(self.ox + x * self.s, self.oy + y * self.s), r * self.s, self.col);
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
