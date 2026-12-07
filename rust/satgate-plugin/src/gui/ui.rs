//! SatGate editor, pass 1 (layout per docs/internal/SatGate_spec.md section 3, the owner's mock satgatepitch1.png): four
//! columns (INPUT / SATURATE / the hub / OUTPUT) over a header with the preset bar. The hub shows one tab at a time (GTE = the
//! transient scope and the gate cells, ENV = the drawn envelope, MAP = not built yet); its bottom row (SATURATE MODE, MORPH,
//! DEPTH, SPEED) and the sat column's bottom row (PRE-GTE / POST-GTE, SAT MIX) stay on every tab, under a divider.
//! Immediate mode on the shared widget kit, the same `act` / `press` drag logic as the rest of the family.

use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use crate::params::{SatGateParams, SLOTS, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use super::{H, W};
use nih_plug::prelude::*;
use satcomp_dsp::shapers::{shaper_name, shaper_step_clamped, Curve, ShaperLut, CUSTOM, MAX_BEND, MENU_ORDER, MIN_GAP, PT_CAP, SHAPER_NAMES};
use satgate_dsp::params::{DIV_NAMES, ENV_CYCLES, ENV_MODES, ENV_OFF, MODE_PHASE, OUT_AUDIO, OUT_MODES, REDUCTION_INF_DB, SAT_MODES, SRC_EXT, SRC_MIDI, STAGE_POST};
use satgate_dsp::GateParams;
use satgate_dsp::env_shapes::{template as env_template, EnvBank, ENV_COUNT, ENV_MENU, ENV_SHAPES};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// `act` while the GRID cell's value row is dragged (viewport range: released by the frame's act >= 100 branch).
const ACT_GRID: i32 = 180;
/// dragging the ENV SHAPE combo's value row
const ACT_SHAPE: i32 = 181;

/// Points the drawn curves may have.
const DRAW_PTS: usize = PT_CAP;

// parameter slots (satgate-dsp/src/spec.rs)
const S_OS: usize = 7;
const S_SOURCE: usize = 8;
const S_CUE: usize = 9;
const S_THRESH: usize = 10;
const S_RMS: usize = 11;
const S_SC_HP: usize = 12;
const S_SC_LP: usize = 13;
const S_NOTE: usize = 14;
const S_CH: usize = 15;
const S_LA: usize = 16;
const S_ATTACK: usize = 17;
const S_HOLD: usize = 18;
const S_RELEASE: usize = 19;
const S_RED: usize = 20;
const S_HYST: usize = 21;
const S_OUT_GAIN: usize = 22;
const S_SAT_ON: usize = 23;
const S_FLIP: usize = 24;
const S_DRIFT: usize = 27;
const S_SAT_MIX: usize = 25;
const S_BYPASS: usize = 26;
const S_VEL_GATE: usize = 28;
const S_VEL_SAT: usize = 29;
const S_INVERT: usize = 30;
const S_STAGE: usize = 31;
const S_MODE: usize = 32;
const S_MORPH: usize = 33;
const S_ENV_MODE: usize = 34;
const S_ENV_CYCLE: usize = 35;
const S_ENV_LEN: usize = 36;
const S_ENV_DIV: usize = 37;
const S_ENV_SMOOTH: usize = 38;
const S_ENV_OFFSET: usize = 39;
const S_DEPTH: usize = 40;
const S_SPEED: usize = 41;
const S_AB: usize = 42;
const S_OUT_MODE: usize = 43;
const S_OUT_NOTE: usize = 45;
const S_OUT_CH: usize = 46;
const S_MIX: usize = 47;

/// Display names of SOURCE (the selector has room for the long form).
const SOURCE_NAMES: [&str; 3] = ["SIDECHAIN INT", "SIDECHAIN EXT", "MIDI"];
const TABS: [&str; 3] = ["GTE", "ENV", "MAP"];
/// ENV editor snap grids: divisions of LENGTH (0 = off).
const GRIDS: [i32; 10] = [0, 2, 3, 4, 6, 8, 12, 16, 24, 32];
const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

// layout (logical units): columns and the three cell rows
const COL_IN: f32 = 10.0;
const COL_SAT: f32 = 84.0;
const COL_HUB: f32 = 232.0;
const COL_OUT: f32 = 522.0;
const CW: f32 = 64.0;
const CH: f32 = 38.0;
const ROW2: f32 = 32.0;
const DISP_Y: f32 = 54.0;
const DISP_H: f32 = 138.0;
const R1: f32 = 200.0;
const R2: f32 = 246.0;
const R3: f32 = 292.0;
/// the divider over the persistent row
const DIV_Y: f32 = 288.0;

#[derive(Clone, Copy)]
enum MenuKind {
    /// a choice parameter: the item id is its index from the parameter's minimum
    Param(usize),
    Palette,
    Size,
    Preset,
    Grid,
    /// ENV SHAPE (saved state, not a host parameter): id = the shape
    EnvShape,
    /// the octave list of a note slot: picking an octave opens its notes (id -1 = ANY)
    NoteOct(usize),
    /// right-click on SAT MODE / MORPH: the modes (id 0..2) and the polarity (10 A>B, 11 B>A)
    SatOpts,
}

/// kind: 0 selectable item, 1 header (dim, not selectable), 2 separator
#[derive(Clone)]
struct MItem {
    label: String,
    kind: u8,
    id: i32,
}

/// Meter ranges: (dB span, dB values labelled), cycled by clicking the bars.
const VU_RANGES: [(f32, &[i32]); 4] = [(48.0, &[-6, -12, -24, -36]), (24.0, &[-3, -6, -12, -18]), (72.0, &[-12, -24, -48, -60]), (12.0, &[-2, -4, -6, -9])];

const MENU_ROWS: usize = 18;
const MENU_ROW_H: f32 = 14.0;

/// Window scale steps (percent of the W x H base size).
const SIZES: [f32; 6] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

struct Menu {
    kind: MenuKind,
    x: f32,
    y: f32,
    items: Vec<MItem>,
    checked: i32,
    scroll: usize,
}

/// Outcome of a file dialog on its worker thread.
pub enum Dlg {
    Pending,
    Cancelled,
    Loaded(Preset),
    Saved(String),
}

mod help;
mod scope;

#[cfg(test)]
pub(crate) use help::copy as help_copy;

pub struct State {
    /// widget interaction state (satcomp-ui); `State` derefs to it
    pub kit: Kit,
    /// packed scope settings (see scope.rs)
    scope_cfg: i32,
    /// scope viewport drag start: (mouse x, mouse y, window step, ceiling step)
    scope_drag: (f32, f32, usize, usize),
    scope_clk: satcomp_ui::scroll::ScrollClock,
    /// animation values from the audio thread, replayed in audio time (see satcomp-ui/src/meter.rs)
    meter: satcomp_ui::meter::MeterReader,
    meter_t: f64,
    scope_t: f64,
    pub app: AppState,
    pub dummy_params: Arc<SatGateParams>,
    pub dummy_shared: Arc<Shared>,
    pub pal: usize,
    pub light: bool,
    pub face: usize,
    logo_pend: f64,
    vt1: usize,
    vt2: usize,
    menu: Option<Menu>,
    // meters
    ivl: f32,
    ivr: f32,
    ihl_l: f32,
    ihl_r: f32,
    ihl_l_t: f64,
    ihl_r_t: f64,
    iclip_t: f64,
    ovl: f32,
    ovr: f32,
    hl_l: f32,
    hl_r: f32,
    hl_l_t: f64,
    hl_r_t: f64,
    clip_lat: bool,
    vu_ri: usize,
    /// I>O as displayed (eased)
    io_disp: f32,
    /// a second checked item in the open menu (SatOpts: the polarity), -1 = none
    menu_check2: i32,
    /// GRID drag start: (mouse y, grid index)
    grid_drag: (f32, usize),
    /// lowest gate gain since the last readout refresh, and the readout
    g_acc: f32,
    rd_g: f32,
    rd_last: f64,
    // sat plot and its draw view
    lut: ShaperLut,
    lut2: ShaperLut,
    curve_edit: bool,
    sym_mode: bool,
    even: bool,
    edit_seen: bool,
    cpt: usize,
    chd: usize,
    /// SQR painting: the last cell painted and the level it got (cells skipped by a fast drag are filled in between).
    sqr_last: (usize, f32),
    chg: bool,
    // window resize grip
    resizing: bool,
    resize_off: (f32, f32),
    pub ptr_pt: (f32, f32),
    pub win_pt: (f32, f32),
    // presets
    factory: Vec<Preset>,
    user: Vec<(String, std::path::PathBuf)>,
    /// 1 = load dialog, 2 = save dialog (run after the frame is drawn)
    pending: u8,
    dlg: Option<Arc<parking_lot::Mutex<Dlg>>>,
    base: Option<(String, Preset)>,
    hold_until: f64,
}

impl State {
    /// Per-frame input snapshot (positions in logical canvas units).
    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        // the egui clock restarts from 0 when the editor reopens while this State lives on: re-base the stored timestamps
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            self.rd_last = now;
            self.hl_l_t = now;
            self.hl_r_t = now;
            self.ihl_l_t = now;
            self.ihl_r_t = now;
            self.iclip_t = -10.0;
            self.hold_until = now;
            self.scope_t = now;
            self.meter_t = now;
        }
    }

    pub fn new(pal: usize, light: bool, face: usize, params: &SatGateParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        let meta = &mut kit.meta;
        for &(n, _, mn, mx, df) in TABLE {
            meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: 1.0 };
        }
        let mut sp = |n: usize, mode: u8, snap: u8, step: f32| {
            meta[n].mode = mode;
            meta[n].snap = snap;
            meta[n].step = step;
        };
        sp(S_THRESH, 0, 0, 0.1);
        sp(S_RMS, 2, 1, 0.1);
        sp(S_SC_HP, 1, 1, 1.0);
        sp(S_SC_LP, 1, 2, 10.0);
        sp(2, 0, 0, 0.5);
        sp(51, 0, 0, 0.5);
        sp(S_LA, 0, 0, 0.1);
        sp(S_ATTACK, 1, 0, 0.01);
        sp(S_HOLD, 2, 1, 1.0);
        sp(S_RELEASE, 1, 0, 1.0);
        sp(S_RED, 0, 0, 0.1);
        sp(S_HYST, 0, 0, 0.1);
        sp(S_ENV_LEN, 1, 0, 1.0);
        sp(S_ENV_OFFSET, 0, 0, 0.1);
        sp(S_OUT_GAIN, 0, 0, 0.1);
        let mut st = Self {
            kit,
            pal,
            light,
            face,
            scope_cfg: params.scope.load(Ordering::Relaxed),
            scope_drag: (0.0, 0.0, 0, 0),
            scope_clk: Default::default(),
            meter: satcomp_ui::meter::MeterReader::new(vec![
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::Peak(0.15),
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::State,
            ]),
            meter_t: 0.0,
            scope_t: 0.0,
            app: AppState::new(),
            dummy_params: Arc::new(SatGateParams::from_defaults(None)),
            dummy_shared: Arc::new(Shared::new()),
            logo_pend: -1.0,
            vt1: 0,
            vt2: 0,
            menu: None,
            ivl: 0.0,
            ivr: 0.0,
            ihl_l: 0.0,
            ihl_r: 0.0,
            ihl_l_t: 0.0,
            ihl_r_t: 0.0,
            iclip_t: -10.0,
            ovl: 0.0,
            ovr: 0.0,
            hl_l: 0.0,
            hl_r: 0.0,
            hl_l_t: 0.0,
            hl_r_t: 0.0,
            clip_lat: false,
            vu_ri: 0,
            io_disp: 0.0,
            menu_check2: -1,
            grid_drag: (0.0, 0),
            g_acc: 1.0,
            rd_g: 1.0,
            rd_last: 0.0,
            lut: ShaperLut::new(0),
            lut2: ShaperLut::new(0),
            curve_edit: false,
            sym_mode: true,
            even: false,
            edit_seen: false,
            cpt: 0,
            chd: 0,
            sqr_last: (0, 0.0),
            chg: false,
            resizing: false,
            resize_off: (0.0, 0.0),
            ptr_pt: (0.0, 0.0),
            win_pt: (W, H),
            factory: presets::factory(),
            user: presets::scan_user(),
            pending: 0,
            dlg: None,
            base: None,
            hold_until: 0.0,
        };
        st.restore_custom(params);
        st
    }

    /// Colours the canvas draws with: the editor preview while editing, else the active scheme.
    pub fn colors(&self) -> [f32; 9] {
        self.app.colors(self.pal, self.light)
    }

    /// The editor state is built before the host restores the project: re-read the saved look every time the window opens.
    pub fn sync_look(&mut self, params: &SatGateParams) {
        let (pal, light) = initial_palette(params);
        self.pal = pal;
        self.light = light;
        self.face = satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed));
        self.scope_cfg = params.scope.load(Ordering::Relaxed);
        self.restore_custom(params);
    }

    /// A project that used a user theme: resolve it from the themes file or the project copy.
    pub fn restore_custom(&mut self, params: &SatGateParams) {
        let pal = self.app.restore_custom(self.pal, &params.custom_theme.lock());
        if pal != self.pal || pal >= satcomp_ui::canvas::PALETTES.len() {
            self.pal = pal;
            params.palette_v2.store(pal as i32, Ordering::Relaxed);
        }
    }

    /// Constant meter / readout values for the theme editor's dummy page.
    pub fn fill_dummy(&self) {
        let d = &self.dummy_shared;
        d.opk[0].store(0.8, Ordering::Relaxed);
        d.opk[1].store(0.5, Ordering::Relaxed);
        d.ipk[0].store(0.7, Ordering::Relaxed);
        d.ipk[1].store(0.6, Ordering::Relaxed);
        d.clip.store(true, Ordering::Relaxed);
        d.g_min.store(0.1, Ordering::Relaxed);
        // drum hits every half second with the gate closing between them; filled once, then the picture stands still
        if d.scope.head() == 0 {
            for i in 0..1600u32 {
                let phase = (i % 250) as f32;
                let amp = if (i / 250) % 2 == 0 { 1.0 } else { 0.7 };
                let pre = 0.08 + 0.9 * amp * (-phase / 30.0).exp() + 0.03 * ((i as f32) * 0.9).sin().abs();
                let out = if phase < 90.0 { pre } else { pre * 0.05 };
                d.scope.push(out, pre);
            }
        }
        for _ in 0..16 {
            d.meter.push([0.6, 0.3, 0.4, 1.0, 0.01, 0.3]);
        }
    }

    /// The parameter snapshot the viewports are drawn from (with the editor's pending writes on top, so they follow the mouse).
    pub fn live_dsp(&self, pr: &SatGateParams) -> GateParams {
        if self.any_pending() {
            pr.to_dsp_over(&|n| self.pending(n))
        } else {
            pr.to_dsp()
        }
    }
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

pub struct Env<'a> {
    pub params: &'a SatGateParams,
    pub setter: &'a ParamSetter<'a>,
    pub shared: &'a Shared,
    pub dsp: GateParams,
}

