//! SatEQ editor, first pass: header, spectrum + response viewport with draggable band nodes, the 7-band selector row, the
//! inspector for the selected band (filter, saturator, saturation stage) and the output column. Widgets (cells, buttons, drag
//! logic) come from `satcomp_ui::kit`. Not in this pass: dynamics, tilt, A/B, presets, About page, window resize.

use crate::params::{SatEqParams, SLOTS, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::biquad::{mag_db, Coef};
use sateq_dsp::band::{chain_coefs, tilt_coefs};
use satcomp_dsp::shapers::{shaper, Curve, CUSTOM, MAX_PTS, MENU_ORDER, MIN_GAP, SHAPER_NAMES};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::spectrum::{freq_to_x, x_to_freq, Spectrum, SPEED_FAST, SPEED_MED, SPEED_RMS, SPEED_SLOW};
use sateq_dsp::NB;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

mod help;
#[cfg(test)]
pub(crate) use help::copy as help_copy;

// ---- layout (logical units; the mockup is drawn at 125 %, docs/feedbacknotes/sateqlayoutblock1.png)
/// left inspector sidebar
const LX: f32 = 10.0;
const LW: f32 = 108.0;
/// viewport
const VX: f32 = 126.0;
const VY: f32 = 56.0;
const VW: f32 = 530.0;
const VH: f32 = 190.0;
/// the theme editor's plate over the viewport: two thirds of it (the rest shows the spectrum preview)
const THEME_W: f32 = (VW * 2.0 / 3.0) as i32 as f32;
/// right column
const RX: f32 = 664.0;
const RW: f32 = 116.0;
/// header rows
const HY1: f32 = 8.0;
const HY2: f32 = 32.0;
/// eq selector row: number + type buttons, then the icon grid
const BAND_Y: f32 = 252.0;
const GRID_Y: f32 = 274.0;
const GRID_H: f32 = 40.0;
/// sidebar rows overlap by one unit so neighbours share a border
const ROW_H: f32 = 20.0;
const ROW_P: f32 = 19.0;

/// Drags owned by the page start here (slots below are vertical-drag cells).
const VIEW_ACT: i32 = 1000;
const ACT_NODE: i32 = 1100;
const ACT_QBR: i32 = 1120;
/// the tilt's pivot line being dragged
const ACT_PIVOT: i32 = 1130;
/// custom-curve editor: the point being dragged
const ACT_CURVE: i32 = 1200;
/// vertical pixels per slope step when a cut node is dragged
const SLOPE_STEP_PX: f32 = 14.0;
/// pixel span of a Q bracket between closed (max Q) and open (min Q)
const BR_SPAN: f32 = 70.0;
/// vertical pixels either side of the response curve where a press grabs a free band
const CURVE_GRAB_PX: f32 = 8.0;

/// Level in dB of a filter list (as `filters` builds it) at `f` Hz: the curve the viewport draws.
fn curve_db_at(filt: &[(Coef, bool, bool)], f: f32, sr: f64) -> f32 {
    let w = 2.0 * std::f64::consts::PI * (f as f64).min(sr * 0.49) / sr;
    filt.iter().filter(|c| c.1).map(|c| mag_db(&c.0, w)).sum::<f64>() as f32
}

/// Of the middle bands (2-6, indices 1..=5) that are off, the one whose frequency is nearest `f` on a log scale.
fn nearest_free_band(f: f32, on: impl Fn(usize) -> bool, freq: impl Fn(usize) -> f32) -> Option<usize> {
    (1..NB - 1).filter(|&b| !on(b)).min_by(|&a, &b| {
        let d = |k: usize| (freq(k).max(1.0) / f.max(1.0)).ln().abs();
        d(a).total_cmp(&d(b))
    })
}

// ---- slots (see tools/gen_eparams.py)
const OS: usize = 1;
const OUT_GAIN: usize = 2;
const OUT_MIX: usize = 3;
const BYPASS: usize = 4;
const SET_GAIN: [usize; 2] = [5, 6];
const GAIN_MATCH: usize = 7;
const TILT: [usize; 2] = [8, 9];
const PIVOT: [usize; 2] = [10, 11];
const SOLO: usize = 12;
const GR_DELTA: usize = 13;

/// First UI slot of band `b` of set `s`.
const fn bbase(s: usize, b: usize) -> usize {
    14 + (s * NB + b) * 24
}
const ON: usize = 0;
const TYPE: usize = 1;
const FREQ: usize = 2;
const Q: usize = 3;
const GAIN: usize = 4;
const SAT_ON: usize = 5;
const SHAPE: usize = 6;
const DRIVE: usize = 7;
const BIAS: usize = 8;
const STAGE: usize = 9;
const AMOUNT: usize = 10;
const KEYQ: usize = 11;
const WET: usize = 12;
const SLOPE: usize = 13;
const DYN_ON: usize = 14;
const DYN_MODE: usize = 15;
const THRES: usize = 16;
const RATIO: usize = 17;
const ATK: usize = 18;
const REL: usize = 19;
const RANGE: usize = 20;
const ASYM: usize = 21;
const DYN_EXT: usize = 22;
/// parameters per band (reset_band walks them all)
const FIELDS: usize = 23;
/// bottom of the inspector column (the end of the icon grid)
const COL_BOTTOM: f32 = GRID_Y + GRID_H;
const SIZES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];
const DYN_MODES: [&str; 3] = ["DOWNWARD", "UPWARD", "UP+DOWN"];

/// Inspector page shown in the sidebar.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Main,
    Dynamic,
    Saturate,
}

const KIND_SHORT: [&str; 8] = ["HPF", "LPF", "L-SHF", "H-SHF", "BAND", "APF", "BPF", "NOTCH"];
const KIND_LONG: [&str; 8] = ["HIGHPASS", "LOWPASS", "LO-SHELF", "HI-SHELF", "BAND", "ALLPASS", "BANDPASS", "NOTCH"];
const STAGE_NAMES: [&str; 4] = ["DELTA-H", "DELTA", "RESID", "EXCITE"];

/// Whether the filter kind has a gain.
fn has_gain(kind: i32) -> bool {
    matches!(kind, 2..=4)
}

#[derive(Clone, Copy)]
enum MenuKind {
    Type(usize),
    Shape(usize),
    Size,
    Panel,
    Preset,
    Palette,
}

#[derive(Clone)]
struct MItem {
    label: String,
    id: i32,
    /// 0 = choice, 1 = heading (dim, not selectable), 2 = separator line
    kind: u8,
}

impl MItem {
    fn pick(label: String, id: i32) -> Self {
        Self { label, id, kind: 0 }
    }
}

/// Outcome of a file dialog on its worker thread.
pub enum Dlg {
    Pending,
    Cancelled,
    Loaded(Preset),
    Saved(String),
}

struct Menu {
    kind: MenuKind,
    x: f32,
    y: f32,
    items: Vec<MItem>,
    checked: i32,
    scroll: usize,
}

const MENU_ROW_H: f32 = 12.0;
const MENU_ROWS: usize = 14;

pub struct State {
    pub kit: Kit,
    /// the theme editor's preview: steady noise in the taps and still meters, so the viewport's spectrum shows while editing
    dummy_shared: Arc<Shared>,
    app: AppState,
    pub pal: usize,
    pub light: bool,
    pub face: usize,
    spec: Spectrum,
    ovl: f32,
    ovr: f32,
    hl_l: f32,
    hl_r: f32,
    hl_l_t: f64,
    hl_r_t: f64,
    opk_max: f32,
    clip_lat: bool,
    rd_last: f64,
    rd_pk: f32,
    /// output RMS (dB) as of the last readout refresh
    rd_rms: f32,
    menu: Option<Menu>,
    page: Page,
    /// viewport: spectrum on (false = off) and its speed (RMS / SLOW / MED / FAST)
    view_on: bool,
    speed: u8,
    spec_dry: Spectrum,
    /// side signal: output and aligned input
    spec_s: Spectrum,
    spec_sd: Spectrum,
    /// IN>OUT readout, smoothed
    io_disp: f32,
    /// the same, refreshed a few times a second so the numbers can be read
    dyn_rd: [f32; 2 * NB],
    dyn_rd_t: f64,
    /// smoothed dynamics gain move per band (set * 7 + band), dB, for the curve, the node markers and the meters
    dyn_disp: [f32; 2 * NB],
    pub ptr_pt: (f32, f32),
    pub win_pt: (f32, f32),
    resizing: bool,
    resize_off: (f32, f32),
    /// custom-curve editor (saturate page): open, tool (symmetric / free, odd / even), the point being dragged
    curve_edit: bool,
    sym_mode: bool,
    even: bool,
    edit_seen: bool,
    cpt: usize,
    /// HPF / LPF node drag: the mouse y and the slope where the press started (a vertical drag steps the slope)
    sl_y0: f32,
    sl_s0: i32,
    /// the WET of an all-pass / band-pass / notch node where its drag started
    wet0: f32,
    /// presets: factory bank, user folder listing, the loaded preset as the reference of the modified marker, pending dialog
    factory: Vec<Preset>,
    user: Vec<(String, std::path::PathBuf)>,
    base: Option<(String, Preset)>,
    /// host parameter writes land a few frames late after a load: no modified marker until then
    hold_until: f64,
    pending: u8,
    dlg: Option<Arc<parking_lot::Mutex<Dlg>>>,
    /// peak into each band's shaper (set * 7 + band), held and decayed for the shaper animation
    sat_disp: [f32; 2 * NB],
    /// logo click waiting out the double-click window
    logo_pend: f64,
}

impl Deref for State {
    type Target = Kit;
    fn deref(&self) -> &Kit {
        &self.kit
    }
}
impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut Kit {
        &mut self.kit
    }
}

fn version_short() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

impl State {
    /// While the theme editor is open: its preview data (pink noise through a gentle high cut in the spectrum taps, still
    /// meters), refreshed for this frame; None otherwise (the frame reads the real shared state).
    pub fn preview_shared(&self) -> Option<Arc<Shared>> {
        if !self.app.editing() {
            return None;
        }
        let d = &self.dummy_shared;
        satcomp_dsp::TapRing::fill_mock(&d.tap_dry, &d.tap_out, 48000.0, 5000.0, 0.9);
        satcomp_dsp::TapRing::fill_mock(&d.tap_s_dry, &d.tap_s_out, 48000.0, 5000.0, 0.9);
        d.opk[0].store(0.8, Ordering::Relaxed);
        d.opk[1].store(0.6, Ordering::Relaxed);
        d.io_db.store(-1.2, Ordering::Relaxed);
        d.rms_db.store(-14.0, Ordering::Relaxed);
        Some(d.clone())
    }

    pub fn new(params: &SatEqParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        for &(n, _, mn, mx, df) in TABLE {
            kit.meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: 1.0 };
        }
        let mut sp = |n: usize, mode: u8, snap: u8, step: f32| {
            kit.meta[n].mode = mode;
            kit.meta[n].snap = snap;
            kit.meta[n].step = step;
        };
        sp(OUT_GAIN, 0, 0, 0.1);
        sp(OUT_MIX, 0, 0, 1.0);
        sp(SET_GAIN[0], 0, 0, 0.1);
        sp(SET_GAIN[1], 0, 0, 0.1);
        for k in 0..2 {
            sp(TILT[k], 0, 0, 0.1);
            sp(PIVOT[k], 1, 0, 1.0);
        }
        for s in 0..2 {
            for b in 0..NB {
                let o = bbase(s, b);
                sp(o + FREQ, 1, 0, 1.0);
                sp(o + Q, 1, 0, 0.01);
                sp(o + GAIN, 0, 0, 0.1);
                sp(o + DRIVE, 0, 0, 0.5);
                sp(o + BIAS, 0, 0, 1.0);
                sp(o + AMOUNT, 0, 0, 0.1);
                sp(o + ASYM, 0, 0, 1.0);
                sp(o + WET, 0, 0, 1.0);
                sp(o + THRES, 0, 0, 0.1);
                sp(o + RATIO, 0, 0, 0.1);
                sp(o + ATK, 1, 0, 0.1);
                sp(o + REL, 1, 0, 1.0);
                sp(o + RANGE, 0, 0, 0.1);
            }
        }
        let mut app = AppState::new();
        let pal = params.palette_v2.load(Ordering::Relaxed).max(0) as usize;
        let pal = app.restore_custom(pal, &params.custom_theme.lock());
        params.palette_v2.store(pal as i32, Ordering::Relaxed);
        Self {
            dummy_shared: Arc::new(Shared::new()),
            kit,
            app,
            pal,
            light: params.light.load(Ordering::Relaxed),
            face: satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed)),
            spec: Spectrum::new(),
            ovl: 0.0,
            ovr: 0.0,
            hl_l: 0.0,
            hl_r: 0.0,
            hl_l_t: 0.0,
            hl_r_t: 0.0,
            opk_max: 0.0,
            clip_lat: false,
            rd_last: 0.0,
            rd_pk: 0.0,
            rd_rms: -120.0,
            menu: None,
            page: Page::Main,
            view_on: true,
            speed: SPEED_MED,
            spec_dry: Spectrum::new(),
            spec_s: Spectrum::new(),
            spec_sd: Spectrum::new(),
            io_disp: 0.0,
            dyn_rd: [0.0; 2 * NB],
            dyn_rd_t: 0.0,
            dyn_disp: [0.0; 2 * NB],
            ptr_pt: (0.0, 0.0),
            win_pt: (super::W, super::H),
            resizing: false,
            resize_off: (0.0, 0.0),
            curve_edit: false,
            sym_mode: true,
            even: false,
            edit_seen: false,
            cpt: 0,
            sl_y0: 0.0,
            sl_s0: 0,
            wet0: 0.0,
            factory: presets::factory(),
            user: presets::scan_user(),
            base: None,
            hold_until: 0.0,
            pending: 0,
            dlg: None,
            sat_disp: [0.0; 2 * NB],
            logo_pend: -1.0,
        }
    }

    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            // the egui clock restarts when the editor window is reopened: re-base every stored timestamp
            self.rd_last = now;
            self.hl_l_t = now;
            self.hl_r_t = now;
            self.spec.rebase(now);
            self.spec_dry.rebase(now);
            self.dyn_rd_t = now;
            self.spec_s.rebase(now);
            self.spec_sd.rebase(now);
        }
    }

    /// nih-plug builds the editor (and so this state) BEFORE the host restores the saved parameters: re-read the saved look
    /// every time the window opens.
    pub fn sync_look(&mut self, params: &SatEqParams) {
        let pal = params.palette_v2.load(Ordering::Relaxed).max(0) as usize;
        self.pal = self.app.restore_custom(pal, &params.custom_theme.lock());
        params.palette_v2.store(self.pal as i32, Ordering::Relaxed);
        self.light = params.light.load(Ordering::Relaxed);
        self.face = satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed));
    }

    pub fn colors(&self) -> [f32; 9] {
        self.app.colors(self.pal, self.light)
    }
}

pub struct Env<'a> {
    pub params: &'a SatEqParams,
    pub setter: &'a ParamSetter<'a>,
    pub shared: &'a Shared,
}

pub struct Gui<'a> {
    pub s: &'a mut State,
    pub cv: Canvas<'a>,
    pub env: Env<'a>,
}

/// About page copy (docs/abouttextcopy.md). Each inner slice is one paragraph, each string one source line.
const ABOUT_TEXT: &[&[&str]] = &[
    &[
        "A 7-band per Mid/Side EQ, each with a saturator and dynamics module.",
        "Switch between Sum/Mid or Side.",
        "For mixing, mastering, or mangling to mush :]",
    ],
    &[
        "[Click] a band in the bottom row or the viewport to select it",
        "[Drag] a node for frequency and gain",
        "[Drag] an [HPF] or [LPF] node up and down to step its slope",
        "[Drag] the brackets for Q",
        "[Double-click] a node to reset it",
    ],
    &[
        "[Right-click] the [SUM Tab] to switch the EQ between the summed stereo signal [SUM] and the isolated mid signal [MID].",
    ],
    &[
        "Saturation stages:",
        "- [SATURATE]: adds harmonics made from the band",
        "- [DELTA-H], [DELTA] and [RESID]: keep the EQ clean and add only what the shaper makes of it",
        "- [EXCITE]: keeps harmonics above twice the band's frequency",
    ],
    &[
        "[Click] the hamburger icon for extended saturation and dynamics parameters:",
        "- [ASYM Slider]",
        "- a custom drawn curve, from the pencil",
        "- the saturation stage",
    ],
    &[
        "[DYNAMIC Button] lets a bell or shelf follow the key level:",
        "- [DOWNWARD], [UPWARD] or [UP+DOWN]",
        "The key comes from the signal in [INT], or the host's sidechain in [EXT].",
        "[GR DELTA Button] plays the difference between compressed and dry signal.",
    ],
    &[
        "[TILT Slider] shifts the balance of high and low frequencies.",
        "[PIVOT Slider] sets the tilting point.",
        "[GAIN MATCH Button] compensates output loudness depending on the EQ curve.",
        "[B.SOLO Button] isolates a band for preview.",
    ],
    &[
        "[A | B Selector] holds two complete settings.",
        "[A>B Button] copies the one being edited over the other.",
        "[RESET A Button] goes back to the loaded preset.",
    ],
    &[
        "== Viewport ==",
        "The spectrum of the output.",
        "Accent: gain reduction",
        "Inverted accent: gain lift",
        "Hatched: the other set",
        "[RMS] is a slow, smooth master view.",
        "[SLOW], [MED] and [FAST] set how fast the picture moves.",
    ],
];
/// Lines under the shared Misc Controls block on the About page.
const ABOUT_MISC: &[&str] = &[
    "[Right-click] the first set tab to flip [SUM] / [MID]",
    "[Click] the output meter to reset its peak and clip readout",
    "[Right-click] an empty part of the panel: [RESET SCALE Option]",
];

