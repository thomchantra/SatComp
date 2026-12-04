//! SatVerb editor, pass 1 (docs/internal/SatVerb_spec.md sections 13-17, the owner's wireframe notes of 2026-12-05): the sat
//! column (scenes A | B, the curve, SHAPE / DRIVE, ASYM / BIAS, STAGE / SAT MIX), the hub ([< CAT:NAME >] [VRB | MOD | GTE]
//! [x EQ]: the IR preview or the GTE scope over a 4 x 2 tab, the persistent SAT MODE / MORPH, DEPTH, SPEED row; the EQ page
//! takes the hub's three rows, SatComp's layout), a full-height IN / OUT meter and the OUTPUT column (FREEZE + mode, FRZ RATE,
//! FRZ FILTER, FRZ DECAY, MIX, OUT GAIN). I>O sits in the header beside BYPASS. Immediate mode on the shared widget kit.

use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use crate::params::{SatVerbParams, SLOTS, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use super::{H, W};
use nih_plug::prelude::*;
use satcomp_dsp::biquad::{eq_coef, mag_db, Coef, IDENTITY};
use satcomp_dsp::eq::{decode_band, decode_tilt, kind_of, ui_idx};
use satcomp_dsp::shapers::{shaper_name, shaper_step_clamped, Curve, ShaperLut, CUSTOM, MAX_BEND, MENU_ORDER, MIN_GAP, PT_CAP, SHAPER_NAMES};
use satverb_dsp::engine::{FRZ_TAIL, GATE_DUCK, SRC_EXT, SRC_MIDI, STAGE_LOOP, STAGE_POST, STAGE_PRE};
use satverb_dsp::params::{DIV_NAMES, FRZ_MODES, GATE_MODES, GATE_SOURCES, MORPH_MODES, RANGE_INF_DB, STAGES, SYNC_MODES, WOB_SHAPES, WOB_TARGETS};
use satverb_dsp::{Algo, VerbParams, ALGOS};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Points the drawn curves may have.
const DRAW_PTS: usize = PT_CAP;

// parameter slots (satverb-dsp/src/spec.rs)
const S_ALGO: usize = 4;
const S_TIME_SYNC: usize = 5;
const S_TIME: usize = 6;
const S_OS: usize = 7;
const S_TIME_DIV: usize = 8;
const S_PRE: usize = 9;
const S_SIZE: usize = 10;
const S_DIFF: usize = 11;
const S_FB: usize = 12;
const S_DAMP: usize = 13;
const S_WIDTH: usize = 14;
const S_HP: usize = 15;
const S_LP: usize = 16;
const S_CHAR: usize = 17; // 17, 18, 19
const S_WOB: usize = 20;
const S_WOB_RATE: usize = 21;
const S_OUT_GAIN: usize = 22;
const S_SAT_ON: usize = 23;
const S_WOB_SHAPE: usize = 24;
const S_SAT_MIX: usize = 25;
const S_BYPASS: usize = 26;
const S_WOB_TARGET: usize = 27;
const S_FREEZE: usize = 28;
const S_FRZ_MODE: usize = 29;
const S_FRZ_SYNC: usize = 30;
const S_STAGE: usize = 31;
const S_MODE: usize = 32;
const S_MORPH: usize = 33;
const S_FRZ_MS: usize = 34;
const S_FRZ_DIV: usize = 35;
const S_FRZ_FILTER: usize = 36;
const S_FRZ_DECAY: usize = 37;
const S_GATE_ON: usize = 38;
const S_GATE_MODE: usize = 39;
const S_DEPTH: usize = 40;
const S_SPEED: usize = 41;
const S_AB: usize = 42;
const S_GATE_SRC: usize = 43;
const S_THRESH: usize = 45;
const S_HYST: usize = 46;
const S_MIX: usize = 47;
const S_ATTACK: usize = 48;
const S_HOLD: usize = 49;
const S_RELEASE: usize = 50;
const S_RANGE: usize = 53;
const S_EQ_ON: usize = 54;
/// first slot of the PRE EQ stage (bands 4 slots each: type, freq, gain, Q; then tilt, pivot, out gain); LOOP = +15
const S_EQ_PRE: usize = 70;

const TABS: [&str; 3] = ["VRB", "MOD", "GTE"];
/// `hub_tab` of the EQ page
const TAB_EQ: i32 = 3;

// layout (logical units): columns and the three cell rows
const COL_SAT: f32 = 10.0;
const COL_HUB: f32 = 154.0;
const HUB_W: f32 = 274.0;
const COL_MTR: f32 = 438.0;
const COL_OUT: f32 = 498.0;
const OUT_W: f32 = 92.0;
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
/// the OUTPUT column's six rows
const OUT_ROWS: [f32; 6] = [54.0, 100.0, 146.0, 200.0, 246.0, 292.0];

/// EQ Q brackets: distance from the node at max Q and its travel (SatComp's).
const EQ_QB_MIN: f32 = 8.0;
const EQ_QB_SPAN: f32 = 40.0;

#[derive(Clone, Copy)]
enum MenuKind {
    /// a choice parameter: the item id is its index from the parameter's minimum
    Param(usize),
    Palette,
    Size,
    Preset,
    /// the ALGO list: id = the stored algo index
    Algo,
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
mod ir;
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
    /// the IR preview's worker and its last render
    ir: ir::IrView,
    pub app: AppState,
    pub dummy_params: Arc<SatVerbParams>,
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
    /// a second checked item in the open menu, -1 = none
    menu_check2: i32,
    // sat plot and its draw view
    lut: ShaperLut,
    lut2: ShaperLut,
    curve_edit: bool,
    sym_mode: bool,
    even: bool,
    edit_seen: bool,
    cpt: usize,
    chd: usize,
    chg: bool,
    // EQ page (SatComp's): plot geometry, the stage's filters for the curve, node positions, drag state
    ex0: f32,
    epw: f32,
    ey0: f32,
    eph: f32,
    dsc: [Coef; 5],
    dsa: [bool; 5],
    enx: [f32; 3],
    eny: [f32; 3],
    ekd: [u8; 3],
    et_t: f32,
    et_p: f32,
    eq_sel: [i32; 2],
    gdx: f32,
    gdy: f32,
    tacc: f32,
    tlast: f32,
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
            self.hl_l_t = now;
            self.hl_r_t = now;
            self.ihl_l_t = now;
            self.ihl_r_t = now;
            self.iclip_t = -10.0;
            self.hold_until = now;
            self.scope_t = now;
            self.meter_t = now;
            self.ir.rebase(now);
        }
    }

    pub fn new(pal: usize, light: bool, face: usize, params: &SatVerbParams) -> Self {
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
        sp(S_TIME, 1, 0, 1.0);
        sp(S_PRE, 2, 1, 0.1);
        for n in [S_SIZE, S_DIFF, S_FB, S_DAMP, S_WIDTH, S_CHAR, S_CHAR + 1, S_CHAR + 2, S_WOB, S_FRZ_FILTER, S_FRZ_DECAY, S_MIX] {
            sp(n, 0, 0, 0.1);
        }
        sp(S_HP, 1, 1, 1.0);
        sp(S_LP, 1, 2, 10.0);
        sp(S_WOB_RATE, 1, 0, 0.01);
        sp(S_FRZ_MS, 1, 0, 1.0);
        sp(S_THRESH, 0, 0, 0.1);
        sp(S_HYST, 0, 0, 0.1);
        sp(S_ATTACK, 1, 0, 0.1);
        sp(S_HOLD, 2, 1, 1.0);
        sp(S_RELEASE, 1, 0, 1.0);
        sp(S_RANGE, 0, 1, 0.1);
        sp(2, 0, 0, 0.5);
        sp(51, 0, 0, 0.5);
        sp(S_OUT_GAIN, 0, 0, 0.1);
        for st in 0..2 {
            let base = S_EQ_PRE + st * 15;
            for b in 0..3 {
                let n = base + b * 4;
                sp(n, 0, 0, 1.0);
                sp(n + 1, 1, 0, 1.0);
                sp(n + 2, 0, 0, 0.1);
                sp(n + 3, 1, 0, 0.01);
            }
            sp(base + 12, 0, 0, 0.1);
            sp(base + 13, 1, 0, 1.0);
            sp(base + 14, 0, 0, 0.1);
        }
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
                satcomp_ui::meter::Kind::Peak(0.15),
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::State,
            ]),
            meter_t: 0.0,
            scope_t: 0.0,
            ir: ir::IrView::new(),
            app: AppState::new(),
            dummy_params: Arc::new(SatVerbParams::from_defaults(None)),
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
            lut: ShaperLut::new(0),
            lut2: ShaperLut::new(0),
            curve_edit: false,
            sym_mode: true,
            even: false,
            edit_seen: false,
            cpt: 0,
            chd: 0,
            chg: false,
            ex0: 0.0,
            epw: 1.0,
            ey0: 0.0,
            eph: 1.0,
            dsc: [IDENTITY; 5],
            dsa: [false; 5],
            enx: [0.0; 3],
            eny: [0.0; 3],
            ekd: [0; 3],
            et_t: 0.0,
            et_p: 600.0,
            eq_sel: [-1; 2],
            gdx: 0.0,
            gdy: 0.0,
            tacc: 0.0,
            tlast: 0.0,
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
    pub fn sync_look(&mut self, params: &SatVerbParams) {
        let (pal, light) = initial_palette(params);
        self.pal = pal;
        self.light = light;
        self.face = satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed));
        self.scope_cfg = params.scope.load(Ordering::Relaxed);
        self.restore_custom(params);
    }

    /// A project that used a user theme: resolve it from the themes file or the project copy.
    pub fn restore_custom(&mut self, params: &SatVerbParams) {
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
        if d.scope.head() == 0 {
            for i in 0..1600u32 {
                let phase = (i % 250) as f32;
                let pre = 0.08 + 0.6 * (-phase / 120.0).exp();
                let out = if phase < 90.0 { pre } else { pre * 0.05 };
                d.scope.push(out, pre);
            }
        }
        for _ in 0..16 {
            d.meter.push([0.3, 1.0, 0.4, 0.3, -1.0, 0.0]);
        }
    }

    /// The parameter snapshot the viewports are drawn from (with the editor's pending writes on top, so they follow the mouse).
    pub fn live_dsp(&self, pr: &SatVerbParams) -> VerbParams {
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
    pub params: &'a SatVerbParams,
    pub setter: &'a ParamSetter<'a>,
    pub shared: &'a Shared,
    pub dsp: VerbParams,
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
        "satverb"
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
        "VIZ FILL"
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
    &["A delay and a reverb in one unit, with the saturator inside the loop.", "Tails that get dirtier as they ring :>"],
    &["[< CAT:NAME >] picks one of twelve algos: delays ([DLY]), reverbs ([VRB]) and effects ([FX]). [VRB] holds the space, [MOD] the wobble and the algo's own character cells, [GTE] a gate or ducker on the wet."],
    &["[STAGE] puts the saturator before the algo ([PRE]), inside its feedback loop ([LOOP]: level-neutral, it colours every pass) or after it ([POST]). [A | B] holds two scenes; [MORPH A>B] sets the resting blend and [DEPTH] lets the tail, the dry or its absence push it."],
    &["[FREEZE] holds the sound: [TAIL] the algo's tail, [LOOP] the last [FRZ RATE] of the input as a loop in place of the dry, [L>VRB] that loop into the verb only."],
    &["The [EQ] page shapes what enters the verb ([PRE]) and how each pass colours the tail ([LOOP])."],
    &["== Meters ==", "[IN] hatched, [OUT] solid"],
];
const ABOUT_MISC: &[&str] = &["[Click] a meter to cycle its range", "[Drag] the GTE scope to zoom it and set its time window"];