pub struct Gui<'a> {
    pub s: &'a mut State,
    pub cv: Canvas<'a>,
    pub env: Env<'a>,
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
    fn masked(&self) -> bool {
        self.s.app.edit.is_some()
    }
    fn fmt(&self, n: usize, v: f32) -> String {
        fmt_slot(n, v)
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
        *self.env.params.custom_theme.lock() = encoded;
        self.apply_pal();
    }
    fn commit_light(&mut self, light: bool) {
        self.s.light = light;
        self.env.params.light.store(light, Ordering::Relaxed);
        self.apply_pal();
    }
    fn plugin_key(&self) -> &'static str {
        "satgate"
    }
    fn presets_dir(&self) -> Option<std::path::PathBuf> {
        crate::presets::user_dir()
    }
    fn factory_fill_solid(&self) -> bool {
        true
    }
    fn commit_face(&mut self, face: usize) {
        self.s.face = face;
        self.env.params.font.store(face as i32, Ordering::Relaxed);
        self.cv.set_face(face);
    }
    fn fft_solid(&self) -> Option<bool> {
        Some(self.env.params.fft_solid.load(Ordering::Relaxed))
    }
    fn commit_fft_solid(&mut self, solid: bool) {
        self.env.params.fft_solid.store(solid, Ordering::Relaxed);
    }
    fn fill_label(&self) -> &'static str {
        "SCOPE FILL"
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
        None // the manual comes with the release pass (spec build step 9)
    }
    fn draw_flow(&mut self, r: Rect, byp: bool) {
        self.draw_flow_at(r.x, r.y, r.w, r.h, byp);
    }
    fn about_scroll_drag_start(&mut self) {
        self.vt1 = 0;
        self.vt2 = 0;
    }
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

/// About page copy. Each inner slice is one paragraph, each string one source line.
const ABOUT_TEXT: &[&[&str]] = &[
    &["A gate with a saturator and a drawn envelope.", "Dirt on the hits, silence between them :>"],
    &["[THRESHOLD] opens the gate, [HYSTERESIS] sets how far under it the gate closes again. The key is the input ([SIDECHAIN INT]), the sidechain bus ([SIDECHAIN EXT]) or held [MIDI] notes."],
    &["[PRE-GTE] saturates before the gate, [POST-GTE] after it. [A | B] holds two saturators; [MORPH A>B] sets the resting blend and [DEPTH] lets the gate ([GATE]) or the key level ([LEVEL]) push it towards the other scene."],
    &["The [ENV] tab draws the gate's shape: with [ENV MODE] on, the drawing replaces [ATTACK] / [HOLD] / [RELEASE], once per hit ([ONE-SHOT]) or repeating while the gate is open ([CYCLE])."],
    &["== Meters ==", "[IN] hatched with the threshold marked, [K] the key, [GTE] the gate's reduction, [OUT] solid"],
];
const ABOUT_MISC: &[&str] = &["[Click] a meter to cycle its range", "[Drag] the scope to zoom it and set its time window"];

/// Changelog, newest first.
const CHANGELOG: &[(&str, &[&str])] = &[("v0.1", &["First version: a gate with PRE / POST saturation, two scenes and a drawn envelope."])];

/// Palette index and light flag to start with (`palette-v2`; -1 = not set yet = the first scheme, dark).
pub fn initial_palette(p: &SatGateParams) -> (usize, bool) {
    let v2 = p.palette_v2.load(Ordering::Relaxed);
    if v2 >= 0 {
        return (v2 as usize, p.light.load(Ordering::Relaxed));
    }
    (0, false)
}

fn version_short() -> String {
    if cfg!(test) {
        return "TEST".into();
    }
    // "0.1.0" -> "0.1", a pre-release "0.1.0-a" -> "0.1a" (the alpha builds)
    let v = env!("CARGO_PKG_VERSION");
    let (base, pre) = v.split_once('-').unwrap_or((v, ""));
    format!("{}{}", base.strip_suffix(".0").unwrap_or(base), pre)
}

/// "C4" = 60
/// Keeps every segment's handle (its unbent mid value plus the bend) within closed..open.
/// SQR cells with GRID OFF.
const SQR_CELLS: usize = 16;

/// The drawing's level at the middle of each of `cells` equal cells.
fn step_levels(c: &Curve, cells: usize) -> Vec<f32> {
    (0..cells).map(|i| c.eval(-1.0 + (2 * i + 1) as f64 / cells as f64) as f32).collect()
}

/// A step curve of cell levels: a point where the level changes, the end point holding the last level. None when it would
/// need more points than a curve holds (at 24 / 32 cells with many changes).
fn steps_of(levels: &[f32]) -> Option<Curve> {
    let n = levels.len();
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n + 1);
    for (i, &l) in levels.iter().enumerate() {
        if i == 0 || (l - levels[i - 1]).abs() > 1e-4 {
            pts.push((-1.0 + 2.0 * i as f32 / n as f32, l));
        }
    }
    pts.push((1.0, levels[n - 1]));
    if pts.len() > DRAW_PTS {
        return None;
    }
    let mut c = Curve::from_points(&pts);
    c.set_step(true);
    Some(c)
}

fn clamp_bends(c: &mut Curve) {
    for k in 0..c.n - 1 {
        let (_, by) = c.handle_base(k);
        c.bend[k] = c.bend[k].clamp(-1.0 - by, 1.0 - by);
    }
}