/// Changelog, newest first. Keep each entry to two short sentences or fewer.
const CHANGELOG: &[(&str, &[&str])] = &[
    ("v0.1.1", &["UI SCALE goes down to 75%.", "Lines and boxes are pixel-sharp at every UI scale (1 or 2 screen pixels).", "MIX shows its amount as a faint fill behind the value, and OUT GAIN is a lit block.", "The theme editor keeps a live preview of the display, and the keyboard popup takes typing from the computer keyboard (in REAPER, enable Send all keyboard input to plug-in in the FX window).", "Right-click an empty part of the panel for RESET SCALE: it redraws the window at the screen's current scale (after a Mac wakes, or a move to another screen).", "The saturator settles faster and cleaner after silence and uses less CPU while idle. New factory presets."]),
    ("v0.1.0", &[
    "First release: seven bands in two sets (SUM + SIDE, or MID + SIDE), with HPF / LPF up to 48 dB/oct, shelves, bells, notch, band-pass and all-pass.",
    "A saturator per band with four stages, ASYM and a drawn curve, and dynamics per band (downward, upward or both) with an external sidechain.",
    "TILT, GAIN MATCH, B.SOLO, GR DELTA, A | B scenes and presets, and a spectrum viewport with RMS / SLOW / MED / FAST speeds.",
    "A help overlay: click ? at the end of the preset bar, then point at any control for a short description of it.",
    "Preferences: a sans-serif mode for the UI font (FONT MONO | SANS) with its own face for the numbers, and a STARTUP SCALE every new instance opens at. Shift + click on the logo rolls a random colour scheme and font."])];

impl<'a> Gui<'a> {
    /// Push the active scheme's colours into the canvas.
    fn apply_pal(&mut self) {
        let a = self.app.scheme_cols(self.pal, self.light);
        self.cv.bk = [a[0], a[1], a[2]];
        self.cv.fg = [a[3], a[4], a[5]];
        self.cv.ac = [a[6], a[7], a[8]];
    }

    /// Signal-flow diagram at the top of the About tab: IN > SETS > BANDS > TILT > GAIN > MIX > OUT. Dots move along the path;
    /// their size follows the live output level.
    fn draw_flow_at(&mut self, r: Rect, byp: bool) {
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let prev = self.kit.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let lvf = |v: f32| ((8.6858896 * v.max(1e-7).ln() + 48.0) / 48.0).clamp(0.0, 1.0);
        let lo = lvf(self.ovl.max(self.ovr));
        let sig = lo > 0.01;
        let any = |f: &dyn Fn(usize) -> bool| (0..2 * NB).any(|i| f(bbase(i / NB, i % NB)));
        let bands = any(&|o| self.sget(o + ON) > 0.5);
        let dynm = any(&|o| self.sget(o + ON) > 0.5 && self.sget(o + DYN_ON) > 0.5);
        let sat = any(&|o| self.sget(o + ON) > 0.5 && self.sget(o + SAT_ON) > 0.5);
        let tilt = self.sget(TILT[0]).abs() > 0.05 || self.sget(TILT[1]).abs() > 0.05;
        let gain = self.sget(SET_GAIN[0]).abs() > 0.05 || self.sget(SET_GAIN[1]).abs() > 0.05;
        let mixed = self.sget(OUT_MIX) < 99.5;
        let names = ["IN", "SETS", "EQ", "DYN", "SAT", "TILT", "GAIN", "MIX", "OUT"];
        let bw = [24.0, 36.0, 26.0, 30.0, 30.0, 34.0, 36.0, 30.0, 30.0];
        let lit = [false, false, bands, dynm, sat, tilt, gain, mixed, false];
        let n = names.len();
        let gap = (w - 24.0 - bw.iter().sum::<f32>()) / (n - 1) as f32;
        let (cy, bh) = (y + 50.0, 22.0);
        let mut bx = [0.0f32; 9];
        let mut cx = x + 12.0;
        for i in 0..n {
            bx[i] = cx;
            cx += bw[i] + gap;
        }
        let phase = ((self.kit.now * 26.0) as f32) % 6.0;
        let dot = |c: &Canvas, px: f32, py: f32| {
            if sig {
                let s = (1.0 + lo * 2.99).floor();
                c.fill((px - s * 0.5).floor(), (py - s * 0.5).floor() + 0.5, s, s);
            }
        };
        self.setc(false);
        for i in 0..n - 1 {
            let (g0, g1) = (bx[i] + bw[i], bx[i + 1]);
            self.cv.fill(g0, cy, g1 - g0 - 3.0, 1.0);
            self.cv.tri((g1 - 4.0, cy - 3.0), (g1 - 4.0, cy + 4.0), (g1, cy + 0.5));
            let mut px = g0 + phase;
            while px < g1 - 4.0 {
                dot(&self.cv, px, cy);
                px += 6.0;
            }
        }
        for i in 0..n {
            let (bxl, byt) = (bx[i], cy - bh * 0.5 + 0.5);
            self.setc(false);
            if lit[i] {
                self.cv.fill(bxl, byt, bw[i], bh);
                self.cv.setbg();
            } else {
                self.cv.fill(bxl + 1.0, byt + 1.0, bw[i] - 2.0, bh - 2.0); // clear the line under the box
                self.cv.setbg();
                self.cv.fill(bxl + 1.0, byt + 1.0, bw[i] - 2.0, bh - 2.0);
                self.setc(false);
                self.cv.boxr(bxl, byt, bw[i], bh);
            }
            self.cv.textc(bxl, byt + 7.0, bw[i], names[i]);
            self.setc(false);
        }
        self.set_dk(prev);
        self.cv.text(x + 6.0, y + h - 15.0, if sig { "DOT SIZE = LEVEL" } else { "PLAY AUDIO TO SEE THE FLOW" });
        let _ = byp;
    }
}

impl<'a> AppearanceUi<'a> for Gui<'a> {
    fn app(&mut self) -> &mut AppState {
        &mut self.s.app
    }
    fn app_ref(&self) -> &AppState {
        &self.s.app
    }
    fn pal(&self) -> usize {
        self.s.pal
    }
    fn light(&self) -> bool {
        self.s.light
    }
    fn face(&self) -> usize {
        self.s.face
    }
    fn commit_scheme(&mut self, pal: usize, encoded: String) {
        self.s.pal = pal;
        self.env.params.palette_v2.store(pal as i32, Ordering::Relaxed);
        // a user theme is also stored in the project, so it survives a machine without the themes file
        *self.env.params.custom_theme.lock() = encoded;
        self.apply_pal();
    }
    fn commit_light(&mut self, light: bool) {
        self.s.light = light;
        self.env.params.light.store(light, Ordering::Relaxed);
        self.apply_pal();
    }
    // the Preferences switch that other plug-ins use for the spectrum fill is SatEQ's op mode: SUM + SIDE or MID + SIDE
    fn fft_solid(&self) -> Option<bool> {
        Some(self.env.params.mid_side.load(Ordering::Relaxed))
    }
    fn commit_fft_solid(&mut self, mid: bool) {
        self.env.params.mid_side.store(mid, Ordering::Relaxed);
    }
    fn fill_label(&self) -> &'static str {
        "EQ OP MODE"
    }
    fn fill_choices(&self) -> [&'static str; 2] {
        ["SUM", "MID"]
    }
    fn plugin_key(&self) -> &'static str {
        "sateq"
    }
    fn presets_dir(&self) -> Option<std::path::PathBuf> {
        crate::presets::user_dir()
    }
    fn commit_face(&mut self, face: usize) {
        self.s.face = face;
        self.env.params.font.store(face as i32, Ordering::Relaxed);
        self.cv.set_face(face);
    }
    fn about_paras(&self) -> &'static [&'static [&'static str]] {
        ABOUT_TEXT
    }
    fn about_misc(&self) -> &'static [&'static str] {
        ABOUT_MISC
    }
    fn changelog(&self) -> &'static [(&'static str, &'static [&'static str])] {
        CHANGELOG
    }
    fn manual_pdf(&self) -> Option<(&'static str, &'static [u8])> {
        // the file must exist for the crate's current version (docs/manual/tools/build.py), or the plug-in does not compile
        Some((
            concat!("SatEQ-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/manual/SatEQ/SatEQ-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf")),
        ))
    }
    fn draw_flow(&mut self, r: Rect, byp: bool) {
        self.draw_flow_at(r, byp);
    }
    fn about_scroll_drag_start(&mut self) {}
}

impl<'a> Deref for Gui<'a> {
    type Target = State;
    fn deref(&self) -> &State {
        self.s
    }
}
impl<'a> DerefMut for Gui<'a> {
    fn deref_mut(&mut self) -> &mut State {
        self.s
    }
}

impl<'a> Widgets<'a> for Gui<'a> {
    fn kit(&mut self) -> &mut Kit {
        &mut self.s.kit
    }
    fn kit_ref(&self) -> &Kit {
        &self.s.kit
    }
    fn cv(&mut self) -> &mut Canvas<'a> {
        &mut self.cv
    }
    fn param_ptr(&self, n: usize) -> Option<ParamPtr> {
        self.env.params.ptr(n)
    }
    fn host(&self) -> &dyn GuiContext {
        self.env.setter.raw_context
    }
    fn fmt(&self, n: usize, v: f32) -> String {
        fmt_slot(n, v)
    }
}

fn hz(v: f32) -> String {
    if v >= 10000.0 {
        format!("{:.0}kHz", v * 0.001)
    } else if v >= 1000.0 {
        format!("{:.2}kHz", v * 0.001)
    } else {
        format!("{:.0}Hz", v)
    }
}

fn fmt_slot(n: usize, v: f32) -> String {
    match n {
        OUT_GAIN | 5 | 6 => return format!("{:+.1}dB", v),
        8 | 9 => return if v.abs() < 0.05 { "0.0dB".into() } else { format!("{:+.1}dB", v) },
        10 | 11 => return hz(v),
        OUT_MIX => return format!("{:.0}%", v),
        _ => {}
    }
    if n >= 14 {
        return match (n - 14) % 24 {
            FREQ => hz(v),
            Q => format!("{:.2}", v),
            GAIN => {
                if v.abs() < 0.05 {
                    "0.0dB".into()
                } else {
                    format!("{:+.1}dB", v)
                }
            }
            DRIVE => format!("{:.0}%", v),
            BIAS => format!("{:+.0}%", v),
            AMOUNT => format!("{:.1}dB", v),
            WET => format!("{:.0}%", v),
            THRES => format!("{:.1}dB", v),
            RATIO => format!("{:.1}:1", v),
            ATK => if v < 10.0 { format!("{:.1}ms", v) } else { format!("{:.0}ms", v) },
            REL => format!("{:.0}ms", v),
            RANGE => format!("{:.1}dB", v),
            SLOPE => ["6dB", "12dB", "24dB", "48dB"][(v + 0.5).floor().clamp(0.0, 3.0) as usize].to_string(),
            KEYQ => {
                if v.abs() < 0.025 {
                    "LINK".into()
                } else {
                    format!("x{:.2}", 2f32.powf(v))
                }
            }
            _ => format!("{:.0}", v),
        };
    }
    format!("{:.1}", v)
}

