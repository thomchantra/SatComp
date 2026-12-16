//! SatGate editor, pass 3 (docs/internal/SatGate_spec.md section 14): SatVerb's gate page forked into SatGate's columns.
//! INPUT (CUE, the IN peak readout + K square over the IN | K meters, THRESHOLD, RMS SIZE, IN GAIN), the key column
//! (L.AHEAD, the key filter view, HPF / LPF), the viewport across the key column and the hub (the scope with its footer;
//! the drawn envelope over it in the ENVELOPE operation; the MIDI map), the hub's two rows (GATE: A / H / R, VOL SPEED,
//! REDUCTION / HYSTERESIS, VOL>GATE / VOL>SAT; ENVELOPE: ENV MODE, FREE | SYNC RATE, SHAPE + preview, SMOOTH, DUTY, LEN / DLY)
//! over the sat row (curve thumbnail, SAT over PRE-GTE, the family shape over DRIVE, MODE over DEPTH, COMP over SPEED) and
//! OUTPUT (I>O, the G square + OUT peak readout over the G | OUT meters, MIDI out, INV GATE / MIX, OUT GAIN). The header
//! carries the oversampling, the preset bar, the UI scale and BYPASS; row 2 SOURCE, NOTE / CH, EXT (or the MIDI monitor)
//! and MIDI MAP. Immediate mode on the shared widget kit.

use satcomp_ui::canvas::Canvas;
use satcomp_ui::spectrum::Spectrum;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use crate::params::{SatGateParams, SLOTS, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use super::{H, W};
use nih_plug::prelude::*;
use satcomp_dsp::shapers::{shaper, Curve, MAX_BEND, MIN_GAP, PT_CAP};
use satgate_dsp::engine::targets;
use satgate_dsp::params::*;
use satgate_dsp::GateParams;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

// parameter slots (satgate-dsp/src/spec.rs, tools/gen_gparams.py)
const S_SHAPE: usize = 1;
const S_DRIVE: usize = 2;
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
const S_BYPASS: usize = 26;
const S_VOL_GATE: usize = 28;
const S_VOL_SAT: usize = 29;
const S_INVERT: usize = 30;
const S_STAGE: usize = 31;
const S_ENV_MODE: usize = 34;
const S_ENV_LEN: usize = 36;
const S_ENV_DIV: usize = 37;
const S_ENV_OFFSET: usize = 39;
const S_OUT_MODE: usize = 43;
const S_OUT_NOTE: usize = 45;
const S_OUT_CH: usize = 46;
const S_MIX: usize = 47;
const S_IN_GAIN: usize = 48;
const S_RETRIG: usize = 49;
const S_GATE_OP: usize = 50;
const S_SYNC: usize = 53;
const S_RATE_HZ: usize = 54;
const S_RATE_DIV: usize = 55;
const S_DUTY: usize = 56;
const S_SMOOTH: usize = 57;
const S_VOL_SPEED: usize = 58;
const S_MODE: usize = 59;
const S_DEPTH: usize = 60;
const S_COMP: usize = 61;
const S_COMP_SPEED: usize = 64;
const S_LEN_MS: usize = 65;
const S_MAP_MODE: usize = 66;
const S_MAP_TARGET: usize = 67;
const S_MAP_CC: usize = 68;
const S_MAP_VEL: usize = 69;
const S_MAP_IN_LO: usize = 70;
const S_MAP_IN_HI: usize = 71;
const S_MAP_OUT_LO: usize = 72;
const S_MAP_OUT_HI: usize = 73;
const S_MAP_CURVE: usize = 74;
const S_MAP_SMOOTH: usize = 75;
const S_NOTE_LEN: usize = 76;
const S_MUTE: usize = 77;

// layout (logical units, W x H = 600 x 388)
const COL_IN: f32 = 10.0;
const COL_KEY: f32 = 84.0;
const COL_HUB: f32 = 160.0;
const COL_OUT: f32 = 522.0;
/// the hub's column step, and its right edge
const HS: f32 = 72.0;
const HUB_R: f32 = COL_HUB + 4.0 * HS + CW;
const CW: f32 = 64.0;
const CH: f32 = 38.0;
const OUT_W: f32 = 68.0;
const ROW2: f32 = 32.0;
const DISP_Y: f32 = 54.0;
const DISP_H: f32 = 186.0;
/// the K / G squares (their width is the K / G meters')
const SQ: f32 = 17.0;
const R1: f32 = 252.0;
const R2: f32 = 298.0;
const R3: f32 = 344.0;
/// the divider between the key column and the hub
const DIV_X: f32 = 155.0;
/// the sat row: thumbnail, SAT / STAGE, shape / DRIVE, MODE / DEPTH (COMP / SPEED sits in the hub's last column)
const THUMB: f32 = 38.0;
const SAT_X: f32 = COL_HUB + THUMB + 2.0;
const SAT_W: f32 = 56.0;
const SHP_X: f32 = SAT_X + SAT_W;
const SHP_W: f32 = 93.0;
const MODE_X: f32 = SHP_X + SHP_W - 1.0;
const MODE_W: f32 = COL_HUB + 3.0 * HS + CW - MODE_X;

/// The MIDI channel choices (0 = ANY).
const MIDI_CHANNELS: [&str; 17] = ["ANY", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];

#[derive(Clone, Copy)]
enum MenuKind {
    /// a choice parameter: the item id is its index from the parameter's minimum
    Param(usize),
    Palette,
    Size,
    Panel,
    Preset,
    /// the family shape menu: id = the shaper index
    Shape,
    /// a note's octave list (then the octave's notes)
    NoteOct(usize),
    /// the envelope editor's SHAPE and GRID lists: id = the index in the list
    EnvShape,
    Grid,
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

const MENU_ROWS: usize = 27;
const MENU_ROW_H: f32 = 14.0;

/// Window scale steps (percent of the W x H base size).
const SIZES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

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

mod envedit;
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
    ovl: f32,
    ovr: f32,
    hl_l: f32,
    hl_r: f32,
    hl_l_t: f64,
    hl_r_t: f64,
    clip_lat: bool,
    vu_ri: usize,
    /// the IN / OUT peak readouts: the highest peak over the last moment and when it was set
    ipk_hold: f32,
    ipk_t: f64,
    opk_hold: f32,
    opk_t: f64,
    /// the EXT SC level per side
    scv: [f32; 2],
    /// the MIDI monitor: the last counter seen and when it changed
    midi_seen: u32,
    midi_t: f64,
    /// COMP's gain reduction as displayed, dB (peak, falling)
    comp_gr: f32,
    /// I>O as displayed (eased)
    io_disp: f32,
    /// the key filter view's spectrum
    spec_key: Spectrum,
    /// envelope editor: the dragged point, the dragged handle; SQR painting: the last cell and level
    cpt: usize,
    chd: usize,
    sqr_last: (usize, f32),
    /// a two-row choice's drag start (y, index)
    combo_drag: (f32, usize),
    /// THRESHOLD's meter drag: the pointer's y last frame (shift = fine)
    thr_my: f32,
    /// the scope as an underlay only (the envelope operation draws over it): no drag
    scope_ro: bool,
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
            self.ipk_t = now;
            self.opk_t = now;
            self.hold_until = now;
            self.scope_t = now;
            self.meter_t = now;
            self.midi_t = -10.0;
        }
    }

    pub fn new(pal: usize, light: bool, face: usize, params: &SatGateParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        let meta = &mut kit.meta;
        for &(n, _, mn, mx, df) in TABLE {
            // percent cells move in 0.1 steps, ints in 1
            meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: if mx - mn > 50.0 { 0.1 } else { 1.0 } };
        }
        for s in satgate_dsp::spec::SPECS {
            if s.step > 0.0 {
                meta[s.slot].step = s.step;
            }
        }
        let mut sp = |n: usize, mode: u8, snap: u8, step: f32| {
            meta[n].mode = mode;
            meta[n].snap = snap;
            meta[n].step = step;
        };
        // log travel: times, frequencies, rates; the key filters snap to OFF at their ends
        for n in [S_RELEASE, S_ENV_LEN] {
            sp(n, 1, 0, 1.0);
        }
        sp(S_ATTACK, 1, 0, 0.01);
        sp(S_SC_HP, 1, 1, 1.0);
        sp(S_SC_LP, 1, 2, 1.0);
        sp(S_RATE_HZ, 1, 0, 0.01);
        sp(S_RMS, 2, 1, 0.1);
        sp(S_HOLD, 2, 1, 1.0);
        sp(S_RED, 0, 1, 0.1);
        sp(S_LA, 2, 1, 0.1);
        sp(S_NOTE_LEN, 2, 1, 1.0);
        sp(S_MAP_SMOOTH, 2, 0, 1.0);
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
            ovl: 0.0,
            ovr: 0.0,
            hl_l: 0.0,
            hl_r: 0.0,
            hl_l_t: 0.0,
            hl_r_t: 0.0,
            clip_lat: false,
            vu_ri: 0,
            ipk_hold: 0.0,
            ipk_t: 0.0,
            opk_hold: 0.0,
            opk_t: 0.0,
            scv: [0.0; 2],
            midi_seen: 0,
            midi_t: -10.0,
            comp_gr: 0.0,
            io_disp: 0.0,
            spec_key: Spectrum::new(),
            cpt: 0,
            chd: 0,
            sqr_last: (0, 0.0),
            combo_drag: (0.0, 0),
            scope_ro: false,
            thr_my: 0.0,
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
        if d.scope.head() == 0 {
            for i in 0..1600u32 {
                let phase = (i % 250) as f32;
                let pre = 0.08 + 0.6 * (-phase / 120.0).exp();
                let out = if phase < 90.0 { pre } else { pre * 0.05 };
                d.scope.push(out, pre);
                d.kscope.push(pre, pre);
            }
        }
        for _ in 0..16 {
            d.meter.push([0.3, 0.4, 0.4, 1.0, 0.01, -1.0]);
        }
    }

    /// Tests: the meter range index.
    #[cfg(test)]
    pub(crate) fn vu_range(&self) -> usize {
        self.vu_ri
    }

    /// Tests: whether a menu is open.
    #[cfg(test)]
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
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
        Some((
            concat!("SatGate-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/manual/SatGate/SatGate-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf")),
        ))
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
    &[
        "A gate and envelope shaper with a comp-saturator.",
        "Slice and sear with saturation 3=:D",
    ],
    &[
        "[SOURCE Selector] picks what opens the gate:",
        "- [DRY]: the input",
        "- [EXT]: the sidechain bus",
        "- [MIDI]: held notes",
        "- [ARP]: its own square on [RATE Slider]",
        "[DUTY Slider] sets how much of each [ARP] step is open.",
        "[RETRIG]: a note restarts it.",
    ],
    &[
        "[GATE] opens and closes with [ATTACK Slider], [HOLD Slider] and [RELEASE Slider].",
        "[ENVELOPE] plays the drawn curve instead:",
        "- [ONE-SHOT]: once per hit",
        "- [RETRIG]: again while open",
        "- [LOOP]: on the [RATE Slider] clock while open",
        "- [CYCLE]: always",
    ],
    &[
        "The hit's loudness, or MIDI velocity, shapes the response:",
        "- [VOL>GATE Slider]: how far the gate opens",
        "- [VOL>SAT Slider]: how hard the sat is pushed",
        "[VOL SPEED Slider] sets how quickly that loudness is read.",
    ],
    &[
        "The sat row has a [SAT Button], a [PRE-GTE] / [POST-GTE] placement and a family shape at [DRIVE Slider].",
        "[MODE Selector] picks where the hits push it:",
        "- [MORPH]: walks [TUBE] > [DIODE] > [SINE FOLD] > [TRI FOLD]",
        "- [DRIVE], [CLIP] or [FOLD]",
        "- the odd ones: [PHASE], [BIAS], [CRUSH] and [RECT]",
        "[DEPTH Slider] sets how far.",
    ],
    &[
        "[COMP Slider] is a one-knob compressor after it all.",
        "Its [SPEED Slider] goes from slow glue to fast flattening.",
    ],
    &[
        "[MIDI OUT Selector] sends a note per hit; [MIDI] sends notes only, with the audio passing through.",
        "[MIDI MAP Button] maps the hit's level to the velocity, a CC, aftertouch or pitch bend.",
    ],
    &[
        "Oversampling is off by default; there is no latency without [L.AHEAD Slider].",
        "[x2] and [x4] in the header help if the folds alias.",
    ],
    &[
        "== Meters ==",
        "[I] / [O] peak readouts over the bars; [K] the key, [G] what the gate takes",
    ],
];
const ABOUT_MISC: &[&str] = &[
    "[Drag] the [I Meter] or [K Meter] to set the threshold",
    "[Right-click] a meter to cycle its range",
    "[Click] the [O] readout to clear the clip hold",
    "[Drag] the scope up or down to set the threshold, sideways for its time window",
    "[Drag] the [O Meter] to set the output gain",
    "[Double-click] a key filter dot to reset it",
    "[Right-click] an empty part of the panel: [RESET SCALE Option]",
];

