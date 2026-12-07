//! SatVerb editor, pass 2 (docs/internal/SatVerb_spec.md section 19, the owner's pitch #2 mockup drawn at 125 %): three
//! module columns in a row, DELAY | REVERB | TEXTURE, each [TAG][< NAME >] over its display, three rows of cells and its sat
//! strip ([SAT][curve][shape] / STAGE, DRIVE; VAPORIZE has its MOD row in its place); a full-height I | O meter with the
//! correlation bar and the goniometer under it; the OUTPUT column (CLEAR, FREEZE + MODE, FREE | SYNC RATE, FILTER / DECAY,
//! ROUTING chips, MIX, OUT GAIN). The GATE header button swaps the three columns for the GATE page (a mini SatGate: scope,
//! source incl. sidechain and MIDI NOTE / CH). Immediate mode on the shared widget kit.

use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use crate::params::{SatVerbParams, SLOTS, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use super::{H, W};
use nih_plug::prelude::*;
use satcomp_dsp::shapers::{shaper, Curve};
use satverb_dsp::chain::{ChainParams, DLY, FRZ_TAIL, GATE_DUCK, MODULE_NAMES, RVB, SRC_MIDI, TXT};
use satverb_dsp::delay::{DUAL, SPRING, SPRING_MS};
use satverb_dsp::filter::Band;
use satverb_dsp::params::{
    order_index, order_of, strip_shape, DIV_BEATS, DIV_NAMES, DLY_MODES, FRZ_MODES, GATE_MODES, GATE_SOURCES, GRAIN_SHAPES, MIDI_CHANNELS, ORDER_NAMES, RANGE_INF_DB,
    RVB_ALGOS, SHIMMER_MODES, STAGES, SYNC_MODES, TXT_ALGOS, VAP_FX,
};
use satverb_dsp::texture::{RESONATOR, SHIMMER, VAPORIZE};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

// parameter slots (satverb-dsp/src/spec.rs, tools/gen_vparams.py)
const S_ORDER: usize = 1;
const S_CLEAR: usize = 2;
const S_OS: usize = 7;
const S_FREEZE: usize = 10;
const S_FRZ_MODE: usize = 11;
const S_FRZ_SYNC: usize = 12;
const S_FRZ_MS: usize = 13;
const S_FRZ_DIV: usize = 14;
const S_FRZ_FILTER: usize = 15;
const S_FRZ_DECAY: usize = 16;
const S_GATE_ON: usize = 20;
const S_GATE_MODE: usize = 21;
const S_OUT_GAIN: usize = 22;
const S_GATE_SRC: usize = 23;
const S_THRESH: usize = 24;
const S_HYST: usize = 25;
const S_BYPASS: usize = 26;
const S_ATTACK: usize = 27;
const S_HOLD: usize = 28;
const S_RELEASE: usize = 29;
const S_RANGE: usize = 30;
const S_NOTE: usize = 31;
const S_CH: usize = 32;
const S_MIX: usize = 47;
// DELAY
const D_ON: usize = 40;
const D_MODE: usize = 41;
const D_SYNC: usize = 42;
const D_TIME: usize = 43;
const D_DIV: usize = 44;
const D_TIME_R: usize = 45;
const D_DIV_R: usize = 46;
const D_FB: usize = 48;
const D_XT: usize = 49;
const D_WIDTH: usize = 50;
const D_FREQ: usize = 51;
const D_BW: usize = 52;
const D_MIX: usize = 53;
const D_DUCK: usize = 54;
const D_SAT: usize = 55;
// REVERB
const R_ON: usize = 60;
const R_ALGO: usize = 61;
const R_PRE: usize = 62;
const R_SIZE: usize = 63;
const R_FB: usize = 64;
const R_DIFF: usize = 65;
const R_WIDTH: usize = 66;
const R_MOD: usize = 67;
const R_RATE: usize = 68;
const R_FREQ: usize = 69;
const R_BW: usize = 70;
const R_MIX: usize = 71;
const R_SAT: usize = 72;
// TEXTURE
const T_ON: usize = 80;
const T_ALGO: usize = 81;
const T_MIX: usize = 82;
const T_SAT: usize = 83;
const V_SHAPE: usize = 90;
const V_DENS: usize = 91;
const V_DET: usize = 92;
const V_REV: usize = 93;
const V_LEN: usize = 94;
const V_LEN_R: usize = 95;
const V_SEM: usize = 96;
const V_SEM_R: usize = 97;
const V_POS: usize = 98;
const V_POS_R: usize = 99;
const V_PAN: usize = 100;
const V_PAN_R: usize = 101;
const V_GAIN: usize = 102;
const V_GAIN_R: usize = 103;
const V_RATE: usize = 104;
const V_FX: usize = 105;
const V_FX_SHAPE: usize = 106;
const V_FX_DRIVE: usize = 107;
const V_FX_RAND: usize = 108;
const H_SHIFT: usize = 110;
const H_MODE: usize = 111;
const H_FB: usize = 112;
const H_DIFF: usize = 113;
const H_SIZE: usize = 114;
const H_SMOOTH: usize = 115;
const H_FREQ: usize = 116;
const H_BW: usize = 117;
const O_TUNE: usize = 120;
const O_INH: usize = 121;
const O_DEC: usize = 122;
const O_DET: usize = 123;
const O_BRI: usize = 124;

/// `hub_tab`: the modules or the GATE page.
const PAGE_GATE: i32 = 1;

// layout (logical units, the mockup's 125 % frame at 100 %): the three module columns, the meter column, the output column
const COL_D: f32 = 10.0;
const COL_R: f32 = 170.0;
const COL_T: f32 = 408.0;
const COL_MTR: f32 = 644.0;
const COL_OUT: f32 = 698.0;
const OUT_W: f32 = 92.0;
/// a cell and the step between cells
const CW: f32 = 68.0;
const CS: f32 = 78.0;
const CH: f32 = 42.0;
const MOD2_W: f32 = 146.0;
const MOD3_W: f32 = 224.0;
const HEAD_Y: f32 = 8.0;
const TAG_Y: f32 = 38.0;
const DISP_Y: f32 = 64.0;
const DISP_H: f32 = 100.0;
const R1: f32 = 176.0;
const R2: f32 = 226.0;
const R3: f32 = 276.0;
const STRIP_Y: f32 = 334.0;
const STRIP_H: f32 = 44.0;

/// The strip's shapes as the menu shows them (`params::STRIP_SHAPES`, upper case).
const STRIP_UP: [&str; 16] = [
    "TUBE", "SOFT", "RATIONAL", "ATAN", "HARD", "TRI FOLD", "SINE FOLD", "CROSSOVER", "CHEBY", "WRAP", "RECTIFY", "BITCRUSH", "ASYM FOLD", "DIODE", "RATIO 2:1", "RATIO 4:1",
];

#[derive(Clone, Copy)]
enum MenuKind {
    /// a choice parameter: the item id is its index from the parameter's minimum
    Param(usize),
    Palette,
    Size,
    Preset,
    /// VAPORIZE's MOD row: id 1..3 = a filter, 100 + menu index = SAT with that shape
    VapFx,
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
    /// the delay's transient scope: its own clock
    dscope_clk: satcomp_ui::scroll::ScrollClock,
    dscope_t: f64,
    /// animation values from the audio thread, replayed in audio time (see satcomp-ui/src/meter.rs)
    meter: satcomp_ui::meter::MeterReader,
    meter_t: f64,
    scope_t: f64,
    /// the reverb's IR preview: its worker and its last render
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
    /// the correlation as displayed (eased)
    corr_disp: f32,
    /// a second checked item in the open menu, -1 = none
    menu_check2: i32,
    /// the filter VAPORIZE's MOD switches back on to (the last one picked)
    vap_last_fx: i32,
    /// router chips: the module pressed (-1 none), where, and whether it has moved far enough to be a drag
    chip_drag: i32,
    chip_x0: f32,
    chip_moved: bool,
    /// CLEAR held down
    clear_down: bool,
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
            self.dscope_t = now;
            self.meter_t = now;
            self.ir.rebase(now);
        }
    }

    pub fn new(pal: usize, light: bool, face: usize, params: &SatVerbParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        let meta = &mut kit.meta;
        for &(n, _, mn, mx, df) in TABLE {
            // percent cells move in 0.1 steps, ints in 1
            meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: if mx - mn > 50.0 { 0.1 } else { 1.0 } };
        }
        for s in satverb_dsp::spec::SPECS {
            if s.step > 0.0 {
                meta[s.slot].step = s.step;
            }
        }
        let mut sp = |n: usize, mode: u8, snap: u8, step: f32| {
            meta[n].mode = mode;
            meta[n].snap = snap;
            meta[n].step = step;
        };
        // log travel: times, frequencies, rates
        for n in [D_TIME, D_TIME_R, S_FRZ_MS, S_RELEASE] {
            sp(n, 1, 0, 1.0);
        }
        for n in [D_FREQ, R_FREQ, H_FREQ] {
            sp(n, 1, 0, 1.0);
        }
        sp(R_PRE, 2, 1, 0.1);
        sp(R_RATE, 1, 0, 0.01);
        sp(V_RATE, 1, 2, 0.01);
        sp(S_ATTACK, 1, 0, 0.1);
        sp(S_HOLD, 2, 1, 1.0);
        sp(S_RANGE, 0, 1, 0.1);
        sp(H_SHIFT, 0, 0, 1.0);
        sp(O_TUNE, 0, 0, 1.0);
        sp(V_PAN, 0, 0, 1.0);
        let mut st = Self {
            kit,
            pal,
            light,
            face,
            scope_cfg: params.scope.load(Ordering::Relaxed),
            scope_drag: (0.0, 0.0, 0, 0),
            scope_clk: Default::default(),
            dscope_clk: Default::default(),
            dscope_t: 0.0,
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
            corr_disp: 1.0,
            menu_check2: -1,
            vap_last_fx: 1,
            chip_drag: -1,
            chip_x0: 0.0,
            chip_moved: false,
            clear_down: false,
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
                d.dscope.push(pre * 0.6, if phase < 20.0 { 0.7 } else { 0.0 });
            }
            for i in 0..crate::XyRing::LEN {
                let a = i as f32 * 0.37;
                d.gonio.push(0.4 * a.sin(), 0.4 * (a * 1.13).sin());
            }
        }
        for _ in 0..16 {
            d.meter.push([0.3, 1.0, 0.4, 0.3, -1.0, 0.0]);
        }
    }

    /// The parameter snapshot the viewports are drawn from (with the editor's pending writes on top, so they follow the mouse).
    pub fn live_dsp(&self, pr: &SatVerbParams) -> ChainParams {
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
    pub dsp: ChainParams,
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
        let d = &self.env.dsp;
        match n {
            // SPRING's RATE is its length, held to the spring's range
            D_TIME if d.delay.mode == SPRING => ms(v.clamp(SPRING_MS.0 as f32, SPRING_MS.1 as f32)),
            // the MOD row's filters read DRIVE as their frequency
            V_FX_DRIVE if (1..=3).contains(&d.texture.vapor.fx) => hz(20.0 * 1000f32.powf(v / 100.0)),
            _ => fmt_slot(n, v),
        }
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
    &["Delay, reverb and texture in series, each with its own saturator.", "Tails that get dirtier as they ring :>"],
    &["[DELAY] ECHO / PING / DUAL / SPRING. [REVERB] ROOM / PLATE / HALL / CLOUD / TANK and VAST, the huge one. [TEXTURE] VAPORIZE (granular), SHIMMER (a pitch loop) and RESONATOR (bowls to cymbals)."],
    &["Click a module's tag, or its chip under [ROUTING], to switch it on or off. Drag a chip to change the order."],
    &["Each module's [SAT] strip: a shape, [STAGE] (where it sits: [PRE], [POST], in the [LOOP], or [WEAR]: every pass a little more worn) and [DRIVE], level matched."],
    &["[FREEZE] holds the sound: [TAIL] the tails, [LOOP] the last [RATE] of the input as a loop in place of the dry, [L>VRB] that loop into the modules only. [CLEAR] wipes every tail."],
    &["[GATE] (header) opens the gate page: a gate or ducker on the wet, keyed by the dry, a sidechain or MIDI notes."],
    &["== Meters ==", "[I] hatched, [O] solid; the correlation over the goniometer"],
];
const ABOUT_MISC: &[&str] = &["[Click] a meter to cycle its range", "[Drag] the GATE scope to zoom it and set its time window", "[Drag] a band graph: x = FREQ, y = BW"];