impl<'a> Gui<'a> {
    fn sel_set(&self) -> usize {
        (self.env.params.sel_set.load(Ordering::Relaxed).clamp(0, 1)) as usize
    }
    fn sel_band(&self) -> usize {
        (self.env.params.sel_band.load(Ordering::Relaxed).clamp(0, NB as i32 - 1)) as usize
    }
    fn mid_side(&self) -> bool {
        self.env.params.mid_side.load(Ordering::Relaxed)
    }
    fn set_name(&self, s: usize) -> &'static str {
        match (s, self.mid_side()) {
            (0, false) => "SUM",
            (0, true) => "MID",
            _ => "SIDE",
        }
    }

    /// Level in dB of band `b`'s own filter at its corner frequency (for a cut: where its node sits on the curve).
    fn cut_db_at_corner(&self, s: usize, b: usize) -> f32 {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        let o = bbase(s, b);
        let f = (self.sget(o + FREQ) as f64).clamp(10.0, sr * 0.45);
        let slope = (self.sget(o + SLOPE) + 0.5).floor().clamp(0.0, 3.0) as u8;
        let (c, n) = chain_coefs(self.kind_of(s, b) as u8, f, 0.0, (self.sget(o + Q) as f64).clamp(0.1, 18.0), 100.0, slope, sr);
        let w = 2.0 * std::f64::consts::PI * f / sr;
        c[..n].iter().map(|c| mag_db(c, w)).sum::<f64>() as f32
    }

    fn kind_of(&self, s: usize, b: usize) -> i32 {
        (self.sget(bbase(s, b) + TYPE) + 0.5).floor() as i32
    }

    /// The filter of band `b` of set `s` as (coefficients, on, y-gain-applies), from the values the editor shows.
    fn filters(&self, s: usize) -> Vec<(Coef, bool, bool)> {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        let mut v = Vec::new();
        for b in 0..NB {
            let o = bbase(s, b);
            let kind = self.kind_of(s, b);
            let dynv = if self.dyn_live(s, b) { self.dyn_disp[s * NB + b] as f64 } else { 0.0 };
            let (c, n) = chain_coefs(
                kind as u8,
                (self.sget(o + FREQ) as f64).clamp(10.0, sr * 0.45),
                self.sget(o + GAIN) as f64 + dynv,
                (self.sget(o + Q) as f64).clamp(0.1, 18.0),
                self.sget(o + WET) as f64,
                (self.sget(o + SLOPE) + 0.5).floor() as u8,
                sr,
            );
            let on = self.sget(o + ON) > 0.5;
            for st in &c[..n] {
                v.push((*st, on, has_gain(kind)));
            }
        }
        let t = self.sget(TILT[s]) as f64;
        if t != 0.0 {
            for c in tilt_coefs(t, self.sget(PIVOT[s]) as f64, sr) {
                v.push((c, true, false));
            }
        }
        v
    }

    /// The band has its dynamics on (they only exist on bells and shelves).
    fn dyn_live(&self, s: usize, b: usize) -> bool {
        self.sget(bbase(s, b) + DYN_ON) > 0.5 && has_gain(self.kind_of(s, b))
    }

    /// Ask the host for `scale` x the base window size (aspect locked).
    fn request_scale(&mut self, scale: f32) {
        let sc = scale.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        if (sc - self.cur_scale()).abs() > 0.001 {
            self.env.params.editor_state.set_requested_size(((super::W * sc).round() as u32, (super::H * sc).round() as u32));
        }
    }

    /// RESET SCALE (right-click on the bare panel): ask the host for the current size again, even unchanged, so the window
    /// and its pixel buffer are rebuilt at the screen's current backing scale (after a Mac wakes, or a move between screens).
    fn reset_scale(&mut self) {
        let sz = self.env.params.editor_state.size();
        self.env.params.editor_state.set_requested_size(sz);
    }

    fn cur_scale(&self) -> f32 {
        self.env.params.editor_state.size().0 as f32 / super::W
    }

    fn open_size_menu(&mut self, x: f32, y: f32) {
        let items = SIZES.iter().enumerate().map(|(i, v)| MItem::pick(format!("{:.0}%", v * 100.0), i as i32)).collect();
        let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
        self.menu = Some(Menu { kind: MenuKind::Size, x, y, items, checked: cur as i32, scroll: 0 });
    }

    /// Bottom-right grip: drag = aspect-locked resize in 25 % steps, right-click = size menu.
    fn resize_grip(&mut self) {
        let (gx, gy, gw, gh) = (super::W - 10.0, super::H - 10.0, 10.0, 10.0);
        let hv = self.hit(gx, gy, gw, gh);
        if hv && self.kit.press && self.kit.act == 0 {
            self.resizing = true;
            self.resize_off = (self.win_pt.0 - self.ptr_pt.0, self.win_pt.1 - self.ptr_pt.1);
            self.kit.press = false;
        }
        if hv && self.kit.rpress {
            self.open_size_menu(gx - 40.0, gy - 90.0);
            self.kit.rpress = false;
        }
        if self.resizing {
            if self.kit.down {
                // absolute target (pointer + fixed corner offset); a new request only once the host window caught up with the last
                let (cw, _) = self.env.params.editor_state.size();
                if (self.win_pt.0 - cw as f32).abs() < 1.5 {
                    let w = (self.ptr_pt.0 + self.resize_off.0) / super::W;
                    let h = (self.ptr_pt.1 + self.resize_off.1) / super::H;
                    self.request_scale((w.min(h) * 4.0).round() / 4.0);
                }
            } else {
                self.resizing = false;
            }
        }
        self.set_dk(1.0);
        self.setc(self.resizing);
        for o in [3.0, 6.0, 9.0] {
            self.cv.line(super::W - 1.0, super::H - 1.0 - o, super::W - 1.0 - o, super::H - 1.0);
        }
        self.setc(false);
    }

    fn reset_band(&mut self, s: usize, b: usize) {
        let o = bbase(s, b);
        for f in 0..FIELDS {
            let d = self.kit.meta[o + f].def;
            self.click_set(o + f, d);
        }
        self.set_band_curve(s * NB + b, vec![(-1.0, -1.0), (1.0, 1.0)]);
    }

    fn select(&mut self, s: usize, b: usize) {
        self.curve_edit = false;
        self.env.params.sel_set.store(s as i32, Ordering::Relaxed);
        self.env.params.sel_band.store(b as i32, Ordering::Relaxed);
        // an active band solo moves with the selection
        if self.sget(SOLO) > 0.5 {
            self.click_set(SOLO, (s * NB + b + 1) as f32);
        }
        if self.sget(GR_DELTA) > 0.5 {
            self.click_set(GR_DELTA, (s * NB + b + 1) as f32);
        }
    }

    // ------------------------------------------------------------------ viewport
    fn draw_spectrum(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !self.view_on {
            // viewport visualisation off: just the frame (the audio thread stops feeding the tap)
            self.setc(false);
            self.cv.boxr(x, y, w, h);
            return;
        }
        let sh = self.env.shared;
        sh.spec_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        let speed = self.speed;
        for sp in [&mut self.s.spec, &mut self.s.spec_dry, &mut self.s.spec_s, &mut self.s.spec_sd] {
            sp.speed = speed;
        }
        let now = self.kit.now;
        let sr = sh.sample_rate.load(Ordering::Relaxed);
        // the edited channel (SUM / MID = set 1, SIDE = set 2) is the line and the gain-difference shade; the other one is
        // hatched behind it when the preference is on
        let side = self.sel_set() == 1;
        let other_on = self.env.params.spec_other.load(Ordering::Relaxed);
        let n = (w - 2.0) as usize;
        let (co, cd, cx) = {
            let st = &mut *self.s;
            let (ta, td, tx) = if side { (&sh.tap_s_out, &sh.tap_s_dry, &sh.tap_out) } else { (&sh.tap_out, &sh.tap_dry, &sh.tap_s_out) };
            let (sa, sd, sx) = if side { (&mut st.spec_s, &mut st.spec_sd, &mut st.spec) } else { (&mut st.spec, &mut st.spec_dry, &mut st.spec_s) };
            sa.update(now, ta.w.load(Ordering::Acquire), |i| ta.get(i));
            sd.update(now, td.w.load(Ordering::Acquire), |i| td.get(i));
            let cx = if other_on {
                sx.update(now, tx.w.load(Ordering::Acquire), |i| tx.get(i));
                Some(sx.columns(n, sr))
            } else {
                None
            };
            (sa.columns(n, sr), sd.columns(n, sr), cx)
        };
        let diff_on = self.env.params.spec_diff.load(Ordering::Relaxed);
        let hh = |v: f32| (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 2.0)).floor();
        let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
        // with the other channel hatched underneath the edited one is always a stroke (a solid fill would hide the hatch)
        let solid = false; // no fill switch any more (Preferences carries the op mode instead)
        let _ = &cx;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        if let Some(cx) = &cx {
            // the other channel: every third column, dim, under everything else
            let prev_dk = self.kit.dk;
            self.set_dk(prev_dk * 0.5);
            self.setc(false);
            for i in (0..n).step_by(3) {
                let ho = hh(cx[i]);
                if ho > 0.0 {
                    self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - ho, 1.0, ho);
                }
            }
            self.set_dk(prev_dk);
        }
        let mut prev: Option<f32> = None;
        for i in 0..n {
            let (ho, hd) = (hh(co[i]), hh(cd[i]));
            let (lo, hi) = (ho.min(hd), ho.max(hd));
            self.setc(false);
            if solid && lo > 0.0 {
                self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - lo, 1.0, lo);
            }
            if hi > lo && diff_on {
                // between output and the aligned input: accent = the EQ took it away, inverted accent = the output is louder
                if hd > ho {
                    self.setc(true);
                } else {
                    self.cv.setrgb(inv);
                }
                self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - hi, 1.0, hi - lo);
            }
            if !solid {
                self.setc(false);
                let (a, b) = match prev {
                    Some(p) => (p.min(ho), p.max(ho)),
                    None => (ho, ho),
                };
                self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - b, 1.0, (b - a).max(1.0));
            }
            prev = Some(ho);
        }
        self.setc(false);
    }

    fn curve_line(&mut self, filt: &[(Coef, bool, bool)], x0: f32, pw: f32, gy: &dyn Fn(f32) -> f32, thick: bool) {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        let wk = |f: f32| 2.0 * std::f64::consts::PI * (f as f64).min(sr * 0.49) / sr;
        let n = pw as i32;
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=n {
            let px = x0 + i as f32 * pw / n as f32;
            let f = x_to_freq(px, x0, pw);
            let db: f64 = filt.iter().filter(|c| c.1).map(|c| mag_db(&c.0, wk(f))).sum();
            let p = (px, gy(db as f32));
            if let Some(l) = last {
                self.cv.line(l.0, l.1, p.0, p.1);
                if thick {
                    self.cv.line(l.0, l.1 + 1.0, p.0, p.1 + 1.0);
                }
            }
            last = Some(p);
        }
    }

    /// Three small square toggles in the viewport's top right: underlay (the other channel, hatched), gain-difference shading,
    /// node tooltip. Called once to take clicks (before the nodes see the press) and once to draw on top.
    fn view_icons(&mut self, x: f32, y: f32, w: f32, draw: bool) {
        let ps = [self.env.params.spec_other.clone(), self.env.params.spec_diff.clone(), self.env.params.spec_tip.clone()];
        let prev = self.kit.dk;
        for (i, p) in ps.iter().enumerate() {
            let (ix, iy) = (x + w - 4.0 - 12.0 * (3 - i) as f32, y + 4.0);
            let hv = self.hit(ix, iy, 10.0, 10.0);
            let on = p.load(Ordering::Relaxed);
            if !draw {
                if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                    p.store(!on, Ordering::Relaxed);
                    self.kit.press = false;
                }
                continue;
            }
            self.cv.setbg();
            self.cv.fill(ix, iy, 10.0, 10.0);
            self.set_dk(prev * if on || hv { 1.0 } else { 0.4 });
            self.setc(false);
            self.cv.boxr(ix, iy, 10.0, 10.0);
            match i {
                0 => {
                    for (k, hgt) in [(3.0f32, 5.0f32), (5.0, 3.0), (7.0, 4.0)] {
                        self.cv.fill(ix + k, iy + 9.0 - hgt, 1.0, hgt - 1.0);
                    }
                }
                1 => self.cv.tri((ix + 2.0, iy + 8.0), (ix + 8.0, iy + 8.0), (ix + 2.0, iy + 2.0)),
                _ => {
                    for (k, lw) in [(2.0f32, 6.0f32), (4.0, 4.0), (6.0, 6.0)] {
                        self.cv.fill(ix + 2.0, iy + k, lw, 1.0);
                    }
                }
            }
            self.set_dk(prev);
        }
        self.setc(false);
    }

    /// Spectrum, the two response curves (the edited set bright) and the draggable band nodes of the edited set.
    fn draw_eq(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.draw_spectrum(x, y, w, h);
        self.view_icons(x, y, w, false);
        let (x0, pw) = (x + 1.0, w - 2.0);
        let (cy, span) = (y + (h * 0.5).floor(), h * 0.5 - 8.0);
        let gy = move |db: f32| cy - (db / 18.0).clamp(-1.0, 1.0) * span;
        // grid: 0 dB and +-12 dB dotted at 20 %, legends for them on the left and the frequency range along the bottom
        let prev_dk = self.kit.dk;
        self.set_dk(prev_dk * 0.2);
        self.setc(false);
        for db in [12.0f32, 0.0, -12.0] {
            let mut xx = x0;
            while xx < x0 + pw {
                self.cv.fill(xx, gy(db), 2.0, 1.0);
                xx += 5.0;
            }
        }
        self.set_dk(prev_dk * 0.5);
        self.setc(false);
        self.cv.set_font(1);
        for (db, l) in [(12.0f32, "+12"), (0.0, "0"), (-12.0, "-12")] {
            self.cv.text_n(x0 + 3.0, gy(db) - 10.0, l);
        }
        for (f, l) in [(20.0f32, "20"), (50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k"), (20000.0, "20k")] {
            let tw = self.cv.text_w_n(l);
            let lx = (freq_to_x(f, x0, pw) - tw * 0.5).clamp(x0 + 2.0, x0 + pw - tw - 2.0);
            self.cv.text_n(lx, y + h - 11.0, l);
        }
        self.set_dk(prev_dk);
        let ss = self.sel_set();
        // the edited band's frequency: a white dashed vertical line behind everything else
        {
            let o = bbase(ss, self.sel_band());
            if self.sget(o + ON) > 0.5 {
                let vx = freq_to_x(self.sget(o + FREQ), x0, pw).floor();
                self.setc(false);
                let mut yy = y + 1.0;
                while yy < y + h - 1.0 {
                    self.cv.fill(vx, yy, 1.0, 2.0);
                    yy += 4.0;
                }
            }
        }
        // the tilt's pivot: a dashed vertical line in the accent while the tilt is engaged
        if self.sget(TILT[ss]).abs() >= 0.05 {
            let vx = freq_to_x(self.sget(PIVOT[ss]), x0, pw).floor();
            self.setc(true);
            let mut yy = y + 1.0;
            while yy < y + h - 1.0 {
                self.cv.fill(vx, yy, 1.0, 2.0);
                yy += 4.0;
            }
            self.setc(false);
        }
        // the other set, dim
        let other = self.filters(1 - ss);
        if other.iter().any(|c| c.1) {
            self.set_dk(prev_dk * 0.4);
            self.setc(false);
            self.curve_line(&other, x0, pw, &gy, false);
            self.set_dk(prev_dk);
        }
        let mine = self.filters(ss);
        self.setc(true);
        self.curve_line(&mine, x0, pw, &gy, true);
        // nodes
        let sb = self.sel_band();
        let mut pos = [(0.0f32, 0.0f32); NB];
        for b in 0..NB {
            let o = bbase(ss, b);
            let kind = self.kind_of(ss, b);
            let g = if has_gain(kind) {
                gy(self.sget(o + GAIN))
            } else if kind <= 1 {
                // a cut node sits on its curve (its level at the corner follows the slope and Q)
                gy(self.cut_db_at_corner(ss, b)).clamp(y + 2.0, y + h - 4.0)
            } else {
                cy
            };
            pos[b] = (freq_to_x(self.sget(o + FREQ), x0, pw), g);
        }
        let hv = self.hit(x, y, w, h);
        let mut best: Option<usize> = None;
        let mut bd = 14.0f32 * 14.0;
        for b in 0..NB {
            if self.sget(bbase(ss, b) + ON) < 0.5 && b != sb {
                continue;
            }
            let d2 = (self.kit.mx - pos[b].0).powi(2) + (self.kit.my - pos[b].1).powi(2);
            if d2 < bd {
                bd = d2;
                best = Some(b);
            }
        }
        if hv && self.kit.wheel != 0 {
            if let Some(b) = best {
                self.wheel_adj(bbase(ss, b) + Q);
            }
        }
        // Q bracket of the selected band: drag a bracket sideways, closed = max Q, open = min Q
        let (qmin, qmax) = (self.kit.meta[bbase(ss, sb) + Q].min, self.kit.meta[bbase(ss, sb) + Q].max);
        let qd = |q: f32| 9.0 + BR_SPAN * ((qmax / q.clamp(qmin, qmax)).ln() / (qmax / qmin).ln());
        let sel_on = self.sget(bbase(ss, sb) + ON) > 0.5;
        if hv && sel_on && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let d = qd(self.sget(bbase(ss, sb) + Q));
            let vis = |bx: f32| bx >= x0 && bx <= x0 + pw - 1.0;
            let near = (self.kit.my - pos[sb].1).abs() <= 10.0 && ((vis(pos[sb].0 - d) && (self.kit.mx - (pos[sb].0 - d)).abs() <= 5.0) || (vis(pos[sb].0 + d) && (self.kit.mx - (pos[sb].0 + d)).abs() <= 5.0));
            if near {
                self.kit.act = ACT_QBR;
                self.kit.press = false;
            }
        }
        if self.kit.act == ACT_QBR && self.kit.down {
            let o = bbase(ss, sb);
            let t = ((self.kit.mx - pos[sb].0).abs() - 9.0) / BR_SPAN;
            let q = qmax * (qmin / qmax).powf(t.clamp(0.0, 1.0));
            self.setv(o + Q, q);
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            if let Some(b) = best {
                self.select(ss, b);
                if self.dbl(9140 + b as i32) {
                    self.reset_band(ss, b);
                } else {
                    if self.sget(bbase(ss, b) + ON) < 0.5 {
                        self.click_set(bbase(ss, b) + ON, 1.0);
                    }
                    self.kit.act = ACT_NODE + b as i32;
                    self.sl_y0 = self.kit.my;
                    self.sl_s0 = (self.sget(bbase(ss, b) + SLOPE) + 0.5).floor() as i32;
                    self.wet0 = self.sget(bbase(ss, b) + WET);
                }
                self.kit.press = false;
            }
        }
        if self.kit.act >= ACT_NODE && self.kit.act < ACT_NODE + NB as i32 && self.kit.down {
            let b = (self.kit.act - ACT_NODE) as usize;
            let o = bbase(ss, b);
            let f = x_to_freq(self.kit.mx, x0, pw);
            self.setv(o + FREQ, f);
            let kind = self.kind_of(ss, b);
            if has_gain(kind) {
                let g = ((cy - self.kit.my) / span * 18.0).clamp(-18.0, 18.0);
                self.setv(o + GAIN, g);
            } else if kind <= 1 {
                // a cut has no gain: the vertical drag steps the slope (6 / 12 / 24 / 48 dB/oct), up = steeper
                let steps = ((self.sl_y0 - self.kit.my) / SLOPE_STEP_PX).round() as i32;
                self.setv(o + SLOPE, (self.sl_s0 + steps).clamp(0, 3) as f32);
            } else {
                // all-pass, band-pass and notch sit on the zero line: the vertical drag blends the filter in (WET)
                self.setv(o + WET, (self.wet0 + (self.sl_y0 - self.kit.my) * 0.7).clamp(0.0, 100.0));
            }
        }
        // the tilt's pivot: the dashed line takes a horizontal drag when no node is in the way
        let tilt_on = self.sget(TILT[ss]).abs() >= 0.05;
        if tilt_on && hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let vx = freq_to_x(self.sget(PIVOT[ss]), x0, pw);
            if (self.kit.mx - vx).abs() <= 3.0 {
                self.kit.act = ACT_PIVOT;
                self.kit.press = false;
            }
        }
        if self.kit.act == ACT_PIVOT && self.kit.down {
            let f = x_to_freq(self.kit.mx, x0, pw);
            self.setv(PIVOT[ss], f);
        }
        // a press on the response curve away from any node: the nearest band of 2-6 that is off (by frequency) switches on,
        // jumps to the pointer and is dragged from there
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() && self.kit.mx >= x0 && self.kit.mx <= x0 + pw {
            let f = x_to_freq(self.kit.mx, x0, pw);
            if (self.kit.my - gy(curve_db_at(&mine, f, self.env.shared.sample_rate.load(Ordering::Relaxed) as f64))).abs() <= CURVE_GRAB_PX {
                if let Some(b) = nearest_free_band(f, |b| self.sget(bbase(ss, b) + ON) > 0.5, |b| self.sget(bbase(ss, b) + FREQ)) {
                    let o = bbase(ss, b);
                    self.select(ss, b);
                    self.click_set(o + ON, 1.0);
                    self.setv(o + FREQ, f);
                    if has_gain(self.kind_of(ss, b)) {
                        self.setv(o + GAIN, ((cy - self.kit.my) / span * 18.0).clamp(-18.0, 18.0));
                    }
                    self.kit.act = ACT_NODE + b as i32;
                    self.sl_y0 = self.kit.my;
                    self.sl_s0 = (self.sget(o + SLOPE) + 0.5).floor() as i32;
                    self.wet0 = self.sget(o + WET);
                    self.kit.press = false;
                }
            }
        }
        // dynamics: a marker at each band's current gain, joined to its node (accent = cut, inverse accent = lift)
        let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
        for b in 0..NB {
            let o = bbase(ss, b);
            if !self.dyn_live(ss, b) || self.sget(o + ON) < 0.5 {
                continue;
            }
            let d = self.dyn_disp[ss * NB + b];
            if d.abs() < 0.05 {
                continue;
            }
            let ay = gy(self.sget(o + GAIN) + d).clamp(y + 2.0, y + h - 4.0);
            let (px, py) = pos[b];
            if d < 0.0 {
                self.setc(true);
            } else {
                self.cv.setrgb(inv);
            }
            let (t, bm) = (py.min(ay).floor(), py.max(ay).floor());
            self.cv.fill(px.floor(), t, 1.0, (bm - t).max(1.0));
            self.cv.fill(px.floor() - 3.0, ay.floor(), 7.0, 2.0);
        }
        for b in 0..NB {
            let on = self.sget(bbase(ss, b) + ON) > 0.5;
            if !on && b != sb {
                // a band that is off has no point in the viewport (the band row switches it on again), except the edited one
                continue;
            }
            let (px, py) = pos[b];
            let bw = 12.0;
            let sel = b == sb;
            let (nx, ny) = (px.floor() - 6.0, py.floor() - 6.0);
            // the edited band is an accent plate with UI-colour text, every other node white with background text
            self.cv.setbg();
            self.cv.fill(nx, ny, bw, bw);
            self.setc(sel && on);
            if on {
                self.cv.fill(nx, ny, bw, bw);
                if sel {
                    self.setc(false);
                } else {
                    self.cv.setbg();
                }
            } else {
                // the edited band while it is off: a black node, outlined
                self.setc(false);
                self.cv.boxr(nx, ny, bw, bw);
            }
            self.cv.set_font(1);
            self.cv.textc_n(nx, py.floor() - 4.0, bw, &format!("{}", b + 1));
        }
        self.setc(false);
        if sel_on {
            let o = bbase(ss, sb);
            let (px, py) = pos[sb];
            let q = self.sget(o + Q);
            let d = qd(q);
            self.setc(self.kit.act == ACT_QBR);
            // a bracket is clipped to the viewport: one that would fall outside is not drawn (nor grabbable)
            let (top, bot) = ((py.floor() - 8.0).max(y + 1.0), (py.floor() + 9.0).min(y + h - 1.0));
            for (sx, dir) in [(px - d, 1.0f32), (px + d, -1.0f32)] {
                let sx = sx.floor();
                if sx < x0 || sx > x0 + pw - 1.0 {
                    continue;
                }
                let tx0 = sx.min(sx + 3.0 * dir).max(x0);
                let tw0 = (4.0f32).min(x0 + pw - tx0);
                self.cv.fill(if dir > 0.0 { sx } else { sx - 1.0 }, top, 2.0, bot - top);
                if py.floor() - 8.0 >= y + 1.0 {
                    self.cv.fill(tx0, top, tw0, 2.0);
                }
                if py.floor() + 8.0 <= y + h - 2.0 {
                    self.cv.fill(tx0, bot - 2.0, tw0, 2.0);
                }
            }
            // tooltip: note, frequency, Q, gain on a translucent plate beside the right bracket
            if self.env.params.spec_tip.load(Ordering::Relaxed) {
            let f = self.sget(o + FREQ);
            let note = (12.0 * (f / 440.0).log2() + 69.0).round() as i32;
            let nn = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][note.rem_euclid(12) as usize];
            let g = match self.kind_of(ss, sb) {
                2..=4 => format!("dB {:+.2}", self.sget(o + GAIN)),
                0 | 1 => format!("{} /oct", fmt_slot(o + SLOPE, self.sget(o + SLOPE))),
                _ => format!("WET {:.0}%", self.sget(o + WET)),
            };
            let mut lines = vec![format!("{}{} {}", nn, note.div_euclid(12) - 1, hz(f)), format!("Q {:.2}", q), g];
            if self.dyn_live(ss, sb) {
                lines.push(format!("DYN {:+.1}dB", self.dyn_rd[ss * NB + sb])); // the 5 Hz readout copy: legible while it moves
            }
            self.cv.set_font(1);
            let tw = lines.iter().map(|l| self.cv.text_w_n(l)).fold(0.0, f32::max) + 8.0;
            let mut tx = px + d + 8.0;
            if tx + tw > x + w - 2.0 {
                tx = px - d - 8.0 - tw;
            }
            let th = 5.0 + 11.0 * lines.len() as f32;
            let ty = (py - th - 2.0).clamp(y + 2.0, y + h - th - 2.0);
            self.cv.fill_bg_alpha(tx, ty, tw, th, 0.7);
            self.setc(false);
            for (i, l) in lines.iter().enumerate() {
                self.cv.text_n(tx + 4.0, ty + 3.0 + 11.0 * i as f32, l);
            }
            }
        }
        self.view_icons(x, y, w, true);
        self.setc(false);
        self.cv.set_font(1);
        let mut line = format!("{}", self.set_name(ss));
        if self.sget(SOLO) > 0.5 {
            line = format!("{}  B{} SOLO", line, (self.sget(SOLO) as usize - 1) % NB + 1);
        }
        if self.sget(bbase(ss, sb) + SAT_ON) > 0.5 {
            line = format!("{}  B{} {}", line, sb + 1, STAGE_NAMES[((self.sget(bbase(ss, sb) + STAGE) + 0.5).floor() as usize).min(3)]);
        }
        self.cv.text(x + 3.0, y + 2.0, &line);
    }

    // ------------------------------------------------------------------ header pieces
    /// plug-in icon: click = next colour scheme, double click = light / dark, right click = scheme dropdown
    fn logo(&mut self, x: f32, y: f32) {
        let hv = self.hit(x, y, 20.0, 20.0);
        if hv && self.kit.shift && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            // shift + click: the dice, a random colour scheme and font
            self.roll_dice();
            self.logo_pend = -1.0;
            self.kit.press = false;
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            // single click = next scheme (after the double-click window), double click = light / dark
            if self.logo_pend >= 0.0 && self.kit.now - self.logo_pend < 0.3 {
                self.logo_pend = -1.0;
                self.set_light(!self.light);
            } else {
                self.logo_pend = self.kit.now;
            }
            self.kit.press = false;
        }
        if self.logo_pend >= 0.0 && self.kit.now - self.logo_pend >= 0.3 {
            self.logo_pend = -1.0;
            let n = self.app.n_schemes();
            self.set_pal((self.pal + 1) % n);
        }
        if hv && self.kit.rpress && self.menu.is_none() {
            self.logo_pend = -1.0;
            let mut items = vec![MItem::pick(format!("MODE: {}", if self.light { "LIGHT" } else { "DARK" }), 1000)];
            items.push(MItem { label: String::new(), id: -1, kind: 2 });
            items.extend((0..self.app.n_schemes()).map(|i| MItem::pick(self.app.scheme_name(i), i as i32)));
            self.menu = Some(Menu { kind: MenuKind::Palette, x, y: y + 22.0, items, checked: self.pal as i32, scroll: 0 });
            self.kit.rpress = false;
        }
        self.setc(false);
        // hovering inverts the icon (a plate in the UI colour, or back to the outline in light mode): it is clickable
        // (the dice plate is always the filled one: a die face in the background colour)
        if self.light != hv || self.kit.shift {
            self.cv.fill(x, y, 20.0, 20.0);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, 20.0, 20.0);
            self.setc(false);
        }
        if self.kit.shift {
            self.cv.dice_art(x, y);
        } else {
            self.cv.logo_art(4, x, y);
        }
        self.setc(false);
    }

    fn out_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let rw = 8.0;
        let bw = w - rw - 2.0;
        let bh = ((h - 3.0) * 0.5).floor();
        let sh = self.env.shared;
        let pa = sh.opk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.opk[1].swap(0.0, Ordering::Relaxed);
        if sh.clip.swap(false, Ordering::Relaxed) {
            self.clip_lat = true;
        }
        if self.hit(x, y, w, h) && self.kit.press && self.kit.act == 0 {
            self.opk_max = 0.0;
            self.clip_lat = false;
            self.hl_l = 0.0;
            self.hl_r = 0.0;
            self.kit.press = false;
        }
        self.ovl = pa.max(self.ovl * 0.85);
        self.ovr = pb.max(self.ovr * 0.85);
        let now = self.kit.now;
        if pa >= self.hl_l {
            self.hl_l = pa;
            self.hl_l_t = now;
        } else if now - self.hl_l_t > 1.0 {
            self.hl_l *= 0.9;
        }
        if pb >= self.hl_r {
            self.hl_r = pb;
            self.hl_r_t = now;
        } else if now - self.hl_r_t > 1.0 {
            self.hl_r *= 0.9;
        }
        self.opk_max = self.opk_max.max(pa.max(pb));
        let lvf = |v: f32| ((8.6858896 * v.max(0.0000001).ln() + 48.0) / 48.0).clamp(0.0, 1.0);
        self.setc(false);
        self.cv.boxr(x, y, bw, h);
        self.cv.fill(x + 1.0, y + 1.0, ((bw - 2.0) * lvf(self.ovl)).floor(), bh);
        self.cv.fill(x + 1.0, y + 2.0 + bh, ((bw - 2.0) * lvf(self.ovr)).floor(), bh);
        if self.hl_l > 0.0001 {
            self.cv.fill(x + 1.0 + ((bw - 3.0) * lvf(self.hl_l)).floor(), y + 1.0, 1.0, bh);
        }
        if self.hl_r > 0.0001 {
            self.cv.fill(x + 1.0 + ((bw - 3.0) * lvf(self.hl_r)).floor(), y + 2.0 + bh, 1.0, bh);
        }
        if self.clip_lat {
            self.setc(true);
            self.cv.fill(x + bw + 2.0, y, rw, h);
        } else {
            self.setc(false);
            self.cv.boxr(x + bw + 2.0, y, rw, h);
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ selectors and menu
    fn menu_geom(&mut self) -> Option<(f32, f32, f32, f32, usize)> {
        self.cv.set_font(1);
        let m = self.menu.as_ref()?;
        let tw = m.items.iter().map(|i| self.cv.text_w(&i.label)).fold(0.0, f32::max);
        let rows = m.items.len().min(MENU_ROWS);
        let (mw, mh) = (tw + 26.0, MENU_ROW_H * rows as f32 + 2.0);
        Some((m.x.min(super::W - mw).max(0.0), m.y.min(super::H - mh).max(0.0), mw, mh, rows))
    }

    fn menu_frame(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let inside = self.hit(x, y, mw, mh);
        let row = ((self.kit.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        let mut chosen: Option<(MenuKind, i32)> = None;
        let mut close = false;
        let (wheel, press, rpress) = (self.kit.wheel, self.kit.press, self.kit.rpress);
        if let Some(m) = self.menu.as_mut() {
            if wheel != 0 && m.items.len() > rows {
                let max = m.items.len() - rows;
                m.scroll = (m.scroll as i32 - wheel).clamp(0, max as i32) as usize;
            }
            if press {
                if inside && row >= 0 && (row as usize) < rows {
                    if let Some(it) = m.items.get(m.scroll + row as usize) {
                        if it.kind == 0 {
                            chosen = Some((m.kind, it.id));
                        }
                    }
                }
                close = true;
            }
            if rpress {
                close = true;
            }
        }
        if close || chosen.is_some() {
            self.menu = None;
            if let Some((kind, id)) = chosen {
                match kind {
                    MenuKind::Type(n) | MenuKind::Shape(n) => self.click_set(n, id as f32),
                    MenuKind::Size => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
                    MenuKind::Panel => self.reset_scale(),
                    MenuKind::Preset => self.preset_action(id),
                    MenuKind::Palette if id >= 1000 => self.set_light(!self.light),
                    MenuKind::Palette => self.set_pal(id as usize),
                }
            }
        }
        // a menu swallows every click and wheel turn while it is open
        self.kit.press = false;
        self.kit.rpress = false;
        self.kit.wheel = 0;
    }

    fn menu_draw(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let Some(m) = self.menu.as_ref() else { return };
        let items: Vec<MItem> = m.items.iter().skip(m.scroll).take(rows).cloned().collect();
        let checked = m.checked;
        self.cv.dk = 1.0;
        self.cv.setbg();
        self.cv.fill(x, y, mw, mh);
        self.setc(false);
        self.cv.boxr(x, y, mw, mh);
        self.cv.set_font(1);
        let hov = ((self.kit.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        let inside = self.hit(x, y, mw, mh);
        for (i, it) in items.iter().enumerate() {
            let iy = y + 1.0 + i as f32 * MENU_ROW_H;
            self.setc(false);
            if it.kind == 2 {
                self.set_dk(0.4);
                self.cv.fill(x + 4.0, iy + 5.0, mw - 8.0, 1.0);
                self.set_dk(1.0);
                continue;
            }
            if it.kind == 1 {
                self.set_dk(0.5);
                self.cv.text(x + 6.0, iy + 1.0, &it.label);
                self.set_dk(1.0);
                continue;
            }
            if inside && hov == i as i32 {
                self.cv.fill(x + 1.0, iy, mw - 2.0, MENU_ROW_H);
                self.cv.setbg();
            }
            if it.id == checked {
                self.cv.fill(x + 5.0, iy + 5.0, 4.0, 4.0);
            }
            self.cv.text(x + 14.0, iy + 1.0, &it.label);
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ small widgets
    /// A gain-move readout: label left, the number right in the UI colour, its sign coloured (cut = accent, lift = inverse accent).
    /// `v` is the magnitude, `dir` the sign it carries; zero shows no sign.
    fn sign_cell(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, v: f32, dir: i32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, lbl);
        let num = format!("{:.1}", v);
        let nw = self.cv.text_w_n(&num);
        self.cv.text_n(x + w - 3.0 - nw, ty, &num);
        if v > 0.0 {
            let sign = if dir < 0 { "-" } else { "+" };
            if dir < 0 {
                self.setc(true);
            } else {
                let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
                self.cv.setrgb(inv);
            }
            let sw = self.cv.text_w_n(sign);
            self.cv.text_n(x + w - 3.0 - nw - sw, ty, sign);
        }
        self.setc(false);
    }

    fn eq_glyph(&mut self, kind: u8, cx: f32, cy: f32) {
        let gk = 0.75;
        let (gx0, gy0) = (cx - 9.0 * gk, cy - 5.5 * gk);
        let segs: &[[f32; 4]] = match kind {
            0 => &[[0.85, 8.0, 5.23, 1.0], [5.23, 1.0, 18.85, 1.0]],
            1 => &[[0.0, 1.0, 13.6, 1.0], [13.6, 1.0, 18.0, 8.0]],
            2 => &[[0.0, 1.0, 6.88, 1.0], [6.88, 1.0, 11.5, 9.0], [11.5, 9.0, 18.0, 9.0]],
            3 => &[[0.0, 9.0, 6.5, 9.0], [6.5, 9.0, 11.1, 1.0], [11.1, 1.0, 18.0, 1.0]],
            5 => &[[0.0, 5.0, 18.0, 5.0], [7.0, 2.0, 11.0, 2.0], [7.0, 8.0, 11.0, 8.0], [7.0, 2.0, 7.0, 8.0], [11.0, 2.0, 11.0, 8.0]],
            6 => &[[0.0, 10.0, 4.5, 10.0], [4.5, 10.0, 7.5, 1.0], [7.5, 1.0, 10.5, 1.0], [10.5, 1.0, 13.5, 10.0], [13.5, 10.0, 18.0, 10.0]],
            7 => &[[0.0, 1.0, 5.69, 1.0], [5.69, 1.0, 9.27, 9.0], [9.27, 9.0, 12.84, 1.0], [12.84, 1.0, 18.0, 1.0]],
            _ => &[[0.0, 10.45, 5.69, 10.45], [5.69, 10.45, 9.27, 2.45], [9.27, 2.45, 12.84, 10.45], [12.84, 10.45, 18.0, 10.45]],
        };
        for g in segs {
            self.cv.line(gx0 + g[0] * gk, gy0 + g[1] * gk, gx0 + g[2] * gk, gy0 + g[3] * gk);
        }
    }

    /// 10 x 7 hamburger (three horizontal lines) with its top left at (bx, by), in the current colour.
    fn menu_glyph(&mut self, bx: f32, by: f32) {
        for k in 0..3 {
            self.cv.fill(bx, by + 3.0 * k as f32, 10.0, 1.0);
        }
    }

    /// Square hamburger button (opens a module's page); returns true on click.
    fn page_btn(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let clicked = self.btn(x, y, w, h, "", 0);
        self.over_btn(x, y, w, h, false);
        self.menu_glyph(x + ((w - 10.0) * 0.5).floor(), y + ((h - 7.0) * 0.5).floor());
        self.setc(false);
        clicked
    }

    /// `< NAME >` over a 0..max integer slot: the small triangles step through the items (wrapping), the middle opens the list,
    /// the wheel steps.
    fn cycle_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str], kind: MenuKind) {
        self.cycle_row_ord(n, x, y, w, h, names, &[], kind);
    }

    /// `cycle_row` with a display order: `order` lists the stored values in menu / arrow order (empty = 0, 1, 2 ...). The
    /// shaper rows use `MENU_ORDER`, which keeps Custom last.
    #[allow(clippy::too_many_arguments)]
    fn cycle_row_ord(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str], order: &[i32], kind: MenuKind) {
        let aw = 14.0;
        let cy = y + h * 0.5;
        let max = names.len() as i32 - 1;
        let ord: Vec<i32> = if order.is_empty() { (0..=max).collect() } else { order.to_vec() };
        let last = ord.len() as i32 - 1;
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let sel = ((self.sget(n) + 0.5).floor() as i32).clamp(0, max);
        let pos = ord.iter().position(|&v| v == sel).unwrap_or(0) as i32;
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            let d = if self.kit.wheel > 0 { -1 } else { 1 };
            self.click_set(n, ord[(pos + d).clamp(0, last) as usize] as f32);
        }
        let open = |s: &mut Self| {
            let items = ord.iter().map(|&i| MItem::pick(names[i as usize].to_string(), i)).collect();
            s.menu = Some(Menu { kind, x, y: y + h, items, checked: sel, scroll: 0 });
        };
        if hv && self.kit.rpress && self.menu.is_none() {
            open(self);
            self.kit.rpress = false;
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            if self.kit.mx < x + aw {
                self.click_set(n, ord[(pos - 1).rem_euclid(last + 1) as usize] as f32);
            } else if self.kit.mx >= x + w - aw {
                self.click_set(n, ord[(pos + 1).rem_euclid(last + 1) as usize] as f32);
            } else {
                open(self);
            }
            self.kit.press = false;
        }
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, &names[sel as usize].to_uppercase());
    }

    /// The band's title row: the label (`EQn KIND`) is the band on / off toggle, the filter icon on the right opens the type list.
    fn type_row(&mut self, o: usize, n_band: usize, kind: i32) {
        let on = self.sget(o + ON) > 0.5;
        let (x, y, h) = (LX, VY, ROW_H);
        let tw = LW - h + 1.0;
        if self.btn(x, y, tw, h, &format!("EQ{} {}", n_band + 1, KIND_LONG[kind.clamp(0, 7) as usize]), on as u8) {
            self.click_set(o + ON, if on { 0.0 } else { 1.0 });
        }
        let ix = x + LW - h;
        let hv = self.hit(ix, y, h, h);
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            let d = if self.kit.wheel > 0 { -1 } else { 1 };
            self.click_set(o + TYPE, (kind + d).clamp(0, 7) as f32);
        }
        if self.btn(ix, y, h, h, "", 0) && self.menu.is_none() {
            let items = KIND_LONG.iter().enumerate().map(|(i, n)| MItem::pick(n.to_string(), i as i32)).collect();
            self.menu = Some(Menu { kind: MenuKind::Type(o + TYPE), x, y: y + h, items, checked: kind, scroll: 0 });
            self.kit.press = false;
        }
        self.over_btn(ix, y, h, h, false);
        self.eq_glyph(kind.clamp(0, 7) as u8, ix + h * 0.5, y + h * 0.5);
        self.setc(false);
        self.help_area("type_row", x, y, LW, h);
    }

    /// Transfer curve of the band's shaper as heard (drive as pre-gain, bias as offset, ASYM taking its share of the even part out)
    /// in a w x h window.
    fn shaper_view(&mut self, shape: i32, drive: f32, bias: f32, asym: f32, curve: &Curve, live: f32, x: f32, y: f32, w: f32, h: f32) {
        self.help_area("shape_preview", x, y, w, h);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.setc(false);
        self.cv.fill(x + (w * 0.5).floor(), y + 1.0, 1.0, h - 2.0);
        self.cv.fill(x + 1.0, y + (h * 0.5).floor(), w - 2.0, 1.0);
        self.set_dk(prev);
        self.setc(false);
        let g = 10f64.powf(drive as f64 * 0.01 * 36.0 / 20.0);
        let b = bias as f64 * 0.01;
        let r = 0.5 * (1.0 - asym as f64 * 0.01);
        let f = |v: f64| if shape == CUSTOM { curve.eval_tiled(v) } else { shaper(shape, v) };
        let (iw, ih) = (w - 2.0, h - 2.0);
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=(iw as i32) {
            let xin = (i as f64 / iw as f64) * 2.0 - 1.0;
            let v = (xin * g + b).clamp(-4.0, 4.0);
            let yo = (f(v) * (1.0 - r) - r * f(2.0 * b - v)).clamp(-1.0, 1.0); // ASYM about the operating point, as the DSP
            let pt = (x + 1.0 + i as f32, y + 1.0 + ((1.0 - yo as f32) * 0.5 * ih).min(ih - 1.0));
            if let Some(l) = last {
                self.cv.line(l.0, l.1, pt.0, pt.1);
            }
            last = Some(pt);
        }
        // the signal as it reaches the shaper: the stretch of the curve it covers (-peak .. +peak) redrawn in the accent, on top;
        // the big view also marks the two ends with a dot
        if live > 0.0005 {
            let a = (live as f64).min(1.0);
            self.setc(true);
            let mut last: Option<(f32, f32)> = None;
            let mut ends = [(0.0f32, 0.0f32); 2];
            for i in 0..=(iw as i32) {
                let xin = (i as f64 / iw as f64) * 2.0 - 1.0;
                if xin.abs() > a {
                    last = None;
                    continue;
                }
                let v = (xin * g + b).clamp(-4.0, 4.0);
                let yo = (f(v) * (1.0 - r) - r * f(2.0 * b - v)).clamp(-1.0, 1.0); // ASYM about the operating point, as the DSP
                let pt = (x + 1.0 + i as f32, y + 1.0 + ((1.0 - yo as f32) * 0.5 * ih).min(ih - 1.0));
                if let Some(l) = last {
                    self.cv.line(l.0, l.1, pt.0, pt.1);
                    self.cv.line(l.0, l.1 + 1.0, pt.0, pt.1 + 1.0);
                } else {
                    ends[0] = pt;
                }
                ends[1] = pt;
                last = Some(pt);
            }
            if w > 60.0 {
                for e in ends {
                    self.cv.fill(e.0.floor() - 1.0, (e.1.floor() - 1.0).max(y + 1.0), 3.0, 3.0);
                }
            }
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ eq selector row
    /// Per-band choice of the six glyph slots (row 1: edge / shelf pair + bell, row 2: all-pass, band-pass, notch). Any of the 8
    /// kinds stays reachable through the sidebar dropdown.
    fn grid_kinds(b: usize) -> [u8; 6] {
        let (a, c) = match b {
            0 => (0, 2),
            b if b == NB - 1 => (1, 3),
            _ => (2, 3),
        };
        [a, c, 4, 5, 6, 7]
    }

    /// Tab that selects something: the selected one is an accent plate with UI-colour text, the rest behave like `btn`.
    fn sel_tab(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, selected: bool) -> bool {
        if !selected {
            return self.btn(x, y, w, h, s, 0);
        }
        let hv = self.hit(x, y, w, h);
        let clicked = hv && self.kit.press && self.kit.act == 0;
        self.setc(true);
        self.cv.fill(x, y, w, h);
        self.setc(false);
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, s);
        clicked
    }

    fn band_row(&mut self) {
        let ss = self.sel_set();
        let sb = self.sel_band();
        let byp = self.sget(BYPASS) > 0.5;
        let bw = (VW - 6.0 * 4.0) / NB as f32;
        for b in 0..NB {
            let x = VX + (bw + 4.0) * b as f32;
            let o = bbase(ss, b);
            let on = self.sget(o + ON) > 0.5;
            self.set_dk(if byp { 0.5 } else { 1.0 });
            // number = on / off toggle
            if self.btn(x, BAND_Y, 18.0, 18.0, &format!("{}", b + 1), on as u8) {
                self.click_set(o + ON, if on { 0.0 } else { 1.0 });
            }
            self.help_area("band_on", x, BAND_Y, 18.0, 18.0);
            // type label = selector for the sidebar inspector (lit while selected); double click resets the band
            let label = KIND_SHORT[(self.kind_of(ss, b)).clamp(0, 7) as usize];
            if self.sel_tab(x + 17.0, BAND_Y, bw - 17.0, 18.0, label, b == sb) {
                self.select(ss, b);
                if self.dbl(9150 + b as i32) {
                    self.reset_band(ss, b);
                }
            }
            self.help_area("band_tab", x + 17.0, BAND_Y, bw - 17.0, 18.0);
            if self.sget(o + SAT_ON) > 0.5 {
                // a small mark in the label's top-right corner: the saturator is in this band
                if b == sb {
                    self.cv.setbg();
                } else {
                    self.setc(false);
                }
                self.cv.fill(x + bw - 5.0, BAND_Y + 3.0, 2.0, 2.0);
                self.setc(false);
            }
            // glyph grid: the six filter kinds of this band
            self.set_dk(if byp { 0.5 } else if on { 1.0 } else { 0.5 });
            self.setc(false);
            self.cv.boxr(x, GRID_Y, bw, GRID_H);
            self.help_slot(o + TYPE, x, GRID_Y, bw, GRID_H);
            let kinds = Self::grid_kinds(b);
            let cur = self.kind_of(ss, b);
            let (cw, ch) = ((bw - 2.0) / 3.0, (GRID_H - 2.0) / 2.0);
            for (t, &k) in kinds.iter().enumerate() {
                let (gx, gy) = (x + 1.0 + (t % 3) as f32 * cw, GRID_Y + 1.0 + (t / 3) as f32 * ch);
                if self.hit(gx, gy, cw, ch) && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                    self.select(ss, b);
                    self.click_set(o + TYPE, k as f32);
                    self.kit.press = false;
                }
                self.setc(false);
                let lit = k as i32 == cur;
                let hv = self.hit(gx, gy, cw, ch);
                if lit || hv {
                    self.cv.fill(gx, gy, cw, ch);
                    self.cv.setbg();
                    if lit && hv {
                        self.cv.boxr(gx + 1.0, gy + 1.0, cw - 2.0, ch - 2.0);
                    }
                }
                self.eq_glyph(k, gx + cw * 0.5, gy + ch * 0.5 - 0.5);
                self.setc(false);
            }
        }
        self.set_dk(1.0);
    }

    // ------------------------------------------------------------------ inspector sidebar
    fn sidebar(&mut self) {
        match self.page {
            Page::Main => self.page_main(),
            Page::Saturate => self.page_sat(),
            Page::Dynamic => self.page_dyn(),
        }
    }

    fn page_main(&mut self) {
        let (ss, sb) = (self.sel_set(), self.sel_band());
        let o = bbase(ss, sb);
        let on = self.sget(o + ON) > 0.5;
        let byp = self.sget(BYPASS) > 0.5;
        let kind = self.kind_of(ss, sb);
        let dim = if byp || !on { 0.5 } else { 1.0 };
        self.set_dk(dim);
        // filter: type dropdown (name + glyph), FREQ, Q | dB. The title rows are drawn after the dimmed rows under them: rows share
        // a border, and a dimmed neighbour must not paint over the title's
        self.set_dk(dim);
        self.cell1(o + FREQ, LX, VY + ROW_P, LW, ROW_H, "FREQ");
        let hw = (LW * 0.5).floor() + 1.0;
        self.cell1(o + Q, LX, VY + 2.0 * ROW_P, hw, ROW_H, "Q");
        // the third slot of the filter block: gain (shelf, bell), slope (HPF, LPF) or wet (all-pass, band-pass, notch)
        let (gx, gw) = (LX + hw - 1.0, LW - hw + 1.0);
        match kind {
            2..=4 => self.cell1(o + GAIN, gx, VY + 2.0 * ROW_P, gw, ROW_H, ""),
            0 | 1 => self.cell1(o + SLOPE, gx, VY + 2.0 * ROW_P, gw, ROW_H, "SLP"),
            _ => self.cell1(o + WET, gx, VY + 2.0 * ROW_P, gw, ROW_H, "WET"),
        }
        self.set_dk(1.0);
        self.type_row(o, sb, kind);

        // dynamics (bells and shelves): toggle + wrench, the four detector cells, the gain-move meter beside them
        let yd = VY + 3.0 * ROW_P + 14.0;
        let dyn_kind = has_gain(kind);
        let dyn_on = self.sget(o + DYN_ON) > 0.5 && dyn_kind;
        self.set_dk(if byp || !on || !dyn_on { 0.5 } else { 1.0 });
        for (i, (f, l)) in [(THRES, "THRES"), (RATIO, "RATIO"), (ATK, "ATK"), (REL, "REL")].iter().enumerate() {
            self.cell1(o + f, LX, yd + ROW_P * (i + 1) as f32, LW - 17.0, ROW_H, l);
        }
        self.dyn_meter(LX + LW - 18.0, yd + ROW_P, 18.0, ROW_P * 3.0 + ROW_H, ss, sb);
        self.set_dk(if byp || !on || !dyn_kind { 0.5 } else { 1.0 });
        if self.btn(LX, yd, LW - ROW_H + 1.0, ROW_H, "DYNAMIC", dyn_on as u8) && dyn_kind {
            self.click_set(o + DYN_ON, if dyn_on { 0.0 } else { 1.0 });
        }
        if self.page_btn(LX + LW - ROW_H, yd, ROW_H, ROW_H) {
            self.page = Page::Dynamic;
        }
        self.help_area("DYNAMIC", LX + LW - ROW_H, yd, ROW_H, ROW_H);

        // saturator: toggle + wrench, shape dropdown, shaper preview, DRVE / BIAS
        let ys = yd + 5.0 * ROW_P + 15.0;
        let sat = self.sget(o + SAT_ON) > 0.5;
        self.set_dk(if byp || !on || !sat { 0.5 } else { 1.0 });
        self.cycle_row_ord(o + SHAPE, LX, ys + ROW_P, LW, ROW_H, &SHAPER_NAMES, &MENU_ORDER, MenuKind::Shape(o + SHAPE));
        let sh = (self.sget(o + SHAPE) + 0.5).floor() as i32;
        let (drv, bias, asym) = (self.sget(o + DRIVE), self.sget(o + BIAS), self.sget(o + ASYM));
        let curve = self.band_curve(ss * NB + sb);
        let live = self.sat_disp[ss * NB + sb];
        self.shaper_view(sh, drv, bias, asym, &curve, live, LX, ys + 2.0 * ROW_P, 40.0, ROW_P + ROW_H);
        self.cell1(o + DRIVE, LX + 39.0, ys + 2.0 * ROW_P, LW - 39.0, ROW_H, "DRVE");
        self.cell1(o + AMOUNT, LX + 39.0, ys + 3.0 * ROW_P, LW - 39.0, ROW_H, "OD");
        self.set_dk(dim);
        if self.btn(LX, ys, LW - ROW_H + 1.0, ROW_H, "SATURATE", sat as u8) {
            self.click_set(o + SAT_ON, if sat { 0.0 } else { 1.0 });
        }
        if self.page_btn(LX + LW - ROW_H, ys, ROW_H, ROW_H) {
            self.page = Page::Saturate;
        }
        self.help_area("SATURATE", LX + LW - ROW_H, ys, ROW_H, ROW_H);
        self.set_dk(1.0);
    }

    /// The saturate inspector page: the stage's full controls (first pass).
    fn page_sat(&mut self) {
        let (ss, sb) = (self.sel_set(), self.sel_band());
        let o = bbase(ss, sb);
        let on = self.sget(o + ON) > 0.5;
        let byp = self.sget(BYPASS) > 0.5;
        let sat = self.sget(o + SAT_ON) > 0.5;
        self.set_dk(if byp || !on || !sat { 0.5 } else { 1.0 });
        self.cycle_row_ord(o + SHAPE, LX, VY + ROW_P, LW, ROW_H, &SHAPER_NAMES, &MENU_ORDER, MenuKind::Shape(o + SHAPE));
        let (drv, bias, asym) = (self.sget(o + DRIVE), self.sget(o + BIAS), self.sget(o + ASYM));
        let wy = VY + 2.0 * ROW_P;
        // the shaper window takes whatever height the controls below it leave, down to the bottom of the inspector column
        let wh = COL_BOTTOM - wy - (5.0 * ROW_P + 4.0 + ROW_H) + 1.0;
        self.sat_window(o, ss * NB + sb, drv, bias, asym, LX, wy, LW, wh);
        let ry = wy + wh - 1.0;
        self.cell1(o + DRIVE, LX, ry, LW, ROW_H, "DRIVE");
        self.cell1(o + BIAS, LX, ry + ROW_P, LW, ROW_H, "BIAS");
        self.cell1(o + ASYM, LX, ry + 2.0 * ROW_P, LW, ROW_H, "ASYM");
        self.cell1(o + AMOUNT, LX, ry + 3.0 * ROW_P, LW, ROW_H, "OVRDRV");
        self.cell1(o + KEYQ, LX, ry + 4.0 * ROW_P, LW, ROW_H, "SAT Q");
        // stage
        let sy = ry + 5.0 * ROW_P + 4.0;
        self.cycle_row(o + STAGE, LX, sy, LW, ROW_H, &STAGE_NAMES, MenuKind::Shape(o + STAGE));
        // title = module on / off, cross = back to the main page (drawn last: its border stays on top of the dimmed rows)
        self.set_dk(if byp || !on { 0.5 } else { 1.0 });
        if self.btn(LX, VY, LW - ROW_H + 1.0, ROW_H, &format!("EQ{} SATURATE", sb + 1), sat as u8) {
            self.click_set(o + SAT_ON, if sat { 0.0 } else { 1.0 });
        }
        self.help_area("sat_title", LX, VY, LW, ROW_H);
        let (cx, cy) = (LX + LW - ROW_H, VY);
        if self.btn(cx, cy, ROW_H, ROW_H, "", 0) {
            self.page = Page::Main;
            self.curve_edit = false;
        }
        self.over_btn(cx, cy, ROW_H, ROW_H, false);
        self.cv.line(cx + 6.0, cy + 6.0, cx + 14.0, cy + 14.0);
        self.cv.line(cx + 14.0, cy + 6.0, cx + 6.0, cy + 14.0);
        self.setc(false);
        self.set_dk(1.0);
    }

    /// The band's drawn curve (linear when none is stored yet).
    fn band_curve(&self, ci: usize) -> Curve {
        self.env.params.custom_curves.lock().get(ci).map(|p| Curve::from_points(p)).unwrap_or_else(Curve::linear)
    }

    fn set_band_curve(&self, ci: usize, pts: Vec<(f32, f32)>) {
        let mut g = self.env.params.custom_curves.lock();
        if g.len() < 2 * NB {
            g.resize(2 * NB, vec![(-1.0, -1.0), (1.0, 1.0)]);
        }
        g[ci] = pts;
    }

    /// The saturate page's shaper window: the transfer curve as heard, and the pencil (top right) that opens the draw view of the
    /// band's custom curve (entering selects the Custom shaper so edits are audible).
    fn sat_window(&mut self, o: usize, ci: usize, drive: f32, bias: f32, asym: f32, x: f32, y: f32, w: f32, h: f32) {
        self.help_area(if self.curve_edit { "draw" } else { "plot" }, x, y, w, h);
        self.help_area("draw", x + w - 14.0, y + 2.0, 12.0, 12.0);
        let pen = self.hit(x + w - 14.0, y + 2.0, 12.0, 12.0);
        if pen && self.press && self.act == 0 && self.menu.is_none() {
            self.curve_edit = !self.curve_edit;
            self.edit_seen = false;
            if self.curve_edit {
                self.click_set(o + SHAPE, CUSTOM as f32);
                // symmetry is the default tool, unless the stored curve is lopsided: opening must not alter it
                self.sym_mode = self.band_curve(ci).is_odd();
                self.even = false;
            }
            self.press = false;
        }
        let shape = (self.sget(o + SHAPE) + 0.5).floor() as i32;
        if self.curve_edit {
            if shape == CUSTOM {
                self.edit_seen = true;
            } else if self.edit_seen {
                self.curve_edit = false; // another shaper was chosen
            }
        }
        if self.curve_edit {
            self.setc(false);
            self.cv.boxr(x, y, w, h);
            self.draw_curve_edit(ci, x, y, w, h);
            self.close_glyph(x + w - 14.0, y + 2.0, pen);
            return;
        }
        let curve = self.band_curve(ci);
        self.shaper_view(shape, drive, bias, asym, &curve, self.sat_disp[ci], x, y, w, h);
        self.pencil_glyph(x + w - 14.0, y + 2.0, false, pen);
    }

    /// 12x12 pencil icon; lit while it is the active tool, bright on hover.
    fn pencil_glyph(&mut self, x: f32, y: f32, on: bool, hover: bool) {
        let prev = self.kit.dk;
        self.set_dk(prev * if on || hover { 1.0 } else { 0.6 });
        self.setc(on);
        let l = |s: &Self, a: f32, b: f32, c: f32, d: f32| s.cv.line(x + a, y + b, x + c, y + d);
        l(self, 8.0, 1.0, 10.0, 3.0);
        l(self, 8.0, 1.0, 1.0, 8.0);
        l(self, 10.0, 3.0, 3.0, 10.0);
        l(self, 1.0, 8.0, 0.0, 11.0);
        l(self, 3.0, 10.0, 0.0, 11.0);
        self.set_dk(prev);
        self.setc(false);
    }

    /// Draw view of the custom curve (unity input, independent of drive/bias). Tools (top right, left of the close cross):
    /// symmetry (default) draws the right half and mirrors it through the origin, `f(-x) = -f(x)`, the pencil draws free.
    /// Left click empty space = add a point (and drag it), drag = move, double click = remove.
    /// The two end points are fixed in x and cannot be removed.
    fn draw_curve_edit(&mut self, ci: usize, x: f32, y: f32, w: f32, h: f32) {
        let mut c = self.band_curve(ci);
        let before = c;
        // tool icons left of the close cross: free draw (pencil), odd (point mirror), even (Y mirror)
        let (pen_x, sym_x, ev_x) = (x + w - 56.0, x + w - 42.0, x + w - 28.0);
        let (hp, hs, he) = (self.hit(pen_x, y + 2.0, 12.0, 12.0), self.hit(sym_x, y + 2.0, 12.0, 12.0), self.hit(ev_x, y + 2.0, 12.0, 12.0));
        if self.press && self.act == 0 {
            // the right half as drawn (x > 0): switching between the two mirrors reinterprets it
            let half: Vec<(f32, f32)> = {
                let h: Vec<(f32, f32)> = c.pts().iter().cloned().filter(|p| p.0 > 0.0).collect();
                if h.is_empty() { vec![(1.0, 1.0)] } else { h }
            };
            if hp && self.sym_mode {
                self.sym_mode = false;
                self.press = false;
            } else if hs && (!self.sym_mode || self.even) {
                // free -> odd keeps the odd part of the curve (what an odd curve can hold); even -> odd keeps the drawn half
                c = Curve::from_odd_half(&if self.sym_mode { half } else { c.odd_half() });
                self.sym_mode = true;
                self.even = false;
                self.press = false;
            } else if he && (!self.sym_mode || !self.even) {
                c = Curve::from_even_half(&if self.sym_mode { half } else { c.even_half() });
                self.sym_mode = true;
                self.even = true;
                self.press = false;
            }
        }
        let sym = self.sym_mode;
        // y of the mirror image: odd = point reflection (-y), even = Y mirror (+y)
        let m: f32 = if self.even { 1.0 } else { -1.0 };
        // domain [-1,1]^2 is inset so end points and the icons never collide (symmetric margins keep the centre cross true)
        let (ex, ey, ew, eh) = (x + 9.0, y + 14.0, w - 18.0, h - 28.0);
        let (px, py) = (|vx: f32| ex + (vx + 1.0) * 0.5 * (ew - 1.0), |vy: f32| ey + (1.0 - (vy + 1.0) * 0.5) * (eh - 1.0));
        let to_v = |mx: f32, my: f32| (((mx - ex) / (ew - 1.0)) * 2.0 - 1.0, 1.0 - ((my - ey) / (eh - 1.0)) * 2.0);
        // working list: the whole curve, or in symmetry mode its right half (x > 0, ending at x = 1); the left is derived
        let mut hv: Vec<(f32, f32)> = if sym { c.pts().iter().cloned().filter(|p| p.0 > 0.0).collect() } else { c.pts().to_vec() };
        if sym && hv.is_empty() {
            hv.push((1.0, 1.0));
        }
        let cap = if sym { MAX_PTS / 2 } else { MAX_PTS };
        let interior = |i: usize, n: usize| if sym { i + 1 < n } else { i > 0 && i + 1 < n };
        let xlo = |hv: &Vec<(f32, f32)>, i: usize| if i == 0 { if sym { 0.0 } else { -1.0 } } else { hv[i - 1].0 };
        // a point is picked on its own spot, or in symmetry mode on its mirror image
        let pick = |s: &Self, hv: &Vec<(f32, f32)>| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, &(vx, vy)) in hv.iter().enumerate() {
                let mut d = ((s.kit.mx - px(vx)).powi(2) + (s.kit.my - py(vy)).powi(2)).sqrt();
                if sym {
                    d = d.min(((s.kit.mx - px(-vx)).powi(2) + (s.kit.my - py(m * vy)).powi(2)).sqrt());
                }
                if d <= 6.0 && best.map_or(true, |b| d < b.1) {
                    best = Some((i, d));
                }
            }
            best.map(|b| b.0)
        };
        let in_box = self.hit(x, y, w, h) && !self.hit(pen_x, y + 2.0, 56.0, 12.0);
        if in_box && self.press && self.act == 0 {
            let n = hv.len();
            if let Some(i) = pick(self, &hv) {
                if self.dbl(1300 + i as i32) && interior(i, n) {
                    hv.remove(i);
                    self.last_clk_n = 0;
                } else {
                    self.act = ACT_CURVE;
                    self.cpt = i;
                }
            } else if n < cap {
                let (mut vx, mut vy) = to_v(self.mx, self.my);
                if sym && vx < 0.0 {
                    vx = -vx;
                    vy *= m;
                }
                let at = if sym { hv.iter().position(|p| p.0 > vx) } else { (1..n).find(|&k| hv[k].0 > vx) }.unwrap_or(n - 1);
                let room = vx - xlo(&hv, at) >= MIN_GAP && hv[at].0 - vx >= MIN_GAP;
                if room {
                    hv.insert(at, (vx, vy.clamp(-1.0, 1.0)));
                    self.act = ACT_CURVE;
                    self.cpt = at;
                    self.last_clk_n = 0; // a creating click never counts towards a double click
                }
            }
            self.press = false;
        }
        if self.act == ACT_CURVE && self.down && self.cpt < hv.len() {
            let (mut vx, mut vy) = to_v(self.mx, self.my);
            let i = self.cpt;
            if sym {
                // dragging the ghost half moves the real point the other way round
                if vx < 0.0 {
                    vx = -vx;
                    vy *= m;
                }
            }
            let n = hv.len();
            if interior(i, n) {
                hv[i].0 = vx.clamp(xlo(&hv, i) + MIN_GAP, hv[i + 1].0 - MIN_GAP);
            }
            hv[i].1 = vy.clamp(-1.0, 1.0);
        }
        c = if !sym { Curve::from_points(&hv) } else if self.even { Curve::from_even_half(&hv) } else { Curve::from_odd_half(&hv) };
        if c != before {
            self.set_band_curve(ci, c.pts().to_vec());
        }
        // identity reference (dotted), the curve, then the points
        let prev = self.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        for i in 0..(ew / 3.0).floor() as i32 {
            let vx = -1.0 + 2.0 * i as f32 / (ew / 3.0).floor();
            self.cv.fill(px(vx), py(vx), 1.0, 1.0); // identity
            self.cv.fill(px(vx), py(1.0), 1.0, 1.0); // domain frame (+-1)
            self.cv.fill(px(vx), py(-1.0), 1.0, 1.0);
            self.cv.fill(px(1.0), py(vx), 1.0, 1.0);
            self.cv.fill(px(-1.0), py(vx), 1.0, 1.0);
        }
        self.set_dk(prev);
        let n = 96;
        let (mut lx, mut ly) = (px(-1.0), py(c.eval(-1.0) as f32));
        for i in 1..=n {
            let vx = -1.0 + 2.0 * i as f32 / n as f32;
            let (qx, qy) = (px(vx), py(c.eval(vx as f64) as f32));
            self.cv.line(lx, ly, qx, qy);
            lx = qx;
            ly = qy;
        }
        // the signal as it reaches the shaper: the stretch of the curve it covers at the current drive and bias (input peak
        // x drive around the bias point), redrawn as a dimmed accent line over the curve (a line only: a dot would sit on the
        // handles). It shows how much of a detailed curve a low drive actually uses.
        {
            let (g, b, pk, on): (f64, f64, f64, bool) = { let o = bbase(ci / NB, ci % NB); let (dr, bi) = (self.sget(o + DRIVE) as f64, self.sget(o + BIAS) as f64); (10f64.powf(dr * 0.01 * 36.0 / 20.0), bi * 0.01, self.sat_disp[ci].min(1.0) as f64, true) };
            if on && pk > 0.0005 {
                let (lo, hi) = ((b - pk * g).max(-1.0) as f32, (b + pk * g).min(1.0) as f32);
                if hi > lo {
                    let keep = self.kit.dk;
                    self.set_dk(keep * 0.6);
                    self.setc(true);
                    let m = ((hi - lo) * 48.0).ceil().max(2.0) as i32;
                    let (mut ax, mut ay) = (px(lo), py(c.eval(lo as f64) as f32));
                    for j in 1..=m {
                        let vx = lo + (hi - lo) * j as f32 / m as f32;
                        let (qx, qy) = (px(vx), py(c.eval(vx as f64) as f32));
                        self.cv.line(ax, ay, qx, qy);
                        ax = qx;
                        ay = qy;
                    }
                    self.set_dk(keep);
                    self.setc(false);
                }
            }
        }
        let hot = if self.act == ACT_CURVE { Some(self.cpt) } else { pick(self, &hv) };
        let nh = hv.len();
        for (i, &(vx, vy)) in hv.iter().enumerate() {
            let (qx, qy) = (px(vx).round(), py(vy).round());
            self.setc(hot == Some(i));
            let end = if sym { i + 1 == nh } else { i == 0 || i + 1 == nh };
            if end {
                self.cv.boxr(qx - 2.0, qy - 2.0, 5.0, 5.0); // y-only end points
            } else {
                self.cv.fill(qx - 2.0, qy - 2.0, 5.0, 5.0);
            }
            if sym {
                // the mirrored partner: a dim outline you can grab just the same
                let (gx, gy) = (px(-vx).round(), py(m * vy).round());
                let pd = self.dk;
                self.set_dk(pd * 0.6);
                self.cv.boxr(gx - 2.0, gy - 2.0, 5.0, 5.0);
                self.set_dk(pd);
            }
        }
        self.setc(false);
        // tools: pencil (free draw), symmetry
        self.pencil_glyph(pen_x, y + 2.0, !sym, hp);
        self.sym_glyph(sym_x, y + 2.0, sym && !self.even, hs);
        self.even_glyph(ev_x, y + 2.0, sym && self.even, he);
        self.cv.set_font(1);
        let tool = if !sym { "FREE" } else if self.even { "EVEN" } else { "ODD" };
        self.cv.text(x + 3.0, y + 3.0, &format!("DRAW {tool}"));
        self.cv.textr_n(x, y + h - 11.0, w - 3.0, &format!("{}/{} PTS", c.n, MAX_PTS));
    }

    /// Vertical gain-move meter of one band: gain cut (GR) fills from the bottom in the accent, gain lift (GL) from the top in
    /// the inverse accent; full scale is the band's RANGE.
    fn dyn_meter(&mut self, x: f32, y: f32, w: f32, h: f32, s: usize, b: usize) {
        self.help_area("dyn_meter", x, y, w, h);
        let o = bbase(s, b);
        let live = self.dyn_live(s, b);
        let d = if live { self.dyn_disp[s * NB + b] } else { 0.0 };
        let range = self.sget(o + RANGE).max(1.0);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let half = ((h - 2.0) * 0.5).floor();
        let n = ((d.abs() / range).clamp(0.0, 1.0) * half).floor();
        let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
        // zero line in the middle, small ticks every quarter of the range
        let prev = self.kit.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        self.cv.fill(x + 1.0, y + 1.0 + half, w - 2.0, 1.0);
        self.set_dk(prev);
        if n > 0.0 {
            if d < 0.0 {
                self.setc(true);
                self.cv.fill(x + 2.0, y + 2.0 + half, w - 4.0, n);
            } else {
                self.cv.setrgb(inv);
                self.cv.fill(x + 2.0, y + 1.0 + half - n, w - 4.0, n);
            }
        }
        self.setc(false);
    }

    /// The dynamic inspector page: the band's detector, range and mode.
    fn page_dyn(&mut self) {
        let (ss, sb) = (self.sel_set(), self.sel_band());
        let o = bbase(ss, sb);
        let kind = self.kind_of(ss, sb);
        let dyn_kind = has_gain(kind);
        let dyn_on = self.sget(o + DYN_ON) > 0.5 && dyn_kind;
        let byp = self.sget(BYPASS) > 0.5;
        // live gain move: GR (cut) and GL (lift)
        let d = if dyn_on { self.dyn_rd[ss * NB + sb] } else { 0.0 };
        let hw = (LW * 0.5).floor() + 1.0;
        self.set_dk(if byp || !dyn_on { 0.5 } else { 1.0 });
        self.sign_cell(LX, VY + ROW_P, hw, ROW_H, "GR", if d < -0.05 { -d } else { 0.0 }, -1);
        self.sign_cell(LX + hw - 1.0, VY + ROW_P, LW - hw + 1.0, ROW_H, "GL", if d > 0.05 { d } else { 0.0 }, 1);
        self.help_area("gr_gl", LX, VY + ROW_P, LW, ROW_H);
        // GR DELTA: listen to what the dynamics change (follows the band selection, like B.SOLO)
        let grd = self.sget(GR_DELTA) > 0.5;
        if self.btn(LX, VY + 2.0 * ROW_P, LW, ROW_H, "GR DELTA", grd as u8) {
            self.click_set(GR_DELTA, if grd { 0.0 } else { (ss * NB + sb + 1) as f32 });
        }
        let y = VY + 3.0 * ROW_P + 14.0;
        for (i, (f, l)) in [(THRES, "THRES"), (RATIO, "RATIO"), (ATK, "ATK"), (REL, "REL")].iter().enumerate() {
            self.cell1(o + f, LX, y + ROW_P * i as f32, LW - 17.0, ROW_H, l);
        }
        self.dyn_meter(LX + LW - 18.0, y, 18.0, ROW_P * 3.0 + ROW_H, ss, sb);
        let y = y + 4.0 * ROW_P + 16.0;
        self.setc(false);
        self.cv.set_font(1);
        self.cv.textc(LX, y, LW, "DYNAMIC MODE");
        self.cycle_row(o + DYN_MODE, LX, y + 11.0, LW, ROW_H, &DYN_MODES, MenuKind::Shape(o + DYN_MODE));
        self.cell1(o + RANGE, LX, y + 11.0 + ROW_P, LW, ROW_H, "RANGE");
        let sy = y + 11.0 + 2.0 * ROW_P + 15.0;
        self.setc(false);
        self.cv.textc(LX, sy, LW, "SIDECHAIN SRC");
        let ext = self.sget(o + DYN_EXT) > 0.5;
        if self.btn(LX, sy + 11.0, 55.0, ROW_H, "INT", (!ext) as u8) {
            self.click_set(o + DYN_EXT, 0.0);
        }
        // EXT = the host's sidechain input; a dot-less label when no bus is connected to this instance
        let bus = self.env.shared.sc_bus.load(Ordering::Relaxed);
        if self.btn(LX + 54.0, sy + 11.0, LW - 54.0, ROW_H, if bus || !ext { "EXT" } else { "EXT -" }, ext as u8) {
            self.click_set(o + DYN_EXT, 1.0);
        }
        // title = module on / off, cross = back to the main page (drawn last: its border stays on top of the dimmed rows)
        self.set_dk(if byp || !dyn_kind { 0.5 } else { 1.0 });
        if self.btn(LX, VY, LW - ROW_H + 1.0, ROW_H, &format!("EQ{} DYNAMIC", sb + 1), dyn_on as u8) && dyn_kind {
            self.click_set(o + DYN_ON, if dyn_on { 0.0 } else { 1.0 });
        }
        self.help_area("dyn_title", LX, VY, LW, ROW_H);
        let (cx, cy) = (LX + LW - ROW_H, VY);
        if self.btn(cx, cy, ROW_H, ROW_H, "", 0) {
            self.page = Page::Main;
        }
        self.over_btn(cx, cy, ROW_H, ROW_H, false);
        self.cv.line(cx + 6.0, cy + 6.0, cx + 14.0, cy + 14.0);
        self.cv.line(cx + 14.0, cy + 6.0, cx + 6.0, cy + 14.0);
        self.setc(false);
        self.set_dk(1.0);
    }

    // ------------------------------------------------------------------ right column
    fn right_column(&mut self, os_i: i32) {
        let ss = self.sel_set();
        let byp = self.sget(BYPASS) > 0.5;
        self.set_dk(1.0);
        self.cv.set_font(1);
        self.setc(false);
        let pk = if self.rd_pk > 0.00001 { format!("{:+05.1}dB", 8.6858896 * self.rd_pk.ln()) } else { "-----dB".into() };
        self.setc(self.rd_pk > 0.9999);
        self.cv.text(RX, VY, "PK");
        self.cv.textr_n(RX, VY, RW, &pk);
        self.setc(false);
        // RMS of the output and the crest factor (the held peak above it)
        let have = self.rd_rms > -100.0;
        self.cv.text(RX, VY + 12.0, "RMS");
        self.cv.textr_n(RX, VY + 12.0, RW, &if have { format!("{:+05.1}dB", self.rd_rms) } else { "-----dB".into() });
        let peak_db = if self.rd_pk > 0.00001 { 8.6858896 * self.rd_pk.ln() } else { -120.0 };
        self.cv.text(RX, VY + 24.0, "CREST");
        self.cv.textr_n(RX, VY + 24.0, RW, &if have && peak_db > -100.0 { format!("{:05.1}dB", (peak_db - self.rd_rms).max(0.0)) } else { "-----dB".into() });
        self.setc(false);
        let lat = [0, 24, 28][(os_i.clamp(0, 2)) as usize];
        self.cv.text(RX, VY + 40.0, "LATENCY");
        self.cv.textr(RX, VY + 40.0, RW, &format!("{lat} smp"));
        self.help_area("readouts", RX, VY - 3.0, RW, 54.0);

        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.cell1(PIVOT[ss], RX, VY + 62.0, RW, ROW_H, "PIVOT");
        self.cell1(TILT[ss], RX, VY + 62.0 + ROW_P, RW, ROW_H, "TILT");
        let lbl = if ss == 0 { if self.mid_side() { "MID GAIN" } else { "SUM GAIN" } } else { "SIDE GAIN" };
        self.cell(SET_GAIN[ss], RX, VY + 100.0, RW, 34.0, lbl);
        self.set_dk(1.0);
        self.set_dk(if byp { 0.5 } else { 1.0 });
        // IN>OUT: output level against input level (slow), with a bar either side of the centre
        let (x, y, w, h) = (RX, VY + 148.0, RW, ROW_H);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, "IN>OUT");
        let io = self.io_disp;
        self.cv.textr_n(x, y + 3.0, w - 3.0, &format!("{:+.1}dB", if io.abs() < 0.05 { 0.0 } else { io }));
        let cx = x + (w * 0.5).floor();
        let bl = ((io.clamp(-12.0, 12.0) / 12.0).abs() * (w * 0.5 - 3.0)).floor();
        if io >= 0.0 {
            self.cv.fill(cx, y + h - 4.0, bl, 2.0);
        } else {
            self.cv.fill(cx - bl, y + h - 4.0, bl, 2.0);
        }
        self.cv.fill(cx, y + h - 6.0, 1.0, 5.0);
        self.help_area("in_out", x, y, w, h);
        // GAIN MATCH: loudness-compensated curve (a slow gain holds the output at the input level)
        let gm = self.sget(GAIN_MATCH) > 0.5;
        if self.btn(RX, VY + 148.0 + ROW_P, RW, ROW_H, "GAIN MATCH", gm as u8) {
            self.click_set(GAIN_MATCH, if gm { 0.0 } else { 1.0 });
        }
        self.set_dk(1.0);
        // output stage under the column
        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.cell1_mix(OUT_MIX, RX, BAND_Y, RW, 18.0, "OUT MIX");
        self.cell_o(OUT_GAIN, RX, GRID_Y, RW, GRID_H, "OUT GAIN");
        self.set_dk(1.0);
    }

    // ------------------------------------------------------------------ presets and scenes
    fn preset_name(&self) -> String {
        self.env.params.preset_name.lock().clone()
    }

    fn set_preset_name(&mut self, n: &str) {
        *self.env.params.preset_name.lock() = n.to_string();
    }

    /// Slots a scene (and a preset) leaves alone: oversampling, bypass, gain match, band solo and GR delta.
    fn scene_skips(id: &str) -> bool {
        presets::EXCLUDED.contains(&id)
    }

    /// Write every stored parameter of `p` (missing ids -> default) and the drawn curves (missing = linear, so a preset never keeps
    /// the previous one's curve).
    fn apply_preset(&mut self, p: &Preset) {
        // the shared layer decides what a load writes (the CLI applies the same list)
        for (n, v) in p.writes() {
            self.click_set(n, v);
        }
        *self.env.params.custom_curves.lock() = p.drawn().iter().map(|c| c.pts().to_vec()).collect();
        self.set_preset_name(&p.name);
        self.base = None;
        self.hold_until = self.kit.now + 0.6;
    }

    /// True when the live parameters differ from the loaded preset (drives the *NAME* marker).
    fn is_modified(&mut self) -> bool {
        if self.kit.now < self.hold_until {
            return false;
        }
        let cur = self.preset_name();
        let key = if cur.is_empty() { "INIT".to_string() } else { cur };
        if self.base.as_ref().map(|b| b.0 != key).unwrap_or(true) {
            let p = if key == "INIT" && self.factory.iter().all(|f| f.name != "INIT") {
                Some(Preset::init())
            } else {
                self.preset_index().and_then(|i| self.preset_at(i))
            };
            self.base = p.map(|p| (key, p));
        }
        let Some((_, b)) = &self.base else { return false };
        for &(n, id, mn, mx, df) in TABLE {
            let Some(want) = presets::value_for(b, id, df) else { continue };
            let want = want.clamp(mn, mx);
            let have = self.sget(n);
            if (want - have).abs() > 2e-4 * want.abs().max(have.abs()) + 1e-4 {
                return true;
            }
        }
        (0..2 * NB).any(|c| Curve::from_points(b.curve(c)) != self.band_curve(c))
    }

    fn capture(&self, name: &str) -> Preset {
        // the shared layer decides what a preset keeps (the CLI's --save-preset writes the same)
        let curves: [Curve; 2 * NB] = std::array::from_fn(|i| self.band_curve(i));
        Preset::capture(name, |n| self.sget(n), &curves)
    }

    fn preset_count(&self) -> usize {
        self.factory.len() + self.user.len()
    }

    fn preset_at(&self, i: usize) -> Option<Preset> {
        if i < self.factory.len() {
            Some(self.factory[i].clone())
        } else {
            let (name, path) = self.user.get(i - self.factory.len())?;
            presets::load_file(path).map(|mut p| {
                p.name = name.clone();
                p
            })
        }
    }

    fn preset_index(&self) -> Option<usize> {
        let cur = self.preset_name();
        let cur = if cur.is_empty() { "INIT".to_string() } else { cur };
        self.factory.iter().position(|p| p.name == cur).or_else(|| self.user.iter().position(|u| u.0 == cur).map(|i| i + self.factory.len()))
    }

    fn step_preset(&mut self, dir: i32) {
        self.user = presets::scan_user();
        let n = self.preset_count() as i32;
        let next = match self.preset_index() {
            Some(i) => (i as i32 + dir).rem_euclid(n),
            None if dir > 0 => 0,
            None => n - 1,
        };
        if let Some(p) = self.preset_at(next as usize) {
            self.apply_preset(&p);
        }
    }

    fn open_preset_menu(&mut self, x: f32, y: f32) {
        self.user = presets::scan_user();
        let sep = || MItem { label: String::new(), id: -1, kind: 2 };
        let head = |t: &str| MItem { label: t.into(), id: -1, kind: 1 };
        let mut items = vec![MItem::pick("Initialize preset".into(), 1), MItem::pick("Load preset...".into(), 0), MItem::pick("Save preset...".into(), 2)];
        // factory[0] is the built-in INIT: the "Initialize preset" entry above, so not listed twice
        if self.factory.len() > 1 {
            items.push(sep());
            items.push(head("FACTORY"));
            for (i, p) in self.factory.iter().enumerate().skip(1) {
                items.push(MItem::pick(p.name.clone(), 1000 + i as i32));
            }
        }
        if !self.user.is_empty() {
            items.push(sep());
            items.push(head("USER"));
            for (i, u) in self.user.iter().enumerate() {
                items.push(MItem::pick(u.0.clone(), 2000 + i as i32));
            }
        }
        let checked = match self.preset_index() {
            Some(0) => 1,
            Some(i) if i < self.factory.len() => 1000 + i as i32,
            Some(i) => 2000 + (i - self.factory.len()) as i32,
            None => -99,
        };
        self.menu = Some(Menu { kind: MenuKind::Preset, x, y, items, checked, scroll: 0 });
    }

    fn preset_action(&mut self, id: i32) {
        match id {
            0 => self.pending = 1,
            2 => self.pending = 2,
            1 => self.apply_preset(&Preset::init()),
            1000..=1999 => {
                if let Some(p) = self.preset_at((id - 1000) as usize) {
                    self.apply_preset(&p);
                }
            }
            2000.. => {
                if let Some(p) = self.preset_at(self.factory.len() + (id - 2000) as usize) {
                    self.apply_preset(&p);
                }
            }
            _ => {}
        }
    }

    /// File dialogs run on a worker thread: a modal panel started inside our frame callback re-enters the host window's event
    /// handling while the editor state is borrowed. The result is picked up by `poll_dialog`.
    fn run_pending(&mut self) {
        let what = std::mem::take(&mut self.pending);
        if what == 0 || self.dlg.is_some() {
            return;
        }
        let slot = Arc::new(parking_lot::Mutex::new(Dlg::Pending));
        self.dlg = Some(slot.clone());
        match what {
            1 => {
                std::thread::spawn(move || {
                    let r = presets::open_dialog().and_then(|path| {
                        presets::load_file(&path).map(|mut p| {
                            if let Some(stem) = path.file_stem() {
                                p.name = stem.to_string_lossy().into_owned();
                            }
                            p
                        })
                    });
                    *slot.lock() = r.map_or(Dlg::Cancelled, Dlg::Loaded);
                });
            }
            2 => {
                let cur = self.preset_name();
                let def = if cur.is_empty() || cur == "INIT" { "My preset".to_string() } else { cur };
                let snapshot = self.capture(&def); // parameters as of the click
                std::thread::spawn(move || {
                    let r = presets::save_dialog(&def).and_then(|path| {
                        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(def);
                        let mut p = snapshot;
                        p.name = name.clone();
                        presets::save_file(&path, &p).ok().map(|_| name)
                    });
                    *slot.lock() = r.map_or(Dlg::Cancelled, Dlg::Saved);
                });
            }
            _ => self.dlg = None,
        }
    }

    /// Apply the outcome of a finished file dialog (called every frame).
    fn poll_dialog(&mut self) {
        let Some(slot) = self.dlg.clone() else { return };
        let r = std::mem::replace(&mut *slot.lock(), Dlg::Pending);
        match r {
            Dlg::Pending => return,
            Dlg::Loaded(p) => self.apply_preset(&p),
            Dlg::Saved(name) => {
                self.set_preset_name(&name);
                self.base = None;
                self.user = presets::scan_user();
            }
            Dlg::Cancelled => {}
        }
        self.dlg = None;
    }

    /// Everything a scene holds: the parameters (TABLE order; the ids a scene leaves alone are stored but never applied) and the
    /// drawn curves.
    fn scene_now(&self) -> (Vec<f32>, Vec<Vec<(f32, f32)>>) {
        (TABLE.iter().map(|e| self.sget(e.0)).collect(), self.env.params.custom_curves.lock().clone())
    }

    fn scene_load(&mut self, vals: &[f32], curves: &[Vec<(f32, f32)>]) {
        for (e, &v) in TABLE.iter().zip(vals) {
            if !Self::scene_skips(e.1) {
                self.click_set(e.0, v.clamp(e.2, e.3));
            }
        }
        if curves.len() == 2 * NB {
            *self.env.params.custom_curves.lock() = curves.to_vec();
        }
        self.hold_until = self.kit.now + 0.6;
    }

    /// Switch the edited scene: the live parameters go into the scene being left, the other one (the same sound when it was never
    /// stored) becomes live.
    fn scene_switch(&mut self, to: usize) {
        let from = self.env.params.scene_active.load(Ordering::Relaxed).clamp(0, 1) as usize;
        if to == from {
            return;
        }
        let (vals, curves) = self.scene_now();
        let (tv, tc) = {
            let mut sv = self.env.params.scene_vals.lock();
            let mut sc = self.env.params.scene_curves.lock();
            sv.resize(2, Vec::new());
            sc.resize(2, Vec::new());
            sv[from] = vals.clone();
            sc[from] = curves.clone();
            if sv[to].len() != TABLE.len() {
                sv[to] = vals;
                sc[to] = curves;
            }
            (sv[to].clone(), sc[to].clone())
        };
        self.scene_load(&tv, &tc);
        self.env.params.scene_active.store(to as i32, Ordering::Relaxed);
    }

    /// Copy the edited scene over the other one.
    fn scene_copy(&mut self) {
        let from = self.env.params.scene_active.load(Ordering::Relaxed).clamp(0, 1) as usize;
        let (vals, curves) = self.scene_now();
        let mut sv = self.env.params.scene_vals.lock();
        let mut sc = self.env.params.scene_curves.lock();
        sv.resize(2, Vec::new());
        sc.resize(2, Vec::new());
        sv[1 - from] = vals;
        sc[1 - from] = curves;
    }

    /// The edited scene goes back to the loaded preset (INIT when none).
    fn scene_reset(&mut self) {
        let p = self.base.as_ref().map(|b| b.1.clone()).or_else(|| self.preset_index().and_then(|i| self.preset_at(i))).unwrap_or_else(Preset::init);
        self.apply_preset(&p);
    }

    /// Header preset bar: save icon | name (dropdown) | prev next, from `x` to `x + w`.
    fn preset_bar(&mut self, x: f32, w: f32) {
        let (y, h) = (HY1, 16.0);
        // save 16 | name | prev 16 | next 16 | gap 4 | ? 16, over the bar's span
        let (nx, nw) = (x + h, w - 4.0 * h - 4.0);
        let (ax, qx) = (nx + nw, x + w - h);
        if self.btn(x, y, h, h, "", 0) {
            self.pending = 2;
        }
        self.help_area("save", x, y, h, h);
        self.over_btn(x, y, h, h, false);
        self.cv.boxr(x + 3.0, y + 3.0, 10.0, 10.0);
        self.cv.fill(x + 6.0, y + 3.0, 4.0, 3.0);
        self.cv.boxr(x + 5.0, y + 8.0, 6.0, 5.0);
        let name = self.preset_name();
        let shown = if name.is_empty() || name == "INIT" { "-- INIT --".to_string() } else { name };
        let hv = self.hit(nx, y, nw, h);
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.open_preset_menu(nx, y + h);
            self.kit.press = false;
        }
        self.help_area("preset", nx, y, nw, h);
        self.setc(false);
        self.cv.boxr(nx, y, nw, h);
        self.cv.set_font(1);
        let modified = self.is_modified();
        let mut t = shown;
        let room = nw - if modified { 22.0 } else { 14.0 };
        while self.cv.text_w(&t) > room && t.chars().count() > 3 {
            t.pop();
        }
        if modified {
            t = format!("*{t}*");
        }
        self.cv.textc(nx, y + ((h - 8.0) * 0.5).floor(), nw, &t);
        self.help_btn(qx, y, h);
        for (i, dir) in [(0, -1), (1, 1)] {
            let bx = ax + i as f32 * h;
            if self.btn(bx, y, h, h, "", 0) {
                self.step_preset(dir);
            }
            self.help_area("prev_next", bx, y, h, h);
            self.over_btn(bx, y, h, h, false);
            let (cx, cy) = (bx + h * 0.5, y + h * 0.5);
            if dir < 0 {
                self.cv.tri((cx + 2.0, cy - 3.0), (cx + 2.0, cy + 3.0), (cx - 2.0, cy));
            } else {
                self.cv.tri((cx - 2.0, cy - 3.0), (cx - 2.0, cy + 3.0), (cx + 2.0, cy));
            }
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ header
    fn tab_group(&mut self, x: f32, y: f32, w: f32, labels: &[&str], lit: Option<usize>) -> Option<usize> {
        let mut hit = None;
        let n = labels.len() as f32;
        let bw = (w / n).floor();
        for (i, l) in labels.iter().enumerate() {
            if self.btn_sel(x + bw * i as f32 - i as f32, y, bw + if i > 0 { 1.0 } else { 0.0 }, 16.0, l, (lit == Some(i)) as u8) {
                hit = Some(i);
            }
        }
        hit
    }

    fn header(&mut self, ss: usize, os_i: i32, byp: bool) {
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = version_short();
        let tw = self.cv.header_title_w("SATEQ", &ver, 110.0);
        let over = self.hit(31.0, 6.0, tw + 6.0, 20.0);
        if over && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let pal = self.pal;
            self.app.toggle_about(pal); // reopens on the tab it was left on
            self.kit.press = false;
        }
        // hovering highlights the lockup (a UI-coloured plate behind it, the text in the background colour): it opens About
        self.cv.header_title(34.0, 16.0, 20.0, "SATEQ", &ver, 110.0, over);
        self.help_area("logo", 10.0, 6.0, 20.0, 20.0);
        self.help_area("title", 31.0, 6.0, tw + 6.0, 20.0);
        self.setc(false);

        // row 1: preset bar (from the title to the INIT button), INIT and the window scale at the viewport's right edge, output meter
        let right = VX + VW;
        // both rows share the columns of row 2's groups: the preset bar runs from the left edge of OFF | SPEC to the right edge of
        // the oversampling group, INIT and the scale sit over SUM | SIDE
        let widths = [82.0f32, 152.0, 88.0, 100.0];
        let x0 = VX + 80.0;
        let gap = ((right - x0 - widths.iter().sum::<f32>()) / 3.0).floor().max(2.0);
        let gx = |i: usize| x0 + widths[..i].iter().sum::<f32>() + gap * i as f32;
        self.preset_bar(gx(0), gx(2) + widths[2] - gx(0));
        // INIT: factory reset of the preset; red with white text under the pointer in every theme
        {
            let (x, w) = (gx(3), 50.0);
            let hv = self.hit(x, HY1, w, 16.0);
            if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                self.apply_preset(&Preset::init());
                self.kit.press = false;
            }
            if hv {
                self.setc(true);
                self.cv.fill(x, HY1, w, 16.0);
                self.cv.setrgb([1.0, 1.0, 1.0]);
            } else {
                self.setc(false);
                self.cv.boxr(x, HY1, w, 16.0);
            }
            self.cv.set_font(1);
            self.cv.textc(x, HY1 + 4.0, w, "INIT");
            self.setc(false);
            self.help_area("init", x, HY1, w, 16.0);
        }
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.btn(gx(3) + 49.0, HY1, right - gx(3) - 49.0, 16.0, &label, 0) {
            self.open_size_menu(gx(3) + 49.0, HY1 + 16.0);
        }
        self.help_area("ui_scale", gx(3) + 49.0, HY1, right - gx(3) - 49.0, 16.0);
        self.out_meter(RX, HY1, RW, 16.0);
        self.help_area("out_meter", RX, HY1, RW, 16.0);

        // row 2, left: the A | B scenes (A>B copies the edited scene over the other, RESET goes back to the loaded preset)
        self.setc(false);
        let sc = self.env.params.scene_active.load(Ordering::Relaxed).clamp(0, 1) as usize;
        for (i, l) in ["A", "B"].iter().enumerate() {
            if self.btn_sel(LX + 21.0 * i as f32, HY2, 22.0, 16.0, l, (sc == i) as u8) {
                self.scene_switch(i);
            }
        }
        let (cp, rs) = if sc == 0 { ("A>B", "RESET A") } else { ("B>A", "RESET B") };
        if self.btn(LX + 50.0, HY2, 58.0, 16.0, cp, 0) {
            self.scene_copy();
        }
        if self.btn(VX, HY2, 74.0, 16.0, rs, 0) {
            self.scene_reset();
        }
        // row 2, right: viewport on / off, spectrum speed, oversampling and the two sets, spread evenly over what is left and
        // ending at the viewport's right edge
        let ms = self.mid_side();
        let first = if ms { "MID" } else { "SUM" };
        if let Some(i) = self.tab_group(gx(0), HY2, widths[0], &["OFF", "SPEC"], Some(self.view_on as usize)) {
            self.view_on = i == 1;
        }
        let dimmed = if self.view_on { 1.0 } else { 0.5 };
        self.set_dk(dimmed);
        let sp_lit = [SPEED_RMS, SPEED_SLOW, SPEED_MED, SPEED_FAST].iter().position(|&v| v == self.speed);
        if let Some(i) = self.tab_group(gx(1), HY2, widths[1], &["RMS", "SLOW", "MED", "FAST"], sp_lit) {
            self.speed = [SPEED_RMS, SPEED_SLOW, SPEED_MED, SPEED_FAST][i];
            self.view_on = true;
        }
        self.set_dk(1.0);
        for i in 0..3 {
            let l = ["x1", "x2", "x4"][i as usize];
            if self.btn_sel(gx(2) + i as f32 * 29.0, HY2, 30.0, 16.0, l, (os_i == i) as u8) {
                self.click_set(OS, i as f32);
            }
        }
        // op mode: two tabs. The first edits set 1 and reads SUM or MID (a preference: right-click the tab to flip it for now),
        // the second edits set 2 (SIDE)
        let hv = self.hit(gx(3), HY2, widths[3], 16.0);
        if hv && self.kit.rpress && self.menu.is_none() {
            self.env.params.mid_side.store(!ms, Ordering::Relaxed);
            self.kit.rpress = false;
        }
        if let Some(i) = self.tab_group(gx(3), HY2, widths[3], &[first, "SIDE"], Some(ss)) {
            let b = self.sel_band();
            self.select(i, b);
        }
        let solo = self.sget(SOLO) > 0.5;
        if self.btn(RX, HY2, 59.0, 16.0, "B.SOLO", solo as u8) {
            let sb = self.sel_band();
            self.click_set(SOLO, if solo { 0.0 } else { (ss * NB + sb + 1) as f32 });
        }
        if self.btn(RX + 58.0, HY2, RW - 58.0, 16.0, "BYPASS", byp as u8) {
            self.click_set(BYPASS, if byp { 0.0 } else { 1.0 });
        }
    }

    // ------------------------------------------------------------------ frame
    pub fn frame(&mut self) {
        let ss = self.sel_set();
        // Theme editor: every widget draws with the input masked; only the editor cells and the picker get it.
        let editing = self.app.editing();
        self.begin_frame_editing();
        if editing {
            self.logo_pend = -1.0;
            self.curve_edit = false;
            self.menu = None;
        }
        // readouts refresh ~8x/s
        if self.kit.now - self.rd_last >= 0.12 {
            self.rd_last = self.kit.now;
            self.rd_pk = self.opk_max;
            self.rd_rms = self.env.shared.rms_db.load(Ordering::Relaxed);
        }
        self.menu_frame();
        // dynamics: the gain moves the audio thread reports, smoothed for display
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        self.io_disp += (io - self.io_disp) * 0.25;
        for i in 0..2 * NB {
            let v = self.env.shared.dyn_db[i].load(Ordering::Relaxed);
            self.dyn_disp[i] += (v - self.dyn_disp[i]) * 0.4;
        }
        for i in 0..2 * NB {
            let v = self.env.shared.sat_pk[i].swap(0.0, Ordering::Relaxed);
            self.sat_disp[i] = v.max(self.sat_disp[i] * 0.88);
        }
        if self.kit.now - self.dyn_rd_t >= 0.2 {
            self.dyn_rd_t = self.kit.now;
            self.dyn_rd = self.dyn_disp;
        }

        // vertical drags of the cells
        if self.kit.act != 0 && self.kit.act < VIEW_ACT {
            let a = self.kit.act as usize;
            if self.kit.down {
                let k = self.kit.shift;
                let t_new = (self.kit.act_t + (self.kit.last_my - self.kit.my) * if k { 0.0008 } else { 0.006 }).clamp(0.0, 1.0);
                self.kit.act_t = t_new;
                self.commit(a, t_new);
            } else {
                self.end_touch(a);
                self.kit.act = 0;
            }
        }
        if self.kit.act >= VIEW_ACT && !self.kit.down {
            for s in 0..2 {
                for b in 0..NB {
                    self.end_touch(bbase(s, b) + FREQ);
                    self.end_touch(bbase(s, b) + GAIN);
                    self.end_touch(bbase(s, b) + Q);
                    self.end_touch(bbase(s, b) + SLOPE);
                    self.end_touch(bbase(s, b) + WET);
                }
                self.end_touch(PIVOT[s]);
            }
            self.kit.act = 0;
        }
        self.kit.last_my = self.kit.my;

        let byp = self.sget(BYPASS) > 0.5;
        let os_i = (self.sget(OS) + 0.5).floor() as i32;

        self.header(ss, os_i, byp);

        // viewport: About / Preferences / Changelog replace it and the band row (the sidebar and right column stay); the theme
        // editor draws the EQ view over its preview data and covers its left two thirds with a plate for its cells, so the right
        // third stays as the spectrum preview
        let about = self.app.about > 0;
        self.set_dk(if byp { 0.5 } else { 1.0 });
        if about {
            self.draw_about(Rect::new(VX, VY + 22.0, VW, COL_BOTTOM - VY - 22.0), byp);
        } else if editing {
            self.set_dk(1.0);
            self.draw_eq(VX, VY, VW, VH);
            self.setc(false);
            self.cv.setbg();
            self.cv.fill(VX, VY, THEME_W, VH);
            self.setc(false);
            self.cv.boxr(VX, VY, THEME_W, VH);
            self.theme_cells(CellGrid { x0: VX + 8.0, y0: VY + 30.0, cw: 82.0, ch: 38.0, px: 86.0, py: 46.0, rows4: false });
        } else {
            self.help_area("eq_graph", VX, VY, VW, VH);
            self.draw_eq(VX, VY, VW, VH);
        }
        self.set_dk(1.0);

        self.right_column(os_i);
        if !about {
            self.band_row();
        }
        self.sidebar();
        self.resize_grip();
        self.help_area("ui_scale", crate::gui::W - 16.0, crate::gui::H - 16.0, 16.0, 16.0);
        // a right-click on the bare panel: the panel menu (RESET SCALE; more items in later releases)
        if self.bg_rpress() && self.menu.is_none() && !self.app.editing() {
            let (mx, my) = (self.mx, self.my);
            let items = vec![MItem { label: "RESET SCALE".into(), kind: 0, id: 0 }];
            self.menu = Some(Menu { kind: MenuKind::Panel, x: mx, y: my, items, checked: -1, scroll: 0 });
        }
        self.menu_draw();
        self.help_draw();
        self.poll_dialog();
        self.run_pending();
        if editing {
            // the colour picker / on-screen keyboard sit over the cells' plate (the spectrum third stays visible)
            let over = Rect::new(VX + ((THEME_W - 266.0) * 0.5).floor(), VY + ((VH - 128.0) * 0.5).floor(), 266.0, 128.0);
            self.unmask_in();
            let osk = self.app.osk_open();
            if osk {
                self.mask_in(); // picker stays visible underneath but inert
            }
            self.theme_picker(over);
            if osk {
                self.unmask_in();
                self.theme_osk(over);
            }
        }
    }
}