/// Changelog, newest first.
const CHANGELOG: &[(&str, &[&str])] = &[
    ("v0.1.1", &["The MIDI OUT dropdown keeps its full outline next to the dimmed NOTE and CH boxes."]),
    ("v0.1", &["UI SCALE goes down to 75%.", "First release: a gate and envelope shaper with a saturator the hits push, and MIDI out.", "SOURCE opens the gate from the input (DRY), the sidechain (EXT), MIDI notes, or ARP, an internal square on a clock (FREE or SYNC, DUTY, SMOOTH). GATE or ENVELOPE: the envelope is drawn (shapes, SQR, grid) and runs ONE-SHOT, RETRIG, LOOP or CYCLE.", "One shaper with DRIVE, and DEPTH pushes it towards a hotter MODE on each opening. VOL>GATE and VOL>SAT follow how hard each hit is (MIDI: velocity). COMP evens it out after.", "MIDI OUT turns the hits into notes, or through MIDI MAP into velocity, a CC, aftertouch or pitch bend.", "Drag the I / K meters for THRESHOLD, the O meter for OUT GAIN; double-click a key filter dot to reset it. Right-click an empty part of the panel for RESET SCALE."]),
];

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
    } else if v >= 10.0 {
        format!("{:.0}ms", v)
    } else {
        // under 10 ms the tenths matter (ATTACK 0.3 ms); from 10 ms whole ms (no ".0" to clip)
        format!("{:.1}ms", v)
    }
}

fn note_name(n: i32) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

/// A shaper's name as the editor shows it.
fn shape_name(s: i32) -> String {
    satcomp_dsp::shapers::SHAPER_NAMES[(s.max(0) as usize).min(satcomp_dsp::shapers::SHAPER_NAMES.len() - 1)].to_uppercase()
}

/// The SHAPE menu's index of shaper `s` (Custom shows as Tube).
fn shape_menu_index(s: i32) -> usize {
    SHAPES.iter().position(|&k| k == shape_of(s)).unwrap_or(0)
}

