//! Help overlay: with help mode on (the `?` button in the preset field), hovering a control shows a bubble with its title and
//! a short description. Widgets report what is under the pointer through `Kit::help_hit` (see `kit::Widgets::help_slot` /
//! `help_id`); each plug-in maps that key to its copy (shared entries live in `common` here) and calls `Canvas::help_bubble`
//! at the end of its frame. The copy is drafted in docs/internal/helpcopy/ (style rules in its README).

use crate::canvas::Canvas;
use nih_plug_egui::egui::{text::LayoutJob, Align, Color32, FontFamily, FontId, Pos2, TextFormat};

/// What the pointer is over: a parameter slot, or a named widget (button label or an id the page gives a non-parameter area).
#[derive(Clone, Debug, PartialEq)]
pub enum HelpKey {
    Slot(usize),
    Id(String),
}

/// One bubble: the title (the label as the UI prints it) and the body. Body lines are literal (`\n` = new line); long lines wrap.
#[derive(Clone, Copy, Debug)]
pub struct Help {
    pub title: &'static str,
    pub body: &'static str,
}

pub const fn h(title: &'static str, body: &'static str) -> Help {
    Help { title, body }
}

/// The egui family the bubbles use (Fira Sans, registered in `init_ctx`).
pub fn help_family() -> FontFamily {
    FontFamily::Name("help".into())
}

/// Bubble text size, line height (both in logical units), widest text line and the padding around the text.
const SIZE: f32 = 11.5;
const LINE: f32 = 15.0;
const TEXT_W: f32 = 240.0;
const PAD: f32 = 8.0;

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0 + 0.5) as u8, (c[1] * 255.0 + 0.5) as u8, (c[2] * 255.0 + 0.5) as u8)
}

impl Canvas<'_> {
    /// Draw the help bubble for `help` next to the pointer at (`mx`, `my`) (logical units) on a `cw` x `ch` canvas: below right
    /// of the pointer, flipped to the other side where it would leave the window. Background colour plate, UI-colour border and
    /// text, never dimmed.
    pub fn help_bubble(&self, mx: f32, my: f32, help: &Help, cw: f32, ch: f32) {
        #[allow(non_snake_case)]
        let (W, H) = (cw, ch);
        let (fg, bk) = (rgb(self.fg), rgb(self.bk));
        let text = format!("{}\n------\n{}", help.title, help.body);
        let text_w = TEXT_W.min(W - 8.0 - 2.0 * PAD);
        let mut job = LayoutJob::simple(text, FontId::new(SIZE * self.s, help_family()), fg, text_w * self.s);
        job.halign = Align::LEFT;
        for sec in job.sections.iter_mut() {
            sec.format = TextFormat { line_height: Some(LINE * self.s), ..sec.format.clone() };
        }
        let galley = self.p.layout_job(job);
        let (tw, th) = (galley.size().x / self.s, galley.size().y / self.s);
        let (bw, bh) = ((tw + 2.0 * PAD).ceil(), (th + 2.0 * PAD).ceil());
        let mut x = mx + 12.0;
        if x + bw > W - 4.0 {
            x = mx - 12.0 - bw;
        }
        let mut y = my + 16.0;
        if y + bh > H - 4.0 {
            y = my - 8.0 - bh;
        }
        let (x, y) = (x.clamp(4.0, (W - 4.0 - bw).max(4.0)).floor(), y.clamp(4.0, (H - 4.0 - bh).max(4.0)).floor());
        let mut c = Canvas { p: self.p, ppp: self.ppp, ox: self.ox, oy: self.oy, s: self.s, bk: self.bk, fg: self.fg, ac: self.ac, dk: 1.0, col: bk, font: self.font, face: self.face, num_face: self.num_face };
        c.fill(x, y, bw, bh);
        c.col = fg;
        c.boxr(x, y, bw, bh);
        let snap = |v: f32| (v * self.ppp).round() / self.ppp;
        self.p.galley(Pos2::new(snap(self.ox + (x + PAD) * self.s), snap(self.oy + (y + PAD - 1.0) * self.s)), galley, fg);
    }
}

/// Copy shared by the family (docs/internal/helpcopy/common.md). A plug-in uses these where its control matches.
pub mod common {
    use super::{h, Help};

    pub const HELP: Help = h("HELP", "Toggles the help overlay. While it is on, hovering over any control shows a tooltip about it.");
    pub const COLOR_SWITCHER: Help = h(
        "COLOR SWITCHER",
        "[Click] Cycles through the plugin's color schemes\n[Right-click] Shows the color scheme list\n[Double-click] Switches between dark and light mode\n[Shift+Click] Randomizes the color scheme and UI font. To keep a random scheme, create a [NEW THEME] from [RANDOM] in [PREFERENCES].",
    );
    pub const TITLE: Help = h("ABOUT", "Opens the About page: a quick guide, preferences (colors, fonts, display) and the changelog.\n[Click] Opens / closes the About page");
    pub const UI_SCALE: Help = h("UI SCALE", "Sets the plugin UI scale.\n[Click] Shows the size list\n[Drag bottom-right corner] Resizes the window");
    pub const BYPASS: Help = h("BYPASS", "Bypasses the plugin processing. The original signal stays latency-compensated, so A/B comparisons line up.");
    pub const DELTA: Help = h("DELTA", "Allows listening to the difference between the original and the processed signal. Turn it off before rendering.");