/// Changelog, newest first.
const CHANGELOG: &[(&str, &[&str])] = &[("v0.1", &["First version: twelve algos, saturation PRE / LOOP / POST with two scenes, three freezes, gate / duck, PRE + LOOP EQ."])];

/// Palette index and light flag to start with (`palette-v2`; -1 = not set yet = the first scheme, dark).
pub fn initial_palette(p: &SatVerbParams) -> (usize, bool) {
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

fn ms(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.2}s", v * 0.001)
    } else if v >= 100.0 {
        format!("{:.0}ms", v)
    } else {
        format!("{:.1}ms", v)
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
    if (S_EQ_PRE..S_EQ_PRE + 30).contains(&n) {
        return match (n - S_EQ_PRE) % 15 {
            12 | 14 => format!("{:+.1}dB", v),
            13 => hz(v),
            k if k % 4 == 1 => hz(v),
            k if k % 4 == 2 => format!("{:+.1}dB", v),
            k if k % 4 == 3 => format!("{:.2}", v),
            _ => format!("{:.0}", v),
        };
    }
    match n {
        1 => shaper_name((v + 0.5).floor() as i32).to_uppercase(),
        2 | 62 | S_SAT_MIX | S_MORPH | S_SPEED | S_DEPTH | S_MIX | S_SIZE | S_DIFF | S_FB | S_DAMP | S_WIDTH | S_WOB | S_FRZ_FILTER | S_FRZ_DECAY => format!("{:.0}%", v),
        17..=19 => format!("{:.0}%", v),
        3 => format!("{:+.0}%", v),
        S_OS => format!("{}x", 1 << ((v + 0.5).floor().clamp(0.0, 3.0) as i32)),
        S_ALGO => satverb_dsp::algo_label((v + 0.5).floor().max(0.0) as usize),
        S_TIME | S_PRE | S_FRZ_MS | S_HOLD | S_RELEASE | S_ATTACK => ms(v),
        S_TIME_DIV | S_FRZ_DIV => choice(&DIV_NAMES, v),
        S_TIME_SYNC | S_FRZ_SYNC => choice(&SYNC_MODES, v),
        S_HP => {
            if v <= 20.5 {
                "OFF".into()
            } else {
                hz(v)
            }
        }
        S_LP => {
            if v >= 19900.0 {
                "OFF".into()
            } else {
                hz(v)
            }
        }
        S_WOB_RATE => format!("{:.2}Hz", v),
        S_WOB_SHAPE => choice(&WOB_SHAPES, v),
        S_WOB_TARGET => choice(&WOB_TARGETS, v),
        S_FRZ_MODE => choice(&FRZ_MODES, v),
        S_GATE_MODE => choice(&GATE_MODES, v),
        S_GATE_SRC => choice(&GATE_SOURCES, v),
        S_THRESH | S_HYST => format!("{:.1}dB", v),
        S_RANGE => {
            if v as f64 <= RANGE_INF_DB {
                "-INF".into()
            } else {
                format!("{:.1}dB", v)
            }
        }
        S_OUT_GAIN => format!("{:+.1}dB", v),
        S_STAGE => choice(&STAGES, v),
        S_MODE => choice(&MORPH_MODES, v),
        _ => format!("{:.1}", v),
    }
}