/// Display text of a slot's value.
fn fmt_slot(n: usize, v: f32) -> String {
    match n {
        S_SHAPE => shape_name(shape_of((v + 0.5).floor() as i32)),
        S_OS => format!("x{}", 1 << ((v + 0.5).floor().clamp(0.0, 2.0) as i32)),
        S_SOURCE => choice(&SOURCES, v),
        S_STAGE => choice(&STAGES, v),
        S_MODE => choice(&MODES, v),
        S_GATE_OP => choice(&GATE_OPS, v),
        S_ENV_MODE => choice(&ENV_MODES, v),
        S_SYNC => choice(&SYNC_MODES, v),
        S_OUT_MODE => choice(&OUT_MODES, v),
        S_MAP_MODE => choice(&MAP_MODES, v),
        S_MAP_TARGET => choice(&MAP_TARGETS, v),
        S_MAP_CC => format!("CC{:.0}", v),
        S_MAP_VEL => format!("{:.0}", v),
        S_MAP_IN_LO | S_MAP_IN_HI => format!("{:.1}dB", v),
        S_MAP_CURVE => format!("{:+.0}%", v),
        S_MAP_SMOOTH => ms(v),
        S_NOTE_LEN => {
            if v < 0.5 { "GATE".into() } else { ms(v) }
        }
        S_ENV_DIV | S_RATE_DIV => choice(&DIV_NAMES, v),
        S_THRESH | S_HYST => format!("{:.1}dB", v),
        S_IN_GAIN | S_OUT_GAIN => format!("{:+.1}dB", v),
        S_RED => {
            if v <= REDUCTION_INF_DB as f32 + 0.05 { "-INF".into() } else { format!("{:.1}dB", v) }
        }
        S_RMS => {
            if v < 0.05 { "PEAK".into() } else { ms(v) }
        }
        S_SC_HP => {
            if v <= 20.5 { "OFF".into() } else { hz(v) }
        }
        S_SC_LP => {
            if v >= 19900.0 { "OFF".into() } else { hz(v) }
        }
        S_LA | S_ATTACK | S_HOLD | S_RELEASE | S_ENV_LEN => ms(v),
        S_ENV_OFFSET => {
            if v.abs() < 0.05 { "0ms".into() } else { format!("{:+.1}ms", v) }
        }
        S_RATE_HZ => {
            if v >= 10.0 { format!("{:.1}Hz", v) } else { format!("{:.2}Hz", v) }
        }
        S_DUTY => format!("{:.0}/{:.0}", v, 100.0 - v),
        S_NOTE => {
            if v < -0.5 { "ANY".into() } else { note_name((v + 0.5).floor() as i32) }
        }
        S_CH => choice(&MIDI_CHANNELS, v),
        S_OUT_NOTE => note_name((v + 0.5).floor() as i32),
        S_OUT_CH => format!("CH{:.0}", v),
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
            // the output mode's list names itself (the cell has no label)
            if n == S_OUT_MODE {
                if let Some(m) = self.menu.as_mut() {
                    m.items.insert(0, MItem { label: String::new(), kind: 2, id: -2 });
                    m.items.insert(0, MItem { label: "GATE OUTPUT".into(), kind: 1, id: -1 });
                }
            }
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

    /// RESET SCALE (right-click on the bare panel): ask the host for the current size again, even unchanged, so the window
    /// and its pixel buffer are rebuilt at the screen's current backing scale (after a Mac wakes, or a move between screens).
    fn reset_scale(&mut self) {
        let sz = self.env.params.editor_state.size();
        self.env.params.editor_state.set_requested_size(sz);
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
                    MenuKind::Panel => self.reset_scale(),
                    MenuKind::Grid => self.pick_env_grid(id as usize),
                    MenuKind::EnvShape => self.pick_env_shape(satgate_dsp::env_shapes::ENV_MENU[(id as usize).min(satgate_dsp::env_shapes::ENV_COUNT - 1)]),
                    MenuKind::Preset => self.preset_action(id),
                    MenuKind::Shape => self.click_set(S_SHAPE, id as f32),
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
        let check2 = -1;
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
        self.env.params.store_env(&p.drawn());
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
        b.drawn() != self.env.params.env() || b.env_bank() != self.env_bank()
    }

    fn capture(&self, name: &str) -> Preset {
        Preset::capture(name, |n| self.sget(n), &self.env.params.env()).with_env_bank(&self.env_bank())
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
        let os = ((self.sget(S_OS) + 0.5).floor() as i32).clamp(0, 2);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            let items = (0..3).map(|i| if i == 0 { "OFF (1x)".to_string() } else { format!("{}x OVERSAMPLE", 1 << i) }).collect();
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

    /// About page signal flow: IN > GATE / SAT in the order STAGE sets > OUT. A stage lights while it works (the gate while
    /// open, the saturator while it has drive or bias). Dots move along the arrows: input level up to the gate, output after it.
    fn draw_flow_at(&mut self, x: f32, y: f32, w: f32, h: f32, byp: bool) {
        let prev = self.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let d = self.env.dsp;
        let post = d.stage == STAGE_POST;
        let sat_on = d.sat_on && (d.drive > 0.0 || d.depth > 0.0);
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
        let lvf = |v: f32| ((8.6858896 * v.max(1e-7).ln() + 48.0) / 48.0).clamp(0.0, 1.0);
        let (li, lo) = (lvf(self.ivl.max(self.ivr)), lvf(self.ovl.max(self.ovr)));
        // dots travel along the arrows (SatDiff / SatEQ): their size follows the live level of that stretch
        let phase = ((self.now * 26.0) as f32) % 6.0;
        self.setc(false);
        for i in 0..n - 1 {
            let (g0, g1) = (bx[i] + bw[i], bx[i + 1]);
            self.cv.fill(g0, cy, g1 - g0 - 3.0, 1.0);
            self.cv.tri((g1 - 4.0, cy - 3.0), (g1 - 4.0, cy + 4.0), (g1, cy + 0.5));
            let lv = if i < if post { 1 } else { 2 } { li } else { lo };
            if !byp && lv > 0.03 {
                let s = (1.0 + lv * 2.99).floor();
                let mut px = g0 + phase;
                while px < g1 - 4.0 {
                    self.cv.fill((px - s * 0.5).floor(), (cy - s * 0.5).floor() + 0.5, s, s);
                    px += 6.0;
                }
            }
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
        
    }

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


    // ------------------------------------------------------------------ cells (SatVerb's gate page)

    /// FREE | SYNC over the value (Hz, or the division at the host tempo).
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

    /// GATE | ENVELOPE: the operation, two stacked buttons in one cell (the lit one is the current).
    fn op_switch(&mut self, x: f32, y: f32, w: f32, h: f32, envop: bool) {
        let hh = (h * 0.5).floor();
        self.help_slot(S_GATE_OP, x, y, w, h);
        for (i, lbl) in GATE_OPS.iter().enumerate() {
            let (by, bh) = (y + hh * i as f32, if i == 0 { hh + 1.0 } else { h - hh });
            let lit = envop as usize == i;
            let hv = self.hit(x, by, w, bh) && self.menu.is_none();
            self.setc(false);
            if lit || hv {
                self.cv.fill(x, by, w, bh);
                self.cv.setbg();
            } else {
                self.cv.boxr(x, by, w, bh);
            }
            self.cv.set_font(1);
            self.cv.textc(x, by + ((bh - 8.0) * 0.5).floor(), w, lbl);
            self.setc(false);
            if hv && self.press && self.act == 0 && !lit {
                self.click_set(S_GATE_OP, i as f32);
                self.press = false;
            }
        }
    }

    /// A blank cell of the grid: a dim outline, nothing to set.
    fn blank(&mut self, x: f32, y: f32, w: f32, h: f32, bd: f32) {
        self.set_dk(bd);
        self.blank_cell(x, y, w, h);
    }

    /// ENV MODE as the two-row choice: the top row lists, the bottom row is a drag slider.
    fn env_mode_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let names: Vec<String> = ENV_MODES.iter().map(|s| s.to_string()).collect();
        let cur = ((self.sget(S_ENV_MODE) + 0.5).floor().max(0.0) as usize).min(names.len() - 1);
        let shown = names[cur].clone();
        self.help_slot(S_ENV_MODE, x, y, w, h);
        let mn = self.meta[S_ENV_MODE].min;
        if let Some(i) = self.combo2(1181, MenuKind::Param(S_ENV_MODE), "env_mode_cell", x, y, w, h, "ENV MODE", &shown, names, cur) {
            self.click_set(S_ENV_MODE, i as f32 + mn);
        }
    }

    /// The MIDI monitor: the last note event as it arrives, flashing on each one; dim when NOTE / CH turn it away.
    fn midi_monitor(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let seq = sh.midi_seq.load(Ordering::Relaxed);
        if seq != self.midi_seen {
            self.midi_seen = seq;
            self.midi_t = self.now;
        }
        let v = sh.midi_last.load(Ordering::Relaxed);
        let heard = seq > 0;
        let (ch, note) = (((v >> 24) & 31) as i32, ((v >> 8) & 127) as i32);
        let d = self.env.dsp;
        let passes = (d.midi_ch == 0 || d.midi_ch == ch) && (d.midi_note < 0 || d.midi_note == note);
        let flash = heard && passes && (v & (1 << 30) != 0 || self.now - self.midi_t < 0.12);
        let w0 = 34.0f32.min(w * 0.35);
        let w1 = ((w - w0) * 0.55).floor();
        let w2 = w - w0 - w1;
        self.setc(false);
        if flash {
            self.cv.fill(x, y, w0, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w0, h);
        }
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 4.0, ty, "MIDI");
        self.setc(false);
        self.cv.boxr(x + w0 - 1.0, y, w1 + 1.0, h);
        self.cv.boxr(x + w0 + w1 - 1.0, y, w2 + 1.0, h);
        if heard {
            let keep = self.dk;
            if !passes {
                self.set_dk(keep * 0.5);
            }
            self.cv.text(x + w0 + 3.0, ty, &note_name(note));
            self.cv.text(x + w0 + w1 + 3.0, ty, &format!("{}", ch));
            self.set_dk(keep);
        }
        self.setc(false);
        self.help_area("midi_mon", x, y, w, h);
    }

    /// EXT SC: the label (NO SC while the host sends no sidechain) and the bus level, left and right, in segments.
    fn ext_sc(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let sc = sh.sc_present.load(Ordering::Relaxed);
        for c in 0..2 {
            let p = sh.scpk[c].swap(0.0, Ordering::Relaxed);
            self.scv[c] = p.max(self.scv[c] * 0.85);
        }
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 4.0, y + ((h - 8.0) * 0.5).floor(), if sc { "EXT SC" } else { "NO SC" });
        let bx = x + 46.0;
        let bw = x + w - 4.0 - bx;
        let sh2 = ((h - 7.0) * 0.5).floor().max(2.0);
        for c in 0..2 {
            let by = y + 3.0 + c as f32 * (sh2 + 1.0);
            let n = (bw * self.lvf(self.scv[c])).floor();
            let mut sx = 0.0;
            while sx < n {
                let seg = 2.0f32.min(n - sx);
                self.setc(self.scv[c] >= 1.0 && sx + seg >= n - 1.0);
                self.cv.fill(bx + sx, by, seg, sh2);
                sx += 3.0;
            }
        }
        self.setc(false);
        self.help_area("sc", x, y, w, h);
    }

    /// The key filters as a view: the response of KEY HPF + KEY LPF over a log frequency axis (20 Hz .. 20 kHz, 24 dB tall)
    /// over the key's spectrum, a dot on each cutoff. Drag a dot sideways (the nearer one) = that cutoff; the ends are OFF.
    fn key_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (hp, lp) = (self.sget(S_SC_HP), self.sget(S_SC_LP));
        let ln_span = (20000.0f32 / 20.0).ln();
        let (ix, iw) = (x + 3.0, w - 6.0);
        let fx = |f: f32| ix + iw * ((f.max(20.0) / 20.0).ln() / ln_span).clamp(0.0, 1.0);
        let (top, bot) = (y + 5.0, y + h - 5.0);
        let resp = |hp: f32, lp: f32, f: f32| -> f32 {
            let mut p = 1.0f32;
            if hp > 20.5 {
                let r = (f / hp).powi(4);
                p *= r / (1.0 + r);
            }
            if lp < 19900.0 {
                let r = (f / lp).powi(4);
                p *= 1.0 / (1.0 + r);
            }
            10.0 * p.max(1e-12).log10()
        };
        let ty = |db: f32| bot - (bot - top) * ((db + 24.0) / 24.0).clamp(0.0, 1.0);
        self.help_area("key_viz", x, y, w, h);
        if self.hit(x, y, w, h) && self.press && self.act == 0 && self.menu.is_none() {
            let which = if (self.mx - fx(hp)).abs() <= (self.mx - fx(lp)).abs() { S_SC_HP } else { S_SC_LP };

            // double-click on a dot resets that cutoff (as its cell, and as SatVerb's band graphs)

            if self.dbl(which as i32) {

                let df = self.meta[which].def;

                self.click_set(which, df);

            } else {

                self.act = 1146;

                self.vt1 = which;

                self.vt2 = 0;

            }

            self.press = false;
        }
        let dragging = self.act == 1146;
        if dragging && self.down {
            let f = 20.0 * (((self.mx - ix) / iw).clamp(0.0, 1.0) * ln_span).exp();
            let f = if self.vt1 == S_SC_HP {
                if f < 24.0 { 20.0 } else { f.min(lp * 0.95).max(20.0) }
            } else if f > 18500.0 {
                20000.0
            } else {
                f.max(hp * 1.05).min(20000.0)
            };
            let n = self.vt1;
            self.setv(n, f);
        }
        self.setc(dragging);
        self.cv.boxr(x, y, w, h);
        {
            let sh = self.env.shared;
            sh.key_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
            let sr = sh.sample_rate.load(Ordering::Relaxed).max(8000.0);
            let ring = sh.key_tap.clone();
            let now = self.now;
            let sp = &mut self.s.spec_key;
            sp.speed = satcomp_ui::spectrum::SPEED_MED;
            sp.update(now, ring.w.load(Ordering::Acquire), |k| ring.get(k));
            let cols = sp.columns(iw as usize, sr);
            let keep = self.dk;
            self.set_dk(keep * 0.55);
            self.setc(true);
            for (i, &db) in cols.iter().enumerate() {
                let hh = (((db + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 4.0)).floor();
                if hh > 0.0 {
                    self.cv.plot(ix + i as f32, y + h - 2.0 - hh, 1.0, hh);
                }
            }
            self.set_dk(keep);
        }
        let (hp, lp) = (self.sget(S_SC_HP), self.sget(S_SC_LP));
        self.setc(false);
        let mut prev: Option<f32> = None;
        for c in 0..iw as i32 {
            let f = 20.0 * ((c as f32 / iw) * ln_span).exp();
            let yy = ty(resp(hp, lp, f)).round();
            let p = prev.unwrap_or(yy);
            let (lo, hi) = (yy.min(p), yy.max(p));
            self.cv.plot(ix + c as f32, lo, 1.0, hi - lo + 1.0);
            prev = Some(yy);
        }
        for (n, f) in [(S_SC_HP, hp), (S_SC_LP, lp)] {
            let hot = dragging && self.vt1 == n;
            self.setc(hot);
            let dx = fx(f).round();
            let dy = ty(resp(hp, lp, f.clamp(20.0, 20000.0))).round();
            self.cv.fill(dx - 2.0, dy - 2.0, 5.0, 5.0);
        }
        self.setc(false);
    }

    /// I>O: the output level against the input level (0.3 s), dB, with a bar either side of the centre (full = 12 dB).
    fn in_out(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        if io.is_finite() {
            self.io_disp += (io - self.io_disp) * 0.25;
        }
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

    /// MIDI MAP: switches the viewport to the MIDI out map (saved with the editor state).
    fn map_button(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let on = self.env.params.hub_tab.load(Ordering::Relaxed) == 1;
        if self.hbtn(x, y, w, h, "MIDI MAP", on as u8) {
            self.env.params.hub_tab.store(if on { 0 } else { 1 }, Ordering::Relaxed);
        }
        self.help_area("MIDI MAP", x, y, w, h);
    }

    /// LEN: in SYNC the label is a button that cycles the length between the division and ms (LEN / MS); in FREE it is ms.
    fn len_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let sync = d.sync > 0;
        let lw = 26.0;
        if sync {
            let hv = self.hit(x, y, lw, h) && self.menu.is_none();
            if hv && self.press && self.act == 0 {
                self.click_set(S_LEN_MS, if d.len_ms { 0.0 } else { 1.0 });
                self.press = false;
            }
        }
        let ms_on = !sync || d.len_ms;
        if ms_on {
            self.cell1(S_ENV_LEN, x, y, w, h, "");
        } else {
            self.choice_row(S_ENV_DIV, x, y, w, h, "", &DIV_NAMES);
        }
        if sync {
            let hv = self.hit(x, y, lw, h) && self.menu.is_none();
            self.setc(false);
            if hv {
                self.cv.fill(x, y, lw, h);
                self.cv.setbg();
            } else {
                self.cv.boxr(x, y, lw, h);
            }
            self.cv.set_font(1);
            self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), lw, if d.len_ms { "MS" } else { "LEN" });
            self.setc(false);
            self.help_slot(S_LEN_MS, x, y, lw, h);
        } else {
            self.cv.set_font(1);
            self.setc(false);
            self.cv.text(x + 3.0, y + ((h - 8.0) * 0.5).floor(), "LEN");
        }
    }

    /// VOL> / VEL>'s live level behind the cell: v, the volume or velocity it scales by, as a faint accent bar.
    fn vol_fill(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let v = self.mval(4).clamp(0.0, 1.0);
        if v > 0.002 {
            let keep = self.dk;
            self.set_dk(keep * 0.3);
            self.setc(true);
            self.cv.fill(x, y, (v * w).round().max(1.0), h);
            self.set_dk(keep);
            self.setc(false);
        }
    }

    /// FIXED | MAPPED, two stacked buttons in one cell.
    fn map_mode_switch(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        let cur = (self.sget(S_MAP_MODE) + 0.5).floor() as usize;
        self.help_slot(S_MAP_MODE, x, y, w, h);
        for (i, lbl) in MAP_MODES.iter().enumerate() {
            let (by, bh) = (y + hh * i as f32, if i == 0 { hh + 1.0 } else { h - hh });
            let lit = cur == i;
            let hv = self.hit(x, by, w, bh) && self.menu.is_none();
            self.setc(false);
            if lit || hv {
                self.cv.fill(x, by, w, bh);
                self.cv.setbg();
            } else {
                self.cv.boxr(x, by, w, bh);
            }
            self.cv.set_font(1);
            self.cv.textc(x, by + ((bh - 8.0) * 0.5).floor(), w, lbl);
            self.setc(false);
            if hv && self.press && self.act == 0 && !lit {
                self.click_set(S_MAP_MODE, i as f32);
                self.press = false;
            }
        }
    }

    /// The MIDI MAP page's cells: FIXED | MAPPED, TARGET, CC#, VELOCITY, NOTE LEN over IN LO / HI, OUT LO / HI, CURVE, SMOOTH.
    fn map_cells(&mut self, bd: f32) {
        let d = self.env.dsp;
        let hx = |i: usize| COL_HUB + HS * i as f32;
        let hh = (CH * 0.5).floor();
        let off = d.out_mode == OUT_AUDIO;
        let mapped = d.map_mode == MAP_MAPPED;
        let ctl = mapped && d.map_target != TGT_VEL;
        self.set_dk(bd);
        self.dim_if(off, bd);
        self.map_mode_switch(hx(0), R1, CW, CH);
        self.dim_if(off || !mapped, bd);
        self.drop(S_MAP_TARGET, hx(1), R1, CW, CH, "TARGET", &MAP_TARGETS, true);
        self.dim_if(off || !(mapped && d.map_target == TGT_CC), bd);
        self.wheel_int(S_MAP_CC, hx(2), R1, CW, CH);
        self.cell(S_MAP_CC, hx(2), R1, CW, CH, "CC#");
        self.dim_if(off || (mapped && d.map_target == TGT_VEL), bd);
        self.cell(S_MAP_VEL, hx(3), R1, CW, CH, "VELOCITY");
        self.dim_if(off, bd);
        self.cell(S_NOTE_LEN, hx(4), R1, CW, CH, "NOTE LEN");
        self.dim_if(off || !mapped, bd);
        self.cell1(S_MAP_IN_LO, hx(0), R2, CW, hh + 1.0, "LO");
        self.cell1(S_MAP_IN_HI, hx(0), R2 + hh, CW, CH - hh, "HI");
        self.cell1(S_MAP_OUT_LO, hx(1), R2, CW, hh + 1.0, "OUT LO");
        self.cell1(S_MAP_OUT_HI, hx(1), R2 + hh, CW, CH - hh, "OUT HI");
        self.cell(S_MAP_CURVE, hx(2), R2, CW, CH, "CURVE");
        self.dim_if(off || !ctl, bd);
        self.cell(S_MAP_SMOOTH, hx(3), R2, CW, CH, "SMOOTH");
        self.blank(hx(4), R2, CW, CH, bd);
        self.set_dk(bd);
    }

    /// The MAP graph: the detector level (dB, -60..0; a velocity source: its velocity 0..1 across) to the output (0..127 or
    /// the target's span) through the input range, the curve and the output range. The two handles are (IN LO, OUT LO) and
    /// (IN HI, OUT HI); the live input is the accent line and the dot on the curve. FIXED shows the fixed velocity.
    fn map_graph(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let mapped = d.map_mode == MAP_MAPPED;
        let vel_src = d.vel_source();
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        let title = if !mapped {
            format!("MIDI OUT  FIXED  NOTE {}  VEL {}", note_name(d.out_note), d.map_vel)
        } else {
            let t = match d.map_target {
                TGT_CC => format!("CC{}", d.map_cc),
                TGT_AT => "AFTERTOUCH".to_string(),
                TGT_PB => "PITCH BEND".to_string(),
                _ => "VELOCITY".to_string(),
            };
            format!("MIDI OUT  MAPPED  {}  {}", t, if vel_src { "FROM VELOCITY" } else { "FROM THE KEY" })
        };
        self.cv.text(x + 6.0, y + 5.0, &title);
        let (ix, iy, iw, ih) = (x + 30.0, y + 20.0, w - 40.0, h - 34.0);
        let fx = |db: f32| ix + iw * ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        let fy = |u: f32| iy + ih - 1.0 - (ih - 1.0) * u.clamp(0.0, 1.0);
        // the grid: 12 dB columns, quarter rows
        let keep = self.dk;
        self.set_dk(keep * 0.25);
        self.setc(false);
        for k in 0..=5 {
            let gx = fx(-60.0 + 12.0 * k as f32).floor();
            self.cv.fill(gx, iy, 1.0, ih);
        }
        for k in 0..=4 {
            let gy = fy(k as f32 * 0.25).floor();
            self.cv.fill(ix, gy, iw, 1.0);
        }
        self.set_dk(keep);
        self.setc(false);
        for k in 0..=5 {
            let db = -60 + 12 * k;
            let gx = fx(db as f32).floor();
            let s = if vel_src { format!("{}", (k * 127 + 2) / 5) } else { format!("{}", db) };
            self.cv.textc(gx - 15.0, iy + ih + 3.0, 30.0, &s);
        }
        let top = if d.map_target == TGT_PB && mapped { "16383" } else { "127" };
        self.cv.textr(x, iy - 1.0, 27.0, top);
        self.cv.textr(x, iy + ih - 8.0, 27.0, "0");
        // the handles' drag (act 1210 = LO, 1211 = HI): x = IN, y = OUT
        let lo = (fx(d.map_in_lo as f32), fy(d.map_out_lo as f32 * 0.01));
        let hi = (fx(d.map_in_hi as f32), fy(d.map_out_hi as f32 * 0.01));
        if mapped && self.hit(ix - 4.0, iy - 4.0, iw + 8.0, ih + 8.0) && self.press && self.act == 0 && self.menu.is_none() {
            let dl = (self.mx - lo.0).hypot(self.my - lo.1);
            let dh = (self.mx - hi.0).hypot(self.my - hi.1);
            if dl.min(dh) < 14.0 {
                let (a, s_in, s_out) = if dl <= dh { (1210, S_MAP_IN_LO, S_MAP_OUT_LO) } else { (1211, S_MAP_IN_HI, S_MAP_OUT_HI) };
                self.act = a;
                self.vt1 = s_in;
                self.vt2 = s_out;
            }
            self.press = false;
        }
        if mapped && self.hit(ix, iy, iw, ih) && self.wheel != 0 && self.menu.is_none() {
            self.wheel_adj(S_MAP_CURVE);
        }
        let drag = self.act == 1210 || self.act == 1211;
        if drag && self.down {
            let db = ((self.mx - ix) / iw * 60.0 - 60.0).clamp(-60.0, 0.0);
            let u = ((iy + ih - 1.0 - self.my) / (ih - 1.0) * 100.0).clamp(0.0, 100.0);
            let (si, so) = (self.vt1, self.vt2);
            self.setv(si, db);
            self.setv(so, u);
        }
        let d = self.env.dsp;
        // the curve (FIXED: a flat line at the velocity)
        self.setc(false);
        let n = iw as i32;
        let mut prev: Option<f32> = None;
        for c in 0..n {
            let db = -60.0 + 60.0 * c as f64 / (n - 1).max(1) as f64;
            let u = if !mapped {
                d.map_vel as f64 / 127.0
            } else if vel_src {
                d.map_unit((db + 60.0) / 60.0)
            } else {
                d.map_db(db)
            };
            let yy = fy(u as f32).round();
            let p = prev.unwrap_or(yy);
            let (a, b) = (yy.min(p), yy.max(p));
            self.cv.plot(ix + c as f32, a, 1.0, b - a + 1.0);
            prev = Some(yy);
        }
        if mapped {
            for (k, (px, py)) in [lo, hi].into_iter().enumerate() {
                let hot = drag && self.act == 1210 + k as i32;
                self.setc(hot);
                self.cv.fill(px.round() - 3.0, py.round() - 3.0, 7.0, 7.0);
            }
        }
        // the live input
        let lv = self.mval(2).max(1e-9);
        let xin = if vel_src { -60.0 + 60.0 * self.mval(4).clamp(0.0, 1.0) } else { 20.0 * lv.log10() };
        if xin > -60.0 {
            let lx = fx(xin).round();
            self.set_dk(keep * 0.6);
            self.setc(true);
            self.cv.fill(lx, iy, 1.0, ih);
            self.set_dk(keep);
            let u = if !mapped { d.map_vel as f64 / 127.0 } else if vel_src { d.map_unit(((xin + 60.0) / 60.0) as f64) } else { d.map_db(xin as f64) };
            self.setc(true);
            self.cv.fill(lx - 2.0, fy(u as f32).round() - 2.0, 5.0, 5.0);
        }
        self.setc(false);
        self.help_area("map", x, y, w, h);
    }

    // ------------------------------------------------------------------ meters

    /// THRESHOLD (accent, past the edges) and the close level (dim) across a meter.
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
        self.cv.fill(x - 1.0, yy, w + 2.0, 1.0);
        self.setc(false);
    }

    /// Click a meter's bars: cycle the range.
    fn meter_click(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.hit(x, y, w, h) && self.rpress && self.act == 0 && self.menu.is_none() {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.rpress = false;
        }
    }

    /// The I / K meters as THRESHOLD's big handle (DRY / EXT): press anywhere on the bars and the threshold jumps to the
    /// pointer, drag up / down moves it (shift = fine, from where the drag is), double-click resets it.
    fn thresh_drag(&mut self, x: f32, by: f32, w: f32, bh: f32) {
        const ACT: i32 = 1220;
        let rng = VU_RANGES[self.vu_ri].0;
        let db_at = |my: f32| (((by + bh - 2.0 - my) / (bh - 3.0)).clamp(0.0, 1.0) * rng - rng).clamp(-80.0, 0.0);
        if self.hit(x, by, w, bh) && self.press && self.act == 0 && self.menu.is_none() {
            self.press = false;
            if self.dbl(ACT) {
                let df = self.meta[S_THRESH].def;
                self.click_set(S_THRESH, df);
                return;
            }
            self.act = ACT;
            self.vt1 = S_THRESH;
            self.vt2 = 0;
            if !self.shift {
                let v = db_at(self.my);
                self.setv(S_THRESH, v);
            }
        }
        if self.act == ACT && self.down {
            let v = if self.shift {
                // fine: 0.05 dB per unit from the current value
                (self.sget(S_THRESH) + (self.s.thr_my - self.my) * 0.05).clamp(-80.0, 0.0)
            } else {
                db_at(self.my)
            };
            if (v - self.sget(S_THRESH)).abs() > 1e-4 {
                self.setv(S_THRESH, v);
            }
        }
        self.s.thr_my = self.my;
    }

    /// Hatched (or solid) stereo bars with peak holds.
    #[allow(clippy::too_many_arguments)]
    fn stereo_bars(&mut self, x: f32, by: f32, w: f32, bh: f32, lv: [f32; 2], hl: [f32; 2], hatch: bool) {
        let bw = ((w - 3.0) * 0.5).floor();
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for i in 0..2 {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * self.lvf(lv[i])).floor();
            if hatch {
                let top = by + bh - 1.0 - fh;
                let mut ry = by + bh - 2.0;
                while ry >= top {
                    self.cv.fill(bx, ry, bw, 1.0);
                    ry -= 2.0;
                }
            } else if fh > 0.0 {
                self.cv.fill(bx, by + bh - 1.0 - fh, bw, fh);
            }
            if hl[i] > 0.0001 {
                let t = self.lvf(hl[i]);
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * t).floor(), bw, 1.0);
            }
        }
    }

    /// A peak readout over a meter: the highest peak of the last moment, dB; `lit` fills it (the clip hold, accent).
    fn peak_readout(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, pk: f32, lit: bool) {
        let db = 20.0 * pk.max(1e-9).log10();
        let s = if db <= -79.95 { "-INF".to_string() } else { format!("{:.1}", db) };
        self.setc(lit);
        if lit {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, lbl);
        self.cv.textr_n(x, ty, w - 3.0, &s);
        self.setc(false);
    }

    /// INPUT: the IN peak readout over the hatched L / R bars (THRESHOLD and the close level marked), the K square over the
    /// key bar (after the key filters and RMS; MIDI / ARP: the gate itself). The K square lights while the gate is open.
    fn input_meters(&mut self, x: f32, y: f32, h: f32) {
        let sh = self.env.shared;
        let pa = sh.ipk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.ipk[1].swap(0.0, Ordering::Relaxed);
        let now = self.now;
        self.ivl = pa.max(self.ivl * 0.85);
        self.ivr = pb.max(self.ivr * 0.85);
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
        if pa.max(pb) >= self.ipk_hold || now - self.ipk_t > 1.5 {
            self.ipk_hold = pa.max(pb).max(if now - self.ipk_t > 1.5 { 0.0 } else { self.ipk_hold });
            self.ipk_t = now;
        }
        let iw = COL_KEY - 14.0 - x - SQ - 2.0;
        let kx = x + iw + 2.0;
        let rh = 16.0;
        let (by, bh) = (y + rh + 2.0, h - rh - 2.0);
        let key = self.env.dsp.source == SRC_DRY || self.env.dsp.source == SRC_EXT;
        // IN
        let pk = self.ipk_hold;
        self.peak_readout(x, y, iw, rh, "I", pk, false);
        self.meter_click(x, by, iw, bh);
        if key {
            self.thresh_drag(x, by, iw, bh);
        }
        let (lv, hl) = ([self.ivl, self.ivr], [self.ihl_l, self.ihl_r]);
        self.stereo_bars(x, by, iw, bh, lv, hl, true);
        if key {
            self.threshold_marks(x, by, iw, bh);
        }
        self.help_area("in_meter", x, y, iw, h);
        // K
        let open = self.mval(3) > 0.5;
        self.lamp(kx, y, SQ, rh, "K", open, false);
        self.meter_click(kx, by, SQ, bh);
        if key {
            self.thresh_drag(kx, by, SQ, bh);
        }
        let t = if key { self.lvf(self.mval(2)) } else if open { 1.0 } else { 0.0 };
        self.setc(false);
        self.cv.boxr(kx, by, SQ, bh);
        let fh = ((bh - 2.0) * t).floor();
        if fh > 0.0 {
            self.cv.fill(kx + 1.0, by + bh - 1.0 - fh, SQ - 2.0, fh);
        }
        if key {
            self.threshold_marks(kx, by, SQ, bh);
        }
        self.meter_ticks(kx + SQ, by, bh);
        self.help_area("key_meter", kx, y, SQ, h);
    }

    /// OUTPUT: the G square over the gate's gain reduction (hanging from the top), the OUT peak readout over the L / R bars.
    /// The G square lights while the gate takes more than 1 dB; the OUT readout holds a clip (accent) until clicked.
    fn output_meters(&mut self, x: f32, y: f32, h: f32) {
        let sh = self.env.shared;
        let pa = sh.opk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.opk[1].swap(0.0, Ordering::Relaxed);
        if sh.clip.swap(false, Ordering::Relaxed) {
            self.clip_lat = true;
        }
        let now = self.now;
        self.ovl = pa.max(self.ovl * 0.85);
        self.ovr = pb.max(self.ovr * 0.85);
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
        if pa.max(pb) >= self.opk_hold || now - self.opk_t > 1.5 {
            self.opk_hold = pa.max(pb).max(if now - self.opk_t > 1.5 { 0.0 } else { self.opk_hold });
            self.opk_t = now;
        }
        let rh = 16.0;
        let (by, bh) = (y + rh + 2.0, h - rh - 2.0);
        let ox = x + SQ + 2.0;
        let ow = COL_OUT + OUT_W - ox;
        // G
        let g = self.mval(0).clamp(1e-7, 1.0);
        self.lamp(x, y, SQ, rh, "G", g < 0.891, false);
        self.meter_click(x, by, SQ, bh);
        let t = 1.0 - self.lvf(g);
        self.setc(false);
        self.cv.boxr(x, by, SQ, bh);
        let fh = ((bh - 2.0) * t).floor();
        if fh > 0.0 {
            self.cv.fill(x + 1.0, by + 1.0, SQ - 2.0, fh);
        }
        self.help_area("gate_meter", x, y, SQ, h);
        // OUT
        if self.hit(ox, y, ow, rh) && self.press && self.act == 0 && self.menu.is_none() {
            self.clip_lat = false;
            self.hl_l = 0.0;
            self.hl_r = 0.0;
            self.opk_hold = 0.0;
            self.press = false;
        }
        let (pk, lit) = (self.opk_hold, self.clip_lat);
        self.peak_readout(ox, y, ow, rh, "O", pk, lit);
        self.meter_click(ox, by, ow, bh);
        let (lv, hl) = ([self.ovl, self.ovr], [self.hl_l, self.hl_r]);
        self.stereo_bars(ox, by, ow, bh, lv, hl, false);
        // the bars are OUT GAIN's fader (SatVerb's meters): drag = OUT GAIN, wheel steps it, its line marks the value
        self.gain_line(S_OUT_GAIN, ox, by, ow, bh);
        self.help_area("out_meter", ox, y, ow, h);
    }

    /// A gain parameter as a fader over a meter's bars (SatVerb's): press + drag sets it (double-click resets, as a cell),
    /// wheel steps it; notches at both edges mark the value, a dotted line across while held or hovered.
    fn gain_line(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        let hv = self.hit(x, y, w, h) && self.menu.is_none();
        if hv && self.press && self.act == 0 {
            self.begin_drag(n);
            self.press = false;
        }
        if hv && self.wheel != 0 && self.act == 0 {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let ly = (y + h - 2.0 - (h - 4.0) * t).floor();
        let held = self.act == n as i32;
        self.setc(false);
        if held || hv {
            let mut xx = x + 1.0;
            while xx < x + w - 1.0 {
                self.cv.fill(xx, ly, 1.0, 1.0);
                xx += 2.0;
            }
        }
        let nw = if held { 4.0 } else { 3.0 };
        self.cv.fill(x, ly - 1.0, nw, 3.0);
        self.cv.fill(x + w - nw, ly - 1.0, nw, 3.0);
    }

    // ------------------------------------------------------------------ the sat row

    /// The shaper's curve at DRIVE, small, with the stretch the signal covers in the accent; it brightens with the push.
    fn sat_thumb(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let shape = shape_of(d.shape);
        let push = self.mval(1).clamp(0.0, 1.0);
        let td = if d.sat_on && push > 0.001 { targets(d.mode, shape, d.drive).0[0].1 } else { d.drive };
        let drive = (d.drive + (td - d.drive) * push as f64) * 0.01;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let pre = 10f64.powf(36.0 * drive.clamp(0.0, 1.0) / 20.0);
        let (ix, iy, iw, ih) = (x + 3.0, y + 3.0, w - 6.0, h - 6.0);
        let n = (iw as usize).max(16);
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let vx = -1.0 + 2.0 * i as f64 / n as f64;
                let vy = shaper(shape, (vx * pre).clamp(-8.0, 8.0)).clamp(-1.0, 1.0);
                (ix + (vx as f32 + 1.0) * 0.5 * (iw - 1.0), iy + (1.0 - (vy as f32 + 1.0) * 0.5) * (ih - 1.0))
            })
            .collect();
        let pk = if d.sat_on { self.ivl.max(self.ivr).min(1.0) } else { 0.0 };
        for (i, p) in pts.windows(2).enumerate() {
            let vx = -1.0 + 2.0 * (i as f32 + 0.5) / n as f32;
            self.setc(pk > 0.002 && vx.abs() <= pk);
            self.cv.line(p[0].0, p[0].1, p[1].0, p[1].1);
        }
        self.setc(false);
        self.help_area("plot", x, y, w, h);
    }

    /// SAT on / off over PRE-GTE | POST-GTE (a two-way toggle).
    fn sat_stage(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        let on = self.sget(S_SAT_ON) > 0.5;
        if self.hbtn(x, y, w, hh + 1.0, "SAT", on as u8) {
            self.click_set(S_SAT_ON, if on { 0.0 } else { 1.0 });
        }
        self.help_slot(S_SAT_ON, x, y, w, hh);
        let st = ((self.sget(S_STAGE) + 0.5).floor() as usize).min(1);
        if self.hbtn(x, y + hh, w, h - hh, STAGES[st], 0) {
            self.click_set(S_STAGE, (1 - st) as f32);
        }
        self.help_slot(S_STAGE, x, y + hh, w, h - hh);
    }

    /// A list head: the name with the list mark (click = `open`, wheel = `step`), framed like the top of a two-row cell.
    fn list_head(&mut self, x: f32, y: f32, w: f32, h: f32, name: &str) -> (bool, i32) {
        let hv = self.hit(x, y, w, h) && self.menu.is_none();
        let open = hv && self.press && self.act == 0;
        if open {
            self.press = false;
        }
        let mut step = 0;
        if hv && self.wheel != 0 {
            step = if self.wheel > 0 { 1 } else { -1 };
            self.wheel = 0;
        }
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + ((h - 8.0) * 0.5).floor() + 1.0, name);
        let (tx, ty) = (x + w - 8.0, y + ((h - 4.0) * 0.5).floor() + 1.0);
        self.cv.tri((tx - 3.0, ty), (tx + 3.0, ty), (tx, ty + 4.0));
        self.setc(false);
        (open, step)
    }

    /// The family shape (list) over DRIVE.
    fn shape_drive(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        let cur = shape_menu_index((self.sget(S_SHAPE) + 0.5).floor() as i32);
        self.help_slot(S_SHAPE, x, y, w, hh);
        let (open, step) = self.list_head(x, y, w, hh + 1.0, &shape_name(SHAPES[cur]));
        if open {
            let items = SHAPES.iter().map(|&s| MItem { label: shape_name(s), kind: 0, id: s }).collect();
            self.menu = Some(Menu { kind: MenuKind::Shape, x, y: y + hh, items, checked: SHAPES[cur], scroll: 0 });
        }
        if step != 0 {
            let nx = (cur as i32 + step).clamp(0, SHAPES.len() as i32 - 1) as usize;
            self.click_set(S_SHAPE, SHAPES[nx] as f32);
        }
        self.cell1(S_DRIVE, x, y + hh, w, h - hh, "DRIVE");
    }

    /// MODE (list: the four everyday modes, a divider, the four odd ones) over DEPTH.
    fn mode_depth(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        let last = MODES.len() as i32 - 1;
        let cur = ((self.sget(S_MODE) + 0.5).floor() as i32).clamp(0, last);
        self.help_slot(S_MODE, x, y, w, hh);
        let (open, step) = self.list_head(x, y, w, hh + 1.0, MODES[cur as usize]);
        if open {
            let split = MODES.len() - MODES_EXOTIC;
            let mut items = Vec::new();
            for (i, m) in MODES.iter().enumerate() {
                if i == split {
                    items.push(MItem { label: String::new(), kind: 2, id: -1 });
                }
                items.push(MItem { label: m.to_string(), kind: 0, id: i as i32 });
            }
            self.menu = Some(Menu { kind: MenuKind::Param(S_MODE), x, y: y + hh, items, checked: cur, scroll: 0 });
        }
        if step != 0 {
            self.click_set(S_MODE, (cur + step).clamp(0, last) as f32);
        }
        // DEPTH: the bar shows the push as it moves
        let push = if self.env.dsp.sat_on { self.mval(1).clamp(0.0, 1.0) } else { 0.0 };
        if push > 0.002 {
            let keep = self.dk;
            self.set_dk(keep * 0.26);
            self.setc(true);
            self.cv.fill(x, y + hh, (push * w).round().max(1.0), h - hh);
            self.set_dk(keep);
            self.setc(false);
        }
        self.cell1(S_DEPTH, x, y + hh, w, h - hh, "DEPTH");
    }

    /// COMP over SPEED; COMP's background shows its gain reduction (accent, full width = 12 dB).
    fn comp_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        let gr = self.env.shared.comp_gr.swap(0.0, Ordering::Relaxed);
        self.comp_gr = gr.max(self.comp_gr - 0.6);
        if self.comp_gr > 0.05 {
            let keep = self.dk;
            self.set_dk(keep * 0.4);
            self.setc(true);
            self.cv.fill(x, y, ((self.comp_gr / 12.0).min(1.0) * w).round().max(1.0), hh + 1.0);
            self.set_dk(keep);
            self.setc(false);
        }
        self.cell1(S_COMP, x, y, w, hh + 1.0, "COMP");
        self.cell1(S_COMP_SPEED, x, y + hh, w, h - hh, "SPEED");
    }

    /// MIDI OUT: the mode (list: AUDIO, MIDI with the audio passing through, BOTH) over NOTE | CH (dim under AUDIO).
    fn midi_out(&mut self, x: f32, y: f32, w: f32, h: f32, bd: f32) {
        let hh = (h * 0.5).floor();
        // NOTE | CH first, then the mode: the mode's bottom edge is shared with them and must not be painted over by their dim stroke
        self.dim_if(self.env.dsp.out_mode == OUT_AUDIO, bd);
        let half = (w * 0.5).floor();
        self.rclick_list(S_OUT_NOTE, x, y + hh, half + 1.0, h - hh, None);
        self.wheel_int(S_OUT_NOTE, x, y + hh, half + 1.0, h - hh);
        self.cell1(S_OUT_NOTE, x, y + hh, half + 1.0, h - hh, "");
        self.wheel_int(S_OUT_CH, x + half, y + hh, w - half, h - hh);
        self.cell1(S_OUT_CH, x + half, y + hh, w - half, h - hh, "");
        self.set_dk(bd);
        self.drop(S_OUT_MODE, x, y, w, hh + 1.0, "", &OUT_MODES, false);
    }

    /// CH with the velocity fill: while a note that passes NOTE / CH is down, a faint bar its velocity wide.
    fn ch_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let v = sh.midi_last.load(Ordering::Relaxed);
        let d = self.env.dsp;
        let (on, ch, note, vel) = (v & (1 << 30) != 0, ((v >> 24) & 31) as i32, ((v >> 8) & 127) as i32, (v & 127) as f32);
        let passes = (d.midi_ch == 0 || d.midi_ch == ch) && (d.midi_note < 0 || d.midi_note == note);
        if on && passes && sh.midi_seq.load(Ordering::Relaxed) > 0 {
            let keep = self.dk;
            self.set_dk(keep * 0.26);
            self.setc(false);
            self.cv.fill(x, y, (vel / 127.0 * w).round().max(1.0), h);
            self.set_dk(keep);
        }
        self.rclick_list(S_CH, x, y, w, h, Some(&MIDI_CHANNELS));
        self.wheel_int(S_CH, x, y, w, h);
        self.cell1(S_CH, x, y, w, h, "CH");
    }

    // ------------------------------------------------------------------ the page

    fn main_page(&mut self, byp: bool, about: bool) {
        let bd = if byp { 0.5 } else { 1.0 };
        let d = self.env.dsp;
        let src = d.source;
        let (midi, arp) = (src == SRC_MIDI, src == SRC_ARP);
        let key = !midi && !arp;
        let envop = d.gate_op == OP_ENV;
        let hx = |i: usize| COL_HUB + HS * i as f32;
        let hh = (CH * 0.5).floor();
        // ---------- row 2: CUE, SOURCE, NOTE, CH, EXT SC / the MIDI monitor (ARP: RETRIG + the monitor), MIDI MAP, I>O
        self.set_dk(bd);
        self.dim_if(!key, bd);
        let cue = self.sget(S_CUE) > 0.5;
        if self.hbtn(COL_IN, ROW2, CW, 16.0, "CUE", if cue && key { 2 } else { 0 }) && key {
            self.click_set(S_CUE, if cue { 0.0 } else { 1.0 });
        }
        self.help_slot(S_CUE, COL_IN, ROW2, CW, 16.0);
        self.set_dk(bd);
        let retrig = d.arp_retrig;
        // a page's tab row takes this row's middle (CUE and I>O stay)
        if !about {
        self.drop(S_SOURCE, COL_KEY, ROW2, 98.0, 16.0, "SOURCE", &SOURCES, false);
        let note_on = midi || (arp && retrig);
        self.dim_if(!note_on, bd);
        self.rclick_list(S_NOTE, 186.0, ROW2, 74.0, 16.0, None);
        self.wheel_int(S_NOTE, 186.0, ROW2, 74.0, 16.0);
        self.cell1(S_NOTE, 186.0, ROW2, 74.0, 16.0, "NOTE");
        self.ch_cell(259.0, ROW2, 74.0, 16.0);
        let (mx, mw) = (337.0, 103.0);
        if arp {
            self.set_dk(bd);
            if self.hbtn(mx, ROW2, 46.0, 16.0, "RETRIG", retrig as u8) {
                self.click_set(S_RETRIG, if retrig { 0.0 } else { 1.0 });
            }
            self.help_slot(S_RETRIG, mx, ROW2, 46.0, 16.0);
            self.dim_if(!retrig, bd);
            self.midi_monitor(mx + 48.0, ROW2, mw - 48.0, 16.0);
        } else if midi {
            self.set_dk(bd);
            self.midi_monitor(mx, ROW2, mw, 16.0);
        } else {
            self.dim_if(src != SRC_EXT, bd);
            self.ext_sc(mx, ROW2, mw, 16.0);
        }
        self.set_dk(bd);
        self.map_button(444.0, ROW2, 68.0, 16.0);
        }
        self.set_dk(bd);
        self.in_out(COL_OUT, ROW2, OUT_W, 16.0);
        // ---------- the meters either side of the viewport
        self.input_meters(COL_IN, DISP_Y, R1 - 8.0 - DISP_Y);
        // the O meter makes room for MUTE under it (above the MIDI OUT list)
        let mute_y = R1 - 8.0 - 16.0;
        self.output_meters(COL_OUT, DISP_Y, mute_y - 3.0 - DISP_Y);
        let muted = self.sget(S_MUTE) > 0.5;
        if self.hbtn(COL_OUT, mute_y, OUT_W, 16.0, "MUTE", if muted { 2 } else { 0 }) {
            self.click_set(S_MUTE, if muted { 0.0 } else { 1.0 });
            self.press = false;
        }
        // ---------- the viewport: the scope (+ footer), the drawing over it in ENVELOPE, or the MIDI map
        let (vx, vw) = (COL_KEY, HUB_R - COL_KEY);
        let sh = DISP_H - 19.0;
        if about {
            // the About page covers the viewport and the rows (drawn by the caller)
        } else if self.env.params.hub_tab.load(Ordering::Relaxed) == 1 {
            self.set_dk(bd);
            self.dim_if(d.out_mode == OUT_AUDIO, bd);
            self.map_graph(vx, DISP_Y, vw, DISP_H);
            self.set_dk(bd);
        } else {
            if envop {
                self.set_dk(bd * 0.4);
                self.scope_ro = true;
            }
            self.draw_scope(vx, DISP_Y, vw, sh);
            self.scope_ro = false;
            self.set_dk(bd);
            if envop {
                self.env_edit(vx, DISP_Y, vw, sh);
                self.help_area("env_edit", vx, DISP_Y + 24.0, vw, sh - 24.0);
            } else {
                self.help_area("scope", vx, DISP_Y, vw, sh);
            }
            self.scope_row(vx, DISP_Y + sh + 2.0, vw);
        }
        // ---------- INPUT column (stays under a page) and the key column
        self.set_dk(bd);
        self.dim_if(!key, bd);
        self.cell(S_THRESH, COL_IN, R1, CW, CH, "THRESHOLD");
        self.cell(S_RMS, COL_IN, R2, CW, CH, "RMS SIZE");
        self.set_dk(bd);
        self.cell(S_IN_GAIN, COL_IN, R3, CW, CH, "IN GAIN");
        let editing = self.app.editing();
        if !about {
        self.cell(S_LA, COL_KEY, R1, CW, CH, "L.AHEAD");
        self.dim_if(!key, bd);
        self.key_viz(COL_KEY, R2, CW, CH);
        self.cell1(S_SC_HP, COL_KEY, R3, CW, hh + 1.0, "HPF");
        self.cell1(S_SC_LP, COL_KEY, R3 + hh, CW, CH - hh, "LPF");
        self.set_dk(bd);
        self.setc(false);
        self.cv.fill(DIV_X, R1, 1.0, R3 + CH - R1);
        // ---------- the hub (the MIDI MAP page puts its cells in rows 1 and 2; the theme editor its cells in all three rows)
        let map = self.env.params.hub_tab.load(Ordering::Relaxed) == 1;
        if editing {
            self.theme_cells(CellGrid { x0: hx(0), y0: R1, cw: CW, ch: CH, px: HS, py: R2 - R1, rows4: false });
        } else {
        if map {
            self.map_cells(bd);
        }
        if !map {
        self.op_switch(hx(0), R1, CW, CH, envop);
        let vol = if midi { "VEL" } else { "VOL" };
        if envop {
            let looped = d.env_mode >= ENV_LOOP;
            self.env_mode_cell(hx(1), R1, CW, CH);
            self.dim_if(!looped && !arp, bd);
            self.sync_cell(S_SYNC, S_RATE_HZ, S_RATE_DIV, hx(2), R1, CW, CH, "RATE");
            self.set_dk(bd);
            self.env_shape_cell(hx(3), R1, CW, CH);
            self.env_preview(hx(4), R1, CW, CH);
            self.cell1(S_RED, hx(0), R2, 2.0 * CW + (HS - CW), hh + 1.0, "REDUCTION");
            self.dim_if(!key, bd);
            self.cell1(S_HYST, hx(0), R2 + hh, 2.0 * CW + (HS - CW), CH - hh, "HYSTERESIS");
            self.set_dk(bd);
            self.cell(S_SMOOTH, hx(2), R2, CW, CH, "SMOOTH");
            self.cell(S_DUTY, hx(3), R2, CW, CH, "DUTY");
            self.dim_if(looped, bd);
            self.len_cell(hx(4), R2, CW, hh + 1.0);
            self.set_dk(bd);
            self.cell1(S_ENV_OFFSET, hx(4), R2 + hh, CW, CH - hh, "DLY");
        } else {
            if arp {
                // ARP's square takes the ATTACK / HOLD / RELEASE cells
                self.sync_cell(S_SYNC, S_RATE_HZ, S_RATE_DIV, hx(1), R1, CW, CH, "RATE");
                self.cell(S_DUTY, hx(2), R1, CW, CH, "DUTY");
                self.cell(S_SMOOTH, hx(3), R1, CW, CH, "SMOOTH");
            } else {
                self.cell(S_ATTACK, hx(1), R1, CW, CH, "ATTACK");
                self.cell(S_HOLD, hx(2), R1, CW, CH, "HOLD");
                self.cell(S_RELEASE, hx(3), R1, CW, CH, "RELEASE");
            }
            self.dim_if(arp, bd);
            self.cell(S_VOL_SPEED, hx(4), R1, CW, CH, &format!("{vol} SPEED"));
            self.set_dk(bd);
            self.cell1(S_RED, hx(0), R2, 2.0 * CW + (HS - CW), hh + 1.0, "REDUCTION");
            self.dim_if(!key, bd);
            self.cell1(S_HYST, hx(0), R2 + hh, 2.0 * CW + (HS - CW), CH - hh, "HYSTERESIS");
            self.dim_if(arp, bd);
            self.vol_fill(hx(2), R2, CW, CH);
            self.cell(S_VOL_GATE, hx(2), R2, CW, CH, &format!("{vol}>GATE"));
            self.vol_fill(hx(3), R2, CW, CH);
            self.cell(S_VOL_SAT, hx(3), R2, CW, CH, &format!("{vol}>SAT"));
            self.blank(hx(4), R2, CW, CH, bd);
        }
        }
        // ---------- the sat row
        self.set_dk(bd);
        let sat = d.sat_on;
        self.dim_if(!sat, bd);
        self.sat_thumb(COL_HUB, R3, THUMB, CH);
        self.set_dk(bd);
        self.sat_stage(SAT_X, R3, SAT_W, CH);
        self.dim_if(!sat, bd);
        self.shape_drive(SHP_X, R3, SHP_W, CH);
        self.mode_depth(MODE_X, R3, MODE_W, CH);
        self.set_dk(bd);
        self.comp_cell(hx(4), R3, CW, CH);
        }
        }
        // ---------- OUTPUT (stays under a page)
        self.set_dk(bd);
        self.midi_out(COL_OUT, R1, OUT_W, CH, bd);
        self.set_dk(bd);
        let inv = d.invert;
        if self.hbtn(COL_OUT, R2, OUT_W, hh + 1.0, "INV GATE", inv as u8) {
            self.click_set(S_INVERT, if inv { 0.0 } else { 1.0 });
        }
        self.help_slot(S_INVERT, COL_OUT, R2, OUT_W, hh);
        self.cell1_mix(S_MIX, COL_OUT, R2 + hh, OUT_W, CH - hh, "MIX");
        self.cell_o(S_OUT_GAIN, COL_OUT, R3, OUT_W, CH, "OUT GAIN");
    }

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

        // drag update (single active widget). act 1..999 = a slot's slider (vertical drag); act >= 1000 = viewport drags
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
        if self.hbtn(COL_OUT, 6.0, OUT_W, 20.0, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }

        if self.app.about > 0 {
            self.main_page(byp, true);
            self.draw_about(Rect::new(COL_KEY, DISP_Y, HUB_R - COL_KEY, R3 + CH - DISP_Y), byp);
        } else {
            self.main_page(byp, false);
        }
        self.set_dk(1.0);

        self.resize_grip();
        self.help_area("ui_scale", W - 16.0, H - 16.0, 16.0, 16.0);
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
            self.unmask_in();
            let osk = self.app.osk_open();
            if osk {
                self.mask_in();
            }
            self.theme_picker(Rect::new(COL_KEY, DISP_Y, HUB_R - COL_KEY, DISP_H));
            if osk {
                self.unmask_in();
                self.theme_osk(Rect::new(COL_KEY, DISP_Y, HUB_R - COL_KEY, DISP_H));
            }
        }
    }

}