    pub const SAVE: Help = h("SAVE PRESET", "Saves the current settings as a user preset.");
    pub const PRESET: Help = h("PRESET", "Shows the preset in use.\n[Click] Browses factory and user presets, or loads one from a file");
    pub const PREV_NEXT: Help = h("PREV / NEXT", "Steps to the previous or next preset in the list.");

    pub const SHAPE: Help = h(
        "SHAPE",
        "Selects the saturation curve, which sets its character.\nSmooth and warm: [Tube], [Soft], [Rational], [Atan].\nHarder and more destructive: [Hard], [Tri Fold], [Sine Fold], [Asym Fold], [Wrap], [Rectify], [Bitcrush].\n\n[Custom] is a user-drawn curve.\n[Click] Shows the shaper list\n[Click arrows] Steps through the shapers",
    );
    pub const TRANSFER: Help = h(
        "TRANSFER PLOT",
        "Shows the saturation curve as heard, with the live input moving along it. The flatter the curve where the signal reaches, the harder it is being squashed.\n[Click SAT value] Matches the level to where it was before the saturator",
    );
    pub const DRAW: Help = h(
        "DRAW",
        "Draws a custom saturation curve.\n[FREE] (pencil) draws freely.\n[ODD] mirrors the curve through the center: a symmetric shape with odd harmonics.\n[EVEN] mirrors it left to right: a rectifier-like shape with even harmonics.\n[Click] Adds a point\n[Drag] Moves a point\n[Double-click] Removes a point",
    );
    pub const DRIVE: Help = h("DRIVE", "Sets how hard the signal is pushed into the saturation. Low settings add warmth, high settings add grit and distortion.");
    pub const BIAS: Help = h("BIAS", "Pushes the signal off-center so one side of the wave saturates harder than the other. This adds a warmer, thicker color, like an overdriven tube.");
    pub const ASYM: Help = h("ASYM", "Sets how much of the lopsided (even) color from [BIAS] is kept. 100% keeps all of it; lower it to clean that color out and make the saturation symmetric again.");
    pub const SAT_HP_LP: Help = h("HP / LP", "Filters the input before the saturation stage. Raise [HP] to keep the low end clean, lower [LP] to keep the top end from getting harsh.");
    pub const TONE: Help = h("TONE", "Softens the top end after the saturator. Turn it down if the distortion sounds fizzy or harsh.");
    pub const SAT_MIX: Help = h("SAT MIX", "Blends the saturated signal with the clean one. Lower it to add color while keeping the original punch.");
    pub const SAT_GAIN: Help = h("SAT GAIN", "Sets the level after the saturator.\n[Click SAT value] Matches it automatically (on the plot)");
    pub const OVERSAMPLING: Help = h("OVERSAMPLING", "Runs the processing at a higher rate so heavy distortion sounds cleaner in the top end, with fewer harsh, metallic artifacts. Higher settings use more CPU.");

    pub const SCOPE_ICON: Help = h("SCOPE", "Switches the display to a scrolling waveform scope (transient view).");
    pub const SCOPE_VIEW: Help = h(
        "SCOPE",
        "Shows the output waveform, with gain reduction drawn on top in the accent color and gain lift in the inverted accent color.\n[Drag up/down] Zooms in or out ([CEIL])\n[Drag left/right] Sets the time window ([WIN])",
    );
    pub const SRC: Help = h("SRC", "Selects what the scope shows: [OUT+GR] the output with the gain reduction or lift on top, [OUT] the output alone, [GR] only the gain reduction or lift.\n[Click] Cycles the sources");
    pub const WAVE: Help = h("WAVE", "[HALF] folds the wave so only its height shows, which makes peaks easy to read. [FULL] shows the whole wave, top and bottom.");
    pub const WIN: Help = h("WIN", "Sets how much time the scope shows across its width. Short for single hits, long for whole phrases.");
    pub const CEIL: Help = h("CEIL", "Zooms the scope in or out: the level at the top of the view. Lower it to inspect peaks on quiet material.");

    pub const LIM: Help = h("LIM", "Enables a safety limiter on the output that catches stray peaks before they clip. The [LIM] readout shows its gain reduction.");
    pub const OUT_METER: Help = h("OUTPUT METER", "Shows the output level, left and right.");
    pub const READOUTS: Help = h("LIM / PK / RMS", "[LIM] shows the output limiter's gain reduction. [PK] shows the loudest peak and lights up above 0 dB. [RMS] shows the average level, closer to how loud it feels.");
    pub const GAIN_MATCH: Help = h(
        "GAIN MATCH",
        "Evens out the output level to match the input level. The readout above shows [MEAS] while listening, [LOCK] once the trim is set, [TRIM] while off.\n[Click] Listens for 3 seconds while the audio plays, then sets a level trim and locks it\n[Click while locked] Turns it off",
    );
    pub const IN_OUT: Help = h("IN>OUT", "Shows how much louder or quieter the output is than the input.");
}