fn note_name(n: i32) -> String {
    format!("{}{}", NOTE_NAMES[n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

fn choice(names: &[&str], v: f32) -> String {
    names[((v + 0.5).floor().max(0.0) as usize).min(names.len() - 1)].to_string()
}

fn hz(v: f32) -> String {
    if v >= 10000.0 {
        format!("{:.1}k", v * 0.001)
    } else if v >= 1000.0 {
        format!("{:.2}k", v * 0.001)
    } else {
        format!("{:.0}Hz", v)
    }
}

/// Display text of a slot's value.
fn fmt_slot(n: usize, v: f32) -> String {
    let n = match n {
        51 => 2,
        52 => 3,
        63 => 62,
        44 => 1,
        _ => n,
    };
    match n {
        1 => shaper_name((v + 0.5).floor() as i32).to_uppercase(),
        2 | 62 | S_SAT_MIX | S_MORPH | S_SPEED | S_ENV_SMOOTH | S_MIX | S_VEL_GATE | S_VEL_SAT => format!("{:.0}%", v),
        3 | S_DRIFT => format!("{:+.0}%", v),
        S_DEPTH => format!("{:.0}%", v),
        S_OS => format!("{}x", 1 << ((v + 0.5).floor().clamp(0.0, 3.0) as i32)),
        S_SOURCE => choice(&SOURCE_NAMES, v),
        S_THRESH | S_HYST => format!("{:.1}dB", v),
        S_RMS => {
            if v < 0.05 {
                "PEAK".into()
            } else {
                format!("{:.1}ms", v)
            }
        }
        S_SC_HP => {
            if v <= 20.5 {
                "OFF".into()
            } else {
                hz(v)
            }
        }
        S_SC_LP => {
            if v >= 19900.0 {
                "OFF".into()
            } else {
                hz(v)
            }
        }
        S_NOTE => {
            let k = (v + 0.5).floor() as i32;
            if k < 0 {
                "ANY".into()
            } else {
                note_name(k)
            }
        }
        S_CH => {
            let k = (v + 0.5).floor() as i32;
            if k <= 0 {
                "ANY".into()
            } else {
                format!("{k}")
            }
        }
        S_LA => format!("{:.1}ms", v),
        S_ATTACK => {
            if v < 10.0 {
                format!("{:.2}ms", v)
            } else {
                format!("{:.1}ms", v)
            }
        }
        S_HOLD | S_RELEASE => format!("{:.0}ms", v),
        S_RED => {
            if v as f64 <= REDUCTION_INF_DB {
                "-INF".into()
            } else {
                format!("{:.1}dB", v)
            }
        }
        S_OUT_GAIN => format!("{:+.1}dB", v),
        S_STAGE => choice(&satgate_dsp::params::STAGES, v),
        S_MODE => choice(&SAT_MODES, v),
        S_ENV_MODE => choice(&ENV_MODES, v),
        S_ENV_CYCLE => choice(&ENV_CYCLES, v),
        S_ENV_LEN => {
            if v >= 1000.0 {
                format!("{:.2}s", v * 0.001)
            } else {
                format!("{:.0}ms", v)
            }
        }
        S_ENV_DIV => choice(&DIV_NAMES, v),
        S_ENV_OFFSET => format!("{:+.1}ms", v),
        S_OUT_MODE => choice(&OUT_MODES, v),
        S_OUT_NOTE => note_name((v + 0.5).floor() as i32),
        S_OUT_CH => format!("CH{:.0}", v),
        _ => format!("{:.1}", v),
    }
}

impl<'a> Gui<'a> {
    /// Push the active scheme's colours into the canvas.
    fn apply_pal(&mut self) {
        let a = self.app.scheme_cols(self.pal, self.light);
        self.cv.bk = [a[0], a[1], a[2]];
        self.cv.fg = [a[3], a[4], a[5]];
        self.cv.ac = [a[6], a[7], a[8]];
    }

    fn refresh_dsp(&mut self) {
        self.env.dsp = self.s.live_dsp(self.env.params);
    }

    /// Dim everything drawn next: `off` = the control does not apply right now (0.35 of the section's level `bd`).
    fn dim_if(&mut self, off: bool, bd: f32) {
        self.set_dk(if off { bd * 0.35 } else { bd });
    }

    // ------------------------------------------------------------------ scenes
    /// 1 while scene B is the one being edited (the A | B switch), else 0.
    fn ab(&self) -> i32 {
        (self.sget(S_AB) + 0.5).floor() as i32
    }

    /// Slot of the edited scene's shaper.
    fn sc_shape(&self) -> usize {
        if self.ab() == 1 {
            44
        } else {
            1
        }
    }

    /// Slot of a scene parameter (drive 2, bias 3, ASYM 62) for the scene being edited.
    fn sc(&self, n: usize) -> usize {
        match (self.ab() == 1, n) {
            (true, 2) => 51,
            (true, 3) => 52,
            (true, 62) => 63,
            _ => n,
        }
    }

    /// The scene parameters as (scene A slot, scene B slot): shaper, drive, bias, ASYM.
    const SCENE_SLOTS: [(usize, usize); 4] = [(1, 44), (2, 51), (3, 52), (62, 63)];

    /// A>B / B>A: copy scene `from` (its parameters and drawn curve) over the other scene.
    fn copy_scene(&mut self, from: i32) {
        for (a, b) in Self::SCENE_SLOTS {
            let (src, dst) = if from == 1 { (b, a) } else { (a, b) };
            let v = self.sget(src);
            self.click_set(dst, v);
        }
        let c = self.env.params.curve_of(from);
        self.env.params.store_curve(1 - from, &c);
    }

    /// INIT A / INIT B: scene `ab` back to the defaults (and a straight drawn curve).
    fn init_scene(&mut self, ab: i32) {
        for (a, b) in Self::SCENE_SLOTS {
            let n = if ab == 1 { b } else { a };
            let d = self.meta[n].def;
            self.click_set(n, d);
        }
        self.env.params.store_curve(ab, &Curve::from_parts(&[(-1.0, -1.0), (1.0, 1.0)], &[]));
    }

    // ------------------------------------------------------------------ widgets
    fn open_menu(&mut self, kind: MenuKind, x: f32, y: f32, items: Vec<String>, checked: usize) {
        let items = items.into_iter().enumerate().map(|(i, label)| MItem { label, kind: 0, id: i as i32 }).collect();
        self.menu = Some(Menu { kind, x, y, items, checked: checked as i32, scroll: 0 });
    }

    /// Button with a hover effect; lit: 0 off, 1 UI colour, 2 accent.
    fn hbtn(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8) -> bool {
        self.hbtn_x(x, y, w, h, s, lit, true)
    }

    /// `toggle`: false for a choice group's buttons (a lit one is the current choice: no hover recolour).
    fn hbtn_x(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8, toggle: bool) -> bool {
        self.help_id(s, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let clicked = hv && self.press && self.act == 0;
        if lit > 0 || hv {
            self.setc((lit > 1) != (toggle && lit > 0 && hv));
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.setc(false);
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, s);
        self.setc(false);
        clicked
    }

    /// Segmented toggle group (one box, shared edges): returns the index that was clicked.
    fn seg(&mut self, x: f32, y: f32, w: f32, h: f32, labels: &[&str], sel: usize) -> Option<usize> {
        let n = labels.len();
        let mut res = None;
        for (i, l) in labels.iter().enumerate() {
            let bx = x + (w * i as f32 / n as f32).floor();
            let bx2 = x + (w * (i + 1) as f32 / n as f32).floor();
            let wi = bx2 - bx + if i + 1 < n { 1.0 } else { 0.0 };
            if self.hbtn_x(bx, y, wi, h, l, (sel == i) as u8, false) {
                res = Some(i);
            }
        }
        res
    }

    /// A choice parameter as a dropdown: `tall` = a full cell (label on top, the choice under it), else one row (label left,
    /// choice right). Click = the list, wheel = steps.
    #[allow(clippy::too_many_arguments)]
    fn drop(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str, names: &[&str], tall: bool) {
        self.help_slot(n, x, y, w, h);
        let mn = self.meta[n].min;
        let last = names.len() as i32 - 1;
        let cur = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            let items = names.iter().map(|s| s.to_string()).collect();
            self.open_menu(MenuKind::Param(n), x, y + h, items, cur as usize);
            self.press = false;
        }
        if hv && self.wheel != 0 {
            let nx = (cur + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last);
            self.click_set(n, nx as f32 + mn);
        }
        let s = names[cur as usize];
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        // the dropdown mark: a small down triangle at the right
        let (tx, ty) = (x + w - 9.0, if tall { y + 5.0 } else { y + ((h - 4.0) * 0.5).floor() });
        self.cv.tri((tx - 3.0, ty), (tx + 3.0, ty), (tx, ty + 4.0));
        if tall {
            self.cv.text(x + 3.0, y + 3.0, lbl);
            self.cv.set_font(2);
            if self.cv.text_w(s) > w - 4.0 {
                self.cv.set_font(1);
            }
            self.cv.textc(x, y + (h * 0.4 + 1.0).floor(), w, s);
        } else if lbl.is_empty() {
            self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w - 10.0, s);
        } else {
            let ty = y + ((h - 8.0) * 0.5).floor();
            self.cv.text(x + 3.0, ty, lbl);
            self.cv.textr(x, ty, w - 14.0, s);
        }
        self.setc(false);
    }

    /// Wheel over a choice / note slot: one step per notch (the kit's wheel moves 3 % of travel, which a short list never
    /// reaches). Consumes the wheel so the cell drawn next does not step it again.
    fn wheel_int(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        if self.hit(x, y, w, h) && self.wheel != 0 && self.menu.is_none() {
            let (mn, mx) = (self.meta[n].min, self.meta[n].max);
            let v = ((self.sget(n) + 0.5).floor() + if self.wheel > 0 { 1.0 } else { -1.0 }).clamp(mn, mx);
            self.click_set(n, v);
            self.wheel = 0;
        }
    }

    /// Right-click over a choice / note / channel slot opens its list: notes go through an octave list first.
    fn rclick_list(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: Option<&[&str]>) {
        if !(self.hit(x, y, w, h) && self.rpress && self.menu.is_none()) {
            return;
        }
        self.rpress = false;
        let mn = self.meta[n].min as i32;
        let cur = (self.sget(n) + 0.5).floor() as i32;
        if n == S_NOTE || n == S_OUT_NOTE {
            let mut items = Vec::new();
            if mn < 0 {
                items.push(MItem { label: "ANY".into(), kind: 0, id: -1 });
                items.push(MItem { label: String::new(), kind: 2, id: -2 });
            }
            items.extend((0..11).map(|o| MItem { label: format!("{} .. {}", note_name(o * 12), note_name((o * 12 + 11).min(127))), kind: 0, id: o }));
            let checked = if cur < 0 { -1 } else { cur / 12 };
            self.menu = Some(Menu { kind: MenuKind::NoteOct(n), x, y: y + h, items, checked, scroll: 0 });
            return;
        }
        let items: Vec<MItem> = match names {
            Some(names) => names.iter().enumerate().map(|(i, s)| MItem { label: s.to_string(), kind: 0, id: i as i32 }).collect(),
            None => (mn..=self.meta[n].max as i32).map(|v| MItem { label: fmt_slot(n, v as f32), kind: 0, id: v - mn }).collect(),
        };
        self.menu = Some(Menu { kind: MenuKind::Param(n), x, y: y + h, items, checked: cur - mn, scroll: 0 });
    }

    /// A choice slot in one short row (label left, value right): drag or wheel steps, right-click = the list.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str, names: &[&str]) {
        self.rclick_list(n, x, y, w, h, Some(names));
        self.wheel_int(n, x, y, w, h);
        self.cell1(n, x, y, w, h, lbl);
    }

    /// Dropdown / stepped-slider combo for a choice slot (SatFilt's): the top button shows the label and opens the list, the
    /// bottom is a stepped slider (drag or wheel steps) that reads the current value. Right-click anywhere = the list.
    #[allow(clippy::too_many_arguments)]
    fn combo(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, label: &str, names: &[&str]) {
        self.help_slot(n, x, y, w, h);
        self.rclick_list(n, x, y, w, h, Some(names));
        let hh = (h * 0.5).floor();
        let mn = self.meta[n].min;
        let last = names.len() as i32 - 1;
        let sel = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        let hv = self.hit(x, y, w, hh);
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            let items = names.iter().map(|s| s.to_string()).collect();
            self.open_menu(MenuKind::Param(n), x, y + hh, items, sel as usize);
            self.press = false;
        }
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, hh);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, hh);
        }
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + ((hh - 8.0) * 0.5).floor(), label);
        self.cv.tri((x + w - 12.0, y + 6.0), (x + w - 4.0, y + 6.0), (x + w - 8.0, y + 11.0));
        self.setc(false);
        let (by, bh) = (y + hh - 1.0, h - hh + 1.0);
        let hv2 = self.hit(x, by + 1.0, w, bh - 1.0);
        self.wheel_int(n, x, by + 1.0, w, bh - 1.0);
        if hv2 && self.press && self.act == 0 && self.menu.is_none() {
            self.begin_drag(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let isact = self.act == n as i32;
        self.setc(isact);
        let sel = ((v - mn + 0.5).floor() as i32).clamp(0, last);
        self.cv.boxr(x, by, w, bh);
        self.cv.set_font(1);
        self.cv.textc(x, by + ((bh - 8.0) * 0.5).floor() - 1.0, w, names[sel as usize]);
        self.cv.fill(x + 2.0, by + bh - 3.0, ((t * (w - 4.0)).floor()).max(1.0), 1.0);
        self.setc(false);
    }

    /// Right-click on the SAT MODE / MORPH cell: the modes and the polarity.
    fn sat_opts_menu(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !(self.hit(x, y, w, h) && self.rpress && self.menu.is_none()) {
            return;
        }
        self.rpress = false;
        let mut items = vec![MItem { label: "SAT MODE".into(), kind: 1, id: -1 }];
        items.extend(SAT_MODES.iter().enumerate().map(|(i, s)| MItem { label: s.to_string(), kind: 0, id: i as i32 }));
        items.push(MItem { label: String::new(), kind: 2, id: -2 });
        items.push(MItem { label: "POLARITY".into(), kind: 1, id: -1 });
        items.push(MItem { label: "A>B".into(), kind: 0, id: 10 });
        items.push(MItem { label: "B>A".into(), kind: 0, id: 11 });
        let mode = (self.sget(S_MODE) + 0.5).floor() as i32;
        self.menu_check2 = if self.sget(S_FLIP) > 0.5 { 11 } else { 10 };
        self.menu = Some(Menu { kind: MenuKind::SatOpts, x, y: y + h, items, checked: mode, scroll: 0 });
    }

    /// MORPH row: the label is the polarity switch (click = A>B / B>A, lit while hovered), the rest drags MORPH.
    fn morph_row(&mut self, x: f32, y: f32, w: f32, h: f32, flip: bool) {
        let lw = 66.0;
        let on_lbl = self.hit(x, y, lw, h);
        if on_lbl && self.press && self.act == 0 && self.menu.is_none() {
            self.click_set(S_FLIP, if flip { 0.0 } else { 1.0 });
            self.press = false;
        }
        let lbl = if flip { "MORPH B>A" } else { "MORPH A>B" };
        self.cell1(S_MORPH, x, y, w, h, lbl);
        self.help_area("flip", x, y, lw, h);
        if on_lbl && self.act == 0 {
            self.setc(false);
            self.cv.fill(x + 1.0, y + 1.0, lw, h - 3.0);
            self.cv.setbg();
            self.cv.set_font(1);
            self.cv.text(x + 3.0, y + ((h - 8.0) * 0.5).floor(), lbl);
            self.setc(false);
        }
    }

    /// ENV CYCLE: FREE | SYNC as two buttons filling the row (no label: the pair reads as the cycle's clock).
    fn env_cycle_row(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let cur = ((self.sget(S_ENV_CYCLE) + 0.5).floor() as usize).min(1);
        self.setc(false);
        if let Some(i) = self.seg(x, y, w, h, &ENV_CYCLES, cur) {
            self.click_set(S_ENV_CYCLE, i as f32);
            self.press = false;
        }
        self.help_slot(S_ENV_CYCLE, x, y, w, h);
    }

    /// Accent-filled cell while `on` (DEPTH away from 0); `centred` = the bar grows from the middle (bipolar).
    #[allow(clippy::too_many_arguments)]
    fn cell_acc(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str, on: bool, centred: bool) {
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            self.begin_drag(n);
        }
        if hv && self.wheel != 0 {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let isact = self.act == n as i32;
        let s = self.fmt(n, v);
        if on {
            self.setc(true);
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.setc(isact);
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, lbl);
        self.cv.set_font(2);
        self.cv.textc_n(x, y + (h * 0.4 + 1.0).floor(), w, &s);
        if centred {
            let (cx, half) = (x + 2.0 + ((w - 4.0) * 0.5).floor(), (w - 4.0) * 0.5);
            let len = ((t - 0.5).abs() * 2.0 * half).floor();
            if len >= 1.0 {
                self.cv.fill(if t < 0.5 { cx - len } else { cx }, y + h - 4.0, len, 2.0);
            }
            self.cv.fill(cx, y + h - 6.0, 1.0, 5.0);
        } else {
            self.cv.fill(x + 2.0, y + h - 4.0, ((t * (w - 4.0)).floor()).max(1.0), 2.0);
        }
        self.setc(false);
    }

    /// SHAPE + DRIVE in one 2 x 1 cell (the owner's CROSSOVER mock): `< NAME >` over the edited scene's shaper (arrows step in
    /// menu order, the name opens the list, right-click too, wheel steps), drawn inverted while scene B is edited; the DRIVE
    /// slider row under it.
    fn shape_combo(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let n = self.sc_shape();
        let hh = (h * 0.5).floor();
        let aw = 18.0;
        let cy = y + hh * 0.5 + 0.5;
        self.help_slot(n, x, y, w, hh);
        let hv = self.hit(x, y, w, hh);
        let sel = (self.sget(n) + 0.5).floor() as i32;
        if hv && self.wheel != 0 && self.menu.is_none() {
            self.click_set(n, shaper_step_clamped(sel, if self.wheel > 0 { -1 } else { 1 }) as f32);
            self.wheel = 0;
        }
        let open = (hv && self.rpress) || (hv && self.press && self.act == 0 && self.mx >= x + aw && self.mx < x + w - aw);
        if open && self.menu.is_none() {
            let items = MENU_ORDER.iter().map(|&i| MItem { label: SHAPER_NAMES[i as usize].to_string(), kind: 0, id: i }).collect();
            self.menu = Some(Menu { kind: MenuKind::Param(n), x: x + aw, y: y + hh, items, checked: sel, scroll: 0 });
            self.press = false;
            self.rpress = false;
        } else if hv && self.press && self.act == 0 && self.menu.is_none() {
            self.click_set(n, shaper_step_clamped(sel, if self.mx < x + aw { -1 } else { 1 }) as f32);
            self.press = false;
        }
        let sel = (self.sget(n) + 0.5).floor() as i32;
        let inv = self.ab() == 1;
        self.setc(false);
        if inv {
            self.cv.fill(x, y, w, hh);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, hh);
        }
        self.cv.fill(x + aw, y, 1.0, hh);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, hh);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((hh - 8.0) * 0.5).floor() + 1.0, w - 2.0 * aw, &shaper_name(sel).to_uppercase());
        self.setc(false);
        let d = self.sc(2);
        self.cell1(d, x, y + hh - 1.0, w, h - hh + 1.0, "DRIVE");
    }

    /// PRE-GTE / POST-GTE: where the saturator sits, a two-way radio stacked in one cell.
    fn stage_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let post = self.sget(S_STAGE) > 0.5;
        let hh = (h * 0.5).floor();
        if self.hbtn_x(x, y, w, hh + 1.0, "PRE-GTE", (!post) as u8, false) {
            self.click_set(S_STAGE, 0.0);
            self.press = false;
        }
        if self.hbtn_x(x, y + hh, w, h - hh, "POST-GTE", post as u8, false) {
            self.click_set(S_STAGE, 1.0);
            self.press = false;
        }
    }

    /// SOURCE: [<] NAME [>], the middle opens the list. SIDECHAIN EXT without a sidechain bus from the host reads in the accent.
    fn source_sel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let aw = 18.0;
        let cy = y + h * 0.5;
        self.help_slot(S_SOURCE, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let sel = ((self.sget(S_SOURCE) + 0.5).floor() as i32).clamp(0, 2);
        if hv && self.wheel != 0 {
            self.click_set(S_SOURCE, (sel + if self.wheel > 0 { -1 } else { 1 }).clamp(0, 2) as f32);
        }
        if hv && self.press && self.act == 0 {
            if self.mx < x + aw {
                self.click_set(S_SOURCE, (sel + 2) as f32 % 3.0);
            } else if self.mx >= x + w - aw {
                self.click_set(S_SOURCE, (sel + 1) as f32 % 3.0);
            } else {
                let items = SOURCE_NAMES.iter().map(|s| s.to_string()).collect();
                self.open_menu(MenuKind::Param(S_SOURCE), x + aw, y + h, items, sel as usize);
            }
            self.press = false;
        }
        let sel = ((self.sget(S_SOURCE) + 0.5).floor() as i32).clamp(0, 2);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        let missing = sel == SRC_EXT && !self.env.shared.sc_present.load(Ordering::Relaxed);
        self.setc(missing);
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, SOURCE_NAMES[sel as usize]);
        self.setc(false);
    }

    /// The ENV editor's snap grid (UI only, saved with the project).
    fn grid_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.help_id("grid", x, y, w, h);
        let g = self.env.params.env_grid.load(Ordering::Relaxed);
        let cur = GRIDS.iter().position(|&v| v == g).unwrap_or(5);
        let items: Vec<String> = GRIDS.iter().map(|&v| if v == 0 { "OFF".to_string() } else { format!("{v} STEPS") }).collect();
        let vals: Vec<String> = GRIDS.iter().map(|&v| if v == 0 { "OFF".to_string() } else { format!("{v}") }).collect();
        if let Some(i) = self.state_combo(ACT_GRID, MenuKind::Grid, x, y, w, h, "GRID", &items, &vals, cur) {
            self.env.params.env_grid.store(GRIDS[i], Ordering::Relaxed);
        }
    }

    /// ENV SHAPE: the ready envelopes (saved state, not a host parameter; spec draft 3, 13.6).
    fn env_shape_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.help_id("env_shape", x, y, w, h);
        let k = self.env.params.env_shape.load(Ordering::Relaxed).clamp(0, ENV_COUNT as i32 - 1);
        let cur = ENV_MENU.iter().position(|&m| m == k).unwrap_or(0);
        let names: Vec<String> = ENV_MENU.iter().map(|&m| ENV_SHAPES[m as usize].to_string()).collect();
        if let Some(i) = self.state_combo(ACT_SHAPE, MenuKind::EnvShape, x, y, w, h, "SHAPE", &names, &names, cur) {
            self.pick_env_shape(ENV_MENU[i]);
        }
    }

    /// The ENV shape bank as persisted.
    fn env_bank(&self) -> EnvBank {
        EnvBank::from_parts(self.env.params.env_shape.load(Ordering::Relaxed), &self.env.params.env_bank.lock())
    }

    fn set_env_bank(&self, b: &EnvBank) {
        self.env.params.env_shape.store(b.shape, Ordering::Relaxed);
        *self.env.params.env_bank.lock() = b.parts();
    }

    /// Switch the drawing to shape `k`: the current drawing stays with its shape, `k`'s last form (or its factory one) plays.
    fn pick_env_shape(&mut self, k: i32) {
        let mut b = self.env_bank();
        if k == b.shape {
            return;
        }
        let c = b.select(k, self.env.params.curve_k(2));
        self.env.params.store_curve_k(2, &c);
        self.set_env_bank(&b);
    }

    /// The drawing, small, with the playhead; double-click = the selected shape's factory form.
    fn env_preview(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.help_id("env_preview", x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            if self.dbl(600) {
                let k = self.env.params.env_shape.load(Ordering::Relaxed);
                self.env.params.store_curve_k(2, &env_template(k));
            }
            self.press = false;
        }
        let c = self.env.params.curve_k(2);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let (ex, ey, ew, eh) = (x + 4.0, y + 4.0, w - 8.0, h - 8.0);
        let py = |vy: f64| (ey + (1.0 - (vy as f32 + 1.0) * 0.5) * (eh - 1.0)).round();
        let k0 = self.dk;
        self.set_dk(k0 * if hv { 0.3 } else { 0.18 });
        let bot = py(-1.0);
        for i in 0..ew as i32 {
            let top = py(c.eval(-1.0 + 2.0 * i as f64 / (ew - 1.0) as f64));
            if bot > top {
                self.cv.fill(ex + i as f32, top, 1.0, bot - top);
            }
        }
        self.set_dk(k0);
        self.setc(false);
        let mut ly = py(c.eval(-1.0));
        for i in 1..ew as i32 {
            let qy = py(c.eval(-1.0 + 2.0 * i as f64 / (ew - 1.0) as f64));
            self.cv.line(ex + i as f32 - 1.0, ly, ex + i as f32, qy);
            ly = qy;
        }
        let ph = self.mval(5);
        if self.env.dsp.env_mode != ENV_OFF && ph >= 0.0 {
            self.setc(true);
            self.cv.fill((ex + ph.clamp(0.0, 1.0) * (ew - 1.0)).floor(), ey, 1.0, eh);
        }
        self.setc(false);
    }

    /// A saved-state choice (not a host parameter) in the combo look: the top opens the list, the bottom steps (drag, one step
    /// per 12 px; wheel); right-click = the list (`kind`, picked in the menu handler). `items` label the list, `vals` the value
    /// row. Returns a step from a drag or the wheel.
    #[allow(clippy::too_many_arguments)]
    fn state_combo(&mut self, act: i32, kind: MenuKind, x: f32, y: f32, w: f32, h: f32, label: &str, items: &[String], vals: &[String], cur: usize) -> Option<usize> {
        let hh = (h * 0.5).floor();
        let last = items.len() - 1;
        let hv = self.hit(x, y, w, hh);
        let (by, bh) = (y + hh - 1.0, h - hh + 1.0);
        let hv2 = self.hit(x, by + 1.0, w, bh - 1.0);
        if (hv || hv2) && self.rpress && self.menu.is_none() {
            self.open_menu(kind, x, y + h, items.to_vec(), cur);
            self.rpress = false;
        }
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            self.open_menu(kind, x, y + hh, items.to_vec(), cur);
            self.press = false;
        }
        if hv2 && self.press && self.act == 0 && self.menu.is_none() {
            self.act = act;
            self.grid_drag = (self.my, cur);
            self.press = false;
        }
        let mut res = None;
        if hv2 && self.wheel != 0 && self.menu.is_none() {
            res = Some((cur as i32 + if self.wheel > 0 { 1 } else { -1 }).clamp(0, last as i32) as usize);
            self.wheel = 0;
        }
        let dragging = self.act == act;
        if dragging && self.down {
            res = Some((self.grid_drag.1 as i32 + ((self.grid_drag.0 - self.my) / 12.0).round() as i32).clamp(0, last as i32) as usize);
        }
        let res = res.filter(|&i| i != cur);
        let show = res.unwrap_or(cur);
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, hh);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, hh);
        }
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + ((hh - 8.0) * 0.5).floor(), label);
        self.cv.tri((x + w - 12.0, y + 6.0), (x + w - 4.0, y + 6.0), (x + w - 8.0, y + 11.0));
        self.setc(dragging);
        self.cv.boxr(x, by, w, bh);
        self.cv.textc_n(x, by + ((bh - 8.0) * 0.5).floor() - 1.0, w, &vals[show]);
        let t = show as f32 / last as f32;
        self.cv.fill(x + 2.0, by + bh - 3.0, ((t * (w - 4.0)).floor()).max(1.0), 1.0);
        self.setc(false);
        res
    }

    /// header logo: left click = next colour scheme, double click = light / dark, right click = scheme list, shift = dice
    fn logo(&mut self, x: f32, y: f32) {
        let hv = self.hit(x, y, 20.0, 20.0);
        if hv && self.shift && self.press && self.act == 0 {
            self.roll_dice();
            self.logo_pend = -1.0;
            self.press = false;
        }
        if hv && self.press && self.act == 0 {
            if self.logo_pend >= 0.0 && self.now - self.logo_pend < 0.3 {
                self.logo_pend = -1.0;
                self.set_light(!self.light);
            } else {
                self.logo_pend = self.now;
            }
            self.press = false;
        }
        if self.logo_pend >= 0.0 && self.now - self.logo_pend >= 0.3 {
            self.logo_pend = -1.0;
            let n = self.app.n_schemes();
            self.set_pal((self.pal + 1) % n);
        }
        if hv && self.rpress {
            self.logo_pend = -1.0;
            let mut items = vec![MItem { label: format!("MODE: {}", if self.light { "LIGHT" } else { "DARK" }), kind: 0, id: 1000 }];
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
            items.extend((0..self.app.n_schemes()).map(|i| MItem { label: self.app.scheme_name(i), kind: 0, id: i as i32 }));
            self.menu = Some(Menu { kind: MenuKind::Palette, x, y: y + 22.0, items, checked: self.pal as i32, scroll: 0 });
        }
        self.setc(false);
        if self.light != hv || self.shift {
            self.cv.fill(x, y, 20.0, 20.0);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, 20.0, 20.0);
            self.setc(false);
        }
        if self.shift {
            self.cv.dice_art(x, y);
        } else {
            self.cv.logo_art(6, x, y);
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ meters
    /// dB position 0..1 on the current meter range
    fn lvf(&self, v: f32) -> f32 {
        let rng = VU_RANGES[self.vu_ri].0;
        ((8.6858896 * v.max(1e-7).ln() + rng) / rng).clamp(0.0, 1.0)
    }

    /// dB ticks beside a meter (the range's labelled values).
    fn meter_ticks(&mut self, x: f32, by: f32, bh: f32) {
        let (rng, labels) = VU_RANGES[self.vu_ri];
        for &db in labels {
            let ty = by + bh - 1.0 - ((bh - 2.0) * ((db as f32 + rng) / rng)).floor();
            self.setc(false);
            self.cv.fill(x, ty, 3.0, 1.0);
        }
        self.setc(false);
    }

    /// A 14-unit lamp: filled while `lit` (accent if `accent`), the label centred.
    fn lamp(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, lit: bool, accent: bool) {
        self.setc(lit && accent);
        if lit {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, lbl);
        self.setc(false);
    }

    /// Input level, hatched L / R bars, with the threshold (accent) and the close level (THRESHOLD - HYSTERESIS, dim) marked
    /// for the audio sources. The IN lamp lights for 1 s after any sample over 0 dBFS. Click the bars to cycle the range.
    fn in_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let pa = sh.ipk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.ipk[1].swap(0.0, Ordering::Relaxed);
        if pa.max(pb) >= 1.0 {
            self.iclip_t = self.now;
        }
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        if self.hit(x, by, w, bh) && self.press && self.act == 0 {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.press = false;
        }
        self.ivl = pa.max(self.ivl * 0.85);
        self.ivr = pb.max(self.ivr * 0.85);
        let now = self.now;
        if pa >= self.ihl_l {
            self.ihl_l = pa;
            self.ihl_l_t = now;
        } else if now - self.ihl_l_t > 1.0 {
            self.ihl_l *= 0.9;
        }
        if pb >= self.ihl_r {
            self.ihl_r = pb;
            self.ihl_r_t = now;
        } else if now - self.ihl_r_t > 1.0 {
            self.ihl_r *= 0.9;
        }
        let bw = ((w - 3.0) * 0.5).floor();
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for (i, (lv, hl)) in [(self.ivl, self.ihl_l), (self.ivr, self.ihl_r)].into_iter().enumerate() {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * self.lvf(lv)).floor();
            let mut ry = by + bh - 2.0;
            let top = by + bh - 1.0 - fh;
            while ry >= top {
                self.cv.fill(bx, ry, bw, 1.0);
                ry -= 2.0;
            }
            if hl > 0.0001 {
                let t = self.lvf(hl);
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * t).floor(), bw, 1.0);
            }
        }
        if self.env.dsp.source != SRC_MIDI {
            self.threshold_marks(x, by, w, bh);
        }
        self.meter_ticks(x + w, by, bh);
        let clip = self.now - self.iclip_t < 1.0;
        self.lamp(x, y, w, lamp, "IN", clip, true);
        self.help_area("in_meter", x, y, w, h);
    }

    /// THRESHOLD (accent, full width) and the close level (dim) across a meter.
    fn threshold_marks(&mut self, x: f32, by: f32, w: f32, bh: f32) {
        let d = self.env.dsp;
        let thr = 10f32.powf(d.thresh as f32 / 20.0);
        let cls = 10f32.powf((d.thresh - d.hyst) as f32 / 20.0);
        let ty = |s: &Self, v: f32| by + bh - 2.0 - ((bh - 3.0) * s.lvf(v)).floor();
        let keep = self.dk;
        if d.hyst > 0.05 {
            self.set_dk(keep * 0.5);
            self.setc(true);
            let yy = ty(self, cls);
            self.cv.fill(x + 1.0, yy, w - 2.0, 1.0);
            self.set_dk(keep);
        }
        self.setc(true);
        let yy = ty(self, thr);
        self.cv.fill(x - 2.0, yy, w + 4.0, 1.0);
        self.setc(false);
    }

    /// The key after its filters (SC INT / SC EXT), solid, with the threshold marked; under MIDI a full bar while the gate is
    /// held. The K lamp lights while the gate is open.
    fn key_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let _ = self.env.shared.kpk.swap(0.0, Ordering::Relaxed); // drained (the animated value comes from the meter ring)
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        if self.hit(x, by, w, bh) && self.press && self.act == 0 {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.press = false;
        }
        let midi = self.env.dsp.source == SRC_MIDI;
        let open = self.mval(3) > 0.5;
        let t = if midi { if open { 1.0 } else { 0.0 } } else { self.lvf(self.mval(2)) };
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        let fh = ((bh - 2.0) * t).floor();
        if fh > 0.0 {
            self.cv.fill(x + 1.0, by + bh - 1.0 - fh, w - 2.0, fh);
        }
        if !midi {
            self.threshold_marks(x, by, w, bh);
        }
        self.lamp(x, y, w, lamp, "K", open, false);
        self.help_area("key_meter", x, y, w, h);
    }

    /// The gate's gain reduction, hanging from the top (0 dB = nothing taken). The GTE lamp lights while the gate is open.
    fn gate_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        if self.hit(x, by, w, bh) && self.press && self.act == 0 {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.press = false;
        }
        let g = self.mval(0).clamp(1e-7, 1.0);
        let t = 1.0 - self.lvf(g);
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        let fh = ((bh - 2.0) * t).floor();
        if fh > 0.0 {
            self.cv.fill(x + 1.0, by + 1.0, w - 2.0, fh);
        }
        self.meter_ticks(x + w, by, bh);
        let open = self.mval(3) > 0.5;
        // the lamp reads the gate's deepest reduction over the last moment (the old row-2 readout)
        let gdb = 20.0 * self.rd_g.max(1e-9).log10();
        let mut gs = if gdb <= -79.95 { "-INF".to_string() } else { format!("{:.1}", if gdb > -0.05 { 0.0 } else { gdb }) };
        self.cv.set_font(1);
        if self.cv.text_w(&gs) > w - 2.0 {
            gs = format!("{:.0}", gdb);
        }
        self.lamp(x, y, w, lamp, &gs, open, false);
        self.help_area("gate_meter", x, y, w, h);
    }

    /// Stereo output level with peak holds; the OUT lamp latches on an over (click it to reset).
    fn out_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let pa = sh.opk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.opk[1].swap(0.0, Ordering::Relaxed);
        if sh.clip.swap(false, Ordering::Relaxed) {
            self.clip_lat = true;
        }
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        if self.hit(x, y, w, lamp) && self.press && self.act == 0 {
            self.clip_lat = false;
            self.hl_l = 0.0;
            self.hl_r = 0.0;
            self.press = false;
        }
        if self.hit(x, by, w, bh) && self.press && self.act == 0 {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.press = false;
        }
        self.ovl = pa.max(self.ovl * 0.85);
        self.ovr = pb.max(self.ovr * 0.85);
        let now = self.now;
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
        let bw = ((w - 3.0) * 0.5).floor();
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for (i, (lv, hl)) in [(self.ovl, self.hl_l), (self.ovr, self.hl_r)].into_iter().enumerate() {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * self.lvf(lv)).floor();
            if fh > 0.0 {
                self.cv.fill(bx, by + bh - 1.0 - fh, bw, fh);
            }
            if hl > 0.0001 {
                let t = self.lvf(hl);
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * t).floor(), bw, 1.0);
            }
        }
        self.meter_ticks(x + w, by, bh);
        let clip = self.clip_lat;
        self.lamp(x, y, w, lamp, "OUT", clip, true);
        self.help_area("out_meter", x, y, w, h);
    }

    /// I>O: the output level against the input level (0.3 s), dB, with a bar either side of the centre (full = 12 dB).
    fn in_out(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        self.io_disp += (io - self.io_disp) * 0.25;
        let io = self.io_disp;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, "I>O");
        let s = if io <= -79.95 { "-INF".to_string() } else { format!("{:+.1}", if io.abs() < 0.05 { 0.0 } else { io }) };
        self.cv.textr_n(x, ty, w - 3.0, &s);
        let cx = x + (w * 0.5).floor();
        let bl = ((io.clamp(-12.0, 12.0) / 12.0).abs() * (w * 0.5 - 3.0)).floor();
        if io >= 0.0 {
            self.cv.fill(cx, y + h - 3.0, bl, 1.0);
        } else {
            self.cv.fill(cx - bl, y + h - 3.0, bl, 1.0);
        }
        self.cv.fill(cx, y + h - 4.0, 1.0, 3.0);
        self.help_area("in_out", x, y, w, h);
    }

    // ------------------------------------------------------------------ sat plot
    fn grid10(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let prev = self.dk;
        self.set_dk(prev * 0.2);
        self.setc(false);
        for i in 1..10 {
            if i == 5 {
                continue;
            }
            let gx = (x + w * i as f32 / 10.0).floor();
            let gy = (y + h * i as f32 / 10.0).floor();
            for k in 0..(h / 2.0).floor() as i32 {
                self.cv.fill(gx, y + k as f32 * 2.0, 1.0, 1.0);
            }
            for k in 0..(w / 2.0).floor() as i32 {
                self.cv.fill(x + k as f32 * 2.0, gy, 1.0, 1.0);
            }
        }
        self.set_dk(prev);
    }

    /// (shaper, drawn curve, drive, bias, ASYM) of scene `ab`.
    fn scene(&self, ab: i32) -> (i32, Curve, f64, f64, f64) {
        let d = &self.env.dsp;
        if ab == 1 {
            (d.shape_b, d.curve_b, d.drive_b, d.bias_b, d.asym_b)
        } else {
            (d.shape, d.curve, d.drive, d.bias, d.asym)
        }
    }

    /// The level the saturator sees (the live dots): the input, or after the gate in POST-GTE.
    fn sat_level(&self) -> f32 {
        let pk = self.ivl.max(self.ivr).min(1.0);
        if self.env.dsp.stage == STAGE_POST {
            pk * self.mval(0).clamp(0.0, 1.0)
        } else {
            pk
        }
    }

    /// The edited scene's static curve over the other scene's (faint), live dots at the level reaching it, the A / B blend
    /// along the bottom edge while the blend is in use. The pencil opens the draw view.
    fn draw_plot(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (ab, ab2) = (self.ab(), 1 - self.ab());
        let (shape, curve, drive, bias_pc, asym_v) = self.scene(ab);
        let sat_on = drive > 0.0 || bias_pc != 0.0;
        let pre = (drive * 0.01 * 36.0 * 0.11512925).exp() as f32;
        let bias = (bias_pc * 0.01) as f32;
        self.lut.sync(shape, &curve);
        let (shape2, curve2, drive2, bias_pc2, asym2) = self.scene(ab2);
        self.lut2.sync(shape2, &curve2);
        let ak = asym_v.clamp(0.0, 100.0) * 0.01;
        let b2 = 2.0 * bias_pc * 0.01;
        let eff = move |l: &ShaperLut, v: f64| {
            let r = 0.5 * (1.0 - ak);
            l.eval(v) * (1.0 - r) - r * l.eval(b2 - v)
        };
        let pen = self.hit(x + w - 19.0, y + 3.0, 16.0, 16.0);
        if pen && self.press && self.act == 0 {
            self.curve_edit = !self.curve_edit;
            self.edit_seen = false;
            if self.curve_edit {
                let sl = self.sc_shape();
                self.click_set(sl, CUSTOM as f32);
                self.sym_mode = self.env.params.curve_of(self.ab()).is_odd();
                self.even = false;
            }
            self.press = false;
        }
        if self.curve_edit {
            if (self.sget(self.sc_shape()) + 0.5).floor() as i32 == CUSTOM {
                self.edit_seen = true;
            } else if self.edit_seen {
                self.curve_edit = false;
            }
        }
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        if !self.curve_edit {
            self.grid10(x + 1.0, y + 1.0, w - 2.0, h - 2.0);
        }
        self.setc(false);
        for i in 0..(w / 2.0).floor() as i32 {
            self.cv.fill(x + i as f32 * 2.0, y + (h / 2.0).floor(), 1.0, 1.0);
        }
        for i in 0..(h / 2.0).floor() as i32 {
            self.cv.fill(x + (w / 2.0).floor(), y + i as f32 * 2.0, 1.0, 1.0);
        }
        self.tool_btn(x + w - 19.0, y + 3.0, if self.curve_edit { 3 } else { 0 }, false);
        if self.curve_edit {
            self.draw_curve_edit(x, y, w, h);
            return;
        }
        if drive2 > 0.0 || bias_pc2 != 0.0 {
            let pre2 = (drive2 * 0.01 * 36.0 * 0.11512925).exp() as f32;
            let bias2 = (bias_pc2 * 0.01) as f32;
            let r2 = 0.5 * (1.0 - asym2.clamp(0.0, 100.0) * 0.01);
            let b22 = 2.0 * bias_pc2 * 0.01;
            let prev = self.dk;
            self.set_dk(prev * 0.35);
            self.setc(false);
            let (mut lx, mut ly) = (0.0, 0.0);
            let un = (w as usize).max(64);
            for i in 0..=un {
                let vx = -1.0 + 2.0 * i as f32 / un as f32;
                let v = (vx * pre2 + bias2) as f64;
                let vy = ((self.lut2.eval(v) * (1.0 - r2) - r2 * self.lut2.eval(b22 - v)) as f32).clamp(-1.0, 1.0);
                let (qx, qy) = (x + (vx + 1.0) * 0.5 * (w - 1.0), y + (1.0 - (vy + 1.0) * 0.5) * (h - 1.0));
                if i > 0 {
                    self.cv.line(lx, ly, qx, qy);
                }
                lx = qx;
                ly = qy;
            }
            self.set_dk(prev);
        }
        let pk = self.sat_level();
        let n = 64;
        let (mut lx, mut ly) = (0.0, 0.0);
        for i in 0..=n {
            let vx = -1.0 + 2.0 * i as f32 / n as f32;
            let vy = if sat_on { eff(&self.lut, (vx * pre + bias) as f64) as f32 } else { vx }.clamp(-1.0, 1.0);
            let px = x + (vx + 1.0) * 0.5 * (w - 1.0);
            let py = y + (1.0 - (vy + 1.0) * 0.5) * (h - 1.0);
            self.setc(sat_on && pk > 0.002 && vx.abs() <= pk);
            if i > 0 {
                self.cv.line(lx, ly, px, py);
            }
            lx = px;
            ly = py;
        }
        if sat_on && pk > 0.002 {
            self.setc(true);
            for s in [1.0f32, -1.0] {
                let vy = (eff(&self.lut, (s * pk * pre + bias) as f64) as f32).clamp(-1.0, 1.0);
                self.cv.fill(x + (s * pk + 1.0) * 0.5 * (w - 1.0) - 1.0, y + (1.0 - (vy + 1.0) * 0.5) * (h - 1.0) - 1.0, 3.0, 3.0);
            }
        }
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, if ab == 1 { "SCENE B" } else { "SCENE A" });
        // the A / B blend in use: a line along the bottom edge from the left (A) towards the right (B)
        if self.env.dsp.blending() {
            let pos = self.mval(1).clamp(0.0, 1.0);
            self.setc(true);
            self.cv.fill(x + 2.0, y + h - 4.0, ((w - 4.0) * pos).floor().max(1.0), 2.0);
            self.setc(false);
            self.cv.text(x + 3.0, y + h - 14.0, "A");
            self.cv.textr(x, y + h - 14.0, w - 3.0, "B");
        }
    }

    /// 16x16 square tool button: 0 pencil, 1 odd, 2 even, 3 close cross.
    fn tool_btn(&mut self, x: f32, y: f32, kind: u8, lit: bool) {
        let hv = self.hit(x, y, 16.0, 16.0);
        self.setc(false);
        if lit || hv {
            self.cv.fill(x, y, 16.0, 16.0);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, 16.0, 16.0);
        }
        let (ox, oy) = (x + 2.0, y + 2.0);
        let l = |s: &Self, a: f32, b: f32, c: f32, d: f32| s.cv.line(ox + a, oy + b, ox + c, oy + d);
        match kind {
            0 => {
                l(self, 9.0, 1.0, 11.0, 3.0);
                l(self, 9.0, 1.0, 1.0, 9.0);
                l(self, 11.0, 3.0, 3.0, 11.0);
                l(self, 1.0, 9.0, 0.0, 12.0);
                l(self, 3.0, 11.0, 0.0, 12.0);
            }
            1 => {
                for w in [(0.0, 11.0), (3.0, 11.0), (5.0, 9.0), (6.0, 6.0), (7.0, 3.0), (9.0, 1.0), (12.0, 1.0)].windows(2) {
                    l(self, w[0].0, w[0].1, w[1].0, w[1].1);
                }
                self.cv.fill(ox + 5.0, oy + 5.0, 2.0, 2.0);
            }
            2 => {
                for w in [(0.0, 2.0), (2.0, 7.0), (4.0, 10.0), (6.0, 11.0), (8.0, 10.0), (10.0, 7.0), (12.0, 2.0)].windows(2) {
                    l(self, w[0].0, w[0].1, w[1].0, w[1].1);
                }
                for k in [0.0, 4.0, 8.0] {
                    self.cv.fill(ox + 6.0, oy + k, 1.0, 2.0);
                }
            }
            _ => {
                l(self, 1.0, 1.0, 11.0, 11.0);
                l(self, 11.0, 1.0, 1.0, 11.0);
            }
        }
        self.setc(false);
    }

    /// Draw view of the edited scene's curve (SatDiff's, narrower): LIN | CRV, then free / odd / even tools left of the close
    /// cross. Click empty space = add a point, drag = move, double click = remove; the hollow handles bend a segment.
    fn draw_curve_edit(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let ab = self.ab();
        let mut c = self.env.params.curve_of(ab);
        let before = c;
        let mut lin = c.linear;
        if let Some(i) = self.seg(x + 3.0, y + 3.0, 56.0, 16.0, &["LIN", "CRV"], if lin { 0 } else { 1 }) {
            lin = i == 0;
            c.linear = lin;
            self.press = false;
        }
        let (pen_x, sym_x, ev_x) = (x + w - 73.0, x + w - 55.0, x + w - 37.0);
        let (hp, hs, he) = (self.hit(pen_x, y + 3.0, 16.0, 16.0), self.hit(sym_x, y + 3.0, 16.0, 16.0), self.hit(ev_x, y + 3.0, 16.0, 16.0));
        if self.press && self.act == 0 {
            let (half, half_b) = {
                let (h, b) = c.right_half();
                if h.is_empty() { (vec![(1.0, 1.0)], vec![0.0]) } else { (h, b) }
            };
            if hp && self.sym_mode {
                self.sym_mode = false;
                self.press = false;
            } else if hs && (!self.sym_mode || self.even) {
                c = if self.sym_mode { Curve::from_half(&half, &half_b, false, lin) } else { Curve::from_half(&c.odd_half_n(DRAW_PTS), &[], false, lin) };
                self.sym_mode = true;
                self.even = false;
                self.press = false;
            } else if he && (!self.sym_mode || !self.even) {
                c = if self.sym_mode { Curve::from_half(&half, &half_b, true, lin) } else { Curve::from_half(&c.even_half_n(DRAW_PTS), &[], true, lin) };
                self.sym_mode = true;
                self.even = true;
                self.press = false;
            }
        }
        let sym = self.sym_mode;
        let m: f32 = if self.even { 1.0 } else { -1.0 };
        let (ex, ey, ew, eh) = (x + 14.0, y + 22.0, w - 28.0, h - 44.0);
        let (px, py) = (|vx: f32| ex + (vx + 1.0) * 0.5 * (ew - 1.0), |vy: f32| ey + (1.0 - (vy + 1.0) * 0.5) * (eh - 1.0));
        let to_v = |mx: f32, my: f32| (((mx - ex) / (ew - 1.0)) * 2.0 - 1.0, 1.0 - ((my - ey) / (eh - 1.0)) * 2.0);
        self.grid10(ex, ey, ew - 1.0, eh - 1.0);
        let (mut hv, mut hb): (Vec<(f32, f32)>, Vec<f32>) = if sym {
            let (h, b) = c.right_half();
            if h.is_empty() { (vec![(1.0, 1.0)], vec![0.0]) } else { (h, b) }
        } else {
            (c.pts().to_vec(), c.bend[..c.n - 1].to_vec())
        };
        let cap = if sym { DRAW_PTS / 2 } else { DRAW_PTS };
        let interior = |i: usize, n: usize| if sym { i + 1 < n } else { i > 0 && i + 1 < n };
        let xlo = |hv: &Vec<(f32, f32)>, i: usize| if i == 0 { if sym { 0.0 } else { -1.0 } } else { hv[i - 1].0 };
        type Hand = (usize, (f32, f32), f32, Option<((f32, f32), f32)>);
        let mut hands: Vec<Hand> = Vec::new();
        if sym {
            let nh = hv.len();
            let first = c.n.saturating_sub(nh);
            for j in 0..nh {
                if j == 0 && !self.even {
                    continue;
                }
                let kf = if j == 0 { first.wrapping_sub(1) } else { first + j - 1 };
                if kf >= c.n - 1 {
                    continue;
                }
                let (xm, by) = c.handle_base(kf);
                let ghost = if j >= 1 && first >= j + 1 {
                    let kl = first - 1 - j;
                    let (gx, gb) = c.handle_base(kl);
                    Some(((gx, gb + c.bend[kl]), gb))
                } else {
                    None
                };
                hands.push((j, (xm, by + c.bend[kf]), by, ghost));
            }
        } else {
            for k in 0..c.n - 1 {
                let (xm, by) = c.handle_base(k);
                hands.push((k, (xm, by + c.bend[k]), by, None));
            }
        }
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
        let pick_hand = |s: &Self, hands: &Vec<Hand>| -> Option<(usize, bool)> {
            let mut best: Option<((usize, bool), f32)> = None;
            for (i, hd) in hands.iter().enumerate() {
                let d = ((s.kit.mx - px((hd.1).0)).powi(2) + (s.kit.my - py((hd.1).1)).powi(2)).sqrt();
                if d <= 5.0 && best.map_or(true, |b| d < b.1) {
                    best = Some(((i, false), d));
                }
                if let Some(((gx, gy), _)) = hd.3 {
                    let d = ((s.kit.mx - px(gx)).powi(2) + (s.kit.my - py(gy)).powi(2)).sqrt();
                    if d <= 5.0 && best.map_or(true, |b| d < b.1) {
                        best = Some(((i, true), d));
                    }
                }
            }
            best.map(|b| b.0)
        };
        let in_box = self.hit(x, y, w, h) && !self.hit(pen_x - 2.0, y, w - (pen_x - x) + 2.0, 22.0) && !self.hit(x, y, 62.0, 22.0);
        if in_box && self.press && self.act == 0 {
            let n = hv.len();
            if let Some(i) = pick(self, &hv) {
                if self.dbl(200 + i as i32) && interior(i, n) {
                    hv.remove(i);
                    if sym {
                        hb[i + 1] = 0.0;
                        hb.remove(i);
                    } else {
                        hb[i - 1] = 0.0;
                        hb.remove(i);
                    }
                    self.last_clk_n = 0;
                } else {
                    self.act = 160;
                    self.cpt = i;
                }
            } else if let Some((hi, ghost)) = pick_hand(self, &hands) {
                let idx = hands[hi].0;
                if self.dbl(300 + idx as i32) {
                    hb[idx] = 0.0;
                    self.last_clk_n = 0;
                } else {
                    self.act = 161;
                    self.chd = hi;
                    self.chg = ghost;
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
                    if sym {
                        hb[at] = 0.0;
                        hb.insert(at + 1, 0.0);
                    } else {
                        hb[at - 1] = 0.0;
                        hb.insert(at, 0.0);
                    }
                    self.act = 160;
                    self.cpt = at;
                    self.last_clk_n = 0;
                }
            }
            self.vt1 = 0;
            self.vt2 = 0;
            self.press = false;
        }
        if self.act == 160 && self.down && self.cpt < hv.len() {
            let (mut vx, mut vy) = to_v(self.mx, self.my);
            let i = self.cpt;
            if sym && vx < 0.0 {
                vx = -vx;
                vy *= m;
            }
            let n = hv.len();
            if interior(i, n) {
                hv[i].0 = vx.clamp(xlo(&hv, i) + MIN_GAP, hv[i + 1].0 - MIN_GAP);
            }
            hv[i].1 = vy.clamp(-1.0, 1.0);
        }
        if self.act == 161 && self.down && self.chd < hands.len() {
            let (_, vy) = to_v(self.mx, self.my);
            let hd = &hands[self.chd];
            let b = match (self.chg, hd.3) {
                (true, Some((_, gbase))) => m * (vy.clamp(-1.0, 1.0) - gbase),
                _ => vy.clamp(-1.0, 1.0) - hd.2,
            };
            hb[hd.0] = b.clamp(-MAX_BEND, MAX_BEND);
        }
        c = if sym { Curve::from_half(&hv, &hb, self.even, lin) } else { Curve::from_points_bends(&hv, &hb, lin) };
        if c != before {
            self.env.params.store_curve(ab, &c);
        }
        let prev = self.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        for i in 0..(ew / 3.0).floor() as i32 {
            let vx = -1.0 + 2.0 * i as f32 / (ew / 3.0).floor();
            self.cv.fill(px(vx), py(vx), 1.0, 1.0);
            self.cv.fill(px(vx), py(1.0), 1.0, 1.0);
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
            if sym && vx <= 0.0 {
                self.setc(true);
                if i % 2 == 0 {
                    self.cv.line(lx, ly, qx, qy);
                }
            } else {
                self.setc(false);
                self.cv.line(lx, ly, qx, qy);
            }
            lx = qx;
            ly = qy;
        }
        // the stretch of the curve the signal reaches at the current drive and bias
        {
            let (_, _, dr, bi, _) = self.scene(ab);
            let (g, b, pk) = ((dr * 0.01 * 36.0 * 0.11512925).exp(), bi * 0.01, self.sat_level() as f64);
            if (dr > 0.0 || bi != 0.0) && pk > 0.0005 {
                let (lo, hi) = ((b - pk * g).max(-1.0) as f32, (b + pk * g).min(1.0) as f32);
                if hi > lo {
                    let keep = self.dk;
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
                }
            }
        }
        self.setc(false);
        let hot = if self.act == 160 { Some(self.cpt) } else { pick(self, &hv) };
        let nh = hv.len();
        for (i, &(vx, vy)) in hv.iter().enumerate() {
            let (qx, qy) = (px(vx).round(), py(vy).round());
            self.setc(hot == Some(i));
            let end = if sym { i + 1 == nh } else { i == 0 || i + 1 == nh };
            if end {
                self.cv.boxr(qx - 2.0, qy - 2.0, 5.0, 5.0);
            } else {
                self.cv.fill(qx - 2.0, qy - 2.0, 5.0, 5.0);
            }
            if sym {
                let (gx, gy) = (px(-vx).round(), py(m * vy).round());
                let pd = self.dk;
                self.set_dk(pd * 0.6);
                self.cv.boxr(gx - 2.0, gy - 2.0, 5.0, 5.0);
                self.set_dk(pd);
            }
        }
        let hot_h = if self.act == 161 { Some(self.chd) } else if hot.is_none() { pick_hand(self, &hands).map(|p| p.0) } else { None };
        let mut now: Vec<(usize, (f32, f32))> = Vec::new();
        if sym {
            let nh = hv.len();
            let first = c.n.saturating_sub(nh);
            for j in 0..nh {
                if (j == 0 && !self.even) || (if j == 0 { first.wrapping_sub(1) } else { first + j - 1 }) >= c.n - 1 {
                    continue;
                }
                let kf = if j == 0 { first - 1 } else { first + j - 1 };
                let (xm, by) = c.handle_base(kf);
                now.push((j, (xm, by + c.bend[kf])));
            }
        } else {
            for k in 0..c.n - 1 {
                let (xm, by) = c.handle_base(k);
                now.push((k, (xm, by + c.bend[k])));
            }
        }
        for (idx, (hx, hy)) in now.iter() {
            let on = hot_h.map_or(false, |hh| hands.get(hh).map_or(false, |hd| hd.0 == *idx));
            let (qx, qy) = (px(*hx).round(), py(*hy).round());
            self.setc(on);
            self.cv.disc(qx, qy, 3.0);
            self.cv.setbg();
            self.cv.disc(qx, qy, 1.6);
            if sym && hands.iter().any(|hd| hd.0 == *idx && hd.3.is_some()) {
                let (gx, gy) = (px(-*hx).round(), py(c.eval(-(*hx) as f64) as f32).round());
                let pd = self.dk;
                self.set_dk(pd * 0.6);
                self.setc(false);
                self.cv.disc(gx, gy, 3.0);
                self.cv.setbg();
                self.cv.disc(gx, gy, 1.6);
                self.set_dk(pd);
            }
        }
        self.setc(false);
        self.tool_btn(pen_x, y + 3.0, 0, !sym);
        self.tool_btn(sym_x, y + 3.0, 1, sym && !self.even);
        self.tool_btn(ev_x, y + 3.0, 2, sym && self.even);
        self.cv.set_font(1);
        let _ = (hp, hs, he);
        let tool = if !sym { "FREE" } else if self.even { "EVEN" } else { "ODD" };
        self.cv.text(x + 3.0, y + h - 11.0, tool);
        self.cv.textr_n(x, y + h - 11.0, w - 3.0, &format!("{}/{}", c.n, DRAW_PTS));
    }

    // ------------------------------------------------------------------ ENV tab
    /// The drawn envelope over LENGTH (x) from closed to open (y). LIN | CRV; click empty space = add a point (on the GRID
    /// unless shift is held), drag = move, double click = remove; the hollow handles bend a segment. The two end points move
    /// in y only. SQR = steps: click or drag sets the level of each GRID cell under the mouse (16 cells with GRID OFF), and
    /// switching to it samples the drawing onto the cells. A playhead follows the envelope while it plays.
    fn env_edit(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let on = d.env_mode != ENV_OFF;
        let keep = self.dk;
        if !on {
            self.set_dk(keep * 0.5);
        }
        let mut c = self.env.params.curve_k(2);
        let before = c;
        let grid = self.env.params.env_grid.load(Ordering::Relaxed).max(0);
        let cells = if grid > 0 { grid as usize } else { SQR_CELLS };
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let mode = if c.step { 2 } else if c.linear { 0 } else { 1 };
        if let Some(i) = self.seg(x + 3.0, y + 3.0, 84.0, 14.0, &["LIN", "CRV", "SQR"], mode) {
            if i == 2 {
                if !c.step {
                    if let Some(s) = steps_of(&step_levels(&c, cells)) {
                        c = s;
                    }
                }
            } else {
                c.step = false;
                c.linear = i == 0;
            }
            self.press = false;
        }
        let (lin, sqr) = (c.linear, c.step);
        let (ex, ey, ew, eh) = (x + 8.0, y + 22.0, w - 16.0, h - 38.0);
        let px = |vx: f32| ex + (vx + 1.0) * 0.5 * (ew - 1.0);
        let py = |vy: f32| ey + (1.0 - (vy + 1.0) * 0.5) * (eh - 1.0);
        let to_v = |mx: f32, my: f32| (((mx - ex) / (ew - 1.0)) * 2.0 - 1.0, 1.0 - ((my - ey) / (eh - 1.0)) * 2.0);
        let shift = self.shift;
        let snap = move |vx: f32| {
            if grid > 0 && !shift {
                let g = grid as f32;
                (((vx + 1.0) * 0.5 * g).round() / g) * 2.0 - 1.0
            } else {
                vx
            }
        };
        // grid and frame (open at the top, closed at the bottom)
        let k0 = self.dk;
        self.set_dk(k0 * 0.25);
        self.setc(false);
        if grid > 0 {
            for i in 1..grid {
                let gx = px(-1.0 + 2.0 * i as f32 / grid as f32).floor();
                for k in 0..(eh / 2.0).floor() as i32 {
                    self.cv.fill(gx, ey + k as f32 * 2.0, 1.0, 1.0);
                }
            }
        }
        for k in 0..(ew / 2.0).floor() as i32 {
            self.cv.fill(ex + k as f32 * 2.0, py(1.0), 1.0, 1.0);
            self.cv.fill(ex + k as f32 * 2.0, py(-1.0), 1.0, 1.0);
            self.cv.fill(ex + k as f32 * 2.0, py(0.0).floor(), 1.0, 1.0);
        }
        self.set_dk(k0);
        let (mut hv, mut hb): (Vec<(f32, f32)>, Vec<f32>) = (c.pts().to_vec(), c.bend[..c.n - 1].to_vec());
        let hands: Vec<(usize, (f32, f32), f32)> = (0..c.n - 1)
            .map(|k| {
                let (xm, by) = c.handle_base(k);
                (k, (xm, by + c.bend[k]), by)
            })
            .collect();
        let pick = |s: &Self, hv: &Vec<(f32, f32)>| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, &(vx, vy)) in hv.iter().enumerate() {
                let dd = ((s.kit.mx - px(vx)).powi(2) + (s.kit.my - py(vy)).powi(2)).sqrt();
                if dd <= 6.0 && best.map_or(true, |b| dd < b.1) {
                    best = Some((i, dd));
                }
            }
            best.map(|b| b.0)
        };
        let pick_hand = |s: &Self| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, hd) in hands.iter().enumerate() {
                let dd = ((s.kit.mx - px((hd.1).0)).powi(2) + (s.kit.my - py((hd.1).1)).powi(2)).sqrt();
                if dd <= 5.0 && best.map_or(true, |b| dd < b.1) {
                    best = Some((i, dd));
                }
            }
            best.map(|b| b.0)
        };
        let in_box = self.hit(x, y + 20.0, w, h - 34.0);
        // SQR: paint the cells' levels (a fast drag fills the cells it skipped, levels in a straight line between)
        let mut painted: Option<Curve> = None;
        if sqr && ((in_box && self.press && self.act == 0) || (self.act == 172 && self.down)) {
            let (vx, vy) = to_v(self.mx, self.my);
            let cell = ((((vx + 1.0) * 0.5) * cells as f32).floor().max(0.0) as usize).min(cells - 1);
            let vy = vy.clamp(-1.0, 1.0);
            let (from, fy) = if self.act == 172 { self.sqr_last } else { (cell, vy) };
            let mut lv = step_levels(&c, cells);
            let (a, b) = (from.min(cell), from.max(cell));
            for (j, l) in lv.iter_mut().enumerate().take(b + 1).skip(a) {
                let f = if b > a { (j as f32 - from as f32) / (cell as f32 - from as f32) } else { 1.0 };
                *l = fy + (vy - fy) * f;
            }
            // a capped drawing (more level changes than points) keeps what it had
            if let Some(s) = steps_of(&lv) {
                painted = Some(s);
            }
            self.sqr_last = (cell, vy);
            if self.press {
                self.act = 172;
                self.press = false;
            }
        }
        if !sqr && in_box && self.press && self.act == 0 {
            let n = hv.len();
            if let Some(i) = pick(self, &hv) {
                if self.dbl(400 + i as i32) && i > 0 && i + 1 < n {
                    hv.remove(i);
                    hb[i - 1] = 0.0;
                    hb.remove(i);
                    self.last_clk_n = 0;
                } else {
                    self.act = 170;
                    self.cpt = i;
                }
            } else if let Some(hi) = pick_hand(self) {
                if self.dbl(500 + hi as i32) {
                    hb[hi] = 0.0;
                    self.last_clk_n = 0;
                } else {
                    self.act = 171;
                    self.chd = hi;
                }
            } else if n < DRAW_PTS {
                let (vx, vy) = to_v(self.mx, self.my);
                let vx = snap(vx.clamp(-1.0, 1.0));
                if let Some(at) = (1..n).find(|&k| hv[k].0 > vx) {
                    if vx - hv[at - 1].0 >= MIN_GAP && hv[at].0 - vx >= MIN_GAP {
                        hv.insert(at, (vx, vy.clamp(-1.0, 1.0)));
                        hb[at - 1] = 0.0;
                        hb.insert(at, 0.0);
                        self.act = 170;
                        self.cpt = at;
                        self.last_clk_n = 0;
                    }
                }
            }
            self.vt1 = 0;
            self.vt2 = 0;
            self.press = false;
        }
        if self.act == 170 && self.down && self.cpt < hv.len() {
            let (vx, vy) = to_v(self.mx, self.my);
            let i = self.cpt;
            let n = hv.len();
            if i > 0 && i + 1 < n {
                hv[i].0 = snap(vx).clamp(hv[i - 1].0 + MIN_GAP, hv[i + 1].0 - MIN_GAP);
            }
            hv[i].1 = vy.clamp(-1.0, 1.0);
        }
        if self.act == 171 && self.down && self.chd < hands.len() {
            let (_, vy) = to_v(self.mx, self.my);
            let hd = hands[self.chd];
            hb[hd.0] = (vy.clamp(-1.0, 1.0) - hd.2).clamp(-MAX_BEND, MAX_BEND);
        }
        if let Some(p) = painted {
            c = p;
        } else if !sqr {
            c = Curve::from_points_bends(&hv, &hb, lin);
            // a bend made before its points moved can leave its handle above open / below closed (outside the box, and the
            // curve clips flat there): pull each one back so the handle stays on the curve inside the display
            clamp_bends(&mut c);
        }
        if c != before {
            // a point added or removed on a stock shape: the drawing becomes CUSTOM (the shape keeps its form from before)
            if c.n != before.n {
                let mut b = self.env_bank();
                if b.edited(&before, &c) {
                    self.set_env_bank(&b);
                }
            }
            self.env.params.store_curve_k(2, &c);
        }
        // the envelope: a faint fill under it, then the line
        let cols = (ew - 1.0).floor() as i32;
        self.set_dk(k0 * 0.18);
        self.setc(false);
        for i in (0..=cols).step_by(2) {
            let vx = -1.0 + 2.0 * i as f32 / cols as f32;
            let top = py(c.eval(vx as f64) as f32).round();
            let bot = py(-1.0).round();
            if bot > top {
                self.cv.fill(ex + i as f32, top, 1.0, bot - top);
            }
        }
        self.set_dk(k0);
        self.setc(false);
        if c.step {
            // the treads and the risers between them
            let p = c.pts();
            for k in 0..c.n - 1 {
                let (x0, x1, y0, y1) = (px(p[k].0).round(), px(p[k + 1].0).round(), py(p[k].1).round(), py(p[k + 1].1).round());
                self.cv.line(x0, y0, x1, y0);
                self.cv.line(x1, y0, x1, y1);
            }
        } else {
            let n = 160;
            let (mut lx, mut ly) = (px(-1.0), py(c.eval(-1.0) as f32));
            for i in 1..=n {
                let vx = -1.0 + 2.0 * i as f32 / n as f32;
                let (qx, qy) = (px(vx), py(c.eval(vx as f64) as f32));
                self.cv.line(lx, ly, qx, qy);
                lx = qx;
                ly = qy;
            }
        }
        // playhead
        let ph = self.mval(5);
        if on && ph >= 0.0 {
            let vx = ph.clamp(0.0, 1.0) * 2.0 - 1.0;
            self.setc(true);
            self.cv.fill(px(vx).floor(), ey, 1.0, eh);
            let vy = c.eval(vx as f64) as f32;
            self.cv.fill(px(vx).floor() - 2.0, py(vy).round() - 2.0, 5.0, 5.0);
            self.setc(false);
        }
        let hot = if sqr { None } else if self.act == 170 { Some(self.cpt) } else { pick(self, &hv) };
        let hv: Vec<(f32, f32)> = c.pts().to_vec();
        let nh = hv.len();
        for (i, &(vx, vy)) in hv.iter().enumerate() {
            let (qx, qy) = (px(vx).round(), py(vy).round());
            self.setc(hot == Some(i));
            if i == 0 || i + 1 == nh {
                self.cv.boxr(qx - 2.0, qy - 2.0, 5.0, 5.0);
            } else {
                self.cv.fill(qx - 2.0, qy - 2.0, 5.0, 5.0);
            }
        }
        let hot_h = if self.act == 171 { Some(self.chd) } else if hot.is_none() { pick_hand(self) } else { None };
        for k in 0..if c.step { 0 } else { c.n - 1 } {
            let (xm, by) = c.handle_base(k);
            let (qx, qy) = (px(xm).round(), py(by + c.bend[k]).round());
            self.setc(hot_h == Some(k));
            self.cv.disc(qx, qy, 3.0);
            self.cv.setbg();
            self.cv.disc(qx, qy, 1.6);
        }
        // labels: the mode at the left, LENGTH at the right
        self.setc(false);
        self.cv.set_font(1);
        let mode = match d.env_mode {
            ENV_OFF => "OFF: GATE A/H/R",
            1 => "ONE-SHOT",
            _ => "CYCLE",
        };
        self.cv.text(x + 4.0, y + h - 12.0, mode);
        let len = if d.env_cycle == 1 {
            let s = self.env.shared.env_len_s.load(Ordering::Relaxed);
            format!("{} = {:.0}ms", DIV_NAMES[d.env_div.clamp(0, 19) as usize], s * 1000.0)
        } else {
            fmt_slot(S_ENV_LEN, d.env_len as f32)
        };
        self.cv.textr_n(x, y + h - 12.0, w - 4.0, &len);
        self.cv.textr(x, y + 6.0, w - 4.0, &format!("{}/{} PTS", c.n, DRAW_PTS));
        self.set_dk(keep);
        self.setc(false);
    }

    /// MAP tab: the MIDI out mapping is the finishing feature (spec build step 8).
    fn map_placeholder(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(2);
        self.cv.textc(x, y + h * 0.5 - 12.0, w, "MIDI OUT MAP");
        self.cv.set_font(1);
        let keep = self.dk;
        self.set_dk(keep * 0.5);
        self.setc(false);
        self.cv.textc(x, y + h * 0.5 + 4.0, w, "NOT BUILT YET: THE FINISHING PASS");
        self.set_dk(keep);
        self.help_area("map", x, y, w, h);
    }

    // ------------------------------------------------------------------ window
    fn cur_scale(&self) -> f32 {
        self.env.params.editor_state.size().0 as f32 / W
    }

    fn request_scale(&mut self, scale: f32) {
        let sc = scale.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        if (sc - self.cur_scale()).abs() > 0.001 {
            self.env.params.editor_state.set_requested_size(((W * sc).round() as u32, (H * sc).round() as u32));
        }
    }

    /// Bottom-right grip: drag = aspect-locked resize in 25% steps, right-click = size menu.
    fn resize_grip(&mut self) {
        let (gx, gy, gw, gh) = (W - 16.0, H - 16.0, 16.0, 16.0);
        let hv = self.hit(gx, gy, gw, gh);
        if hv && self.press && self.act == 0 {
            self.resizing = true;
            self.resize_off = (self.win_pt.0 - self.ptr_pt.0, self.win_pt.1 - self.ptr_pt.1);
            self.press = false;
        }
        if hv && self.rpress {
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            self.open_menu(MenuKind::Size, gx - 40.0, gy - 90.0, items, cur);
        }
        if self.resizing {
            if self.down {
                let (cw, _) = self.env.params.editor_state.size();
                let caught_up = (self.win_pt.0 - cw as f32).abs() < 1.5;
                if caught_up {
                    let w = (self.ptr_pt.0 + self.resize_off.0) / W;
                    let h = (self.ptr_pt.1 + self.resize_off.1) / H;
                    self.request_scale((w.min(h) * 4.0).round() / 4.0);
                }
            } else {
                self.resizing = false;
            }
        }
        self.set_dk(1.0);
        self.setc(self.resizing);
        for o in [4.0, 8.0, 12.0] {
            self.cv.line(W - 1.0, H - 1.0 - o, W - 1.0 - o, H - 1.0);
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ popup menu
    fn menu_geom(&self) -> Option<(f32, f32, f32, f32, usize)> {
        let m = self.menu.as_ref()?;
        let tw = m.items.iter().map(|i| self.cv.text_w(&i.label)).fold(0.0, f32::max);
        let rows = m.items.len().min(MENU_ROWS);
        let (mw, mh) = (tw + 26.0, MENU_ROW_H * rows as f32 + 2.0);
        let x = m.x.min(W - mw).max(0.0);
        let y = m.y.min(H - mh).max(0.0);
        Some((x, y, mw, mh, rows))
    }

    fn menu_frame(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let inside = self.hit(x, y, mw, mh);
        let row = ((self.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        let mut chosen: Option<(i32, MenuKind, f32, f32)> = None;
        let mut close = false;
        let (wheel, press, rpress) = (self.wheel, self.press, self.rpress);
        if let Some(m) = self.menu.as_mut() {
            if wheel != 0 && m.items.len() > rows {
                let max = m.items.len() - rows;
                m.scroll = (m.scroll as i32 - wheel).clamp(0, max as i32) as usize;
            }
            if press {
                if inside && row >= 0 && (row as usize) < rows {
                    if let Some(it) = m.items.get(m.scroll + row as usize) {
                        if it.kind == 0 {
                            chosen = Some((it.id, m.kind, m.x, m.y));
                        } else {
                            return self.eat_menu_input();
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
            if let Some((id, kind, mx, my)) = chosen {
                match kind {
                    MenuKind::Param(n) => {
                        let mn = self.meta[n].min;
                        self.click_set(n, id as f32 + mn);
                    }
                    MenuKind::Palette if id >= 1000 => self.set_light(!self.light),
                    MenuKind::Palette => self.set_pal(id as usize),
                    MenuKind::Size => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
                    MenuKind::Grid => self.env.params.env_grid.store(GRIDS[(id as usize).min(GRIDS.len() - 1)], Ordering::Relaxed),
                    MenuKind::EnvShape => self.pick_env_shape(ENV_MENU[(id as usize).min(ENV_COUNT - 1)]),
                    MenuKind::Preset => self.preset_action(id),
                    MenuKind::SatOpts if id >= 10 => self.click_set(S_FLIP, (id - 10) as f32),
                    MenuKind::SatOpts => self.click_set(S_MODE, id as f32),
                    MenuKind::NoteOct(n) if id < 0 => self.click_set(n, -1.0),
                    MenuKind::NoteOct(n) => {
                        // the octave's notes, in place of the octave list
                        let mn = self.meta[n].min as i32;
                        let cur = (self.sget(n) + 0.5).floor() as i32;
                        let items = (id * 12..(id * 12 + 12).min(128)).map(|k| MItem { label: note_name(k), kind: 0, id: k - mn }).collect();
                        self.menu = Some(Menu { kind: MenuKind::Param(n), x: mx, y: my, items, checked: cur - mn, scroll: 0 });
                        self.eat_menu_input();
                        return;
                    }
                }
            }
        }
        self.eat_menu_input();
    }

    fn eat_menu_input(&mut self) {
        self.press = false;
        self.rpress = false;
        self.wheel = 0;
    }

    fn menu_draw(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let Some(m) = self.menu.as_ref() else { return };
        let items: Vec<MItem> = m.items.iter().skip(m.scroll).take(rows).cloned().collect();
        let checked = m.checked;
        let check2 = if matches!(m.kind, MenuKind::SatOpts) { self.menu_check2 } else { -1 };
        let (more_up, more_down) = (m.scroll > 0, m.scroll + rows < m.items.len());
        self.cv.dk = 1.0;
        self.cv.setbg();
        self.cv.fill(x, y, mw, mh);
        self.setc(false);
        self.cv.boxr(x, y, mw, mh);
        self.cv.set_font(1);
        let hov = ((self.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        for (i, it) in items.iter().enumerate() {
            let iy = y + 1.0 + i as f32 * MENU_ROW_H;
            match it.kind {
                2 => {
                    self.setc(false);
                    self.cv.fill(x + 4.0, iy + 6.0, mw - 8.0, 1.0);
                }
                1 => {
                    self.cv.dk = 0.5;
                    self.setc(false);
                    self.cv.text(x + 6.0, iy + 1.0, &it.label);
                    self.cv.dk = 1.0;
                }
                _ => {
                    let hot = self.hit(x, y, mw, mh) && hov == i as i32;
                    self.setc(false);
                    if hot {
                        self.cv.fill(x + 1.0, iy, mw - 2.0, MENU_ROW_H);
                        self.cv.setbg();
                    }
                    if it.id == checked || it.id == check2 {
                        self.cv.fill(x + 5.0, iy + 5.0, 4.0, 4.0);
                    }
                    self.cv.text(x + 14.0, iy + 1.0, &it.label);
                }
            }
        }
        self.setc(false);
        if more_up {
            self.cv.tri((x + mw - 10.0, y + 7.0), (x + mw - 4.0, y + 7.0), (x + mw - 7.0, y + 3.0));
        }
        if more_down {
            self.cv.tri((x + mw - 10.0, y + mh - 7.0), (x + mw - 4.0, y + mh - 7.0), (x + mw - 7.0, y + mh - 3.0));
        }
    }

    // ------------------------------------------------------------------ presets
    fn preset_name(&self) -> String {
        self.env.params.preset_name.lock().clone()
    }

    fn set_preset_name(&mut self, n: &str) {
        *self.env.params.preset_name.lock() = n.to_string();
    }

    fn apply_preset(&mut self, p: &Preset) {
        for (n, v) in p.writes() {
            self.click_set(n, v);
        }
        for (k, c) in p.drawn().iter().enumerate() {
            self.env.params.store_curve_k(k, c);
        }
        self.set_env_bank(&p.env_bank());
        self.set_preset_name(&p.name);
        self.base = None;
        self.hold_until = self.now + 0.6;
    }

    /// True when the live parameters differ from the loaded preset (drives the *NAME* marker).
    fn is_modified(&mut self) -> bool {
        if self.now < self.hold_until {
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
            if presets::EXCLUDED.contains(&id) {
                continue;
            }
            let want = b.params.get(id).copied().unwrap_or(df).clamp(mn, mx);
            let have = self.sget(n);
            if (want - have).abs() > 2e-4 * want.abs().max(have.abs()) + 1e-4 {
                return true;
            }
        }
        b.drawn() != self.env.params.curves() || b.env_bank() != self.env_bank()
    }

    fn capture(&self, name: &str) -> Preset {
        Preset::capture(name, |n| self.sget(n), &self.env.params.curves()).with_env_bank(&self.env_bank())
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
        self.factory
            .iter()
            .position(|p| p.name == cur)
            .or_else(|| self.user.iter().position(|u| u.0 == cur).map(|i| i + self.factory.len()))
    }

    fn step_preset(&mut self, dir: i32) {
        self.user = presets::scan_user();
        let n = self.preset_count() as i32;
        let next = match self.preset_index() {
            Some(i) => (i as i32 + dir).rem_euclid(n),
            None => {
                if dir > 0 {
                    0
                } else {
                    n - 1
                }
            }
        };
        if let Some(p) = self.preset_at(next as usize) {
            self.apply_preset(&p);
        }
    }

    fn open_preset_menu(&mut self, x: f32, y: f32) {
        self.user = presets::scan_user();
        let mut items = vec![
            MItem { label: "Initialize preset".into(), kind: 0, id: 1 },
            MItem { label: "Load preset...".into(), kind: 0, id: 0 },
            MItem { label: String::new(), kind: 2, id: -1 },
            MItem { label: "FACTORY".into(), kind: 1, id: -1 },
        ];
        for (i, p) in self.factory.iter().enumerate().skip(1) {
            items.push(MItem { label: p.name.clone(), kind: 0, id: 1000 + i as i32 });
        }
        if !self.user.is_empty() {
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
            items.push(MItem { label: "USER".into(), kind: 1, id: -1 });
            for (i, u) in self.user.iter().enumerate() {
                items.push(MItem { label: u.0.clone(), kind: 0, id: 2000 + i as i32 });
            }
        }
        let checked = match self.preset_index() {
            Some(0) => 1,
            Some(i) if i < self.factory.len() => 1000 + i as i32,
            Some(i) => 2000 + (i - self.factory.len()) as i32,
            None => -1,
        };
        self.menu = Some(Menu { kind: MenuKind::Preset, x, y, items, checked, scroll: 0 });
    }

    fn preset_action(&mut self, id: i32) {
        match id {
            0 => self.pending = 1,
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

    /// File dialogs run on a worker thread (a modal panel inside the frame callback re-enters the host's event handling).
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
                let snapshot = self.capture(&def);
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

    /// Preset bar (header, over the hub): save | name dropdown | prev next | ?
    fn preset_bar(&mut self, y: f32, h: f32) {
        let (sx, nx, nw, ax, qx) = (232.0, 250.0, 140.0, 390.0, 430.0);
        if self.hbtn(sx, y, h, h, "", 0) {
            self.pending = 2;
        }
        self.help_area("save", sx, y, h, h);
        let hv = self.hit(sx, y, h, h);
        if hv {
            self.cv.setbg();
        } else {
            self.setc(false);
        }
        self.cv.boxr(sx + 4.0, y + 3.0, 11.0, 11.0);
        self.cv.fill(sx + 7.0, y + 3.0, 5.0, 4.0);
        self.cv.boxr(sx + 6.0, y + 8.0, 7.0, 6.0);
        self.setc(false);
        let name = self.preset_name();
        let shown = if name.is_empty() || name == "INIT" { "-- INIT --".to_string() } else { name };
        let hv = self.hit(nx, y, nw, h);
        if hv && self.press && self.act == 0 {
            self.open_preset_menu(nx, y + h);
            self.press = false;
        }
        self.help_area("preset", nx, y, nw, h);
        self.setc(false);
        self.cv.boxr(nx, y, nw + 1.0, h);
        self.cv.set_font(2);
        let modified = self.is_modified();
        let mut t = shown;
        while self.cv.text_w(&t) > if modified { nw - 18.0 } else { nw - 8.0 } && t.chars().count() > 3 {
            t.pop();
        }
        if modified {
            t = format!("*{t}*");
        }
        self.cv.textc(nx, y + ((h - 8.0) * 0.5).floor(), nw, &t);
        for (i, dir) in [(0, -1), (1, 1)] {
            let x = ax + i as f32 * h;
            if self.hbtn(x, y, h, h, "", 0) {
                self.step_preset(dir);
            }
            self.help_area("prev_next", x, y, h, h);
            if self.hit(x, y, h, h) {
                self.cv.setbg();
            } else {
                self.setc(false);
            }
            let (cx, cy) = (x + h * 0.5, y + h * 0.5);
            if dir < 0 {
                self.cv.tri((cx + 2.0, cy - 3.0), (cx + 2.0, cy + 3.0), (cx - 2.0, cy));
            } else {
                self.cv.tri((cx - 2.0, cy - 3.0), (cx - 2.0, cy + 3.0), (cx + 2.0, cy));
            }
            self.setc(false);
        }
        self.help_btn(qx, y, h);
        self.setc(false);
    }

    /// Oversampling dropdown (header): 1x 2x 4x 8x of the saturator.
    fn os_dropdown(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let os = ((self.sget(S_OS) + 0.5).floor() as i32).clamp(0, 3);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            let items = (0..4).map(|i| format!("{}x OVERSAMPLE", 1 << i)).collect();
            self.open_menu(MenuKind::Param(S_OS), x, y + h, items, os as usize);
            self.press = false;
        }
        if hv && self.wheel != 0 {
            self.click_set(S_OS, (os + if self.wheel > 0 { -1 } else { 1 }).clamp(0, 3) as f32);
        }
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(2);
        self.cv.textc_n(x, y + ((h - 8.0) * 0.5).floor(), w, &format!("{}x", 1 << os));
        self.setc(false);
    }

    /// About page signal flow: IN > GATE / SAT in the order STAGE sets > OUT. A stage lights while it works (the gate while
    /// open, the saturator while it has drive or bias).
    fn draw_flow_at(&mut self, x: f32, y: f32, w: f32, h: f32, byp: bool) {
        let prev = self.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let d = self.env.dsp;
        let post = d.stage == STAGE_POST;
        let sat_on = d.drive > 0.0 || d.bias != 0.0 || d.blending();
        let open = self.mval(3) > 0.5;
        let names = if post { ["IN", "GATE", "SAT", "OUT"] } else { ["IN", "SAT", "GATE", "OUT"] };
        let lit = if post { [false, open, sat_on, false] } else { [false, sat_on, open, false] };
        let bw = [34.0, 48.0, 48.0, 38.0];
        let n = names.len();
        let gap = (w - 24.0 - bw.iter().sum::<f32>()) / (n - 1) as f32;
        let (cy, bh) = (y + 50.0, 22.0);
        let mut bx = [0.0f32; 4];
        let mut cx = x + 12.0;
        for i in 0..n {
            bx[i] = cx;
            cx += bw[i] + gap;
        }
        self.setc(false);
        for i in 0..n - 1 {
            let (g0, g1) = (bx[i] + bw[i], bx[i + 1]);
            self.cv.fill(g0, cy, g1 - g0 - 3.0, 1.0);
            self.cv.tri((g1 - 4.0, cy - 3.0), (g1 - 4.0, cy + 4.0), (g1, cy + 0.5));
        }
        for i in 0..n {
            let (bxl, byt) = (bx[i], cy - bh * 0.5 + 0.5);
            self.setc(false);
            if lit[i] {
                self.cv.fill(bxl, byt, bw[i], bh);
                self.cv.setbg();
            } else {
                self.cv.setbg();
                self.cv.fill(bxl + 1.0, byt + 1.0, bw[i] - 2.0, bh - 2.0);
                self.setc(false);
                self.cv.boxr(bxl, byt, bw[i], bh);
            }
            self.cv.textc(bxl, byt + 7.0, bw[i], names[i]);
            self.setc(false);
        }
        self.set_dk(prev);
        self.cv.text(x + 6.0, y + h - 15.0, if post { "POST-GTE: GATE, THEN SATURATE" } else { "PRE-GTE: SATURATE, THEN GATE" });
        let _ = byp;
    }

    // ------------------------------------------------------------------ main frame
    pub fn frame(&mut self) {
        self.meter_tick();
        let editing = self.app.editing();
        self.begin_frame_editing();
        if editing {
            self.logo_pend = -1.0;
            self.curve_edit = false;
            self.menu = None;
        }
        // the gate readout (lowest gain since the last refresh) refreshes ~8x/s
        let gm = self.env.shared.g_min.swap(1.0, Ordering::Relaxed);
        self.g_acc = self.g_acc.min(gm);
        if self.now - self.rd_last >= 0.12 {
            self.rd_last = self.now;
            self.rd_g = self.g_acc;
            self.g_acc = 1.0;
        }
        self.refresh_dsp();
        self.menu_frame();

        // drag update (single active widget). act 1..99 = slider (vertical drag); act >= 100 = viewport drags
        if self.act != 0 && self.act < 100 {
            let a = self.act as usize;
            if self.down {
                let t_new = (self.act_t + (self.last_my - self.my) * if self.shift { 0.0008 } else { 0.006 }).clamp(0.0, 1.0);
                self.act_t = t_new;
                self.commit(a, t_new);
            } else {
                self.end_touch(a);
                self.act = 0;
            }
        }
        if self.act >= 100 && !self.down {
            let (v1, v2) = (self.vt1, self.vt2);
            if v1 > 0 {
                self.end_touch(v1);
            }
            if v2 > 0 {
                self.end_touch(v2);
            }
            self.act = 0;
        }
        self.last_my = self.my;

        let byp = self.sget(S_BYPASS) > 0.5;

        // ---------- header: logo, title, oversampling, preset bar, UI scale, BYPASS
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = version_short();
        let tw = self.cv.header_title_w("SATGATE", &ver, 140.0);
        let over = self.hit(31.0, 6.0, tw + 6.0, 20.0);
        if over && self.press && self.act == 0 {
            let pal = self.pal;
            self.app.toggle_about(pal);
            self.press = false;
        }
        self.cv.header_title(34.0, 16.0, 20.0, "SATGATE", &ver, 140.0, over);
        self.help_area("logo", 10.0, 6.0, 20.0, 20.0);
        self.help_area("title", 31.0, 6.0, tw + 6.0, 20.0);
        self.os_dropdown(180.0, 7.0, 42.0, 18.0);
        self.help_area("os", 180.0, 7.0, 42.0, 18.0);
        self.preset_bar(7.0, 18.0);
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.hbtn(452.0, 7.0, 60.0, 18.0, &label, 0) {
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            self.open_menu(MenuKind::Size, 452.0, 25.0, items, cur);
        }
        self.help_area("ui_scale", 452.0, 7.0, 60.0, 18.0);
        self.setc(false);
        if self.hbtn(COL_OUT, 6.0, 68.0, 20.0, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }

        if self.app.about > 0 {
            self.draw_about(Rect::new(10.0, DISP_Y, 580.0, 276.0), byp);
        } else {
            self.main_page(byp, editing);
        }
        self.set_dk(1.0);

        self.resize_grip();
        self.help_area("ui_scale", W - 16.0, H - 16.0, 16.0, 16.0);
        self.menu_draw();
        self.help_draw();
        self.poll_dialog();
        self.run_pending();
        if editing {
            self.unmask_in();
            let osk = self.app.osk_open();
            if osk {
                self.mask_in();
            }
            self.theme_picker(Rect::new(COL_HUB, DISP_Y, 280.0, DISP_H));
            if osk {
                self.unmask_in();
                self.theme_osk(Rect::new(COL_HUB, DISP_Y, 280.0, DISP_H));
            }
        }
    }

    fn main_page(&mut self, byp: bool, editing: bool) {
        let bd = if byp { 0.5 } else { 1.0 };
        let d = self.env.dsp;
        let midi = d.source == SRC_MIDI;
        let env_on = d.env_mode != ENV_OFF;
        let tab = self.env.params.hub_tab.load(Ordering::Relaxed).clamp(0, 2) as usize;
        // the live A / B blend shows on MORPH's value bar (accent, with a mark at the blend in use)
        // (with FLIP, MORPH reads from scene B: the live mark too)
        let pos = self.mval(1).clamp(0.0, 1.0);
        let pos = if d.morph_flip { 1.0 - pos } else { pos };
        self.kit.modv[S_MORPH] = if d.blending() && d.sat_mode != MODE_PHASE { pos * 100.0 } else { f32::NAN };

        // ---------- row 2: CUE | A B, A>B, INIT | SOURCE, the hub tabs | the gate readout
        self.dim_if(midi, bd);
        let cue = self.sget(S_CUE) > 0.5;
        if self.hbtn(COL_IN, ROW2, CW, 16.0, "CUE", if cue { 2 } else { 0 }) && !midi {
            self.click_set(S_CUE, if cue { 0.0 } else { 1.0 });
        }
        self.set_dk(bd);
        let sat_on = d.sat_on;
        if self.hbtn(COL_SAT, ROW2, 30.0, 16.0, "SAT", sat_on as u8) {
            self.click_set(S_SAT_ON, if sat_on { 0.0 } else { 1.0 });
        }
        let abi = self.ab().clamp(0, 1) as usize;
        if let Some(i) = self.seg(COL_SAT + 34.0, ROW2, 36.0, 16.0, &["A", "B"], abi) {
            self.click_set(S_AB, i as f32);
            self.press = false;
        }
        self.help_area("ab", COL_SAT + 34.0, ROW2, 36.0, 16.0);
        let (me, other) = if abi == 1 { ("B", "A") } else { ("A", "B") };
        if self.hbtn(COL_SAT + 74.0, ROW2, 32.0, 16.0, &format!("{me}>{other}"), 0) {
            self.copy_scene(abi as i32);
        }
        if self.hbtn(COL_SAT + 110.0, ROW2, 28.0, 16.0, &format!("*{me}"), 0) {
            self.init_scene(abi as i32);
        }
        self.source_sel(COL_HUB, ROW2, 164.0, 16.0);
        if let Some(i) = self.seg(404.0, ROW2, 108.0, 16.0, &TABS, tab) {
            self.env.params.hub_tab.store(i as i32, Ordering::Relaxed);
            self.press = false;
        }
        if env_on {
            // ENV is on: a dot on its tab, so it shows from the other tabs too
            self.setc(tab != 1);
            if tab == 1 {
                self.cv.setbg();
            }
            self.cv.fill(404.0 + 72.0 - 6.0, ROW2 + 3.0, 3.0, 3.0);
            self.setc(false);
        }
        self.in_out(COL_OUT, ROW2, 68.0, 16.0);

        // ---------- display row: meters | sat plot | the tab's display | meters
        let tab = self.env.params.hub_tab.load(Ordering::Relaxed).clamp(0, 2) as usize;
        self.in_meter(COL_IN, DISP_Y, 40.0, DISP_H);
        self.key_meter(COL_IN + 46.0, DISP_Y, 18.0, DISP_H);
        self.draw_plot(COL_SAT, DISP_Y, 138.0, DISP_H);
        self.help_area(if self.curve_edit { "draw" } else { "plot" }, COL_SAT, DISP_Y, 138.0, DISP_H);
        self.help_area("draw", COL_SAT + 138.0 - 19.0, DISP_Y + 3.0, 16.0, 16.0);
        match tab {
            0 => {
                self.draw_scope(COL_HUB, DISP_Y, 280.0, 119.0);
                self.help_area("scope", COL_HUB, DISP_Y, 280.0, 119.0);
                self.scope_row(COL_HUB, DISP_Y + 121.0, 280.0);
            }
            1 => {
                self.env_edit(COL_HUB, DISP_Y, 280.0, DISP_H);
                self.help_area("env", COL_HUB, DISP_Y + 20.0, 280.0, DISP_H - 20.0);
            }
            _ => {
                self.set_dk(bd * 0.5);
                self.map_placeholder(COL_HUB, DISP_Y, 280.0, DISP_H);
                self.set_dk(bd);
            }
        }
        self.gate_meter(COL_OUT, DISP_Y, 30.0, DISP_H);
        self.out_meter(COL_OUT + 38.0, DISP_Y, 30.0, DISP_H);

        // ---------- the divider over the persistent row (sat column + hub)
        self.set_dk(bd);
        self.setc(false);
        self.cv.fill(COL_SAT, DIV_Y, COL_HUB + 280.0 - COL_SAT, 1.0);

        if editing {
            self.theme_cells(CellGrid { x0: COL_HUB, y0: R1, cw: CW, ch: CH, px: 72.0, py: 46.0 });
            return;
        }

        // ---------- INPUT: THRESHOLD, RMS SIZE, HPF / LPF (SOURCE MIDI: NOTE / CH, the rest greyed)
        if midi {
            let hh = (CH * 0.5).floor();
            self.rclick_list(S_NOTE, COL_IN, R1, CW, hh, None);
            self.rclick_list(S_CH, COL_IN, R1 + hh, CW, CH - hh, None);
            self.wheel_int(S_NOTE, COL_IN, R1, CW, hh);
            self.wheel_int(S_CH, COL_IN, R1 + hh, CW, CH - hh);
            self.cell2(S_NOTE, S_CH, COL_IN, R1, CW, CH, "NOTE", "CH");
        } else {
            self.cell(S_THRESH, COL_IN, R1, CW, CH, "THRESHOLD");
        }
        self.dim_if(midi, bd);
        self.cell(S_RMS, COL_IN, R2, CW, CH, "RMS SIZE");
        self.cell2(S_SC_HP, S_SC_LP, COL_IN, R3, CW, CH, "HPF", "LPF");
        self.set_dk(bd);

        // ---------- SATURATE: the edited scene's SHAPE / DRIVE, ASYM / BIAS; PRE-GTE | POST-GTE and SAT MIX persistent
        // SAT off: the whole column and the hub's sat row are dimmed (still editable)
        let (s_asym, s_bias) = (self.sc(62), self.sc(3));
        self.dim_if(!sat_on, bd);
        self.shape_combo(COL_SAT, R1, 138.0, CH);
        self.cell(s_asym, COL_SAT, R2, CW, CH, "ASYM");
        self.cell(s_bias, COL_SAT + 74.0, R2, CW, CH, "BIAS");
        self.stage_cell(COL_SAT, R3, CW, CH);
        self.cell(S_SAT_MIX, COL_SAT + 74.0, R3, CW, CH, "SAT MIX");
        self.set_dk(bd);

        // ---------- the hub: the tab's two rows
        let hx = |i: usize| COL_HUB + 72.0 * i as f32;
        match tab {
            0 => {
                self.cell(S_LA, hx(0), R1, CW, CH, "L.AHEAD");
                self.dim_if(env_on, bd);
                self.cell(S_ATTACK, hx(1), R1, CW, CH, "ATTACK");
                self.cell(S_HOLD, hx(2), R1, CW, CH, "HOLD");
                self.cell(S_RELEASE, hx(3), R1, CW, CH, "RELEASE");
                self.set_dk(bd);
                self.cell2(S_RED, S_HYST, hx(0), R2, 136.0, CH, "REDUCTION", "HYSTERESIS");
                // VEL>GATE / VEL>SAT: the note-on velocity, so only with the MIDI source (VEL>SAT also needs the sat and a push)
                self.dim_if(!midi, bd);
                self.cell(S_VEL_GATE, hx(2), R2, CW, CH, "VEL>GATE");
                self.dim_if(!midi || !d.sat_on || d.morph_depth == 0.0, bd);
                self.cell(S_VEL_SAT, hx(3), R2, CW, CH, "VEL>SAT");
                self.set_dk(bd);
            }
            1 => {
                // ENV MODE over ENV CYCLE at the left (ENV MODE is the tab's on / off), one split cell: drag / wheel steps,
                // right-click = the list. The dimmed row is drawn first so the lit row's edge stays on top.
                let hh = (CH * 0.5).floor();
                self.dim_if(!env_on, bd);
                self.env_cycle_row(hx(0), R1 + hh, 136.0, CH - hh);
                self.set_dk(bd);
                self.choice_row(S_ENV_MODE, hx(0), R1, 136.0, hh + 1.0, "ENV MODE", &ENV_MODES);
                // the ready shapes and their preview (draft 3, 13.6)
                self.dim_if(!env_on, bd);
                self.env_shape_cell(hx(2), R1, CW, CH);
                self.env_preview(hx(3), R1, CW, CH);
                if d.env_cycle == 1 {
                    self.combo(S_ENV_DIV, hx(0), R2, CW, CH, "LENGTH", &DIV_NAMES);
                } else {
                    self.cell(S_ENV_LEN, hx(0), R2, CW, CH, "LENGTH");
                }
                self.cell(S_ENV_SMOOTH, hx(1), R2, CW, CH, "SMOOTH");
                self.grid_cell(hx(2), R2, CW, CH);
                self.cell(S_ENV_OFFSET, hx(3), R2, CW, CH, "OFFSET");
                self.set_dk(bd);
            }
            _ => {
                // the MAP cells come with the finishing pass: empty, dimmed boxes hold their place
                self.set_dk(bd * 0.35);
                self.setc(false);
                for r in [R1, R2] {
                    for i in 0..4 {
                        self.cv.boxr(hx(i), r, CW, CH);
                    }
                }
                self.set_dk(bd);
            }
        }

        // ---------- the hub's persistent row: SATURATE MODE over MORPH A>B, DEPTH, SPEED
        let phase = d.sat_mode == MODE_PHASE;
        let hh = (CH * 0.5).floor();
        let bd_sat = if sat_on { bd } else { bd * 0.35 };
        self.set_dk(bd_sat);
        self.sat_opts_menu(hx(0), R3, 136.0, CH);
        self.drop(S_MODE, hx(0), R3, 136.0, hh + 1.0, "SAT MODE", &SAT_MODES, false);
        self.morph_row(hx(0), R3 + hh, 136.0, CH - hh, d.morph_flip);
        self.dim_if(phase, bd_sat);
        let depth_on = d.morph_depth != 0.0 && !phase && sat_on;
        self.cell_acc(S_DEPTH, hx(2), R3, CW, CH, "DEPTH", depth_on, false);
        self.dim_if(phase || d.morph_depth == 0.0, bd_sat);
        self.cell2(S_SPEED, S_DRIFT, hx(3), R3, CW, CH, "SPEED", "DRIFT");
        self.set_dk(bd);

        // ---------- OUTPUT: MIDI out (step 7) over NOTE | CH, INV GATE over MIX, OUT GAIN
        let audio_only = d.out_mode == OUT_AUDIO;
        // the dimmed note / channel row first, so the output-mode row's edge stays on top
        self.dim_if(audio_only, bd);
        for (n, x, w) in [(S_OUT_NOTE, COL_OUT, 35.0), (S_OUT_CH, COL_OUT + 34.0, 34.0)] {
            self.rclick_list(n, x, R1 + hh, w, CH - hh, None);
            self.wheel_int(n, x, R1 + hh, w, CH - hh);
            self.cell1(n, x, R1 + hh, w, CH - hh, "");
        }
        self.set_dk(bd);
        self.drop(S_OUT_MODE, COL_OUT, R1, 68.0, hh + 1.0, "", &OUT_MODES, false);
        let inv = self.sget(S_INVERT) > 0.5;
        if self.hbtn(COL_OUT, R2, 68.0, hh + 1.0, "INV GATE", inv as u8) {
            self.click_set(S_INVERT, if inv { 0.0 } else { 1.0 });
        }
        self.cell1(S_MIX, COL_OUT, R2 + hh, 68.0, CH - hh, "MIX");
        self.cell_o(S_OUT_GAIN, COL_OUT, R3, 68.0, CH, "OUT GAIN");
    }
}

impl<'a> Gui<'a> {
    /// Replay the audio thread's animation buckets up to the constant-rate clock: call once per frame, before anything reads a value.
    fn meter_tick(&mut self) {
        let ring = self.env.shared.meter.clone();
        let dt = (self.now - self.meter_t).clamp(0.0, 0.25);
        self.meter_t = self.now;
        // audio-time counter for the pending writes (kit.rs `audio`: stands still while the host bypasses us)
        self.kit.audio = Some(ring.head());
        self.meter.update(ring.head(), dt, 1.0 / satcomp_dsp::ScopeRing::BUCKET_S, |i, c| ring.get(i)[c]);
    }

    /// Animation value `c` (see `Shared::meter`), continuous in audio time.
    fn mval(&self, c: usize) -> f32 {
        self.meter.value(c)
    }
}