/// Does the algo use TIME (the delays and GRAIN) / SIZE (the rest)?
fn uses_time(algo: usize) -> bool {
    matches!(ALGOS[algo.min(ALGOS.len() - 1)].core, Algo::Echo(_) | Algo::Grain)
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


    /// Right-click over a choice slot opens its list.
    fn rclick_list(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: Option<&[&str]>) {
        if !(self.hit(x, y, w, h) && self.rpress && self.menu.is_none()) {
            return;
        }
        self.rpress = false;
        let mn = self.meta[n].min as i32;
        let cur = (self.sget(n) + 0.5).floor() as i32;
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
            self.cv.logo_art(7, x, y);
        }
        self.setc(false);
    }


    /// Right-click on the SAT MODE / MORPH cell: what the morph follows.
    fn sat_opts_menu(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !(self.hit(x, y, w, h) && self.rpress && self.menu.is_none()) {
            return;
        }
        self.rpress = false;
        let mut items = vec![MItem { label: "SAT MODE".into(), kind: 1, id: -1 }];
        items.extend(MORPH_MODES.iter().enumerate().map(|(i, s)| MItem { label: s.to_string(), kind: 0, id: i as i32 }));
        let mode = (self.sget(S_MODE) + 0.5).floor() as i32;
        self.menu_check2 = -1;
        self.menu = Some(Menu { kind: MenuKind::Param(S_MODE), x, y: y + h, items, checked: mode, scroll: 0 });
    }

    /// FREE | SYNC over the value (ms, or the division at the host tempo): TIME and FRZ RATE.
    #[allow(clippy::too_many_arguments)]
    fn sync_cell(&mut self, sync: usize, free: usize, div: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        let hh = (h * 0.5).floor();
        let on = self.sget(sync) > 0.5;
        if let Some(i) = self.seg(x, y, w, hh + 1.0, &SYNC_MODES, on as usize) {
            self.click_set(sync, i as f32);
            self.press = false;
        }
        self.help_slot(sync, x, y, w, hh);
        if on {
            self.choice_row(div, x, y + hh, w, h - hh, lbl, &DIV_NAMES);
        } else {
            self.cell1(free, x, y + hh, w, h - hh, lbl);
        }
    }

    /// [<] CAT:NAME [>]: the arrows step the algos, the name opens the list (grouped by category), wheel steps.
    fn algo_sel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let aw = 16.0;
        let cy = y + h * 0.5;
        self.help_slot(S_ALGO, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let last = ALGOS.len() as i32 - 1;
        let sel = ((self.sget(S_ALGO) + 0.5).floor() as i32).clamp(0, last);
        let mut pick = None;
        if hv && self.wheel != 0 && self.menu.is_none() {
            pick = Some((sel + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last));
            self.wheel = 0;
        }
        if hv && (self.press || self.rpress) && self.act == 0 && self.menu.is_none() {
            if self.press && self.mx < x + aw {
                pick = Some((sel + last) % (last + 1));
            } else if self.press && self.mx >= x + w - aw {
                pick = Some((sel + 1) % (last + 1));
            } else {
                let mut items = Vec::new();
                let mut cat = "";
                for (i, a) in ALGOS.iter().enumerate() {
                    if a.cat != cat {
                        if !cat.is_empty() {
                            items.push(MItem { label: String::new(), kind: 2, id: -1 });
                        }
                        cat = a.cat;
                        items.push(MItem { label: cat.to_string(), kind: 1, id: -1 });
                    }
                    items.push(MItem { label: satverb_dsp::algo_label(i), kind: 0, id: i as i32 });
                }
                self.menu = Some(Menu { kind: MenuKind::Algo, x: x + aw, y: y + h, items, checked: sel, scroll: 0 });
            }
            self.press = false;
            self.rpress = false;
        }
        if let Some(a) = pick {
            self.pick_algo(a as usize);
        }
        let sel = ((self.sget(S_ALGO) + 0.5).floor() as i32).clamp(0, last);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, &satverb_dsp::algo_label(sel as usize));
        self.setc(false);
    }

    /// A new algo: its character cells go to the algo's defaults (they mean something else on every algo).
    fn pick_algo(&mut self, a: usize) {
        let a = a.min(ALGOS.len() - 1);
        if (self.sget(S_ALGO) + 0.5).floor() as usize == a {
            return;
        }
        self.click_set(S_ALGO, a as f32);
        for k in 0..3 {
            if !ALGOS[a].cells[k].is_empty() {
                self.click_set(S_CHAR + k, (ALGOS[a].defaults[k] * 100.0) as f32);
            }
        }
    }

    /// The EQ page's header button (SatComp's): the label opens / closes the page, the square switches the EQ (lit = a band
    /// is active, X = off).
    fn eq_button(&mut self, x: f32, y: f32, w: f32, h: f32, tab: i32) {
        let on = self.sget(S_EQ_ON) > 0.5;
        let sq = (x + 6.0, y + 4.0, 8.0);
        let on_sq = self.hit(sq.0 - 3.0, sq.1 - 3.0, sq.2 + 6.0, sq.2 + 6.0);
        self.sq_tog(S_EQ_ON, sq.0, sq.1, sq.2);
        if !on_sq {
            self.help_area("EQ", x, y, w, h);
        } else {
            self.help_area("eq_sq", x, y, 18.0, h);
        }
        let page = tab == TAB_EQ;
        if self.hbtn(x, y, w, h, "  EQ", page as u8) {
            let back = self.env.params.eq_back.load(Ordering::Relaxed).clamp(0, 2);
            if page {
                self.env.params.hub_tab.store(back, Ordering::Relaxed);
            } else {
                self.env.params.eq_back.store(tab.clamp(0, 2), Ordering::Relaxed);
                self.env.params.hub_tab.store(TAB_EQ, Ordering::Relaxed);
            }
        }
        let hot = page || self.hit(x, y, w, h);
        let act = self.eq_active();
        self.sqind(sq.0, sq.1, sq.2, act.0 || act.1, hot, !on);
    }

    /// FREEZE: the button (accent while frozen) over its mode.
    fn freeze_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = 20.0;
        let frz = self.sget(S_FREEZE) > 0.5;
        let live = self.mval(5) > 0.01;
        if self.hbtn(x, y, w, hh, "FREEZE", if frz { 2 } else { 0 }) {
            self.click_set(S_FREEZE, if frz { 0.0 } else { 1.0 });
        }
        // still ramping out after a release: a dim accent bar under the label
        if !frz && live {
            self.setc(true);
            self.cv.fill(x + 2.0, y + hh - 3.0, ((w - 4.0) * self.mval(5).clamp(0.0, 1.0)).floor().max(1.0), 1.0);
            self.setc(false);
        }
        self.drop(S_FRZ_MODE, x, y + hh - 1.0, w, h - hh + 1.0, "MODE", &FRZ_MODES, false);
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


    /// Input level, hatched L / R bars. The IN lamp lights for 1 s after any sample over 0 dBFS. Click the bars to cycle the
    /// range.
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
        let clip = self.now - self.iclip_t < 1.0;
        self.lamp(x, y, w, lamp, "IN", clip, true);
        self.help_area("in_meter", x, y, w, h);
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
        let s = if ab == 1 { &d.sat_b } else { &d.sat_a };
        (s.shape, s.curve, s.drive, s.bias, s.asym.unwrap_or(100.0))
    }

    /// The level the saturator sees (the live dots): the input (PRE) or the wet (LOOP / POST).
    fn sat_level(&self) -> f32 {
        if self.env.dsp.sat_stage == STAGE_PRE {
            self.ivl.max(self.ivr).min(1.0)
        } else {
            self.mval(3).clamp(0.0, 1.0)
        }
    }

    /// The A / B blend moves (or rests away from A).
    fn blending(&self) -> bool {
        let d = &self.env.dsp;
        d.sat_on && (d.morph > 0.0 || d.morph_depth > 0.0)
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
        if self.blending() {
            let pos = self.mval(0).clamp(0.0, 1.0);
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


    // ------------------------------------------------------------------ EQ page (SatComp's, two stages: PRE and LOOP)
    fn eqv(&self) -> usize {
        self.env.params.eq_view.load(Ordering::Relaxed).clamp(0, 1) as usize
    }

    fn eq_stage(&self, st: usize) -> satcomp_dsp::EqStageParams {
        if st == 1 {
            self.env.dsp.eq_loop
        } else {
            self.env.dsp.eq_pre
        }
    }

    fn eq_fx(&self, f: f32) -> f32 {
        self.ex0 + (f.max(20.0) / 20.0).ln() * 0.14476483 * (self.epw - 1.0)
    }
    fn eq_xf(&self, px: f32) -> f32 {
        20.0 * ((px - self.ex0) / (self.epw - 1.0) * 6.9077553).exp()
    }
    fn eq_gy(&self, g: f32) -> f32 {
        self.ey0 + (self.eph - 2.0) * 0.5 * (1.0 - g / 18.0)
    }
    fn eq_yg(&self, py: f32) -> f32 {
        (1.0 - (py - self.ey0) / ((self.eph - 2.0) * 0.5)) * 18.0
    }

    /// Pixel distance from a node to its Q brackets for Q slot `n` (log Q: closed = max Q, open = min Q).
    fn eq_qd(&self, n: usize) -> f32 {
        let (qmin, qmax) = (self.meta[n].min, self.meta[n].max);
        EQ_QB_MIN + EQ_QB_SPAN * ((qmax / self.sget(n).clamp(qmin, qmax)).ln() / (qmax / qmin).ln())
    }

    fn eq_disp_prep(&mut self, st: usize) {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        let stage = self.eq_stage(st);
        for b in 0..3 {
            let d = decode_band(&stage, b);
            self.dsc[b] = eq_coef(d.kind, d.freq, d.gain, d.q, sr);
            self.dsa[b] = d.on;
            self.enx[b] = self.eq_fx(d.freq as f32);
            self.eny[b] = if d.kind <= 1 { self.eq_gy(0.0) } else { self.eq_gy(d.gain as f32) };
            self.ekd[b] = d.kind;
        }
        let (t, p) = decode_tilt(&stage);
        self.et_t = t as f32;
        self.et_p = p as f32;
        self.dsc[3] = eq_coef(2, p, -t * 0.5, 0.4, sr);
        self.dsc[4] = eq_coef(3, p, t * 0.5, 0.4, sr);
        self.dsa[3] = t != 0.0;
        self.dsa[4] = t != 0.0;
    }

    fn eq_curve_db(&self, f: f32) -> f32 {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        let w = 2.0 * std::f64::consts::PI * (f as f64).min(sr * 0.49) / sr;
        let mut d = 0.0;
        for k in 0..5 {
            if self.dsa[k] {
                d += mag_db(&self.dsc[k], w);
            }
        }
        d as f32
    }

    /// filter glyphs (SatComp's). kind: 0 HPF, 1 LPF, 2 low shelf, 3 high shelf, 4 bell
    fn glyph(&mut self, kind: u8, cx: f32, cy: f32) {
        let gk = 0.75;
        let (gx0, gy0) = (cx - 9.0 * gk, cy - 5.5 * gk);
        let seg = |ax: f32, ay: f32, bx: f32, by: f32| {
            self.cv.line(gx0 + ax * gk, gy0 + ay * gk, gx0 + bx * gk, gy0 + by * gk);
        };
        match kind {
            0 => {
                seg(0.85, 8.0, 5.23, 1.0);
                seg(5.23, 1.0, 18.85, 1.0);
            }
            1 => {
                seg(0.0, 1.0, 13.6, 1.0);
                seg(13.6, 1.0, 18.0, 8.0);
            }
            2 => {
                seg(0.0, 1.0, 6.88, 1.0);
                seg(6.88, 1.0, 11.5, 9.0);
                seg(11.5, 9.0, 18.0, 9.0);
            }
            3 => {
                seg(0.0, 9.0, 6.5, 9.0);
                seg(6.5, 9.0, 11.1, 1.0);
                seg(11.1, 1.0, 18.0, 1.0);
            }
            _ => {
                seg(0.0, 10.45, 5.69, 10.45);
                seg(5.69, 10.45, 9.27, 2.45);
                seg(9.27, 2.45, 12.84, 10.45);
                seg(12.84, 10.45, 18.0, 10.45);
            }
        }
    }

    /// one band's type strip (3 filter glyphs) over its Q cell. n = the band's Type slot, Q = n+3
    #[allow(clippy::too_many_arguments)]
    fn typeq(&mut self, n: usize, b: usize, x: f32, y: f32, w: f32, h: f32) {
        let nq = n + 3;
        let sw = (w / 3.0).floor();
        let sel = ui_idx(b, self.sget(n) as f64);
        let def = if b == 1 { 2 } else { 1 };
        self.help_slot(n, x, y, w, 17.0);
        self.help_slot(nq, x, y + 18.0, w, h - 18.0);
        for i in 0..3usize {
            let sx = x + i as f32 * sw;
            if self.hit(sx, y, sw, 17.0) && self.press && self.act == 0 {
                self.click_set(n, ((i + 3 - def) % 3) as f32);
                self.press = false;
            }
            if i == sel {
                self.setc(false);
                self.cv.fill(sx, y, sw, 17.0);
                self.cv.setbg();
            } else {
                self.setc(false);
            }
            self.glyph(kind_of(b, i), sx + sw * 0.5, y + 8.5);
        }
        self.setc(self.act == nq as i32);
        self.cv.boxr(x, y, w, h);
        self.setc(false);
        self.cv.fill(x, y + 17.0, w, 1.0);
        let hq = self.hit(x, y + 18.0, w, h - 18.0);
        if hq && self.press && self.act == 0 {
            self.begin_drag(nq);
        }
        if hq && self.wheel != 0 {
            self.wheel_adj(nq);
        }
        let t = self.n2t(nq, self.sget(nq));
        self.setc(self.act == nq as i32);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 22.0, "Q");
        let s = self.fmt(nq, self.sget(nq));
        self.cv.textc_n(x + 8.0, y + 22.0, w - 8.0, &s);
        self.cv.fill(x + 2.0, y + h - 4.0, ((t * (w - 4.0)).floor()).max(1.0), 2.0);
        self.setc(false);
    }

    /// The EQ plot of the stage on view (nodes: drag = freq / gain, double-click = reset; brackets of the node clicked last =
    /// Q; the dotted line = PIVOT; drag empty space sideways = TILT), PRE | LOOP at its foot.
    fn draw_eq(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.ex0 = x + 1.0;
        self.epw = w - 2.0;
        self.ey0 = y + 1.0;
        self.eph = h - 14.0;
        let eqv = self.eqv();
        let sb = S_EQ_PRE + eqv * 15;
        let tn = sb + 12;
        let hv = self.hit(x, y, w, self.eph);
        self.eq_disp_prep(eqv);
        let mut best: i32 = -1;
        let mut bd = 80.0;
        for b in 0..3 {
            let d2 = (self.mx - self.enx[b]).powi(2) + (self.my - self.eny[b]).powi(2);
            if d2 < bd {
                bd = d2;
                best = b as i32;
            }
        }
        let mut pvx = self.eq_fx(self.et_p);
        let sel = self.eq_sel[eqv];
        if hv && sel >= 0 && self.press && self.act == 0 {
            let b = sel as usize;
            let d = self.eq_qd(sb + b * 4 + 3);
            let vis = |bx: f32| bx >= x + 1.0 && bx <= x + w - 2.0;
            let (nx, ny) = (self.enx[b], self.eny[b]);
            let on_node = (0..3).any(|k| k != b && (self.mx - self.enx[k]).abs() <= 4.5 && (self.my - self.eny[k]).abs() <= 4.5);
            let near = !on_node && (self.my - ny).abs() <= 8.0 && [nx - d, nx + d].iter().any(|&bx| vis(bx) && (self.mx - bx).abs() <= 3.0);
            if near {
                self.act = 112;
                self.vt1 = sb + b * 4 + 3;
                self.vt2 = 0;
                self.press = false;
            }
        }
        if self.act == 112 && self.down && sel >= 0 {
            let n = sb + sel as usize * 4 + 3;
            let (qmin, qmax) = (self.meta[n].min, self.meta[n].max);
            let t = ((self.mx - self.enx[sel as usize]).abs() - EQ_QB_MIN) / EQ_QB_SPAN;
            let q = qmax * (qmin / qmax).powf(t.clamp(0.0, 1.0));
            self.setv(n, q);
        }
        if hv && self.wheel != 0 && best >= 0 {
            self.wheel_adj(sb + best as usize * 4 + 3);
        }
        if hv && self.press && self.act == 0 {
            if best >= 0 {
                let bi = best as usize;
                let n = sb + bi * 4;
                self.eq_sel[eqv] = best;
                if self.dbl(130 + best) {
                    let d = self.meta[n + 1].def;
                    self.sset(n + 1, d);
                    self.sset(n + 2, 0.0);
                    self.end_touch(n + 1);
                    self.end_touch(n + 2);
                } else {
                    self.act = 101 + best;
                    self.vt1 = n + 1;
                    self.vt2 = if self.ekd[bi] > 1 { n + 2 } else { 0 };
                    self.gdx = self.enx[bi] - self.mx;
                    self.gdy = self.eny[bi] - self.my;
                }
            } else if (self.mx - pvx).abs() <= 3.0 {
                if self.dbl(140) {
                    let d = self.meta[sb + 13].def;
                    self.click_set(sb + 13, d);
                } else {
                    self.act = 110;
                    self.vt1 = sb + 13;
                    self.vt2 = 0;
                    self.gdx = pvx - self.mx;
                }
            } else if self.dbl(141) {
                self.click_set(tn, 0.0);
            } else {
                self.act = 111;
                self.vt1 = tn;
                self.vt2 = 0;
                self.tacc = self.sget(tn);
                self.tlast = self.mx;
            }
            self.press = false;
        }
        if (101..=103).contains(&self.act) && self.down {
            let b = (self.act - 101) as usize;
            let n = sb + b * 4;
            let f = self.eq_xf(self.mx + self.gdx);
            self.setv(n + 1, f);
            if self.ekd[b] > 1 {
                let g = self.eq_yg(self.my + self.gdy);
                self.setv(n + 2, g);
            }
        }
        if self.act == 110 && self.down {
            let f = self.eq_xf(self.mx + self.gdx);
            self.setv(sb + 13, f);
        }
        if self.act == 111 && self.down {
            self.tacc += (self.mx - self.tlast) * (24.0 / self.epw) * if self.shift { 0.15 } else { 1.0 };
            self.tlast = self.mx;
            self.tacc = self.tacc.clamp(-12.0, 12.0);
            let t = self.tacc;
            self.setv(tn, t);
        }
        self.refresh_dsp();
        self.eq_disp_prep(eqv);
        pvx = self.eq_fx(self.et_p);
        // ---- drawing
        let eq_on = self.env.dsp.eq_on;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.grid10(x + 1.0, y + 1.0, w - 2.0, self.eph - 2.0);
        self.setc(false);
        self.cv.fill(x + 1.0, self.eq_gy(0.0).floor(), w - 2.0, 1.0);
        for i in 0..((self.eph - 2.0) / 3.0).floor() as i32 {
            self.cv.fill(pvx, self.ey0 + i as f32 * 3.0, 1.0, if self.act == 110 { 3.0 } else { 2.0 });
        }
        // the other stage, faint
        let other = 1 - eqv;
        let keep = (self.dsc, self.dsa);
        self.eq_disp_prep(other);
        let n = (self.epw / 2.0).floor() as i32;
        let k0 = self.dk;
        self.set_dk(k0 * 0.3);
        self.setc(false);
        let (mut lx, mut ly) = (0.0, 0.0);
        for i in 0..=n {
            let px = self.ex0 + i as f32 * (self.epw - 1.0) / n as f32;
            let py = self.eq_gy(self.eq_curve_db(self.eq_xf(px)).clamp(-18.0, 18.0));
            if i > 0 {
                self.cv.line(lx, ly, px, py);
            }
            lx = px;
            ly = py;
        }
        self.set_dk(k0);
        self.eq_disp_prep(eqv);
        (self.dsc, self.dsa) = keep;
        self.set_dk(if eq_on { k0 } else { k0 * 0.5 });
        self.setc(false);
        let (mut lx, mut ly) = (0.0, 0.0);
        for i in 0..=n {
            let px = self.ex0 + i as f32 * (self.epw - 1.0) / n as f32;
            let py = self.eq_gy(self.eq_curve_db(self.eq_xf(px)).clamp(-18.0, 18.0));
            if i > 0 {
                self.cv.line(lx, ly, px, py);
            }
            lx = px;
            ly = py;
        }
        self.set_dk(k0);
        for b in 0..3 {
            self.cv.setbg();
            self.cv.fill(self.enx[b] - 4.0, self.eny[b] - 4.0, 9.0, 9.0);
            self.setc(false);
            self.cv.fill(self.enx[b] - 3.0, self.eny[b] - 3.0, 7.0, 7.0);
            if self.act == 101 + b as i32 {
                self.setc(true);
                self.cv.fill(self.enx[b] - 1.0, self.eny[b] - 1.0, 3.0, 3.0);
            }
        }
        let sel = self.eq_sel[eqv];
        if sel >= 0 {
            let b = sel as usize;
            let d = self.eq_qd(sb + b * 4 + 3);
            let (px, py) = (self.enx[b], self.eny[b].floor());
            let (top, bot) = ((py - 7.0).max(y + 1.0), (py + 8.0).min(self.ey0 + self.eph - 2.0));
            self.setc(self.act == 112);
            for (bx, dir) in [(px - d, 1.0f32), (px + d, -1.0f32)] {
                let bx = bx.floor();
                if bx < x + 1.0 || bx > x + w - 2.0 {
                    continue;
                }
                let tx = bx.min(bx + 2.0 * dir).max(x + 1.0);
                let tw = 3.0f32.min(x + w - 1.0 - tx);
                self.cv.fill(bx, top, 1.0, bot - top);
                if py - 7.0 >= y + 1.0 {
                    self.cv.fill(tx, top, tw, 1.0);
                }
                if py + 8.0 <= self.ey0 + self.eph - 2.0 {
                    self.cv.fill(tx, bot - 1.0, tw, 1.0);
                }
            }
        }
        self.setc(false);
        self.cv.set_font(1);
        let s = if self.et_t.abs() < 0.05 { "TILT 0.0dB".to_string() } else { format!("TILT {:+.1}dB", self.et_t) };
        self.cv.text_n(x + 3.0, y + 2.0, &s);
        if !eq_on {
            self.cv.textr(x, y + 2.0, w - 4.0, "EQ OFF");
        }
        self.help_area("eq_graph", x, y, w, self.eph);
        // ---- stage tabs
        let sw = (w / 2.0).floor();
        let ey = y + self.eph;
        if self.btn_sel(x, ey, sw + 1.0, 14.0, "PRE", (eqv == 0) as u8) {
            self.env.params.eq_view.store(0, Ordering::Relaxed);
        }
        if self.btn_sel(x + sw, ey, w - sw, 14.0, "LOOP", (eqv == 1) as u8) {
            self.env.params.eq_view.store(1, Ordering::Relaxed);
        }
        self.help_area("eq_tabs", x, ey, w, 14.0);
    }

    /// (PRE, LOOP) stage active: any band on, tilt, or out gain != 0
    fn eq_active(&self) -> (bool, bool) {
        let act = |st: usize| {
            let p = self.eq_stage(st);
            (0..3).any(|b| decode_band(&p, b).on) || decode_tilt(&p).0 != 0.0 || p.out_gain.clamp(-12.0, 12.0) != 0.0
        };
        (act(0), act(1))
    }

    /// The EQ page's cells: three band columns (type + Q, FREQ, GAIN) and PIVOT / TILT / OUT GAIN.
    fn draw_eq_cells(&mut self) {
        let eqv = self.eqv();
        let sb = S_EQ_PRE + eqv * 15;
        let hx = |i: usize| COL_HUB + 70.0 * i as f32;
        for b in 0..3usize {
            let n = sb + b * 4;
            let x = hx(b);
            self.typeq(n, b, x, R1, CW, CH);
            self.cell(n + 1, x, R2, CW, CH, "FREQ");
            let d = decode_band(&self.eq_stage(eqv), b);
            if d.kind <= 1 {
                self.setc(false);
                self.cv.boxr(x, R3, CW, CH);
                self.cv.set_font(1);
                self.cv.text(x + 3.0, R3 + 3.0, "GAIN");
                self.cv.set_font(2);
                self.cv.textc_n(x, R3 + 16.0, CW, "---");
            } else {
                self.cell(n + 2, x, R3, CW, CH, "GAIN");
            }
        }
        self.cell(sb + 13, hx(3), R1, CW, CH, "PIVOT");
        self.cell(sb + 12, hx(3), R2, CW, CH, "TILT");
        self.cell_o(sb + 14, hx(3), R3, CW, CH, "OUT GAIN");
    }

    // ------------------------------------------------------------------ window size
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
        let mut chosen: Option<(i32, MenuKind)> = None;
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
                            chosen = Some((it.id, m.kind));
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
            if let Some((id, kind)) = chosen {
                match kind {
                    MenuKind::Param(n) => {
                        let mn = self.meta[n].min;
                        self.click_set(n, id as f32 + mn);
                    }
                    MenuKind::Algo => self.pick_algo(id as usize),
                    MenuKind::Palette if id >= 1000 => self.set_light(!self.light),
                    MenuKind::Palette => self.set_pal(id as usize),
                    MenuKind::Size => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
                    MenuKind::Preset => self.preset_action(id),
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
        let check2 = self.menu_check2;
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
        b.drawn() != self.env.params.curves()
    }

    fn capture(&self, name: &str) -> Preset {
        Preset::capture(name, |n| self.sget(n), &self.env.params.curves())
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


    /// Preset bar (header): save | name dropdown | prev next | ?
    fn preset_bar(&mut self, y: f32, h: f32) {
        let (sx, nx, nw, ax, qx) = (222.0, 240.0, 100.0, 340.0, 380.0);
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


    /// About page signal flow: IN > EQ > SAT (PRE) > ALGO (SAT LOOP, EQ LOOP) > SAT (POST) > GATE > OUT. A stage lights while it
    /// works.
    fn draw_flow_at(&mut self, x: f32, y: f32, w: f32, h: f32, byp: bool) {
        let prev = self.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let d = self.env.dsp;
        let sat = |st: u8| d.sat_on && d.sat_stage == st;
        let a = ALGOS[d.algo.min(ALGOS.len() - 1)].name;
        let names = ["IN", "EQ", "SAT", a, "SAT", "GATE", "OUT"];
        let lit = [false, d.eq_on, sat(STAGE_PRE), true, sat(STAGE_POST), d.gate_on, false];
        let n = names.len();
        self.cv.set_font(1);
        let bw: Vec<f32> = names.iter().map(|s| self.cv.text_w(s) + 10.0).collect();
        let gap = ((w - 24.0 - bw.iter().sum::<f32>()) / (n - 1) as f32).max(4.0);
        let (cy, bh) = (y + 50.0, 22.0);
        let mut bx = vec![0.0f32; n];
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
        let what = if sat(STAGE_LOOP) { "SAT IN THE LOOP: EVERY PASS SATURATES" } else { "SAT STAGE AS SET BY STAGE" };
        self.cv.text(x + 6.0, y + h - 15.0, what);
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

        // ---------- header: logo, title, oversampling, preset bar, UI scale, I>O, BYPASS
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = version_short();
        let tw = self.cv.header_title_w("SATVERB", &ver, 140.0);
        let over = self.hit(31.0, 6.0, tw + 6.0, 20.0);
        if over && self.press && self.act == 0 {
            let pal = self.pal;
            self.app.toggle_about(pal);
            self.press = false;
        }
        self.cv.header_title(34.0, 16.0, 20.0, "SATVERB", &ver, 140.0, over);
        self.help_area("logo", 10.0, 6.0, 20.0, 20.0);
        self.help_area("title", 31.0, 6.0, tw + 6.0, 20.0);
        self.os_dropdown(180.0, 7.0, 36.0, 18.0);
        self.help_area("os", 180.0, 7.0, 36.0, 18.0);
        self.preset_bar(7.0, 18.0);
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.hbtn(400.0, 7.0, 34.0, 18.0, &label, 0) {
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            self.open_menu(MenuKind::Size, 400.0, 25.0, items, cur);
        }
        self.help_area("ui_scale", 400.0, 7.0, 34.0, 18.0);
        self.in_out(COL_MTR, 7.0, 56.0, 18.0);
        self.setc(false);
        if self.hbtn(COL_OUT, 6.0, OUT_W, 20.0, "BYPASS", byp as u8) {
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
            self.theme_picker(Rect::new(COL_HUB, DISP_Y, HUB_W, DISP_H));
            if osk {
                self.unmask_in();
                self.theme_osk(Rect::new(COL_HUB, DISP_Y, HUB_W, DISP_H));
            }
        }
    }

    fn main_page(&mut self, byp: bool, editing: bool) {
        let bd = if byp { 0.5 } else { 1.0 };
        let d = self.env.dsp;
        let tab = self.env.params.hub_tab.load(Ordering::Relaxed).clamp(0, TAB_EQ);
        let eq_page = tab == TAB_EQ;
        // the live A / B blend shows on MORPH's value bar (accent, with a mark at the blend in use)
        let pos = self.mval(0).clamp(0.0, 1.0);
        self.kit.modv[S_MORPH] = if self.blending() { pos * 100.0 } else { f32::NAN };

        // ---------- row 2: SAT, A | B, A>B, INIT | the algo, the tabs, EQ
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
        if self.hbtn(COL_SAT + 110.0, ROW2, 24.0, 16.0, &format!("*{me}"), 0) {
            self.init_scene(abi as i32);
        }
        self.algo_sel(COL_HUB, ROW2, 122.0, 16.0);
        let shown = if eq_page { usize::MAX } else { tab as usize };
        if let Some(i) = self.seg(COL_HUB + 126.0, ROW2, 104.0, 16.0, &TABS, shown) {
            self.env.params.hub_tab.store(i as i32, Ordering::Relaxed);
            self.press = false;
        }
        if d.gate_on {
            // GATE is on: a dot on its tab, so it shows from the other tabs too
            let gx = COL_HUB + 126.0 + 104.0 - 7.0;
            self.setc(tab != 2);
            if tab == 2 {
                self.cv.setbg();
            }
            self.cv.fill(gx, ROW2 + 3.0, 3.0, 3.0);
            self.setc(false);
        }
        self.eq_button(COL_HUB + 234.0, ROW2, HUB_W - 234.0, 16.0, tab);

        // ---------- display row: the sat plot | the tab's display
        let tab = self.env.params.hub_tab.load(Ordering::Relaxed).clamp(0, TAB_EQ);
        let eq_page = tab == TAB_EQ;
        self.draw_plot(COL_SAT, DISP_Y, 134.0, DISP_H);
        self.help_area(if self.curve_edit { "draw" } else { "plot" }, COL_SAT, DISP_Y, 134.0, DISP_H);
        self.help_area("draw", COL_SAT + 134.0 - 19.0, DISP_Y + 3.0, 16.0, 16.0);
        match tab {
            2 => {
                self.draw_scope(COL_HUB, DISP_Y, HUB_W, 119.0);
                self.help_area("scope", COL_HUB, DISP_Y, HUB_W, 119.0);
                self.scope_row(COL_HUB, DISP_Y + 121.0, HUB_W);
            }
            TAB_EQ => {
                self.draw_eq(COL_HUB, DISP_Y, HUB_W, DISP_H);
            }
            _ => {
                self.draw_ir(COL_HUB, DISP_Y, HUB_W, DISP_H);
                self.help_area("ir", COL_HUB, DISP_Y, HUB_W, DISP_H);
            }
        }
        self.in_meter(COL_MTR, ROW2, 24.0, H - 10.0 - ROW2);
        self.out_meter(COL_MTR + 26.0, ROW2, 24.0, H - 10.0 - ROW2);

        // ---------- the divider over the persistent row (sat column + hub; the EQ page uses the hub's three rows)
        self.set_dk(bd);
        self.setc(false);
        let dw = if eq_page { 134.0 } else { COL_HUB + HUB_W - COL_SAT };
        self.cv.fill(COL_SAT, DIV_Y, dw, 1.0);

        if editing {
            self.theme_cells(CellGrid { x0: COL_HUB, y0: R1, cw: CW, ch: CH, px: 70.0, py: 46.0 });
            return;
        }

        // ---------- SATURATE: the edited scene's SHAPE / DRIVE, ASYM / BIAS; STAGE and SAT MIX persistent
        let (s_asym, s_bias) = (self.sc(62), self.sc(3));
        self.dim_if(!sat_on, bd);
        self.shape_combo(COL_SAT, R1, 134.0, CH);
        self.cell(s_asym, COL_SAT, R2, CW, CH, "ASYM");
        self.cell(s_bias, COL_SAT + 70.0, R2, CW, CH, "BIAS");
        self.combo(S_STAGE, COL_SAT, R3, CW, CH, "STAGE", &STAGES);
        self.cell(S_SAT_MIX, COL_SAT + 70.0, R3, CW, CH, "SAT MIX");
        self.set_dk(bd);

        // ---------- the hub: the tab's two rows
        let hx = |i: usize| COL_HUB + 70.0 * i as f32;
        let hh = (CH * 0.5).floor();
        match tab {
            0 => {
                self.dim_if(!uses_time(d.algo), bd);
                self.sync_cell(S_TIME_SYNC, S_TIME, S_TIME_DIV, hx(0), R1, CW, CH, "TIME");
                self.set_dk(bd);
                self.cell(S_PRE, hx(1), R1, CW, CH, "PRE-DLY");
                self.cell(S_SIZE, hx(2), R1, CW, CH, "SIZE");
                self.cell(S_DIFF, hx(3), R1, CW, CH, "DIFFUSION");
                self.cell(S_FB, hx(0), R2, CW, CH, "FEEDBACK");
                self.cell(S_DAMP, hx(1), R2, CW, CH, "DAMP");
                self.cell(S_WIDTH, hx(2), R2, CW, CH, "WIDTH");
                self.cell2(S_HP, S_LP, hx(3), R2, CW, CH, "HPF", "LPF");
            }
            1 => {
                self.cell(S_WOB, hx(0), R1, CW, CH, "WOBBLE");
                self.dim_if(d.wobble == 0.0, bd);
                self.cell(S_WOB_RATE, hx(1), R1, CW, CH, "RATE");
                self.drop(S_WOB_TARGET, hx(2), R1, CW, CH, "TARGET", &WOB_TARGETS, true);
                self.drop(S_WOB_SHAPE, hx(3), R1, CW, CH, "SHAPE", &WOB_SHAPES, true);
                self.set_dk(bd);
                // the algo's character cells (named per algo; an unused one is an empty, dimmed box)
                let a = &ALGOS[d.algo.min(ALGOS.len() - 1)];
                for k in 0..3 {
                    if a.cells[k].is_empty() {
                        self.set_dk(bd * 0.35);
                        self.setc(false);
                        self.cv.boxr(hx(k), R2, CW, CH);
                        self.set_dk(bd);
                    } else {
                        self.cell(S_CHAR + k, hx(k), R2, CW, CH, a.cells[k]);
                    }
                }
                // the algo, named, as the row's legend
                self.setc(false);
                self.cv.set_font(1);
                self.cv.textc(hx(3), R2 + 6.0, CW, a.cat);
                self.cv.set_font(2);
                self.cv.textc(hx(3), R2 + 18.0, CW, a.name);
                self.help_area("algo_legend", hx(3), R2, CW, CH);
            }
            2 => {
                let midi = d.gate_src == SRC_MIDI;
                let on = d.gate_on;
                self.dim_if(!on, bd);
                self.drop(S_GATE_SRC, hx(0), R1, CW, CH, "SOURCE", &GATE_SOURCES, true);
                self.dim_if(!on || midi, bd);
                self.cell(S_THRESH, hx(1), R1, CW, CH, "THRESHOLD");
                self.cell(S_HYST, hx(2), R1, CW, CH, "HYSTERESIS");
                self.dim_if(!on, bd);
                self.cell(S_RANGE, hx(3), R1, CW, CH, "RANGE");
                self.cell(S_ATTACK, hx(0), R2, CW, CH, "ATTACK");
                self.cell(S_HOLD, hx(1), R2, CW, CH, "HOLD");
                self.cell(S_RELEASE, hx(2), R2, CW, CH, "RELEASE");
                self.set_dk(bd);
                if self.hbtn(hx(3), R2, CW, hh + 1.0, "GATE ON", on as u8) {
                    self.click_set(S_GATE_ON, if on { 0.0 } else { 1.0 });
                }
                self.dim_if(!on, bd);
                let duck = (d.gate_mode == GATE_DUCK) as usize;
                if let Some(i) = self.seg(hx(3), R2 + hh, CW, CH - hh, &GATE_MODES, duck) {
                    self.click_set(S_GATE_MODE, i as f32);
                    self.press = false;
                }
                self.set_dk(bd);
                let _ = SRC_EXT;
            }
            _ => self.draw_eq_cells(),
        }

        // ---------- the hub's persistent row: SATURATE MODE over MORPH A>B, DEPTH, SPEED (not on the EQ page)
        if !eq_page {
            let bd_sat = if sat_on { bd } else { bd * 0.35 };
            self.set_dk(bd_sat);
            self.sat_opts_menu(hx(0), R3, 134.0, CH);
            self.drop(S_MODE, hx(0), R3, 134.0, hh + 1.0, "SAT MODE", &MORPH_MODES, false);
            self.cell1(S_MORPH, hx(0), R3 + hh, 134.0, CH - hh, "MORPH A>B");
            let depth_on = d.morph_depth != 0.0 && sat_on;
            self.cell_acc(S_DEPTH, hx(2), R3, CW, CH, "DEPTH", depth_on, false);
            self.dim_if(d.morph_depth == 0.0, bd_sat);
            self.cell(S_SPEED, hx(3), R3, CW, CH, "SPEED");
            self.set_dk(bd);
        }

        // ---------- OUTPUT: FREEZE + mode, FRZ RATE (LOOP modes), FRZ FILTER, FRZ DECAY, MIX, OUT GAIN
        let tail = d.frz_mode == FRZ_TAIL;
        self.freeze_cell(COL_OUT, OUT_ROWS[0], OUT_W, CH);
        self.dim_if(tail, bd);
        self.sync_cell(S_FRZ_SYNC, S_FRZ_MS, S_FRZ_DIV, COL_OUT, OUT_ROWS[1], OUT_W, CH, "FRZ RATE");
        self.set_dk(bd);
        self.cell(S_FRZ_FILTER, COL_OUT, OUT_ROWS[2], OUT_W, CH, "FRZ FILTER");
        self.cell(S_FRZ_DECAY, COL_OUT, OUT_ROWS[3], OUT_W, CH, "FRZ DECAY");
        self.cell(S_MIX, COL_OUT, OUT_ROWS[4], OUT_W, CH, "MIX");
        self.cell_o(S_OUT_GAIN, COL_OUT, OUT_ROWS[5], OUT_W, CH, "OUT GAIN");
    }
}

impl<'a> Gui<'a> {
    /// Replay the audio thread's animation buckets up to the constant-rate clock: call once per frame, before anything reads a value.
    fn meter_tick(&mut self) {
        let ring = self.env.shared.meter.clone();
        let dt = (self.now - self.meter_t).clamp(0.0, 0.25);
        self.meter_t = self.now;
        self.meter.update(ring.head(), dt, 1.0 / satcomp_dsp::ScopeRing::BUCKET_S, |i, c| ring.get(i)[c]);
    }

    /// Animation value `c` (see `Shared::meter`), continuous in audio time.
    fn mval(&self, c: usize) -> f32 {
        self.meter.value(c)
    }

}