/// Changelog, newest first.
const CHANGELOG: &[(&str, &[&str])] = &[
    ("v0.1a pass 2", &["DELAY, REVERB and TEXTURE in series in any order, a sat strip each, VAST, VAPORIZE, SHIMMER rebuilt, RESONATOR, the GATE page with MIDI NOTE / CH, CLEAR, correlation + goniometer."]),
    ("v0.1a", &["First version: twelve algos, saturation PRE / LOOP / POST with two scenes, three freezes, gate / duck, PRE + LOOP EQ."]),
];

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

fn note_name(n: i32) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

fn secs(t: f32) -> String {
    if t >= 10.0 {
        format!("{:.0}s", t)
    } else if t >= 1.0 {
        format!("{:.1}s", t)
    } else {
        format!("{:.0}ms", t * 1000.0)
    }
}

/// Display text of a slot's value.
fn fmt_slot(n: usize, v: f32) -> String {
    let p = v / 100.0;
    match n {
        S_ORDER => choice(&ORDER_NAMES, v),
        S_OS => format!("{}x", 1 << ((v + 0.5).floor().clamp(0.0, 2.0) as i32)),
        S_OUT_GAIN => format!("{:+.1}dB", v),
        S_FRZ_MODE => choice(&FRZ_MODES, v),
        S_FRZ_SYNC | D_SYNC => choice(&SYNC_MODES, v),
        S_FRZ_DIV | D_DIV | D_DIV_R => choice(&DIV_NAMES, v),
        S_FRZ_MS | D_TIME | D_TIME_R | R_PRE | S_HOLD | S_RELEASE | S_ATTACK => ms(v),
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
        S_NOTE => {
            let k = (v + 0.5).floor() as i32;
            if k < 0 { "ANY".into() } else { note_name(k) }
        }
        S_CH => choice(&MIDI_CHANNELS, v),
        D_MODE => choice(&DLY_MODES, v),
        R_ALGO => choice(&RVB_ALGOS, v),
        T_ALGO => choice(&TXT_ALGOS, v),
        D_FREQ | R_FREQ | H_FREQ => hz(v),
        R_RATE => if v >= 10.0 { format!("{:.0}Hz", v) } else { format!("{:.1}Hz", v) },
        n if n == D_SAT + 1 || n == R_SAT + 1 || n == T_SAT + 1 || n == V_FX_SHAPE => choice(&STRIP_UP, v),
        n if n == D_SAT + 3 || n == R_SAT + 3 || n == T_SAT + 3 => choice(&STAGES, v),
        V_SHAPE => choice(&GRAIN_SHAPES, v),
        V_FX => choice(&VAP_FX, v),
        H_MODE => choice(&SHIMMER_MODES, v),
        V_DENS => format!("{:.1}/s", 100f32.powf(p)),
        V_LEN => ms(10.0 * 100f32.powf(p)),
        V_POS => ms(5.0 * 400f32.powf(p)),
        V_DET => format!("{:.0}ct", 50.0 * p),
        V_SEM | H_SHIFT => format!("{:+.0}st", v),
        V_SEM_R => format!("+-{:.0}st", (24.0 * p).round()),
        V_RATE => {
            if v >= 99.95 {
                "GRAIN".into()
            } else if v >= 10.0 {
                format!("{:.1}Hz", v)
            } else {
                format!("{:.2}Hz", v)
            }
        }
        V_PAN => {
            if v.abs() < 0.5 {
                "C".into()
            } else if v < 0.0 {
                format!("L{:.0}", -v)
            } else {
                format!("R{:.0}", v)
            }
        }
        O_TUNE => note_name((v + 0.5).floor() as i32),
        O_DEC => secs(0.2 * 100f32.powf(p)),
        _ => format!("{:.0}%", v),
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
        self.lamp(x, y, w, lamp, "I", clip, true);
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
        self.lamp(x, y, w, lamp, "O", clip, true);
        self.help_area("out_meter", x, y, w, h);
    }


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
                    MenuKind::VapFx if id >= 100 => {
                        self.click_set(V_FX, 4.0);
                        self.click_set(V_FX_SHAPE, (id - 100) as f32);
                        self.vap_last_fx = 4;
                    }
                    MenuKind::VapFx => {
                        self.click_set(V_FX, id as f32);
                        self.vap_last_fx = id;
                    }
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
        self.set_curves(&p.strip_curves());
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
        if b.strip_curves() != self.curves() {
            return true;
        }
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
        false
    }

    fn capture(&self, name: &str) -> Preset {
        Preset::capture_with(name, |n| self.sget(n), &self.curves())
    }

    /// The strips' drawn curves (DLY, RVB, TXT).
    fn curves(&self) -> [Curve; 3] {
        crate::params::curves_of(&self.env.params.strip_curves.lock())
    }

    fn set_curves(&mut self, c: &[Curve; 3]) {
        *self.env.params.strip_curves.lock() = c.iter().map(|c| (c.pts().to_vec(), c.ext())).collect();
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
        let (sx, nx, nw, ax, qx) = (180.0, 198.0, 240.0, 440.0, 482.0);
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

    /// Oversampling dropdown (header): 1x 2x 4x for every sat stage.
    fn os_dropdown(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let os = ((self.sget(S_OS) + 0.5).floor() as i32).clamp(0, 2);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            let items = (0..3).map(|i| format!("{}x OVERSAMPLE", 1 << i)).collect();
            self.open_menu(MenuKind::Param(S_OS), x, y + h, items, os as usize);
            self.press = false;
        }
        if hv && self.wheel != 0 {
            self.click_set(S_OS, (os + if self.wheel > 0 { -1 } else { 1 }).clamp(0, 2) as f32);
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
}

impl<'a> Gui<'a> {
    // ------------------------------------------------------------------ module pieces
    /// [<] NAME [>] over a choice slot: the arrows step (wrapping), the name opens the list, wheel steps.
    fn arrow_sel(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str]) {
        let aw = 16.0;
        let cy = y + h * 0.5;
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let mn = self.meta[n].min;
        let last = names.len() as i32 - 1;
        let sel = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        if hv && self.wheel != 0 && self.menu.is_none() {
            let nx = (sel + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last);
            self.click_set(n, nx as f32 + mn);
            self.wheel = 0;
        }
        if hv && (self.press || self.rpress) && self.act == 0 && self.menu.is_none() {
            if self.press && self.mx < x + aw {
                self.click_set(n, ((sel + last) % (last + 1)) as f32 + mn);
            } else if self.press && self.mx >= x + w - aw {
                self.click_set(n, ((sel + 1) % (last + 1)) as f32 + mn);
            } else {
                let items = names.iter().map(|s| s.to_string()).collect();
                self.open_menu(MenuKind::Param(n), x + aw, y + h, items, sel as usize);
            }
            self.press = false;
            self.rpress = false;
        }
        let sel = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, names[sel as usize]);
        self.setc(false);
    }

    /// A module's head: [TAG] (lit while on; click = on / off) and [< NAME >].
    fn module_head(&mut self, m: u8, x: f32, w: f32, bd: f32) {
        let (on_slot, sel, tag, names): (usize, usize, &str, &[&str]) = match m {
            DLY => (D_ON, D_MODE, "DELAY", &DLY_MODES),
            RVB => (R_ON, R_ALGO, "REVERB", &RVB_ALGOS),
            _ => (T_ON, T_ALGO, "TEXTURE", &TXT_ALGOS),
        };
        let on = self.sget(on_slot) > 0.5;
        self.set_dk(bd);
        self.cv.set_font(1);
        let tw = (self.cv.text_w(tag) + 12.0).ceil();
        if self.hbtn(x, TAG_Y, tw, 20.0, tag, on as u8) {
            self.click_set(on_slot, if on { 0.0 } else { 1.0 });
        }
        self.dim_if(!on, bd);
        self.arrow_sel(sel, x + tw + 4.0, TAG_Y, w - tw - 4.0, 20.0, names);
        self.set_dk(bd);
    }

    /// A box with nothing in it (a module with fewer controls than cells), dimmed.
    fn empty_cell(&mut self, x: f32, y: f32) {
        let keep = self.dk;
        self.set_dk(keep * 0.35);
        self.setc(false);
        self.cv.boxr(x, y, CW, CH);
        self.set_dk(keep);
    }

    /// RATE: ms when FREE, the division (drag / wheel steps, right-click = the list) when SYNC.
    fn rate_cell(&mut self, free: usize, div: usize, x: f32, y: f32, lbl: &str, sync: bool) {
        if sync {
            self.rclick_list(div, x, y, CW, CH, Some(&DIV_NAMES));
            self.wheel_int(div, x, y, CW, CH);
            self.cell(div, x, y, CW, CH, lbl);
        } else {
            self.cell(free, x, y, CW, CH, lbl);
        }
    }

    /// The band as a small response graph (Serum's HPF-BPF-LPF combo): x = FREQ, y = BW (top = open, bottom = a narrow
    /// band-pass). Drag moves both, wheel = BW, double-click resets both.
    #[allow(clippy::too_many_arguments)]
    fn band_graph(&mut self, nf: usize, nb: usize, x: f32, y: f32, w: f32, h: f32, act: i32) {
        self.help_area("band", x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            if self.dbl(act) {
                let (df, db) = (self.meta[nf].def, self.meta[nb].def);
                self.click_set(nf, df);
                self.click_set(nb, db);
            } else {
                self.act = act;
                self.vt1 = nf;
                self.vt2 = nb;
            }
            self.press = false;
        }
        if hv && self.wheel != 0 && self.act == 0 {
            self.wheel_adj(nb);
        }
        let (px, pw) = (x + 3.0, w - 6.0);
        if self.act == act && self.down {
            let tx = ((self.mx - px) / pw).clamp(0.0, 1.0);
            let ty = ((y + h - 3.0 - self.my) / (h - 6.0)).clamp(0.0, 1.0);
            self.setv(nf, 20.0 * 1000f32.powf(tx));
            self.setv(nb, ty * 100.0);
        }
        let (f, b) = (self.sget(nf), self.sget(nb));
        let band = Band { freq: f as f64, bw: b as f64 / 100.0 };
        self.setc(self.act == act);
        self.cv.boxr(x, y, w, h);
        // the response: 0 dB near the top, -30 dB at the bottom
        let (top, span) = (y + 5.0, h - 8.0);
        let mut prev: Option<(f32, f32)> = None;
        for c in 0..=(pw as usize) {
            let fr = 20.0 * 1000f64.powf(c as f64 / pw as f64);
            let db = band.response_db(fr).max(-30.0) as f32;
            let p = (px + c as f32, top + (-db / 30.0) * span);
            if let Some(o) = prev {
                self.cv.line(o.0, o.1, p.0, p.1);
            }
            prev = Some(p);
        }
        let nx = px + ((f / 20.0).max(1.0).ln() / 1000f32.ln()).clamp(0.0, 1.0) * pw;
        let ny = y + h - 3.0 - (b / 100.0).clamp(0.0, 1.0) * (h - 6.0);
        self.cv.disc(nx, ny, 2.5);
        self.setc(false);
    }

    /// The shaper's curve, small (the strip's icon), in the accent colour.
    fn curve_icon(&mut self, x: f32, y: f32, w: f32, h: f32, shape: i32, drive: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let g = 0.5 * 10f64.powf(36.0 * drive as f64 / 20.0);
        let n = 20;
        let ys: Vec<f64> = (0..=n).map(|i| shaper(shape, ((-1.0 + 2.0 * i as f64 / n as f64) * g).clamp(-8.0, 8.0))).collect();
        let m = ys.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        if m < 1e-9 {
            return;
        }
        let (ix, iy, iw, ih) = (x + 3.0, y + 3.0, w - 6.0, h - 6.0);
        self.setc(true);
        for i in 1..=n {
            let p = |k: usize| (ix + iw * k as f32 / n as f32, iy + ih * 0.5 - (ys[k] / m) as f32 * ih * 0.5);
            let (a, b) = (p(i - 1), p(i));
            self.cv.line(a.0, a.1, b.0, b.1);
        }
        self.setc(false);
    }

    /// A filter's shape, small (VAPORIZE's MOD icon): 1 LPF, 2 BPF, 3 HPF.
    fn filter_icon(&mut self, x: f32, y: f32, w: f32, h: f32, kind: i32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let (l, r, t, b) = (x + 3.0, x + w - 3.0, y + 5.0, y + h - 4.0);
        let m = (l + r) * 0.5;
        self.setc(true);
        match kind {
            1 => {
                self.cv.line(l, t, m, t);
                self.cv.line(m, t, r, b);
            }
            2 => {
                self.cv.line(l, b, m, t);
                self.cv.line(m, t, r, b);
            }
            3 => {
                self.cv.line(l, b, m, t);
                self.cv.line(m, t, r, t);
            }
            _ => {}
        }
        self.setc(false);
    }

    /// STAGE in one short row, limited to the positions the module allows: click cycles, wheel steps, right-click = the list.
    fn stage_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, stages: &[&str]) {
        self.help_slot(n, x, y, w, h);
        let last = stages.len() as i32 - 1;
        let cur = ((self.sget(n) + 0.5).floor() as i32).clamp(0, last);
        let hv = self.hit(x, y, w, h);
        if hv && self.menu.is_none() {
            if self.press && self.act == 0 {
                self.click_set(n, ((cur + 1) % (last + 1)) as f32);
                self.press = false;
            } else if self.rpress {
                let items = stages.iter().map(|s| s.to_string()).collect();
                self.open_menu(MenuKind::Param(n), x, y + h, items, cur as usize);
                self.rpress = false;
            } else if self.wheel != 0 {
                self.click_set(n, (cur + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last) as f32);
                self.wheel = 0;
            }
        }
        let cur = ((self.sget(n) + 0.5).floor() as i32).clamp(0, last);
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, "STAGE");
        self.cv.textr(x, ty, w - 3.0, stages[cur as usize]);
        self.setc(false);
    }

    /// A module's sat strip: [SAT][curve][SHAPE] over [STAGE][DRIVE] (`stages`: the positions this module allows).
    fn strip(&mut self, base: usize, x: f32, y: f32, w: f32, stages: &[&str], bd: f32) {
        let on = self.sget(base) > 0.5;
        let rh = (STRIP_H * 0.5).floor();
        self.set_dk(bd);
        if self.hbtn(x, y, 30.0, rh + 1.0, "SAT", on as u8) {
            self.click_set(base, if on { 0.0 } else { 1.0 });
        }
        self.dim_if(!on, bd);
        let shape = strip_shape((self.sget(base + 1) + 0.5).floor() as i32);
        let drive = self.sget(base + 2) / 100.0;
        self.curve_icon(x + 29.0, y, 20.0, rh + 1.0, shape, drive);
        self.help_slot(base + 1, x + 29.0, y, 20.0, rh + 1.0);
        self.drop(base + 1, x + 48.0, y, w - 48.0, rh + 1.0, "", &STRIP_UP, false);
        let hw = (w * 0.5).floor();
        self.stage_row(base + 3, x, y + rh, hw + 1.0, STRIP_H - rh, stages);
        self.cell1(base + 2, x + hw, y + rh, w - hw, STRIP_H - rh, "DRIVE");
        self.set_dk(bd);
    }

    /// VAPORIZE's MOD row in place of a sat strip: [MOD][icon][FX] over DRIVE (FREQ for the filters) and RAND.
    fn vap_mod_row(&mut self, x: f32, y: f32, w: f32, bd: f32) {
        let fx = ((self.sget(V_FX) + 0.5).floor() as i32).clamp(0, 4);
        let on = fx > 0;
        let rh = (STRIP_H * 0.5).floor();
        self.set_dk(bd);
        if self.hbtn(x, y, 30.0, rh + 1.0, "MOD", on as u8) {
            if on {
                self.vap_last_fx = fx;
                self.click_set(V_FX, 0.0);
            } else {
                let last = self.vap_last_fx.clamp(1, 4);
                self.click_set(V_FX, last as f32);
            }
        }
        self.dim_if(!on, bd);
        let menu = ((self.sget(V_FX_SHAPE) + 0.5).floor() as i32).clamp(0, 15);
        if fx == 4 {
            self.curve_icon(x + 29.0, y, 20.0, rh + 1.0, strip_shape(menu), self.sget(V_FX_DRIVE) / 100.0);
        } else {
            self.filter_icon(x + 29.0, y, 20.0, rh + 1.0, fx);
        }
        let label = match fx {
            1..=3 => VAP_FX[fx as usize].to_string(),
            4 => format!("SAT:{}", STRIP_UP[menu as usize]),
            _ => "OFF".to_string(),
        };
        let (dx, dw, dh) = (x + 48.0, w - 48.0, rh + 1.0);
        self.help_slot(V_FX, dx, y, dw, dh);
        let hv = self.hit(dx, y, dw, dh);
        if hv && (self.press || self.rpress) && self.act == 0 && self.menu.is_none() {
            let mut items = vec![MItem { label: "FILTER".into(), kind: 1, id: -1 }];
            for k in 1..=3 {
                items.push(MItem { label: VAP_FX[k].into(), kind: 0, id: k as i32 });
            }
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
            items.push(MItem { label: "SATURATE".into(), kind: 1, id: -1 });
            for (i, s) in STRIP_UP.iter().enumerate() {
                items.push(MItem { label: format!("SAT:{s}"), kind: 0, id: 100 + i as i32 });
            }
            let checked = if fx == 4 { 100 + menu } else { fx };
            self.menu = Some(Menu { kind: MenuKind::VapFx, x: dx, y: y + dh, items, checked, scroll: 0 });
            self.press = false;
            self.rpress = false;
        }
        self.setc(false);
        self.cv.boxr(dx, y, dw, dh);
        let (tx, ty) = (dx + dw - 9.0, y + ((dh - 4.0) * 0.5).floor());
        self.cv.tri((tx - 3.0, ty), (tx + 3.0, ty), (tx, ty + 4.0));
        self.cv.set_font(1);
        self.cv.textc(dx, y + ((dh - 8.0) * 0.5).floor(), dw - 10.0, &label);
        let hw = (w * 0.5).floor();
        self.cell1(V_FX_DRIVE, x, y + rh, hw + 1.0, STRIP_H - rh, if fx == 4 { "DRIVE" } else { "FREQ" });
        self.cell1(V_FX_RAND, x + hw, y + rh, w - hw, STRIP_H - rh, "RAND");
        self.set_dk(bd);
    }

    // ------------------------------------------------------------------ displays
    /// The delay times (L, R) in ms as the module runs them.
    fn delay_times(&self) -> (f64, f64) {
        let d = self.env.dsp.delay;
        let tempo = (self.env.shared.tempo.load(Ordering::Relaxed) as f64).max(20.0);
        let t = |sync: bool, ms: f64, div: usize| if sync { DIV_BEATS[div.min(DIV_BEATS.len() - 1)] * 60000.0 / tempo } else { ms };
        if d.mode == SPRING {
            let s = d.time_ms.clamp(SPRING_MS.0, SPRING_MS.1);
            return (s, s);
        }
        let l = t(d.sync, d.time_ms, d.div);
        (l, if d.mode == DUAL { t(d.sync, d.time_r_ms, d.div_r) } else { l })
    }

    /// The DELAY's display: DUCK across the top, the transient scope (the input faint, the repeats over it, the delay time
    /// ticked along the edges: L on top, R at the bottom), FREE | SYNC under it.
    fn delay_viz(&mut self, x: f32, y: f32, w: f32, h: f32, bd: f32) {
        let d = self.env.dsp.delay;
        self.cell1(D_DUCK, x, y, w, 16.0, "DUCK");
        self.delay_scope(x, y + 15.0, w, h - 30.0);
        self.help_area("dscope", x, y + 15.0, w, h - 30.0);
        let spring = d.mode == SPRING;
        let keep = self.dk;
        if spring {
            self.set_dk(keep * 0.35);
        }
        if let Some(i) = self.seg(x, y + h - 16.0, w, 16.0, &SYNC_MODES, d.sync as usize) {
            if !spring {
                self.click_set(D_SYNC, i as f32);
            }
            self.press = false;
        }
        self.set_dk(keep);
        let _ = bd;
    }

    fn delay_scope(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let bucket = satcomp_dsp::ScopeRing::BUCKET_S;
        let (tl, tr) = self.delay_times();
        let win = (5.0 * tl.max(tr) / 1000.0).clamp(0.25, 8.0);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let ring = self.env.shared.dscope.clone();
        let head = ring.head();
        let ncol = (w - 2.0).max(1.0) as usize;
        let k = win / bucket / ncol as f64;
        let dt = (self.now - self.dscope_t).clamp(0.0, 0.25);
        self.dscope_t = self.now;
        let pos = self.dscope_clk.update(head, dt, 1.0 / bucket);
        let last = (pos / k).floor() as i64 - 1;
        let len = satcomp_dsp::ScopeRing::LEN as i64;
        let col = |j: i64| -> (f32, f32) {
            let b0 = j as f64 * k;
            let i0 = b0.floor() as i64;
            let i1 = ((b0 + k).floor() as i64).max(i0 + 1);
            let (mut o, mut p) = (0.0f32, 0.0f32);
            for i in i0..i1 {
                if i < 0 || head as i64 - i >= len || i >= head as i64 {
                    continue;
                }
                let (a, b) = ring.get(i as usize);
                if a.is_finite() {
                    o = o.max(a);
                }
                if b.is_finite() {
                    p = p.max(b);
                }
            }
            (o, p)
        };
        let span = h - 2.0;
        let base = y + h - 1.0;
        let hpx = |v: f32| {
            let db = 20.0 * v.max(1e-6).log10();
            (((db + 48.0) / 48.0).clamp(0.0, 1.0) * span).floor()
        };
        let cols: Vec<(f32, f32)> = (0..ncol).map(|c| col(last - (ncol - 1 - c) as i64)).collect();
        let solid = self.env.params.fft_solid.load(Ordering::Relaxed);
        let keep = self.dk;
        for faint in [true, false] {
            self.set_dk(if faint { keep * 0.35 } else { keep });
            self.setc(false);
            let mut prev = 0.0f32;
            for (c, &(o, p)) in cols.iter().enumerate() {
                let hh = hpx(if faint { p } else { o });
                let cx = x + 1.0 + c as f32;
                if solid {
                    if hh > 0.0 {
                        self.cv.fill(cx, base - hh, 1.0, hh);
                    }
                } else {
                    let (lo, hi) = (hh.min(prev), hh.max(prev));
                    if hi > 0.0 {
                        self.cv.fill(cx, base - hi, 1.0, hi - lo + 1.0);
                    }
                }
                prev = hh;
            }
        }
        self.set_dk(keep);
        // the delay time back from the newest edge: L ticks along the top, R along the bottom
        self.setc(false);
        for (t, top) in [(tl, true), (tr, false)] {
            let step = (t / 1000.0 / win) as f32 * (w - 2.0);
            if step < 3.0 {
                continue;
            }
            let mut tx = x + w - 1.0 - step;
            while tx > x + 1.0 {
                self.cv.fill(tx.floor(), if top { y + 1.0 } else { base - 4.0 }, 1.0, 4.0);
                tx -= step;
            }
        }
        self.cv.set_font(1);
        let d = self.env.dsp.delay;
        let lbl = |sync: bool, ms: f64, div: usize| if sync { DIV_NAMES[div.min(DIV_NAMES.len() - 1)].to_string() } else { self::ms(ms as f32) };
        let s = match d.mode {
            SPRING => self::ms(tl as f32),
            DUAL => format!("L {}  R {}", lbl(d.sync, d.time_ms, d.div), lbl(d.sync, d.time_r_ms, d.div_r)),
            _ => lbl(d.sync, d.time_ms, d.div),
        };
        self.cv.text_n(x + 4.0, y + 6.0, &s);
    }

    /// VAPORIZE's grains: time runs right to left (now at the right edge, the buffer's start at the left), pan up / down, a
    /// grain's dot swells with its window. POS is the dotted line, POS RAND's reach the faint one.
    fn grain_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let v = self.env.dsp.texture.vapor;
        let buf = satverb_dsp::grains::BUF_S as f32;
        let gx = |s: f32| x + w - 3.0 - (s / buf).clamp(0.0, 1.0) * (w - 6.0);
        let pos = 0.005 * 400f32.powf(v.pos as f32);
        let keep = self.dk;
        for (s, faint) in [(pos, 0.6f32), (pos * (1.0 + v.pos_rand as f32), 0.3)] {
            self.set_dk(keep * faint);
            self.setc(false);
            let px = gx(s).floor();
            let mut yy = y + 2.0;
            while yy < y + h - 2.0 {
                self.cv.fill(px, yy, 1.0, 1.0);
                yy += 3.0;
            }
        }
        self.set_dk(keep);
        let sh = self.env.shared;
        let n = sh.n_grains.load(Ordering::Relaxed).min(crate::GRAINS);
        let (cy, half) = (y + h * 0.5, h * 0.5 - 6.0);
        self.setc(false);
        for g in &sh.grains[..n] {
            let (p, age, pan) = (g[0].load(Ordering::Relaxed), g[1].load(Ordering::Relaxed), g[2].load(Ordering::Relaxed));
            if !(p.is_finite() && age.is_finite() && pan.is_finite()) {
                continue;
            }
            let r = 1.0 + 2.5 * (std::f32::consts::PI * age.clamp(0.0, 1.0)).sin();
            let px = x + w - 3.0 - p.clamp(0.0, 1.0) * (w - 6.0);
            self.cv.disc(px, cy - pan.clamp(-1.0, 1.0) * half, r);
        }
        self.cv.set_font(1);
        self.cv.text_n(x + 4.0, y + 4.0, &format!("{} GRAINS", n));
        self.cv.textr_n(x, y + 4.0, w - 4.0, &format!("POS {}", ms(pos * 1000.0)));
    }

    /// SHIMMER: the pitch ladder the loop builds. Each pass shifts again (DUAL alternates up and down), each fainter by
    /// FEEDBACK; the dry pitch is the outlined bar.
    fn shimmer_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let s = self.env.dsp.texture.shimmer;
        let (lo, hi) = (-36.0f32, 48.0f32);
        let sx = |st: f32| x + 3.0 + (st - lo) / (hi - lo) * (w - 6.0);
        let (base, span) = (y + h - 3.0, h - 18.0);
        // octave grid
        let keep = self.dk;
        self.set_dk(keep * 0.25);
        self.setc(false);
        for o in -3..=4 {
            let gx = sx(o as f32 * 12.0).floor();
            self.cv.fill(gx, y + 1.0, 1.0, h - 2.0);
        }
        self.set_dk(keep);
        let shift = s.shift as f32;
        let fb = (s.feedback as f32).clamp(0.0, 1.0);
        let dual = s.mode == 1 || s.mode == 3;
        let mut bars: Vec<(f32, f32)> = Vec::new();
        let mut amp = 1.0f32;
        for k in 1..=8 {
            amp *= fb;
            if amp < 0.02 {
                break;
            }
            bars.push((shift * k as f32, amp));
            if dual {
                bars.push((-shift * k as f32, amp));
            }
        }
        self.setc(false);
        self.cv.boxr(sx(0.0) - 2.0, base - span, 4.0, span);
        let bw = 4.0;
        for (st, a) in bars {
            if st < lo || st > hi {
                continue;
            }
            let hh = (a * span).floor().max(1.0);
            self.setc(true);
            self.cv.fill(sx(st) - bw * 0.5, base - hh, bw, hh);
        }
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text_n(x + 4.0, y + 4.0, &format!("{:+.0}st", shift));
        if s.mode >= 2 {
            self.cv.textr(x, y + 4.0, w - 4.0, "REVERSED");
        }
    }

    /// RESONATOR: its modes on a log frequency axis, from TUNE up (INHARM moves the ratios), taller = rings longer and louder.
    fn reso_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let r = self.env.dsp.texture.reso;
        let f0 = 440.0 * 2f64.powf((r.tune - 69.0) / 12.0);
        let fx = |f: f64| x + 3.0 + ((f / 20.0).ln() / 1000f64.ln()).clamp(0.0, 1.0) as f32 * (w - 6.0);
        let (base, span) = (y + h - 3.0, h - 18.0);
        let br = r.bright.clamp(0.0, 1.0) as f32;
        let spread = 0.006 * r.detune.clamp(0.0, 1.0);
        for i in 0..satverb_dsp::resonator::MODES {
            let f = f0 * satverb_dsp::resonator::ratio(i, r.inharm);
            if f >= 20000.0 {
                break;
            }
            let a = (0.25 + 0.75 * br).powf(i as f32 * 0.6);
            let hh = (a * span).floor().max(2.0);
            self.setc(i == 0);
            self.cv.fill(fx(f * (1.0 - spread)).floor(), base - hh, 1.0, hh);
            self.cv.fill(fx(f * (1.0 + spread)).floor() + 1.0, base - hh, 1.0, hh);
        }
        self.setc(false);
        self.cv.set_font(1);
        let kind = if r.inharm < 0.25 {
            "BOWL"
        } else if r.inharm < 0.75 {
            "BELL"
        } else {
            "CYMBAL"
        };
        self.cv.text_n(x + 4.0, y + 4.0, &note_name(r.tune.round() as i32));
        self.cv.textr(x, y + 4.0, w - 4.0, kind);
    }

    /// A grain window's shape, small (VAPORIZE's SHAPE icon), in the accent colour.
    fn window_icon(&mut self, x: f32, y: f32, w: f32, h: f32, shape: i32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let n = 16;
        let win = |t: f32| -> f32 {
            match shape {
                1 => 1.0 - (2.0 * t - 1.0).abs(),
                2 => t,
                3 => 1.0 - t,
                4 => 1.0,
                5 => (3.0 * (1.0 - (2.0 * t - 1.0).abs())).min(1.0),
                6 => (4.0 * (t - 1.0)).exp(),
                7 => (-4.0 * t).exp(),
                _ => 0.5 - 0.5 * (std::f32::consts::TAU * t).cos(),
            }
        };
        let (ix, iy, iw, ih) = (x + 3.0, y + 3.0, w - 6.0, h - 6.0);
        self.setc(true);
        for i in 1..=n {
            let p = |k: usize| (ix + iw * k as f32 / n as f32, iy + ih - win(k as f32 / n as f32) * ih);
            let (a, b) = (p(i - 1), p(i));
            self.cv.line(a.0, a.1, b.0, b.1);
        }
        self.setc(false);
    }

    /// The correlation bar (-1 left .. +1 right; accent while out of phase) over the goniometer (mid up, side across).
    fn corr_gonio(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let c = self.mval(0);
        if c.is_finite() {
            self.corr_disp += (c.clamp(-1.0, 1.0) - self.corr_disp) * 0.2;
        }
        let t = self.corr_disp;
        self.setc(false);
        self.cv.boxr(x, y, w, 9.0);
        let cx = x + (w * 0.5).floor();
        let len = (t.abs() * (w * 0.5 - 2.0)).floor();
        self.setc(t < 0.0);
        if t >= 0.0 {
            self.cv.fill(cx, y + 2.0, len.max(1.0), 5.0);
        } else {
            self.cv.fill(cx - len, y + 2.0, len, 5.0);
        }
        self.setc(false);
        self.cv.fill(cx, y + 1.0, 1.0, 7.0);
        self.help_area("corr", x, y, w, 9.0);
        let (gy, gh) = (y + 11.0, h - 11.0);
        self.cv.boxr(x, gy, w, gh);
        self.help_area("gonio", x, gy, w, gh);
        let (gcx, gcy) = (x + w * 0.5, gy + gh * 0.5);
        let r = (w.min(gh) * 0.5 - 2.0) * 0.7071;
        let ring = self.env.shared.gonio.clone();
        let head = ring.head();
        let n = 384.min(head);
        let keep = self.dk;
        for i in 0..n {
            if i == n / 2 {
                self.set_dk(keep);
            } else if i == 0 {
                self.set_dk(keep * 0.45);
            }
            let (l, rr) = ring.get(head - n + i);
            if !(l.is_finite() && rr.is_finite()) {
                continue;
            }
            let px = (gcx + (l - rr) * r).clamp(x + 1.0, x + w - 2.0);
            let py = (gcy - (l + rr) * r).clamp(gy + 1.0, gy + gh - 2.0);
            self.cv.fill(px.floor(), py.floor(), 1.0, 1.0);
        }
        self.set_dk(keep);
        self.setc(false);
    }

    // ------------------------------------------------------------------ output column
    /// CLEAR: momentary (the parameter is up while the button is held, so the chain wipes once on the press).
    fn clear_btn(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.hbtn(x, y, w, h, "CLEAR", if self.clear_down { 2 } else { 0 }) {
            self.sset(S_CLEAR, 1.0);
            self.clear_down = true;
        }
        if self.clear_down && !self.down {
            self.click_set(S_CLEAR, 0.0);
            self.clear_down = false;
        }
    }

    /// ROUTING: the four chips (DLY / RVB / TXT / GTE) in signal order. Click = the module (or the gate) on / off (filled while
    /// on); drag a chip sideways = move it in the order (it lands where it is dropped).
    fn router(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let order = order_of((self.sget(S_ORDER) + 0.5).floor() as i32);
        let n = order.len();
        let cw = (w / n as f32).floor();
        let ons = [D_ON, R_ON, T_ON, S_GATE_ON];
        let geom = |i: usize| (x + cw * i as f32, if i == n - 1 { w - (n - 1) as f32 * cw } else { cw + 1.0 });
        for (i, &m) in order.iter().enumerate() {
            let (bx, bw) = geom(i);
            self.help_area("chip", bx, y, bw, h);
            if self.hit(bx, y, bw, h) && self.press && self.act == 0 && self.menu.is_none() {
                self.chip_drag = m as i32;
                self.chip_x0 = self.mx;
                self.chip_moved = false;
                self.act = 1130;
                self.vt1 = 0;
                self.vt2 = 0;
                self.press = false;
            }
        }
        // where the dragged chip would land
        let mut shown = order;
        if self.chip_drag >= 0 {
            if (self.mx - self.chip_x0).abs() > 4.0 {
                self.chip_moved = true;
            }
            let m = self.chip_drag as u8;
            if self.chip_moved {
                let slot = (((self.mx - x) / cw).floor() as i32).clamp(0, n as i32 - 1) as usize;
                let mut o: Vec<u8> = order.iter().copied().filter(|&v| v != m).collect();
                o.insert(slot, m);
                shown = [o[0], o[1], o[2], o[3]];
            }
            if !self.down {
                if self.chip_moved {
                    if shown != order {
                        self.click_set(S_ORDER, order_index(shown) as f32);
                    }
                } else {
                    let k = ons[m as usize];
                    let on = self.sget(k) > 0.5;
                    self.click_set(k, if on { 0.0 } else { 1.0 });
                }
                self.chip_drag = -1;
                self.chip_moved = false;
            }
        }
        self.cv.set_font(1);
        for (i, &m) in shown.iter().enumerate() {
            let (bx, bw) = geom(i);
            let on = self.sget(ons[m as usize]) > 0.5;
            let lifted = self.chip_drag == m as i32 && self.chip_moved;
            let fade = if (m as usize) < 3 { self.env.shared.activity[m as usize].load(Ordering::Relaxed) } else { 1.0 };
            self.setc(lifted);
            if on {
                self.cv.fill(bx, y, bw, h);
                self.cv.setbg();
            } else {
                self.cv.boxr(bx, y, bw, h);
            }
            self.cv.textc(bx, y + ((h - 8.0) * 0.5).floor(), bw, MODULE_NAMES[m as usize]);
            // still fading in or out: a bar at the fade's level
            if fade > 0.01 && fade < 0.99 {
                self.cv.fill(bx + 2.0, y + h - 3.0, ((bw - 4.0) * fade).floor().max(1.0), 1.0);
            }
            self.setc(false);
        }
    }

    /// The ROUTING label row, with I>O (the output level against the input level, 0.3 s) on its right.
    fn routing_label(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        if io.is_finite() {
            self.io_disp += (io - self.io_disp) * 0.25;
        }
        let io = self.io_disp;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, "ROUTING");
        let s = if io <= -79.95 { "-INF".to_string() } else { format!("{:+.1}", if io.abs() < 0.05 { 0.0 } else { io }) };
        self.cv.textr_n(x, ty, w - 3.0, &s);
        self.help_area("in_out", x + w * 0.5, y, w * 0.5, h);
        self.help_area("routing", x, y, w * 0.5, h);
    }

    /// The header's GATE button: the label opens / closes the GATE page, the square switches the gate (lit = on).
    fn gate_button(&mut self, x: f32, y: f32, w: f32, h: f32, page: bool) {
        let on = self.sget(S_GATE_ON) > 0.5;
        let sq = (x + 6.0, y + 5.0, 8.0);
        let on_sq = self.hit(sq.0 - 3.0, sq.1 - 3.0, sq.2 + 6.0, sq.2 + 6.0);
        self.sq_tog(S_GATE_ON, sq.0, sq.1, sq.2);
        if self.hbtn(x, y, w, h, "  GATE", page as u8) {
            self.env.params.hub_tab.store(if page { 0 } else { PAGE_GATE }, Ordering::Relaxed);
        }
        if on_sq {
            self.help_area("gate_sq", x, y, 18.0, h);
        } else {
            self.help_area("GATE", x, y, w, h);
        }
        let hot = page || self.hit(x, y, w, h);
        self.sqind(sq.0, sq.1, sq.2, on, hot, !on);
    }

    // ------------------------------------------------------------------ pages
    fn modules(&mut self, bd: f32, editing: bool) {
        let d = self.env.dsp;
        let hb = (DISP_Y + DISP_H - 16.0, 16.0);

        // ---------- DELAY
        self.module_head(DLY, COL_D, MOD2_W, bd);
        self.dim_if(!d.delay.on, bd);
        let bdm = self.dk;
        self.delay_viz(COL_D, DISP_Y, MOD2_W, DISP_H, bdm);
        let c = |i: usize| COL_D + CS * i as f32;
        let sync = d.delay.sync && d.delay.mode != SPRING;
        if d.delay.mode == DUAL {
            self.rate_cell(D_TIME, D_DIV, c(0), R1, "RATE L", sync);
            self.rate_cell(D_TIME_R, D_DIV_R, c(1), R1, "RATE R", sync);
            self.band_graph(D_FREQ, D_BW, c(0), R2, CW, CH, 1120);
            self.cell2(D_FB, D_XT, c(1), R2, CW, CH, "FDBK", "XTALK");
            self.cell2(D_FREQ, D_BW, c(0), R3, CW, CH, "FREQ", "BW");
            self.cell2(D_WIDTH, D_MIX, c(1), R3, CW, CH, "WIDTH", "MIX");
        } else {
            let lbl = if d.delay.mode == SPRING { "LENGTH" } else { "RATE" };
            self.rate_cell(D_TIME, D_DIV, c(0), R1, lbl, sync);
            self.cell(D_FB, c(1), R1, CW, CH, "FEEDBACK");
            self.band_graph(D_FREQ, D_BW, c(0), R2, CW, CH, 1120);
            self.cell(D_WIDTH, c(1), R2, CW, CH, "WIDTH");
            self.cell2(D_FREQ, D_BW, c(0), R3, CW, CH, "FREQ", "BW");
            self.cell(D_MIX, c(1), R3, CW, CH, "MIX");
        }
        self.strip(D_SAT, COL_D, STRIP_Y, MOD2_W, &STAGES[..2], bdm);
        self.set_dk(bd);

        // ---------- REVERB
        self.module_head(RVB, COL_R, MOD3_W, bd);
        self.dim_if(!d.reverb.on, bd);
        let bdm = self.dk;
        self.draw_ir(COL_R, DISP_Y, MOD3_W, DISP_H);
        self.help_area("ir", COL_R, DISP_Y, MOD3_W, DISP_H);
        let r = |i: usize| COL_R + CS * i as f32;
        if editing {
            self.theme_cells(CellGrid { x0: COL_R, y0: R1, cw: 52.0, ch: CH, px: 57.0, py: 50.0 });
        } else {
            self.cell(R_PRE, r(0), R1, CW, CH, "PRE-DLY");
            self.cell(R_SIZE, r(1), R1, CW, CH, "SIZE");
            self.cell(R_FB, r(2), R1, CW, CH, "FEEDBACK");
            self.band_graph(R_FREQ, R_BW, r(0), R2, CW, CH, 1121);
            self.cell(R_DIFF, r(1), R2, CW, CH, "DIFFUSION");
            self.cell(R_WIDTH, r(2), R2, CW, CH, "WIDTH");
            self.cell2(R_FREQ, R_BW, r(0), R3, CW, CH, "FREQ", "BW");
            self.cell2(R_MOD, R_RATE, r(1), R3, CW, CH, "MOD", "RATE");
            self.cell(R_MIX, r(2), R3, CW, CH, "MIX");
        }
        self.strip(R_SAT, COL_R, STRIP_Y, MOD3_W, &STAGES, bdm);
        self.set_dk(bd);

        // ---------- TEXTURE
        self.module_head(TXT, COL_T, MOD3_W, bd);
        self.dim_if(!d.texture.on, bd);
        let bdm = self.dk;
        let t = |i: usize| COL_T + CS * i as f32;
        match d.texture.algo {
            VAPORIZE => {
                self.grain_viz(COL_T, DISP_Y, MOD3_W, DISP_H - 15.0);
                self.help_area("grains", COL_T, DISP_Y, MOD3_W, DISP_H - 15.0);
                let shape = (self.sget(V_SHAPE) + 0.5).floor() as i32;
                self.window_icon(COL_T, hb.0, 18.0, hb.1, shape);
                self.help_slot(V_SHAPE, COL_T, hb.0, 18.0, hb.1);
                let sw = 84.0;
                self.drop(V_SHAPE, COL_T + 17.0, hb.0, sw, hb.1, "SHAPE", &GRAIN_SHAPES, false);
                let rest = MOD3_W - 17.0 - sw + 1.0;
                let pw = (rest * 0.5).floor();
                self.cell1(V_POS, COL_T + 16.0 + sw, hb.0, pw + 1.0, hb.1, "POS");
                self.cell1(V_POS_R, COL_T + 16.0 + sw + pw, hb.0, rest - pw, hb.1, "RAND");
                self.cell(V_DENS, t(0), R1, CW, CH, "DENSITY");
                self.cell(V_DET, t(1), R1, CW, CH, "DETUNE");
                self.cell(V_REV, t(2), R1, CW, CH, "REV");
                self.cell2(V_LEN, V_LEN_R, t(0), R2, CW, CH, "LEN", "RAND");
                self.cell2(V_SEM, V_SEM_R, t(1), R2, CW, CH, "SEM", "RAND");
                self.cell(V_RATE, t(2), R2, CW, CH, "RAND RATE");
                self.cell2(V_PAN, V_PAN_R, t(0), R3, CW, CH, "PAN", "RAND");
                self.cell2(V_GAIN, V_GAIN_R, t(1), R3, CW, CH, "GAIN", "RAND");
                self.cell(T_MIX, t(2), R3, CW, CH, "MIX");
                self.vap_mod_row(COL_T, STRIP_Y, MOD3_W, bdm);
            }
            SHIMMER => {
                self.shimmer_viz(COL_T, DISP_Y, MOD3_W, DISP_H - 15.0);
                self.help_area("shimmer", COL_T, DISP_Y, MOD3_W, DISP_H - 15.0);
                self.drop(H_MODE, COL_T, hb.0, MOD3_W, hb.1, "MODE", &SHIMMER_MODES, false);
                self.cell(H_SHIFT, t(0), R1, CW, CH, "SHIFT");
                self.cell(H_FB, t(1), R1, CW, CH, "FEEDBACK");
                self.cell(H_SMOOTH, t(2), R1, CW, CH, "SMOOTH");
                self.band_graph(H_FREQ, H_BW, t(0), R2, CW, CH, 1122);
                self.cell(H_DIFF, t(1), R2, CW, CH, "DIFFUSION");
                self.cell(H_SIZE, t(2), R2, CW, CH, "SIZE");
                self.cell2(H_FREQ, H_BW, t(0), R3, CW, CH, "FREQ", "BW");
                self.empty_cell(t(1), R3);
                self.cell(T_MIX, t(2), R3, CW, CH, "MIX");
                self.strip(T_SAT, COL_T, STRIP_Y, MOD3_W, &STAGES, bdm);
            }
            _ => {
                let _ = RESONATOR;
                self.reso_viz(COL_T, DISP_Y, MOD3_W, DISP_H);
                self.help_area("reso", COL_T, DISP_Y, MOD3_W, DISP_H);
                self.cell(O_TUNE, t(0), R1, CW, CH, "TUNE");
                self.cell(O_INH, t(1), R1, CW, CH, "INHARM");
                self.cell(O_DEC, t(2), R1, CW, CH, "DECAY");
                self.cell(O_DET, t(0), R2, CW, CH, "DETUNE");
                self.cell(O_BRI, t(1), R2, CW, CH, "BRIGHT");
                self.empty_cell(t(2), R2);
                self.empty_cell(t(0), R3);
                self.empty_cell(t(1), R3);
                self.cell(T_MIX, t(2), R3, CW, CH, "MIX");
                self.strip(T_SAT, COL_T, STRIP_Y, MOD3_W, &STAGES[..2], bdm);
            }
        }
        self.set_dk(bd);
    }

    /// The GATE page (a mini SatGate on the wet): the switches and source over the scope, the six timing / level cells under it.
    fn gate_page(&mut self, bd: f32) {
        let d = self.env.dsp;
        let (on, midi) = (d.gate_on, d.gate_src == SRC_MIDI);
        let (x, w) = (COL_D, COL_T + MOD3_W - COL_D);
        self.set_dk(bd);
        if self.hbtn(x, TAG_Y, 72.0, 20.0, "GATE ON", on as u8) {
            self.click_set(S_GATE_ON, if on { 0.0 } else { 1.0 });
        }
        self.dim_if(!on, bd);
        let duck = (d.gate_mode == GATE_DUCK) as usize;
        if let Some(i) = self.seg(x + 76.0, TAG_Y, 104.0, 20.0, &GATE_MODES, duck) {
            self.click_set(S_GATE_MODE, i as f32);
            self.press = false;
        }
        self.drop(S_GATE_SRC, x + 184.0, TAG_Y, 120.0, 20.0, "SOURCE", &GATE_SOURCES, false);
        self.dim_if(!on || !midi, bd);
        self.wheel_int(S_NOTE, x + 308.0, TAG_Y, 104.0, 20.0);
        self.cell1(S_NOTE, x + 308.0, TAG_Y, 104.0, 20.0, "NOTE");
        self.rclick_list(S_CH, x + 416.0, TAG_Y, 92.0, 20.0, Some(&MIDI_CHANNELS));
        self.wheel_int(S_CH, x + 416.0, TAG_Y, 92.0, 20.0);
        self.cell1(S_CH, x + 416.0, TAG_Y, 92.0, 20.0, "CH");
        // the sidechain bus, as the host has it
        self.dim_if(!on || d.gate_src != satverb_dsp::chain::SRC_EXT, bd);
        let sc = self.env.shared.sc_present.load(Ordering::Relaxed);
        self.lamp(x + 512.0, TAG_Y, w - 512.0, 20.0, if sc { "SC IN" } else { "NO SC" }, sc, false);
        self.help_area("sc", x + 512.0, TAG_Y, w - 512.0, 20.0);
        self.dim_if(!on, bd);
        let sh = R3 + CH - 17.0 - DISP_Y - 2.0;
        self.draw_scope(x, DISP_Y, w, sh);
        self.help_area("scope", x, DISP_Y, w, sh);
        self.scope_row(x, DISP_Y + sh + 2.0, w);
        let cw = ((w - 5.0 * 8.0) / 6.0).floor();
        let gx = |i: usize| x + (cw + 8.0) * i as f32;
        self.dim_if(!on || midi, bd);
        self.cell(S_THRESH, gx(0), STRIP_Y, cw, STRIP_H, "THRESHOLD");
        self.cell(S_HYST, gx(1), STRIP_Y, cw, STRIP_H, "HYSTERESIS");
        self.dim_if(!on, bd);
        self.cell(S_RANGE, gx(2), STRIP_Y, cw, STRIP_H, "RANGE");
        self.cell(S_ATTACK, gx(3), STRIP_Y, cw, STRIP_H, "ATTACK");
        self.cell(S_HOLD, gx(4), STRIP_Y, cw, STRIP_H, "HOLD");
        self.cell(S_RELEASE, gx(5), STRIP_Y, x + w - gx(5), STRIP_H, "RELEASE");
        self.set_dk(bd);
    }

    fn main_page(&mut self, byp: bool, editing: bool) {
        let bd = if byp { 0.5 } else { 1.0 };
        let d = self.env.dsp;
        let page = self.env.params.hub_tab.load(Ordering::Relaxed).clamp(0, PAGE_GATE);
        if page == PAGE_GATE && !editing {
            self.gate_page(bd);
        } else {
            self.modules(bd, editing);
        }
        // ---------- meters: I | O full height, the correlation and the goniometer under them
        self.set_dk(bd);
        let mh = R3 + CH - TAG_Y;
        self.in_meter(COL_MTR, TAG_Y, 20.0, mh);
        self.out_meter(COL_MTR + 22.0, TAG_Y, 20.0, mh);
        self.corr_gonio(COL_MTR, STRIP_Y, 42.0, STRIP_H);

        // ---------- OUTPUT: CLEAR, FREEZE + MODE, FREE | SYNC RATE, FILTER / DECAY, ROUTING, MIX, OUT GAIN
        self.clear_btn(COL_OUT, TAG_Y, OUT_W, 20.0);
        self.freeze_cell(COL_OUT, DISP_Y, OUT_W, CH);
        self.dim_if(d.frz_mode == FRZ_TAIL, bd);
        self.sync_cell(S_FRZ_SYNC, S_FRZ_MS, S_FRZ_DIV, COL_OUT, DISP_Y + 50.0, OUT_W, CH, "RATE");
        self.set_dk(bd);
        self.cell2(S_FRZ_FILTER, S_FRZ_DECAY, COL_OUT, R1, OUT_W, CH, "FILTER", "DECAY");
        self.setc(false);
        self.cv.fill(COL_OUT, R2 - 5.0, OUT_W, 1.0);
        self.routing_label(COL_OUT, R2, OUT_W, 20.0);
        self.router(COL_OUT, R2 + 19.0, OUT_W, CH - 19.0);
        self.cell(S_MIX, COL_OUT, R3, OUT_W, CH, "MIX");
        self.cell_o(S_OUT_GAIN, COL_OUT, STRIP_Y, OUT_W, STRIP_H, "OUT GAIN");
    }

    /// About page signal flow: IN > the three modules in their order > GATE > OUT. A stage lights while it is on.
    fn draw_flow_at(&mut self, x: f32, y: f32, w: f32, h: f32, byp: bool) {
        let prev = self.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let d = self.env.dsp;
        let order = satverb_dsp::chain::valid_order(d.order);
        let on = |m: u8| match m {
            DLY => d.delay.on,
            RVB => d.reverb.on,
            _ => d.texture.on,
        };
        let name = |m: u8| match m {
            DLY => DLY_MODES[(d.delay.mode as usize).min(3)],
            RVB => RVB_ALGOS[(d.reverb.algo as usize).min(5)],
            _ => TXT_ALGOS[(d.texture.algo as usize).min(2)],
        };
        let names = ["IN", name(order[0]), name(order[1]), name(order[2]), "GATE", "OUT"];
        let lit = [false, on(order[0]), on(order[1]), on(order[2]), d.gate_on, false];
        let n = names.len();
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
        self.cv.text(x + 6.0, y + h - 15.0, "EACH MODULE HAS ITS OWN SATURATOR: STAGE SAYS WHERE");
        let _ = byp;
    }

    // ------------------------------------------------------------------ main frame
    pub fn frame(&mut self) {
        self.meter_tick();
        let editing = self.app.editing();
        self.begin_frame_editing();
        if editing {
            self.logo_pend = -1.0;
            self.menu = None;
        }
        self.refresh_dsp();
        self.menu_frame();

        // drag update (single active widget). act 1..999 = a slot's slider (vertical drag; SatVerb has slots past 100); act >= 1000 = viewport drags
        if self.act != 0 && self.act < 1000 {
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
        if self.act >= 1000 && !self.down {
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

        // ---------- header: logo, title, preset bar, GATE, UI scale, oversampling, BYPASS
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
        self.preset_bar(HEAD_Y - 1.0, 18.0);
        let page = self.env.params.hub_tab.load(Ordering::Relaxed) == PAGE_GATE;
        self.gate_button(506.0, HEAD_Y - 1.0, 60.0, 18.0, page);
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.hbtn(COL_T + MOD3_W - 56.0, HEAD_Y - 1.0, 56.0, 18.0, &label, 0) {
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            self.open_menu(MenuKind::Size, COL_T + MOD3_W - 56.0, HEAD_Y + 17.0, items, cur);
        }
        self.help_area("ui_scale", COL_T + MOD3_W - 56.0, HEAD_Y - 1.0, 56.0, 18.0);
        self.os_dropdown(COL_MTR, HEAD_Y - 1.0, 42.0, 18.0);
        self.help_area("os", COL_MTR, HEAD_Y - 1.0, 42.0, 18.0);
        self.setc(false);
        if self.hbtn(COL_OUT, 6.0, OUT_W, 20.0, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }

        if self.app.about > 0 {
            self.draw_about(Rect::new(COL_D, TAG_Y, COL_T + MOD3_W - COL_D, STRIP_Y + STRIP_H - TAG_Y), byp);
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
            self.theme_picker(Rect::new(COL_R, DISP_Y, MOD3_W, DISP_H));
            if osk {
                self.unmask_in();
                self.theme_osk(Rect::new(COL_R, DISP_Y, MOD3_W, DISP_H));
            }
        }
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
