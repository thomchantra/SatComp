//! SatFilt editor, lab pass: header, spectrum + small-signal response viewport with the cutoff / resonance point, the four
//! knob cells, the saturation panel (shaper, drive, bias, stage) and a LAB block that exposes every control the DSP audit
//! needs. Layout is a placeholder; widgets (cells, buttons, drag logic) come from `satcomp_ui::kit`.

use crate::params::*;
use crate::presets::{self, Preset};
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::biquad::{eq_coef, mag_db};
use satcomp_dsp::eq::{decode_band, decode_tilt, kind_of, ui_idx};
use satcomp_dsp::shapers::{shaper, Curve, CUSTOM, MAX_BEND, MIN_GAP, PT_CAP, SHAPER_NAMES};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::spectrum::{freq_to_x, x_to_freq, Spectrum};
use satfilt_dsp::filter::Family;
use satfilt_dsp::lfo::{CYCLE_NAMES, DEST_NAMES, DIR_NAMES, DIV_NAMES, SHAPE_NAMES as MOD_SHAPE_NAMES, SRC_NAMES};
use satfilt_dsp::{response, EngineParams, ROUTE_A, ROUTE_AB};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

mod help;
#[cfg(test)]
pub(crate) use help::copy as help_copy;

// ---- layout (logical units): the pass-2 frame. Left column LW wide, right strip SW wide.
const X0: f32 = 10.0;
const LW: f32 = 330.0;
const SX: f32 = 348.0;
const SW: f32 = 62.0;
/// Left edge of the family selector (row 2); the preset name field above it starts at the same x.
const FAM_X: f32 = X0 + 158.0;
const ROW_H: f32 = 20.0;
const ROW_P: f32 = 23.0;
const HY: f32 = 8.0;
const R2Y: f32 = 30.0;
const VY: f32 = 56.0;
const VH: f32 = 173.0;
const KY: f32 = 237.0;
const KH: f32 = 40.0;
/// The right strip's head (last sweep 0.6.0): three groups with a wider gap between them, the last one's bottom on the
/// viewport's: scale / OS, routing (RTE_H tall) / A / B, I>O.
const RTE_H: f32 = 46.0;
const GRP_GAP: f32 = ((VH - (ROW_P + ROW_H) - (RTE_H + 2.0 * ROW_P) - ROW_H) * 0.5) as i32 as f32;
const RTE_Y: f32 = VY + ROW_P + ROW_H + GRP_GAP;
const IO_Y: f32 = VY + VH - ROW_H;
/// the LIMIT group (button over its readout, built like a dropdown cell) sits on the knob row; the meters span the FB TAP
/// row's top to the PHASE row's bottom (SATURATE tab)
const LIM_Y: f32 = KY;
const R3Y: f32 = 283.0;
const R3H: f32 = ROW_H + ROW_P;
const SY: f32 = 335.0;
/// saturation transfer view width, and the width of its two control columns (= the LFO columns below)
/// the 4-column grid every section lines up on (the filter rows, the EQ rows, every tab): column width and its x
const KW: f32 = (LW - 3.0 * 4.0) / 4.0;
const fn colx(i: usize) -> f32 {
    X0 + i as f32 * (KW + 4.0)
}
/// SATURATE: the transfer / draw view spans columns 0-1
const SATW: f32 = 2.0 * KW + 4.0;
/// draft 4 (internal spec 18.2): the tab row (SATURATE | MODULATE | COLOR) sits at SY, the tab's content (8 rows) under it
const TY: f32 = SY + ROW_P;
const BOT: f32 = TY + 8.0 * ROW_P - 3.0;
/// the theme editor's 3 rows of cells, centred in the tab panel
const THEME_Y: f32 = TY + ((BOT - TY - (2.0 * 42.0 + 38.0)) * 0.5).floor();
/// EQ view drags: a band node (+ band), the pivot, the tilt, the selected band's Q bracket
const ACT_EQ_NODE: i32 = 1200;
const ACT_EQ_PIVOT: i32 = 1210;
const ACT_EQ_TILT: i32 = 1211;
const ACT_EQ_Q: i32 = 1212;
/// MOD DEST's value half dragged vertically: steps OFF / CUTOFF .. COLOR MIX
const ACT_MOD_DEST: i32 = 1220;
/// modulator cycle editor: a point / a bend handle dragged
const ACT_MCV_PT: i32 = 1230;
const ACT_MCV_H: i32 = 1231;
/// Q bracket distance from its node: closed (max Q) .. open (min Q), as SatComp's
const EQ_QB_MIN: f32 = 8.0;
const EQ_QB_SPAN: f32 = 40.0;
/// tab row labels
const TAB_NAMES: [&str; 3] = ["SATURATE", "MODULATE", "COLOR"];
/// colour FX types (SatDiff's order) and the ring modulator's carrier shapes
const FX_NAMES: [&str; 5] = ["DIFFUSOR", "PHASER", "FLANGER", "RINGMOD", "FREQ SHIFT"];
const FX_SHAPE_NAMES: [&str; 4] = ["SINE", "TRI", "SQUARE", "SAW"];
/// MOD DEST's OFF entry (switches the slot off) and the grouped list (target ids as `DEST_NAMES`)
const MOD_OFF: i32 = 99;
const MOD_DEST_GROUPS: [(&str, &[(i32, &str)]); 3] = [
    ("FILTER", &[(0, "CUTOFF"), (1, "RES"), (2, "GAIN"), (3, "SHAPE")]),
    ("SATURATE", &[(4, "DRIVE"), (5, "BIAS"), (6, "MIX")]),
    ("COLOR", &[(7, "AMOUNT"), (8, "MIX")]),
];
/// scene routing names: (first line, second line) per route
const ROUTE_NAMES: [(&str, &str); 4] = [("SINGLE", "A"), ("SERIES", "A>B"), ("SERIES", "A<B"), ("PARALLEL", "A||B")];
const ROUTE_MENU: [&str; 4] = ["SINGLE  A ONLY", "SERIES  A > B", "SERIES  A < B", "PARALLEL  A || B"];

/// act values below this are slot numbers (a vertical cell drag); at or above it view drags (the shared pages use `ACT_ABOUT_SCROLL` / `ACT_THEME_SCROLL`, 9140 / 9141). Double-click ids (`dbl`) share the namespace with slots too: keep them >= 9000
const VIEW_ACT: i32 = 1000;
const ACT_NODE: i32 = 1100;
const ACT_SLOPE: i32 = 1101;
const ACT_GAIN: i32 = 1102;
/// draw view: a point / a curve handle is being dragged (view actions are >= VIEW_ACT: below it the frame reads `act` as a slot)
const ACT_PT: i32 = 1160;
/// drag of an ordered combo's value row (`combo_ord`): steps through its display order instead of the stored values
const ACT_ORD: i32 = 1170;
const ACT_HANDLE: i32 = 1161;
const VU_RANGES: [(f32, &[i32]); 4] = [(48.0, &[-6, -12, -24, -36]), (24.0, &[-3, -6, -12, -18]), (12.0, &[-2, -4, -6, -9]), (6.0, &[-1, -2, -3, -4, -5])];
const RESP_N: usize = 16384;
/// Points the drawn waveshape may have (15 per half in the odd / even views).
const DRAW_PTS: usize = PT_CAP;
const SIZES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

const FAMILY_NAMES: [&str; 13] = ["LADDER", "SVF", "WARP", "K35", "DUAL", "TRIPLE", "ALLPASS", "COMB", "RINGMOD", "FSHIFT", "CRUSH", "FORMANT", "TANK"];
/// Per family: the label of the MODE slider (empty = unused) and of p1..p3 (empty = unused).
const FAMILY_CELLS: [(&str, [&str; 4]); 13] = [
    ("MODE LP-BP-HP", ["", "", "", ""]),
    ("MODE LP-BP-HP", ["", "", "", ""]),
    ("MODE LP-BP-HP", ["", "", "", ""]),
    ("MODE LP-BP-HP", ["", "", "", ""]),
    ("PAIR", ["SPREAD", "", "", ""]),
    ("SET", ["SPREAD", "", "", ""]),
    ("STAGES", ["SPREAD", "", "", ""]),
    ("POLARITY", ["DAMP", "", "", ""]),
    ("RING-AM", ["HPF", "LPF", "", ""]),
    ("UP-DOWN", ["HPF", "LPF", "", ""]),
    ("HOLD-DIFF-GLIDE", ["BITS", "JITTER", "", ""]),
    ("VOWEL", ["VOICE", "", "", ""]),
    ("HPF", ["SIZE", "DIFFUSION", "WIDTH", "LPF"]),
];
const RESP_NAMES: [&str; 4] = ["LP", "HP", "BP", "NOTCH"];
const SLOPE_NAMES: [&str; 6] = ["6 dB", "12 dB", "18 dB", "24 dB", "36 dB", "48 dB"];
const STAGE_NAMES: [&str; 6] = ["PRE", "POST", "LOOP", "DELTA", "DELTA-H", "RESID"];
const TAP_NAMES: [&str; 6] = ["-P4 (Moog)", "-P3", "-P2", "+P2 (K35)", "+P3", "+P4"];

#[derive(Clone, Copy)]
enum MenuKind {
    Pick(usize),
    /// right-click on a modulator slot tab: INIT (0) or COPY TO slot (1 + target)
    ModSlot(usize),
    /// a modulator slot's MOD DEST list: OFF (`MOD_OFF`) or a target (grouped like the family list)
    ModDest(usize),
    Os,
    Size,
    Panel,
    Route,
    Preset,
    Palette,
}

/// Outcome of a file dialog on its worker thread.
pub enum Dlg {
    Pending,
    Cancelled,
    Loaded(Preset),
    Saved(String),
}

#[derive(Clone)]
struct MItem {
    label: String,
    id: i32,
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
const MENU_ROWS: usize = 20;

/// Level meters (forked from SatDiff): decaying levels, peak holds, clip times, the shared range index.
#[derive(Default)]
struct Vu {
    ri: usize,
    iv: [f32; 2],
    ih: [f32; 2],
    ih_t: [f64; 2],
    iclip_t: f64,
    ov: [f32; 2],
    oh: [f32; 2],
    oh_t: [f64; 2],
}

pub struct State {
    pub kit: Kit,
    /// the theme editor's preview: steady noise in the taps and still meters, so the viewport shows a spectrum while editing
    pub dummy_shared: Arc<Shared>,
    pub app: AppState,
    pub pal: usize,
    pub light: bool,
    pub face: usize,
    spec: Spectrum,
    spec_dry: Spectrum,
    spec_s: Spectrum,
    /// the COLOR tab's view: the colour output's mid and side spectra
    spec_fx: Spectrum,
    spec_fx_s: Spectrum,
    /// the editor shows (and edits) scene B instead of scene A
    pub eb: bool,
    /// time of a logo click waiting out the double-click window (then it cycles the colour scheme)
    logo_pend: f64,
    /// presets: factory bank, user folder listing, the loaded preset as the reference of the modified marker, pending dialog
    factory: Vec<Preset>,
    user: Vec<(String, std::path::PathBuf)>,
    base: Option<(String, Preset)>,
    /// no modified marker until this time (host writes of a loaded preset land a frame or more later)
    hold_until: f64,
    /// 1 = load dialog, 2 = save dialog (started after the frame is drawn)
    pending: u8,
    dlg: Option<Arc<parking_lot::Mutex<Dlg>>>,
    /// waveshape draw view open (pencil on the shaper view): tool (odd / even mirror or free), handle and point being dragged
    curve_edit: bool,
    /// `combo_ord` drag: (slot, pointer y at the press, display position at the press)
    ord_drag: (usize, f32, i32),
    sym_mode: bool,
    even: bool,
    /// shaper was observed as Custom since the draw view opened (host writes land a frame or more later)
    edit_seen: bool,
    cpt: usize,
    chd: usize,
    chg: bool,
    /// gain-bracket drag: the gain and the pointer y at the start
    grab: (f32, f32),
    vu: Vu,
    clip_lat: bool,
    pk_hold: f32,
    /// limiter gain reduction readout (dB, decays)
    gr_hold: f32,
    /// IN>OUT as displayed (smoothed), and whether the window size was checked against the grid on open
    io_disp: f32,
    size_checked: bool,
    /// each scene's input peak (decaying), for the saturator view's signal marker
    sat_pk: [f32; 2],
    menu: Option<Menu>,
    /// cached small-signal response per scene (A, B): the parameters it was made for, dB per FFT bin; and the sample rate
    resp_key: [[f32; 17]; 2],
    resp_sr: [f32; 2],
    resp_db: [Vec<f32>; 2],
    pub ptr_pt: (f32, f32),
    pub win_pt: (f32, f32),
    resizing: bool,
    resize_off: (f32, f32),
    /// the EQ view is up (the header's EQ tab): the viewport and the rows under it show the EQ instead of the filter
    eq_view: bool,
    /// EQ stage edited (0 pre, 1 post) and the band clicked last per stage (its Q brackets show; -1 none)
    eqv: usize,
    eq_sel: [i32; 2],
    /// EQ drags: node grab offset, tilt accumulator and last x, the slots being written (released at the end of the drag)
    eq_gd: (f32, f32),
    eq_tacc: f32,
    eq_tlast: f32,
    eq_touch: [usize; 2],
    /// the tab under the tab row: 0 SATURATE, 1 MODULATE, 2 COLOR
    tab: usize,
    /// the modulator slot the MODULATE tab edits (0..3 = A..D)
    mod_slot: usize,
    /// MOD DEST drag: its position (0 OFF, 1.. targets) and the pointer y at the press
    mdrag: (i32, f32),
    /// modulator cycle editor: the point / handle being dragged
    mcv_i: usize,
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

impl State {
    /// The theme editor's preview data: a resonant low-pass on pink noise in the spectrum taps, still meters (call per frame:
    /// the meters are read by swapping).
    pub fn fill_dummy(&self) {
        let d = &self.dummy_shared;
        satcomp_dsp::TapRing::fill_mock(&d.tap_dry, &d.tap_out, 48000.0, 700.0, 2.5);
        satcomp_dsp::TapRing::fill_mock(&d.tap_dry_s, &d.tap_out_s, 48000.0, 700.0, 2.5);
        for (i, v) in [0.7, 0.6].into_iter().enumerate() {
            d.ipk[i].store(v, Ordering::Relaxed);
            d.opk[i].store(v * 0.8, Ordering::Relaxed);
        }
        d.gr.store(1.5, Ordering::Relaxed);
        d.io_db.store(-2.9, Ordering::Relaxed);
    }

    /// Tests: the EQ view is up / the tab under the tab row.
    #[cfg(test)]
    pub(crate) fn eq_view_open(&self) -> bool {
        self.eq_view
    }
    #[cfg(test)]
    pub(crate) fn tab_open(&self) -> usize {
        self.tab
    }
    /// Tests: the analysers' columns (output, dry) as the viewport would draw them `n` wide.
    #[cfg(test)]
    pub(crate) fn spec_columns(&self, n: usize) -> (Vec<f32>, Vec<f32>) {
        (self.spec.columns(n, 48000.0), self.spec_dry.columns(n, 48000.0))
    }

    /// The cached response of scene `sc` (tests: a new address = it was recomputed).
    #[cfg(test)]
    pub(crate) fn resp_ptr(&self, sc: usize) -> *const f32 {
        self.resp_db[sc].as_ptr()
    }

    pub fn new(params: &SatFiltParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        for &(n, _, mn, mx, df) in TABLE {
            kit.meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: 1.0 };
        }
        let mut sp = |n: usize, mode: u8, step: f32| {
            for n in [n, bslot(n)] {
                kit.meta[n].mode = mode;
                kit.meta[n].step = step;
            }
        };
        sp(S_CUTOFF, 1, 1.0);
        sp(S_RES, 0, 1.0);
        sp(S_GAIN, 0, 0.1);
        sp(S_SAT_DRIVE, 0, 0.1);
        for s in [S_P1, S_P2, S_P3, S_P4, S_MODE] {
            sp(s, 0, 1.0);
        }
        sp(S_LFO_HZ, 1, 0.01);
        sp(S_LFO_DEPTH, 0, 1.0);
        sp(S_LFO_WIDTH, 0, 1.0);
        sp(S_LFO_PHASE, 0, 1.0);
        sp(S_BIAS, 0, 1.0);
        sp(S_SAT_ASYM, 0, 1.0);
        sp(S_MIX, 0, 1.0);
        sp(S_OUT_GAIN, 0, 0.1);
        sp(S_A_WET, 0, 1.0);
        sp(S_B_WET, 0, 1.0);
        // draft 4: EQ (global: bslot maps these to themselves), saturation additions
        for base in [S_PRE_B1_TYPE, S_POST_B1_TYPE] {
            for b in 0..3 {
                sp(base + b * 4 + 1, 1, 1.0);
                sp(base + b * 4 + 2, 0, 0.1);
                sp(base + b * 4 + 3, 1, 0.01);
            }
            sp(base + 12, 0, 0.1);
            sp(base + 13, 1, 1.0);
            sp(base + 14, 0, 0.1);
        }
        sp(S_SAT_HP, 1, 1.0);
        sp(S_SAT_LP, 1, 1.0);
        sp(S_SAT_MIX, 0, 1.0);
        sp(S_ROT, 0, 1.0);
        sp(S_FX_FREQ, 1, 1.0);
        sp(S_FX_Q, 1, 0.01);
        sp(S_FX_STAGES, 0, 1.0);
        sp(S_FX_SPREAD, 0, 1.0);
        sp(S_FX_MIX, 0, 1.0);
        sp(S_FX_RATE, 1, 0.01);
        sp(S_FX_DEPTH, 0, 1.0);
        sp(S_FX_FB, 0, 1.0);
        sp(S_FX_DELAY, 1, 0.01);
        sp(S_FX_SHIFT, 0, 0.1);
        sp(S_FX_HP, 1, 1.0);
        sp(S_FX_LP, 1, 1.0);
        for ids in MOD_IDS.iter() {
            sp(ids[MF_HZ], 1, 0.01);
            sp(ids[MF_DEPTH], 0, 1.0);
            sp(ids[MF_PHASE], 0, 1.0);
            sp(ids[MF_WIDTH], 0, 1.0);
            sp(ids[MF_ROUND], 0, 1.0);
            sp(ids[MF_THRES], 0, 0.1);
            sp(ids[MF_RATIO], 0, 0.1);
            sp(ids[MF_ATK], 1, 0.1);
            sp(ids[MF_REL], 1, 1.0);
        }
        let mut app = AppState::new();
        let pal = params.palette_v2.load(Ordering::Relaxed).max(0) as usize;
        let pal = app.restore_custom(pal, &params.custom_theme.lock().clone());
        Self {
            dummy_shared: Arc::new(Shared::new()),
            kit,
            app,
            pal,
            light: params.light.load(Ordering::Relaxed),
            face: satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed)),
            spec: Spectrum::new(),
            spec_dry: Spectrum::new(),
            spec_s: Spectrum::new(),
            spec_fx: Spectrum::new(),
            spec_fx_s: Spectrum::new(),
            eb: false,
            logo_pend: -1.0,
            factory: presets::factory(),
            user: presets::scan_user(),
            base: None,
            hold_until: 0.0,
            pending: 0,
            dlg: None,
            curve_edit: false,
            ord_drag: (0, 0.0, 0),
            sym_mode: true,
            even: false,
            edit_seen: false,
            cpt: 0,
            chd: 0,
            chg: false,
            grab: (0.0, 0.0),
            vu: Vu::default(),
            clip_lat: false,
            pk_hold: 0.0,
            gr_hold: 0.0,
            io_disp: 0.0,
            size_checked: false,
            sat_pk: [0.0; 2],
            menu: None,
            resp_key: [[f32::NAN; 17]; 2],
            resp_sr: [0.0; 2],
            resp_db: [vec![], vec![]],
            ptr_pt: (0.0, 0.0),
            win_pt: (super::W, super::H),
            resizing: false,
            resize_off: (0.0, 0.0),
            eq_view: false,
            eqv: 0,
            eq_sel: [-1; 2],
            eq_gd: (0.0, 0.0),
            eq_tacc: 0.0,
            eq_tlast: 0.0,
            eq_touch: [0; 2],
            tab: 0,
            mod_slot: 0,
            mdrag: (0, 0.0),
            mcv_i: 0,
        }
    }

    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            // the egui clock restarts when the editor window is reopened: re-base every stored timestamp
            self.spec.rebase(now);
            self.spec_dry.rebase(now);
            self.spec_s.rebase(now);
            self.spec_fx.rebase(now);
            self.spec_fx_s.rebase(now);
        }
    }

    /// nih-plug builds the editor (and so this state) BEFORE the host restores the saved parameters: re-read the saved look
    /// every time the window opens.
    pub fn sync_look(&mut self, params: &SatFiltParams) {
        let pal = params.palette_v2.load(Ordering::Relaxed).max(0) as usize;
        self.pal = self.app.restore_custom(pal, &params.custom_theme.lock().clone());
        self.light = params.light.load(Ordering::Relaxed);
        self.face = satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed));
    }

    /// The slot of a per-scene parameter in the scene being edited.
    pub fn sl(&self, n: usize) -> usize {
        if self.eb {
            bslot(n)
        } else {
            n
        }
    }

    /// Is the waveshape draw view open (test hook).
    #[cfg(test)]
    pub fn curve_edit_open(&self) -> bool {
        self.curve_edit
    }

    pub fn colors(&self) -> [f32; 9] {
        self.app.colors(self.pal, self.light)
    }
}

pub struct Env<'a> {
    pub params: &'a SatFiltParams,
    pub setter: &'a ParamSetter<'a>,
    pub shared: &'a Shared,
}

pub struct Gui<'a> {
    pub s: &'a mut State,
    pub cv: Canvas<'a>,
    pub env: Env<'a>,
}

const ABOUT_TEXT: &[&[&str]] = &[
    &[
        "A dual-scene creative filter with a saturator in the loop.",
        "Run each filter in series, or both in parallel.",
        "Fry it to filth with waveshapers, then modulate up to 4 parameters per scene.",
        "Squelch responsibly ;)",
    ],
    &[
        "Filter types:",
        "- [LADDER], [K35], [SVF] and [WARP] cores",
        "- [DUAL] and [TRIPLE] spreads",
        "- [ALLPASS], [COMB], [RINGMOD], [FSHIFT], [CRUSH] and [FORMANT]",
        "- a [TANK] reverb",
    ],
    &[
        "Two scenes, [A] and [B], each have their own filter, drawn waveshaper, color effect and four modulators.",
        "Routing:",
        "- [SINGLE]: one scene alone",
        "- [SERIES]: one into the other, either way",
        "- [PARALLEL]: side by side",
        "Each scene has its own filter wet.",
        "The three-band [EQ Tab] wraps both, before and after the filter.",
    ],
    &[
        "The saturator sits in one of three places:",
        "- [LOOP]: a resonance that growls and compresses",
        "- [PRE]: before the filter",
        "- [POST]: after the filter",
        "The modulators move nine targets.",
        "Sources are [LFO], [MIDI] notes, or the [SC INT] and [SC EXT] sidechains.",
        "Cycles can be drawn, and run in one of three ways:",
        "- [FREE]: at their own rate",
        "- [SYNC]: locked to the host",
        "- [ENVELOPE]: once per hit",
        "[Drag] the node for cutoff and resonance",
        "[Drag] the side brackets for slope; closed is steep, open is broad",
        "[Drag] the top bracket for gain",
        "[Click] the pencil on the saturator curve to draw a custom waveshape",
    ],
];
/// Lines under the shared Misc Controls block on the About page.
const ABOUT_MISC: &[&str] = &[
    "[Click] a meter to cycle its range",
    "[Right-click] an empty part of the panel: [RESET SCALE Option]",
];

const CHANGELOG: &[(&str, &[&str])] = &[
    ("v0.1.1", &["UI SCALE goes down to 75%.", "LIMIT and its readout sit right under I>O, and the meters are taller.", "Lines and boxes are pixel-sharp at every UI scale (1 or 2 screen pixels).", "MIX shows its amount as a faint fill behind the value, and OUT GAIN is a lit block.", "The theme editor keeps a live preview of the display, and the keyboard popup takes typing from the computer keyboard (in REAPER, enable Send all keyboard input to plug-in in the FX window).", "Right-click an empty part of the panel for RESET SCALE: it redraws the window at the screen's current scale (after a Mac wakes, or a move to another screen).", "The saturator settles faster and cleaner after silence and uses less CPU while idle. New factory presets."]),
    ("v0.1.0", &[
    "First release: thirteen filter families, a saturator with six stages and a drawable waveshape, a color effect and four modulators per scene (LFO, MIDI or sidechain; FREE, SYNC or ENVELOPE; drawable cycles), and a pre / post EQ.",
    "Two scenes with routing (single, A > B, B > A, A || B), per-scene filter wet, MIDI and sidechain inputs, presets, a limiter, a spectrum viewport with the side channel as an underlay, and a manual (OPEN MANUAL on this page).",
    "A help overlay: click ? at the end of the preset bar, then point at any control for a short description of it.",
    "Preferences: a sans-serif mode for the UI font (FONT MONO | SANS) with its own face for the numbers, and a STARTUP SCALE every new instance opens at. Shift + click on the logo rolls a random colour scheme and font.",
])];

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
    fn fft_solid(&self) -> Option<bool> {
        Some(self.env.params.fft_solid.load(Ordering::Relaxed))
    }
    fn commit_fft_solid(&mut self, solid: bool) {
        self.env.params.fft_solid.store(solid, Ordering::Relaxed);
    }
    fn plugin_key(&self) -> &'static str {
        "satfilt"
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
            concat!("SatFilt-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/manual/SatFilt/SatFilt-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf")),
        ))
    }
    fn draw_flow(&mut self, r: Rect, byp: bool) {
        self.draw_flow_at(r, byp);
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
        let i = (v + 0.5).floor().max(0.0) as usize;
        match aslot(n) {
            S_SLOPE => SLOPE_NAMES[i.min(max_slope(self.family()))].to_string(),
            S_FBTAP => TAP_NAMES[i.min(5)].to_string(),
            S_STAGE => STAGE_NAMES[i.min(5)].to_string(),
            S_SHAPE => satcomp_dsp::shapers::shaper_name(i as i32).to_string(),
            S_FX_TYPE => FX_NAMES[i.min(4)].to_string(),
            S_FX_SHAPE => FX_SHAPE_NAMES[i.min(3)].to_string(),
            S_FX_POS => ["PRE-FILT", "POST-FILT"][i.min(1)].to_string(),
            S_TILE => ["OFF", "MIRROR", "REPEAT"][i.min(2)].to_string(),
            S_MODE => match self.ival(self.sl(S_FAMILY)) {
                6 => format!("{} stg", 1 + (v * 0.11).round() as i32),
                12 => {
                    if v < 0.5 {
                        "off".to_string()
                    } else {
                        hz(20.0 * 50f32.powf(v * 0.01))
                    }
                }
                _ => format!("{:.0}%", v),
            },
            a if mod_field(a).is_some() => {
                let f = mod_field(a).unwrap_or(0);
                match f {
                    MF_SRC => SRC_NAMES[i.min(3)].to_string(),
                    MF_DEST => DEST_NAMES[i.min(8)].to_string(),
                    MF_CYCLE => CYCLE_NAMES[i.min(2)].to_string(),
                    MF_PP => ["OFF", "ON"][i.min(1)].to_string(),
                    MF_SHAPE => MOD_SHAPE_NAMES[i.min(8)].to_string(),
                    MF_DIR => DIR_NAMES[i.min(2)].to_string(),
                    MF_DIV => DIV_NAMES[i.min(19)].to_string(),
                    MF_HZ => format!("{:.2}Hz", v),
                    MF_DEPTH | MF_ROUND => format!("{:.0}%", v),
                    MF_PHASE => format!("{:.0}°", v),
                    MF_WIDTH => format!("{:.0}°", v * 1.8),
                    MF_THRES => format!("{:.1}", v), // no unit: it would clip in the column
                    MF_RATIO => format!("{:.1}:1", v),
                    MF_ATK | MF_REL => format!("{:.0}ms", v),
                    _ => format!("{:.0}", v),
                }
            }
            // the phaser builds its own (even) stage count from the shared STAGES percentage
            S_FX_STAGES if self.ival(self.sl(S_FX_TYPE)) == 1 => format!("{} st", satdiff_dsp::color::phaser_stages(satdiff_dsp::diffuse::stages_from_pct(v as f64))),
            _ => fmt_slot(aslot(n), v),
        }
    }
}

/// CRUSH's viewport curve: the linear part of a sample-and-hold at `2 x cutoff` (the impulse probe the other families use gives a
/// flat line). HOLD is the zero-order hold's sinc (nulls at every multiple of the hold rate), HOLD- the input minus the held
/// signal (half an interval late on average), GLIDE the linear interpolation between holds (sinc squared).
fn crush_db(mode_pct: f32, f: f32, cutoff: f32) -> f32 {
    let x = (f / (2.0 * cutoff.max(1.0))) as f64;
    let px = std::f64::consts::PI * x;
    let s = if px.abs() < 1e-9 { 1.0 } else { px.sin() / px };
    let mag = if mode_pct < 100.0 / 3.0 {
        s.abs()
    } else if mode_pct < 200.0 / 3.0 {
        (1.0 - 2.0 * s * px.cos() + s * s).max(0.0).sqrt()
    } else {
        s * s
    };
    (20.0 * (mag + 1e-6).log10()) as f32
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

/// Per family: the starting MODE and p1..p3 (percent). Switching the family snaps to these.
fn family_defaults(fam: i32) -> (f32, [f32; 3]) {
    match fam {
        4 | 5 => (0.0, [50.0, 0.0, 0.0]),   // DUAL, TRIPLE: SPREAD one octave
        6 => (30.0, [50.0, 0.0, 0.0]),      // ALLPASS: four stages
        7 => (0.0, [30.0, 0.0, 0.0]),       // COMB: + polarity, a little damping
        8 | 9 => (0.0, [0.0, 0.0, 0.0]),    // RINGMOD / FSHIFT: the wet band wide open
        10 => (0.0, [0.0, 0.0, 0.0]),       // CRUSH: plain hold, no bit crush, no jitter
        11 => (0.0, [50.0, 0.0, 0.0]),      // FORMANT: A, tenor
        12 => (0.0, [50.0, 50.0, 50.0]),    // TANK: no low cut
        _ => (0.0, [50.0, 50.0, 50.0]),
    }
}

/// The modulator field (`MF_*`) a scene-A slot is, if it is one.
fn mod_field(a: usize) -> Option<usize> {
    MOD_IDS.iter().find_map(|ids| ids.iter().position(|&x| x == a))
}

fn fmt_slot(n: usize, v: f32) -> String {
    match n {
        S_CUTOFF => hz(v),
        S_RES | S_MIX | S_A_WET | S_B_WET => format!("{:.0}%", v),
        S_MODE | S_P1 | S_P2 | S_P3 | S_P4 => format!("{:.0}%", v),
        S_GAIN => format!("{:.1}dB", v),
        // the saturation drive reads in percent like the family's other drives (36 dB = 100 %)
        S_SAT_DRIVE => format!("{:.0}%", v),
        S_LFO_HZ => format!("{:.2}Hz", v),
        S_LFO_DEPTH => format!("{:.1}oct", v * 0.04),
        S_LFO_WIDTH => format!("{:.0}°", v * 1.8),
        S_LFO_PHASE => format!("{:.0}°", v),
        S_OUT_GAIN => format!("{:+.1}dB", v),
        S_BIAS => format!("{:+.0}%", v),
        S_SAT_ASYM | S_SAT_MIX => format!("{:.0}%", v),
        S_SAT_HP | S_SAT_LP | S_FX_FREQ | S_FX_HP | S_FX_LP => hz(v),
        S_FX_Q => format!("{:.2}", v),
        S_FX_STAGES => format!("{} st", satdiff_dsp::diffuse::stages_from_pct(v as f64)),
        S_FX_SPREAD | S_FX_MIX | S_FX_DEPTH => format!("{:.0}%", v),
        S_FX_FB => format!("{:+.0}%", v),
        S_FX_RATE => format!("{:.2}Hz", v),
        S_FX_DELAY => format!("{:.2}ms", v),
        S_FX_SHIFT => format!("{:+.1}Hz", v),
        S_ROT => format!("{:+.0}°", v),
        n if (S_PRE_B1_TYPE..S_PRE_B1_TYPE + 30).contains(&n) => {
            let k = (n - S_PRE_B1_TYPE) % 15;
            match k {
                12 | 14 => format!("{:+.1}dB", v),
                13 => hz(v),
                _ => match k % 4 {
                    1 => hz(v),
                    2 => format!("{:+.1}dB", v),
                    3 => format!("{:.2}", v),
                    _ => format!("{:.0}", v),
                },
            }
        }
        _ => format!("{:.1}", v),
    }
}

impl<'a> Gui<'a> {
    fn ival(&self, n: usize) -> i32 {
        (self.sget(n) + 0.5).floor() as i32
    }

    fn family(&self) -> Family {
        family_of(self.ival(self.sl(S_FAMILY)))
    }

    fn snapshot(&self) -> EngineParams {
        let d = self.env.params.drawn();
        let mut p = engine_params_with(|n| self.sget(n), d.shaper);
        satfilt_dsp::apply_mod_curves(&mut p, &d.mods);
        p
    }

    // ------------------------------------------------------------------ choices and presets
    /// A click on a choice slot.
    fn choose(&mut self, n: usize, v: f32) {
        let changed = n == self.sl(S_FAMILY) && (v - self.sget(self.sl(S_FAMILY))).abs() > 0.5;
        self.click_set(n, v);
        if changed {
            // a new family starts from its own mode / p1..p3 (the generic slots mean something else in each)
            let (m, p) = family_defaults(v.round() as i32);
            self.click_set(self.sl(S_MODE), m);
            for (s, d) in [self.sl(S_P1), self.sl(S_P2), self.sl(S_P3)].into_iter().zip(p) {
                self.click_set(s, d);
            }
            self.click_set(self.sl(S_P4), 0.0);
        }
    }

    fn resp_name(&self) -> String {
        match self.resp_tab() {
            Some(i) => RESP_NAMES[i].to_string(),
            None => format!("MORPH {:.0}%", self.sget(self.sl(S_MODE))),
        }
    }

    /// The current response tab (LP HP BP NOTCH) from mode class + mode.
    fn resp_tab(&self) -> Option<usize> {
        if self.ival(self.sl(S_MODE_CLS)) == 1 {
            return Some(3);
        }
        let m = self.sget(self.sl(S_MODE));
        // the morph is continuous: a tab lights only at its own position
        [(0.0, 0usize), (100.0, 1), (50.0, 2)].iter().find(|(p, _)| (m - p).abs() < 2.0).map(|(_, t)| *t)
    }

    // ------------------------------------------------------------------ window scale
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
        let items = SIZES.iter().enumerate().map(|(i, v)| MItem { label: format!("{:.0}%", v * 100.0), id: i as i32 }).collect();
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

    // ------------------------------------------------------------------ menu
    fn menu_geom(&mut self) -> Option<(f32, f32, f32, f32, usize)> {
        self.cv.set_font(1);
        let m = self.menu.as_ref()?;
        let tw = m.items.iter().map(|i| self.cv.text_w(&i.label)).fold(0.0, f32::max);
        let rows = m.items.len().min(MENU_ROWS);
        let fam = matches!(m.kind, MenuKind::Pick(n) if aslot(n) == S_FAMILY);
        let (mw, mh) = ((tw + 26.0 + if fam { 12.0 } else { 0.0 }).max(if fam { 188.0 } else { 0.0 }), MENU_ROW_H * rows as f32 + 2.0);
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
                        if it.id >= 0 {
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
                    MenuKind::Pick(n) => self.choose(n, id as f32),
                    MenuKind::ModSlot(k) => self.mod_slot_action(k, id),
                    MenuKind::ModDest(k) => self.set_mod_dest(k, id),
                    MenuKind::Os => self.click_set(S_OS, id as f32),
                    MenuKind::Route => self.click_set(S_ROUTE, id as f32),
                    MenuKind::Preset => self.preset_action(id),
                    MenuKind::Palette if id >= 1000 => self.set_light(!self.light),
                    MenuKind::Palette => self.set_pal(id as usize),
                    MenuKind::Size => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
                    MenuKind::Panel => self.reset_scale(),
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
        let fam_menu = matches!(m.kind, MenuKind::Pick(n) if aslot(n) == S_FAMILY) || matches!(m.kind, MenuKind::ModDest(_));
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
            let head = it.id < 0;
            if head && i > 0 {
                // a separator above every group heading but the first
                self.set_dk(0.5);
                self.setc(false);
                self.cv.fill(x + 3.0, iy, mw - 6.0, 1.0);
                self.set_dk(1.0);
                self.setc(false);
            }
            if head {
                self.set_dk(0.5);
                self.setc(false);
            }
            if inside && hov == i as i32 && !head {
                self.cv.fill(x + 1.0, iy, mw - 2.0, MENU_ROW_H);
                self.cv.setbg();
            }
            if it.id == checked {
                self.cv.fill(x + 5.0, iy + 5.0, 4.0, 4.0);
            }
            let flush = head || !fam_menu || it.id == MOD_OFF;
            self.cv.text(x + if flush { 14.0 } else { 26.0 }, iy + 1.0, &it.label);
            if head {
                self.set_dk(1.0);
            }
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ small widgets
    fn dead_cell(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, val: &str) {
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, lbl);
        self.cv.textr_n(x, ty, w - 3.0, val);
        self.set_dk(prev);
    }

    /// `< NAME >` selector over a choice slot: arrows step, the middle opens the list, wheel steps, right-click opens the list.
    fn cycle_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str], inv: bool) {
        self.help_slot(n, x, y, w, h);
        let aw = 14.0;
        let cy = y + h * 0.5;
        let max = names.len() as i32 - 1;
        let hv = self.hit(x, y, w, h);
        let sel = self.ival(n).clamp(0, max);
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            let d = if self.kit.wheel > 0 { -1 } else { 1 };
            self.choose(n, (sel + d).clamp(0, max) as f32);
        }
        let open = |s: &mut Self| {
            let items: Vec<MItem> = if aslot(n) == S_FAMILY { family_menu_items() } else { names.iter().enumerate().map(|(i, n)| MItem { label: n.to_string(), id: i as i32 }).collect() };
            s.menu = Some(Menu { kind: MenuKind::Pick(n), x, y: y + h, items, checked: sel, scroll: 0 });
        };
        if hv && self.kit.rpress && self.menu.is_none() {
            open(self);
            self.kit.rpress = false;
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            if self.kit.mx < x + aw {
                self.choose(n, if sel <= 0 { max } else { sel - 1 } as f32);
            } else if self.kit.mx >= x + w - aw {
                self.choose(n, if sel >= max { 0 } else { sel + 1 } as f32);
            } else {
                open(self);
            }
            self.kit.press = false;
        }
        // `inv`: drawn filled with everything in the background colour (scene B is being edited, like SatDiff's selector)
        self.setc(false);
        if inv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, names[sel as usize]);
    }

    fn tab_group(&mut self, x: f32, y: f32, w: f32, labels: &[&str], lit: Option<usize>) -> Option<usize> {
        let mut hit = None;
        let n = labels.len() as f32;
        let bw = (w / n).floor();
        for (i, l) in labels.iter().enumerate() {
            if self.btn_sel(x + bw * i as f32 - i as f32, y, bw + if i > 0 { 1.0 } else { 0.0 }, ROW_H, l, (lit == Some(i)) as u8) {
                hit = Some(i);
            }
        }
        hit
    }

    // ------------------------------------------------------------------ viewport
    /// The response FFT of scene `sc` (0 A, 1 B) for the current parameters (cached until they change).
    fn refresh_response(&mut self, sc: usize, sr: f32) {
        let ep = self.snapshot();
        let f = if sc == 0 { &ep.f } else { &ep.fb };
        let s = |n: usize| self.sget(if sc == 0 { n } else { bslot(n) });
        let key = [s(S_FAMILY), s(S_MODE_CLS), s(S_MODE), s(S_SLOPE), s(S_CUTOFF), s(S_RES), s(S_FBTAP), s(S_STAGE), s(S_P1), s(S_P2), s(S_P3), s(S_SAT_ON), s(S_SAT_DRIVE), s(S_SHAPE), s(S_BIAS), f.fbtap as f32, s(S_SAT_ASYM)];
        if key != self.resp_key[sc] || sr != self.resp_sr[sc] || self.resp_db[sc].is_empty() {
            self.resp_db[sc] = response(f, sr as f64, RESP_N);
            self.resp_key[sc] = key;
            self.resp_sr[sc] = sr;
        }
    }

    /// Scene `sc`'s response in dB at `f` Hz (its filter GAIN lifts the whole curve: 0 dB = the passband matches the dry input).
    fn resp_at(&self, sc: usize, f: f32, sr: f32) -> f32 {
        let p = (f / sr * RESP_N as f32).clamp(0.0, (RESP_N / 2 - 1) as f32);
        let i = p.floor() as usize;
        let t = p - i as f32;
        let sl = |n: usize| if sc == 0 { n } else { bslot(n) };
        let lift = self.sget(sl(S_GAIN));
        if self.ival(sl(S_FAMILY)) == 10 {
            return crush_db(self.sget(sl(S_MODE)), f, self.sget(sl(S_CUTOFF))) + lift;
        }
        let db = &self.resp_db[sc];
        db[i] + (db[i + 1] - db[i]) * t + lift
    }

    fn draw_spectrum(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        sh.spec_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        let now = self.kit.now;
        let sr = sh.sample_rate.load(Ordering::Relaxed);
        let n = (w - 2.0) as usize;
        // the sum is the line and the gain-difference shade; the side signal (L - R) / 2 is hatched behind it when the toggle is on
        let other_on = self.env.params.spec_other.load(Ordering::Relaxed);
        let (co, cd, cx) = {
            let st = &mut *self.s;
            let (ta, td, tx) = (&sh.tap_out, &sh.tap_dry, &sh.tap_out_s);
            st.spec.update(now, ta.w.load(Ordering::Acquire), |i| ta.get(i));
            st.spec_dry.update(now, td.w.load(Ordering::Acquire), |i| td.get(i));
            let cx = if other_on {
                st.spec_s.update(now, tx.w.load(Ordering::Acquire), |i| tx.get(i));
                Some(st.spec_s.columns(n, sr))
            } else {
                None
            };
            (st.spec.columns(n, sr), st.spec_dry.columns(n, sr), cx)
        };
        let diff_on = self.env.params.spec_diff.load(Ordering::Relaxed);
        let hh = |v: f32| (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 2.0)).floor();
        let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
        // with the side hatched underneath the sum is always a stroke (a solid fill would hide the hatch)
        let solid = self.env.params.fft_solid.load(Ordering::Relaxed) && cx.is_none();
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        if let Some(cx) = &cx {
            // every third column, dim, under everything else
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
                // between output and the aligned input: accent = the filter took it away, inverted accent = the output is louder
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

    /// Scene `sc`'s response curve, shifted along the log-frequency axis by `dx` pixels (the modulation underlay reuses it: the
    /// families' shapes scale with the cutoff, so a shifted copy is the curve at the modulated cutoff).
    fn curve(&mut self, sc: usize, x0: f32, pw: f32, cy: f32, span: f32, sr: f32, dx: f32, thick: bool) {
        let gy = |db: f32| cy - (db / 24.0).clamp(-1.0, 1.0) * span;
        let n = pw as i32;
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=n {
            let px = x0 + i as f32 * pw / n as f32;
            let f = x_to_freq(px - dx, x0, pw);
            let p = (px, gy(self.resp_at(sc, f, sr)));
            if let Some(l) = last {
                self.cv.line(l.0, l.1, p.0, p.1);
                if thick {
                    self.cv.line(l.0, l.1 + 1.0, p.0, p.1 + 1.0);
                }
            }
            last = Some(p);
        }
    }

    /// One bracket handle: `[` / `]` (vertical bar with stubs pointing inward) or a top bracket (horizontal bar, stubs down).
    fn bracket(&mut self, kind: u8, x: f32, y: f32, len: f32, lit: bool) {
        self.setc(lit);
        match kind {
            0 => {
                self.cv.fill(x.floor(), (y - len).floor(), 1.0, len * 2.0);
                self.cv.fill(x.floor() + 1.0, (y - len).floor(), 3.0, 1.0);
                self.cv.fill(x.floor() + 1.0, (y + len).floor() - 1.0, 3.0, 1.0);
            }
            1 => {
                self.cv.fill((x - len).floor(), y.floor(), len * 2.0, 1.0);
                self.cv.fill((x - len).floor(), y.floor() + 1.0, 1.0, 3.0);
                self.cv.fill((x + len).floor() - 1.0, y.floor() + 1.0, 1.0, 3.0);
            }
            _ => {
                self.cv.fill(x.floor(), (y - len).floor(), 1.0, len * 2.0);
                self.cv.fill(x.floor() - 3.0, (y - len).floor(), 3.0, 1.0);
                self.cv.fill(x.floor() - 3.0, (y + len).floor() - 1.0, 3.0, 1.0);
            }
        }
        self.setc(false);
    }

    /// Two small square toggles in the viewport's top right (like SatEQ's): the side channel hatched behind the spectrum, and the
    /// gain-difference shading. Called once to take the clicks (before the handles see the press) and once to draw on top.
    fn view_icons(&mut self, x: f32, y: f32, w: f32, draw: bool) {
        let ps = [self.env.params.spec_other.clone(), self.env.params.spec_diff.clone()];
        let prev = self.kit.dk;
        for (i, p) in ps.iter().enumerate() {
            let (ix, iy) = (x + w - 4.0 - 12.0 * (2 - i) as f32, y + 4.0);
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
            if i == 0 {
                for (k, hgt) in [(3.0f32, 5.0f32), (5.0, 3.0), (7.0, 4.0)] {
                    self.cv.fill(ix + k, iy + 9.0 - hgt, 1.0, hgt - 1.0);
                }
            } else {
                self.cv.tri((ix + 2.0, iy + 8.0), (ix + 8.0, iy + 8.0), (ix + 2.0, iy + 2.0));
            }
            self.set_dk(prev);
        }
        self.setc(false);
    }

    fn draw_view(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed);
        let (es, other) = (self.eb as usize, !self.eb as usize);
        let two_scenes = self.ival(S_ROUTE) != ROUTE_A as i32;
        self.refresh_response(es, sr);
        if two_scenes {
            self.refresh_response(other, sr);
        }
        self.draw_spectrum(x, y, w, h);
        self.view_icons(x, y, w, false);
        let (x0, pw) = (x + 1.0, w - 2.0);
        let (cy, span) = (y + (h * 0.5).floor(), h * 0.5 - 8.0);
        let gy = move |db: f32| cy - (db / 24.0).clamp(-1.0, 1.0) * span;
        // grid: 0 dB and +-12 dB dotted at 20 %, legends for them and the frequency range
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
        // the cutoff: a white dashed vertical line
        let cut = self.sget(self.sl(S_CUTOFF));
        let vx = freq_to_x(cut, x0, pw).floor();
        self.setc(false);
        let mut yy = y + 1.0;
        while yy < y + h - 1.0 {
            self.cv.fill(vx, yy, 1.0, 2.0);
            yy += 4.0;
        }
        // modulation underlay: the cutoff slots' sweep range as two dotted lines, the live curve(s) as dim copies shifted to the
        // modulated cutoff (the engine reports the cutoff offset in octaves per channel)
        let (lo, hi, wide) = self.cut_range(es);
        if lo != 0.0 || hi != 0.0 {
            let sh = self.env.shared;
            let lf = if self.eb { &sh.lfo_b } else { &sh.lfo };
            let lv = [lf[0].load(Ordering::Relaxed) as f64, lf[1].load(Ordering::Relaxed) as f64];
            let dk = self.kit.dk;
            self.set_dk(dk * 0.3);
            self.setc(false);
            for o in [lo, hi] {
                if o == 0.0 {
                    continue;
                }
                let f = (cut as f64 * o.exp2()).clamp(20.0, 20000.0) as f32;
                let xx = freq_to_x(f, x0, pw).floor();
                let mut yy = y + 2.0;
                while yy < y + h - 2.0 {
                    self.cv.fill(xx, yy, 1.0, 1.0);
                    yy += 3.0;
                }
            }
            self.set_dk(dk * 0.5);
            self.setc(true);
            for c in 0..if wide { 2 } else { 1 } {
                let f = (cut as f64 * lv[c].exp2()).clamp(20.0, 20000.0) as f32;
                let dx = freq_to_x(f, x0, pw) - freq_to_x(cut, x0, pw);
                self.curve(es, x0, pw, cy, span, sr, dx, false);
            }
            self.set_dk(dk);
        }
        // the other scene's curve underneath (dim, riding its own modulation), when the route uses both
        if two_scenes {
            let sb = |n: usize| if other == 0 { n } else { bslot(n) };
            let cut_o = self.sget(sb(S_CUTOFF));
            let mut dx = 0.0;
            let (lo_o, hi_o, _) = self.cut_range(other);
            if lo_o != 0.0 || hi_o != 0.0 {
                let lf = if other == 1 { &self.env.shared.lfo_b } else { &self.env.shared.lfo };
                let l0 = lf[0].load(Ordering::Relaxed) as f64;
                let f = (cut_o as f64 * l0.exp2()).clamp(20.0, 20000.0) as f32;
                dx = freq_to_x(f, x0, pw) - freq_to_x(cut_o, x0, pw);
            }
            let dk = self.kit.dk;
            self.set_dk(dk * 0.4);
            self.setc(false);
            self.curve(other, x0, pw, cy, span, sr, dx, false);
            self.set_dk(dk);
        }
        // the small-signal response curve (accent, thick)
        self.setc(true);
        self.curve(es, x0, pw, cy, span, sr, 0.0, true);
        // the point: cutoff along x, resonance up y
        let (ry0, ry1) = (y + h - 10.0, y + 10.0);
        let res = self.sget(self.sl(S_RES));
        let (px, py) = (vx, ry0 + (ry1 - ry0) * (res / 100.0).clamp(0.0, 1.0));
        let hv = self.hit(x, y, w, h);
        let fam = self.family();
        let has_slope = matches!(fam, Family::Ladder | Family::Svf | Family::Warp | Family::Dual | Family::Triple);
        let smax = max_slope(fam) as i32;
        let sidx = self.ival(self.sl(S_SLOPE)).clamp(0, smax);
        // like the EQ's brackets: closed (near the node) = steep, open = broad
        let dside = 14.0 + 5.0 * (smax - sidx) as f32;
        let gain = self.sget(self.sl(S_GAIN));
        // the gain bracket rides 12 px above the node at the lowest gain (never behind it) and 1 px per dB higher
        let gby = (py - 12.0 - (gain + 24.0)).clamp(y + 6.0, y + h - 14.0);
        let near_l = has_slope && (self.kit.mx - (px - dside)).abs() < 5.0 && (self.kit.my - py).abs() < 10.0;
        let near_r = has_slope && (self.kit.mx - (px + dside)).abs() < 5.0 && (self.kit.my - py).abs() < 10.0;
        let near_g = (self.kit.mx - px).abs() < 12.0 && (self.kit.my - gby).abs() < 6.0;
        let near = (self.kit.mx - px).powi(2) + (self.kit.my - py).powi(2) < 14.0 * 14.0;
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            self.wheel_adj(self.sl(S_RES));
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            if near_g {
                if self.dbl(9141) {
                    self.click_set(self.sl(S_GAIN), 0.0);
                } else {
                    self.kit.act = ACT_GAIN;
                    self.grab = (gain, self.kit.my);
                }
                self.kit.press = false;
            } else if near_l || near_r {
                self.kit.act = ACT_SLOPE;
                self.kit.press = false;
            } else if near {
                if self.dbl(9140) {
                    let (dc, dr) = (self.kit.meta[self.sl(S_CUTOFF)].def, self.kit.meta[self.sl(S_RES)].def);
                    self.click_set(self.sl(S_CUTOFF), dc);
                    self.click_set(self.sl(S_RES), dr);
                } else {
                    self.kit.act = ACT_NODE;
                }
                self.kit.press = false;
            }
        }
        if self.kit.act == ACT_NODE && self.kit.down {
            self.setv(self.sl(S_CUTOFF), x_to_freq(self.kit.mx, x0, pw));
            self.setv(self.sl(S_RES), ((ry0 - self.kit.my) / (ry0 - ry1) * 100.0).clamp(0.0, 100.0));
        }
        if self.kit.act == ACT_SLOPE && self.kit.down {
            let d = (self.kit.mx - px).abs();
            self.setv(self.sl(S_SLOPE), (smax - (((d - 14.0) / 5.0).round() as i32).clamp(0, smax)) as f32);
        }
        if self.kit.act == ACT_GAIN && self.kit.down {
            let k = if self.kit.shift { 0.1 } else { 1.0 };
            self.setv(self.sl(S_GAIN), (self.grab.0 + (self.grab.1 - self.kit.my) * k).clamp(-24.0, 36.0));
        }
        // handles: side brackets (slope, where the family has one) and the top bracket (filter gain), around the node
        if has_slope {
            self.bracket(0, px - dside, py, 8.0, self.kit.act == ACT_SLOPE || near_l);
            self.bracket(2, px + dside, py, 8.0, self.kit.act == ACT_SLOPE || near_r);
        }
        self.bracket(1, px, gby, 8.0, self.kit.act == ACT_GAIN || near_g);
        self.cv.setbg();
        self.cv.fill(px.floor() - 6.0, py.floor() - 6.0, 12.0, 12.0);
        self.setc(self.kit.act == ACT_NODE);
        self.cv.fill(px.floor() - 6.0, py.floor() - 6.0, 12.0, 12.0);
        self.cv.setbg();
        self.cv.set_font(1);
        self.cv.textc(px.floor() - 6.0, py.floor() - 4.0, 12.0, "F");
        self.setc(false);
        self.view_icons(x, y, w, true);
        // readout: what runs, and the output peak below it
        self.cv.set_font(1);
        let stage = if self.sget(self.sl(S_SAT_ON)) > 0.5 { STAGE_NAMES[self.ival(self.sl(S_STAGE)).clamp(0, 5) as usize] } else { "OFF" };
        let tag = if two_scenes { if self.eb { "B " } else { "A " } } else { "" };
        let fname = FAMILY_NAMES[self.ival(self.sl(S_FAMILY)).clamp(0, 12) as usize];
        let line = if self.ival(self.sl(S_FAMILY)) <= 3 { format!("{tag}{fname} {}  {}", self.resp_name(), stage) } else { format!("{tag}{fname}  {}", stage) };
        self.cv.text(x + 3.0, y + 2.0, &line);
        let pk = if self.pk_hold > 0.00001 { format!("PK {:+05.1}dB", 8.6858896 * self.pk_hold.ln()) } else { "PK -----dB".into() };
        self.setc(self.clip_lat);
        self.cv.text_n(x + 3.0, y + 12.0, &pk);
        self.setc(false);
    }

    /// The waveshape draw view, in the saturator's own viewport (one scene's curve; closed with the cross, or by choosing another
    /// shaper).
    fn curve_panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if (self.sget(self.sl(S_SHAPE)) + 0.5).floor() as i32 == CUSTOM {
            self.edit_seen = true;
        } else if self.edit_seen {
            self.curve_edit = false; // another shaper was chosen
            return;
        }
        let dk = self.kit.dk;
        self.set_dk(1.0);
        self.cv.setbg();
        self.cv.fill(x, y, w, h);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.draw_curve_edit(x, y, w, h);
        self.set_dk(dk);
    }

    /// Secondary grid: the domain split 10 x 10, dotted like the centre cross but dimmer (the cross is drawn separately).
    fn grid10(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let prev = self.dk;
        self.set_dk(prev * 0.2);
        self.setc(false);
        for i in 1..10 {
            if i == 5 {
                continue;
            }
            // the same 1 px dots every 2 px as the centre cross, only dimmer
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

    /// 16x16 square tool button with a hover fill, lit while its tool is active: 0 pencil (free), 1 odd (point mirror),
    /// 2 even (Y mirror), 3 close cross. The icons are drawn in the background colour on the fill, else in the UI colour.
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

    /// Draw view of the custom curve (unity input, independent of drive/bias). Tools (top right, left of the close cross):
    /// symmetry (default) draws the right half and mirrors it through the origin, `f(-x) = -f(x)`, the pencil draws free.
    /// Left click empty space = add a point (and drag it), drag = move, double click = remove.
    /// The two end points are fixed in x and cannot be removed.
    fn draw_curve_edit(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let ab = self.eb as usize;
        let mut c = self.env.params.curve_snapshot(ab);
        let before = c;
        let mut lin = c.linear;
        // LINEAR | CURVE: straight segments, or the smooth monotone cubic
        for (i, l) in ["LIN", "CRV"].iter().enumerate() {
            if self.btn_sel(x + 3.0 + 26.0 * i as f32, y + 3.0, 27.0, 16.0, l, ((i == 0) == lin) as u8) {
                lin = i == 0;
                c.linear = lin;
                self.press = false;
            }
        }
        // tool icons left of the close cross: free draw (pencil), odd (point mirror), even (Y mirror)
        let (pen_x, sym_x, ev_x) = (x + w - 73.0, x + w - 55.0, x + w - 37.0);
        let (hp, hs, he) = (self.hit(pen_x, y + 3.0, 16.0, 16.0), self.hit(sym_x, y + 3.0, 16.0, 16.0), self.hit(ev_x, y + 3.0, 16.0, 16.0));
        if self.press && self.act == 0 {
            // the right half of the curve as drawn (x > 0): switching between the two mirrors reinterprets it
            let (half, half_b) = {
                let (h, b) = c.right_half();
                if h.is_empty() { (vec![(1.0, 1.0)], vec![0.0]) } else { (h, b) }
            };
            if hp && self.sym_mode {
                self.sym_mode = false;
                self.press = false;
            } else if hs && (!self.sym_mode || self.even) {
                // free -> odd keeps the odd part of the curve (what an odd curve can hold); even -> odd keeps the drawn half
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
        // y of the mirror image: odd = point reflection (-y), even = Y mirror (+y)
        let m: f32 = if self.even { 1.0 } else { -1.0 };
        // domain [-1,1]^2 is inset so end points and the icons never collide (symmetric margins keep the centre cross true)
        let (ex, ey, ew, eh) = (x + 10.0, y + 24.0, w - 20.0, h - 24.0 - 14.0);
        let (px, py) = (|vx: f32| ex + (vx + 1.0) * 0.5 * (ew - 1.0), |vy: f32| ey + (1.0 - (vy + 1.0) * 0.5) * (eh - 1.0));
        let to_v = |mx: f32, my: f32| (((mx - ex) / (ew - 1.0)) * 2.0 - 1.0, 1.0 - ((my - ey) / (eh - 1.0)) * 2.0);
        self.grid10(ex, ey, ew - 1.0, eh - 1.0);
        // working lists: the whole curve, or in symmetry mode its right half (x > 0, ending at x = 1); the left is derived.
        // `hb[i]`: free = the bend of the segment that starts at point i, symmetry = of the one that ends at it (0 = across the centre)
        let (mut hv, mut hb): (Vec<(f32, f32)>, Vec<f32>) = if sym {
            let (h, b) = c.right_half();
            if h.is_empty() { (vec![(1.0, 1.0)], vec![0.0]) } else { (h, b) }
        } else {
            (c.pts().to_vec(), c.bend[..c.n - 1].to_vec())
        };
        let cap = if sym { DRAW_PTS / 2 } else { DRAW_PTS };
        let interior = |i: usize, n: usize| if sym { i + 1 < n } else { i > 0 && i + 1 < n };
        let xlo = |hv: &Vec<(f32, f32)>, i: usize| if i == 0 { if sym { 0.0 } else { -1.0 } } else { hv[i - 1].0 };
        // curve handles: (index into hb, spot, y of the unbent curve there, the mirrored ghost's (spot, base y))
        type Hand = (usize, (f32, f32), f32, Option<((f32, f32), f32)>);
        let mut hands: Vec<Hand> = Vec::new();
        if sym {
            let nh = hv.len();
            let first = c.n.saturating_sub(nh);
            for j in 0..nh {
                if j == 0 && !self.even {
                    continue; // an odd curve passes through the origin: its middle segment cannot bend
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
        // a handle is picked on its own spot or on its ghost: (position in `hands`, grabbed on the ghost)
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
        let in_box = self.hit(x, y, w, h) && !self.hit(pen_x - 2.0, y, w - (pen_x - x) + 2.0, 22.0) && !self.hit(x, y, 60.0, 22.0);
        if in_box && self.press && self.act == 0 {
            let n = hv.len();
            if let Some(i) = pick(self, &hv) {
                if self.dbl(9200 + i as i32) && interior(i, n) {
                    // removing a point merges its two segments (the merged one is straight again)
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
                    self.act = ACT_PT;
                    self.cpt = i;
                }
            } else if let Some((hi, ghost)) = pick_hand(self, &hands) {
                let idx = hands[hi].0;
                if self.dbl(9300 + idx as i32) {
                    hb[idx] = 0.0; // double click = straighten the segment
                    self.last_clk_n = 0;
                } else {
                    self.act = ACT_HANDLE;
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
                    // the new point splits a segment: both halves start straight
                    if sym {
                        hb[at] = 0.0;
                        hb.insert(at + 1, 0.0);
                    } else {
                        hb[at - 1] = 0.0;
                        hb.insert(at, 0.0);
                    }
                    self.act = ACT_PT;
                    self.cpt = at;
                    self.last_clk_n = 0; // a creating click never counts towards a double click
                }
            }
            self.press = false;
        }
        if self.act == ACT_PT && self.down && self.cpt < hv.len() {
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
        if self.act == ACT_HANDLE && self.down && self.chd < hands.len() {
            // the handle follows the pointer vertically: its bend is the distance from the unbent curve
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
            // the derived half of a mirrored curve is an accent dash; the half you draw is solid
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
        // the signal as it reaches the shaper: the stretch of the curve it covers at the current drive and bias (input peak
        // x drive around the bias point), redrawn as a dimmed accent line over the curve (a line only: a dot would sit on the
        // handles). It shows how much of a detailed curve a low drive actually uses.
        {
            let (g, b, pk, on): (f64, f64, f64, bool) = { let on = self.sget(self.sl(S_SAT_ON)) > 0.5; let pk = (self.sat_pk[ab] * 10f32.powf(self.sget(self.sl(S_GAIN)) / 20.0)).min(1.0) as f64; (10f64.powf(self.sget(self.sl(S_SAT_DRIVE)) as f64 * 0.36 / 20.0), self.sget(self.sl(S_BIAS)) as f64 * 0.01, pk, on) };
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
        self.setc(false);
        let hot = if self.act == ACT_PT { Some(self.cpt) } else { pick(self, &hv) };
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
        // curve handles: hollow circles on the curve, in the middle of each segment (the hovered / dragged one in the accent)
        let hot_h = if self.act == ACT_HANDLE { Some(self.chd) } else if hot.is_none() { pick_hand(self, &hands).map(|p| p.0) } else { None };
        // the handles come from the curve as it was before this frame's edit: redraw from the new one so they never lag the line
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
        for (ni, (idx, (hx, hy))) in now.iter().enumerate() {
            let on = hot_h.map_or(false, |hh| hands.get(hh).map_or(false, |hd| hd.0 == *idx)) && ni < now.len();
            let (qx, qy) = (px(*hx).round(), py(*hy).round());
            self.setc(on);
            self.cv.disc(qx, qy, 3.0);
            self.cv.setbg();
            self.cv.disc(qx, qy, 1.6);
            if sym {
                if let Some(Some(((gx, gy), _))) = hands.iter().find(|hd| hd.0 == *idx).map(|hd| hd.3) {
                    // keep the ghost in step with the (possibly just edited) bend: it sits on the mirrored curve
                    let _ = (gx, gy);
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
        }
        self.setc(false);
        // tools: pencil (free draw), odd, even
        self.tool_btn(pen_x, y + 3.0, 0, !sym);
        self.tool_btn(sym_x, y + 3.0, 1, sym && !self.even);
        self.tool_btn(ev_x, y + 3.0, 2, sym && self.even);
        self.cv.set_font(1);
        let _ = (hp, hs, he);
        let tool = if !sym { "FREE" } else if self.even { "EVEN" } else { "ODD" };
        self.cv.text(x + 3.0, y + h - 11.0, &format!("DRAW {tool}"));
        self.cv.textr_n(x, y + h - 11.0, w - 3.0, &format!("{}/{} PTS", c.n, DRAW_PTS));
    }

    /// The 4 x 4 dashed grid of the plots (MODULATE view, transfer view): horizontals at `cy` and `cy -+ amp / 2`, verticals at
    /// the quarters of `x0..x0 + iw`, running `pt..pb`; dashes 2 on 2 off, the centre lines at `dk`, the inner ones at 30 %.
    fn dash_grid(&mut self, x0: f32, iw: f32, pt: f32, pb: f32, cy: f32, amp: f32, dk: f32) {
        for (v, centre) in [(0.5f32, false), (-0.5, false), (0.0, true)] {
            self.set_dk(dk * if centre { 1.0 } else { 0.3 });
            self.setc(false);
            let yy = (cy - v * amp).floor();
            let mut xx = x0;
            while xx < x0 + iw {
                self.cv.fill(xx, yy, 2.0f32.min(x0 + iw - xx), 1.0);
                xx += 4.0;
            }
        }
        for (t, centre) in [(0.25f32, false), (0.75, false), (0.5, true)] {
            self.set_dk(dk * if centre { 1.0 } else { 0.3 });
            self.setc(false);
            let xx = (x0 + t * (iw - 1.0)).floor();
            let mut yy = pt;
            while yy < pb {
                self.cv.fill(xx, yy, 1.0, 2.0f32.min(pb - yy));
                yy += 4.0;
            }
        }
        self.set_dk(dk);
    }

    // ------------------------------------------------------------------ saturation panel
    /// Transfer curve of the shaper (preview: drive as pre-gain, bias as offset) with the drive readout.
    fn shaper_view(&mut self, shape: i32, curve: &Curve, drive_db: f32, bias_pct: f32, pk: f32, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let prev = self.kit.dk;
        // the MODULATE view's 4 x 4 dashed grid: the centre lines (0 in, 0 out) full, the +-0.5 ones dimmed
        self.dash_grid(x + 1.0, w - 2.0, y + 1.0, y + h - 1.0, y + 1.0 + ((h - 2.0) * 0.5).floor(), (h - 2.0) * 0.5, prev);
        self.set_dk(prev);
        let g = 10f64.powf(drive_db as f64 / 20.0);
        let b = bias_pct as f64 * 0.01;
        let (iw, ih) = (w - 2.0, h - 2.0);
        // ASYM as heard (the stage blocks; inside the loop it does not act): S(v) - r (S(v) + S(2b - v))
        let in_loop = self.ival(self.sl(S_STAGE)) == 2 && self.family().has_loop();
        let r = if in_loop { 0.0 } else { 0.5 * (1.0 - (self.sget(self.sl(S_SAT_ASYM)) as f64 * 0.01).clamp(0.0, 1.0)) };
        // the wrap mode as heard (the periodic shapers wrap themselves: no change there)
        let tile = if satcomp_dsp::shapers::tile_applies(shape) { self.ival(self.sl(S_TILE)).clamp(0, 2) as u8 } else { 0 };
        let tc = Curve { tile, ..*curve };
        let sv = |v: f64| if shape == CUSTOM { tc.eval_tiled(v) } else { shaper(shape, satcomp_dsp::shapers::tile_x(tile, v)) };
        let f = |xin: f64| {
            let v = (xin * g + b).clamp(-8.0, 8.0);
            (sv(v) * (1.0 - r) - r * sv((2.0 * b - v).clamp(-8.0, 8.0))).clamp(-1.0, 1.0)
        };
        let to_y = |yo: f64| y + 1.0 + ((1.0 - yo as f32) * 0.5 * ih).min(ih - 1.0);
        // the curve in the UI colour; the stretch the signal reaches (its input peak, drive and gain included) lights in the accent
        // with a dot at each end, like SatDiff's plot
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=(iw as i32) {
            let xin = (i as f64 / iw as f64) * 2.0 - 1.0;
            let pt = (x + 1.0 + i as f32, to_y(f(xin)));
            self.setc(pk > 0.002 && xin.abs() <= pk as f64);
            if let Some(l) = last {
                self.cv.line(l.0, l.1, pt.0, pt.1);
            }
            last = Some(pt);
        }
        if pk > 0.002 {
            self.setc(true);
            for s in [1.0f64, -1.0] {
                let xin = s * pk as f64;
                self.cv.fill(x + 1.0 + ((xin + 1.0) * 0.5 * iw as f64) as f32 - 1.0, to_y(f(xin)) - 1.0, 3.0, 3.0);
            }
        }
        self.setc(false);
        self.cv.set_font(1);
        self.cv.textr_n(x, y + h - 11.0, w - 3.0, &format!("DRIVE {:.0}%", drive_db / 36.0 * 100.0));
    }

    // ------------------------------------------------------------------ small components (pass 3)
    /// Dropdown / stepped-slider combo for a choice slot: the top button shows the label and opens the list, the bottom is a
    /// stepped slider (drag or wheel steps, a line below shows the position like any slider) that reads the current value.
    fn combo(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, label: &str, names: &[&str]) {
        self.help_slot(n, x, y, w, h);
        let hh = (h * 0.5).floor();
        let sel = self.ival(n).clamp(0, names.len() as i32 - 1);
        let hv = self.hit(x, y, w, hh);
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let items = names.iter().enumerate().map(|(i, s)| MItem { label: s.to_string(), id: i as i32 }).collect();
            self.menu = Some(Menu { kind: MenuKind::Pick(n), x, y: y + hh, items, checked: sel, scroll: 0 });
            self.kit.press = false;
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
        self.cv.tri((x + w - 12.0, y + 5.0), (x + w - 4.0, y + 5.0), (x + w - 8.0, y + 10.0));
        self.setc(false);
        let (by, bh) = (y + hh - 1.0, h - hh + 1.0);
        let hv2 = self.hit(x, by + 1.0, w, bh - 1.0);
        if hv2 && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.begin_drag(n);
        }
        if hv2 && self.kit.wheel != 0 && self.menu.is_none() {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let isact = self.kit.act == n as i32;
        self.setc(isact);
        let s = self.fmt(n, v);
        self.cv.boxr(x, by, w, bh);
        self.cv.set_font(1);
        self.cv.textc(x, by + ((bh - 8.0) * 0.5).floor() - 1.0, w, &s);
        self.cv.fill(x + 2.0, by + bh - 3.0, ((t * (w - 4.0)).floor()).max(1.0), 1.0);
        self.setc(false);
    }

    /// `combo` for a list shown in a display order (`order` = stored values in menu order; the shaper list keeps Custom
    /// last): the dropdown lists that order, and the value row drags / wheels through it instead of the stored values.
    #[allow(clippy::too_many_arguments)]
    fn combo_ord(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, label: &str, names: &[&str], order: &[i32]) {
        self.help_slot(n, x, y, w, h);
        let hh = (h * 0.5).floor();
        let last = order.len() as i32 - 1;
        let sel = self.ival(n).clamp(0, names.len() as i32 - 1);
        let pos = order.iter().position(|&v| v == sel).unwrap_or(0) as i32;
        let hv = self.hit(x, y, w, hh);
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let items = order.iter().map(|&i| MItem { label: names[i as usize].to_string(), id: i }).collect();
            self.menu = Some(Menu { kind: MenuKind::Pick(n), x, y: y + hh, items, checked: sel, scroll: 0 });
            self.kit.press = false;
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
        self.cv.tri((x + w - 12.0, y + 5.0), (x + w - 4.0, y + 5.0), (x + w - 8.0, y + 10.0));
        self.setc(false);
        let (by, bh) = (y + hh - 1.0, h - hh + 1.0);
        let hv2 = self.hit(x, by + 1.0, w, bh - 1.0);
        if hv2 && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.kit.act = ACT_ORD;
            self.ord_drag = (n, self.kit.my, pos);
            self.kit.press = false;
        }
        if hv2 && self.kit.wheel != 0 && self.menu.is_none() {
            let d = if self.kit.wheel > 0 { 1 } else { -1 };
            self.choose(n, order[(pos + d).clamp(0, last) as usize] as f32);
            self.kit.wheel = 0;
        }
        let dragging = self.kit.act == ACT_ORD && self.ord_drag.0 == n;
        if dragging && self.kit.down {
            // one step per 12 px (shift: 30 px), up = later in the list
            let step = if self.kit.shift { 30.0 } else { 12.0 };
            let p = (self.ord_drag.2 + ((self.ord_drag.1 - self.kit.my) / step).round() as i32).clamp(0, last);
            if order[p as usize] != sel {
                self.choose(n, order[p as usize] as f32);
            }
        }
        let sel = self.ival(n).clamp(0, names.len() as i32 - 1);
        let pos = order.iter().position(|&v| v == sel).unwrap_or(0) as i32;
        self.setc(dragging);
        let s = self.fmt(n, sel as f32);
        self.cv.boxr(x, by, w, bh);
        self.cv.set_font(1);
        self.cv.textc(x, by + ((bh - 8.0) * 0.5).floor() - 1.0, w, &s);
        let t = if last > 0 { pos as f32 / last as f32 } else { 0.0 };
        self.cv.fill(x + 2.0, by + bh - 3.0, ((t * (w - 4.0)).floor()).max(1.0), 1.0);
        self.setc(false);
    }

    /// A small filter / wave glyph in a unit box. Kinds: 0 LP, 1 BP, 2 HP; 10 sine, 11 triangle, 12 square, 13 saw up, 14 saw
    /// down, 15 noise. The colour follows `over_btn` (call it first).
    fn glyph(&mut self, kind: u8, x: f32, y: f32, w: f32, h: f32) {
        let pts: Vec<(f32, f32)> = match kind {
            0 => vec![(0.0, 0.3), (0.45, 0.3), (0.8, 0.8), (1.0, 0.8)],
            1 => vec![(0.0, 0.8), (0.3, 0.8), (0.5, 0.25), (0.7, 0.8), (1.0, 0.8)],
            2 => vec![(0.0, 0.8), (0.2, 0.8), (0.55, 0.3), (1.0, 0.3)],
            10 => (0..=12).map(|i| (i as f32 / 12.0, 0.5 - 0.35 * (i as f32 / 12.0 * std::f32::consts::TAU).sin())).collect(),
            11 => vec![(0.0, 0.5), (0.25, 0.15), (0.75, 0.85), (1.0, 0.5)],
            12 => vec![(0.0, 0.8), (0.0, 0.2), (0.5, 0.2), (0.5, 0.8), (1.0, 0.8), (1.0, 0.2)],
            13 => vec![(0.0, 0.8), (0.5, 0.2), (0.5, 0.8), (1.0, 0.2)],
            14 => vec![(0.0, 0.2), (0.5, 0.8), (0.5, 0.2), (1.0, 0.8)],
            // the custom-curve pencil, and the depth directions (down, both ways, up)
            23 => vec![(0.15, 0.85), (0.2, 0.65), (0.75, 0.1), (0.9, 0.25), (0.35, 0.8), (0.15, 0.85)],
            24 => vec![(0.0, 0.5), (1.0, 0.5), (0.65, 0.15), (1.0, 0.5), (0.65, 0.85)],
            25 => vec![(0.5, 0.05), (0.85, 0.5), (0.5, 0.95), (0.15, 0.5), (0.5, 0.05)],
            26 => vec![(1.0, 0.5), (0.0, 0.5), (0.35, 0.15), (0.0, 0.5), (0.35, 0.85)],
            // wrap modes: off (a plain clip), mirror (folds back), repeat (wraps around)
            20 => vec![(0.0, 0.85), (0.3, 0.85), (0.7, 0.15), (1.0, 0.15)],
            21 => vec![(0.0, 0.85), (0.25, 0.15), (0.5, 0.85), (0.75, 0.15), (1.0, 0.85)],
            22 => vec![(0.0, 0.85), (0.33, 0.15), (0.33, 0.85), (0.66, 0.15), (0.66, 0.85), (1.0, 0.15)],
            _ => vec![(0.0, 0.5), (0.14, 0.2), (0.28, 0.7), (0.42, 0.35), (0.57, 0.8), (0.71, 0.25), (0.85, 0.6), (1.0, 0.4)],
        };
        for p in pts.windows(2) {
            self.cv.line((x + p[0].0 * w).floor(), (y + p[0].1 * h).floor(), (x + p[1].0 * w).floor(), (y + p[1].1 * h).floor());
        }
    }

    /// A borderless selector (like the EQ's filter-kind grid): one outer box, `cols` tiles per row, no lines between the tiles,
    /// the picked tile filled (inverted), the hovered one filled. Each tile holds one or more glyph kinds (see `glyph`).
    /// Returns the tile that was clicked.
    fn glyph_group(&mut self, x: f32, y: f32, w: f32, h: f32, cols: usize, tiles: &[&[u8]], lit: Option<usize>) -> Option<usize> {
        let rows = (tiles.len() + cols - 1) / cols;
        let (tw, th) = (w / cols as f32, h / rows as f32);
        let mut clicked = None;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        for (i, kinds) in tiles.iter().enumerate() {
            let (c, r) = (i % cols, i / cols);
            let (tx, ty) = ((x + tw * c as f32).floor(), (y + th * r as f32).floor());
            let (tx2, ty2) = ((x + tw * (c + 1) as f32).floor(), (y + th * (r + 1) as f32).floor());
            let (cw, ch) = (tx2 - tx, ty2 - ty);
            let hv = self.hit(tx, ty, cw, ch);
            if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                clicked = Some(i);
                self.kit.press = false;
            }
            let on = lit == Some(i);
            self.setc(false);
            if on || hv {
                self.cv.fill(tx + 1.0, ty + 1.0, cw - 2.0, ch - 2.0);
                self.cv.setbg();
            }
            let n = kinds.len() as f32;
            let gw = ((cw - 8.0) / n).min(22.0);
            let gx = tx + (cw - gw * n) * 0.5;
            for (k, kind) in kinds.iter().enumerate() {
                self.glyph(*kind, gx + k as f32 * gw + 1.0, ty + 4.0, gw - 2.0, ch - 8.0);
            }
            self.setc(false);
        }
        clicked
    }

    /// The SATURATE tab (pass 5): the transfer view (or the draw view) on the left, two control columns on the right, 8 rows:
    /// SHAPE | STAGE, DRIVE | ASYM + PHASE, BIAS and the wrap modes across both, HPF + LPF | SAT MIX. The tab's square switches
    /// the saturator; the section dims while it is off.
    fn sat_panel(&mut self) {
        let (rx, cw, c2) = (colx(2), KW, colx(3));
        let row = |k: f32| TY + k * ROW_P;
        let vh = BOT - TY;
        let on = self.sget(self.sl(S_SAT_ON)) > 0.5;
        let prev = self.kit.dk;
        self.set_dk(prev * if on { 1.0 } else { 0.4 });
        let shape = self.ival(self.sl(S_SHAPE)).clamp(0, satcomp_dsp::shapers::LAST_SHAPER);
        // DRIVE is stored in percent (100 % = 36 dB); the transfer view takes dB
        let (drv, bias) = (self.sget(self.sl(S_SAT_DRIVE)) * 0.36, self.sget(self.sl(S_BIAS)));
        let curve = self.env.params.curve_snapshot(self.eb as usize);
        if self.curve_edit {
            self.curve_panel(X0, TY, SATW, vh);
        } else {
            let pk = if on { (self.sat_pk[self.eb as usize] * 10f32.powf(self.sget(self.sl(S_GAIN)) / 20.0)).min(1.0) } else { 0.0 };
            self.shaper_view(shape, &curve, drv, bias, pk, X0, TY, SATW, vh);
        }
        // pencil (top right of the view): opens the draw view in its place; it picks the Custom shaper so edits are heard
        let (pbx, pby) = (X0 + SATW - 19.0, TY + 3.0);
        if self.hit(pbx, pby, 16.0, 16.0) && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.curve_edit = !self.curve_edit;
            self.edit_seen = false;
            if self.curve_edit {
                let sl = self.sl(S_SHAPE);
                self.click_set(sl, CUSTOM as f32);
                // symmetry is the default tool, unless the stored curve is lopsided: opening must not alter it
                self.sym_mode = curve.is_odd();
                self.even = false;
            }
            self.kit.press = false;
        }
        self.tool_btn(pbx, pby, if self.curve_edit { 3 } else { 0 }, false);
        self.help_area(if self.curve_edit { "draw" } else { "plot" }, X0, TY, SATW, vh);
        self.help_area("draw", pbx, pby, 16.0, 16.0);
        self.combo_ord(self.sl(S_SHAPE), rx, row(0.0), cw, ROW_P + ROW_H, "SHAPE", &SHAPER_NAMES, &satcomp_dsp::shapers::MENU_ORDER);
        self.combo(self.sl(S_STAGE), c2, row(0.0), cw, ROW_P + ROW_H, "STAGE", &STAGE_NAMES);
        self.cell(self.sl(S_SAT_DRIVE), rx, row(2.0), cw, ROW_P + ROW_H, "DRIVE");
        // ASYM works on the stage blocks, not inside the filter loop: dimmed (and inert) on LOOP (a family without a loop runs
        // LOOP as POST, where ASYM works)
        let in_loop = self.ival(self.sl(S_STAGE)) == 2 && self.family().has_loop();
        let dk_a = self.kit.dk;
        if in_loop {
            self.set_dk(dk_a * 0.4);
        }
        self.cell1(self.sl(S_SAT_ASYM), c2, row(2.0), cw, ROW_H, "ASYM");
        self.set_dk(dk_a);
        self.cell1(self.sl(S_ROT), c2, row(3.0), cw, ROW_H, "PHASE");
        self.cell1(self.sl(S_BIAS), rx, row(4.0), 2.0 * cw + 4.0, ROW_H, "BIAS");
        // wrap: off / mirror / repeat (the periodic shapers wrap themselves: dimmed there)
        let wraps = satcomp_dsp::shapers::tile_applies(shape);
        if !wraps {
            self.set_dk(dk_a * 0.4);
        }
        let tile = self.ival(self.sl(S_TILE)).clamp(0, 2) as usize;
        let tiles: [&[u8]; 3] = [&[20], &[21], &[22]];
        if let Some(i) = self.glyph_group(rx, row(5.0), 2.0 * cw + 4.0, ROW_H, 3, &tiles, Some(tile)) {
            self.click_set(self.sl(S_TILE), i as f32);
        }
        self.help_area("wrap", rx, row(5.0), 2.0 * cw + 4.0, ROW_H);
        self.set_dk(dk_a);
        self.cell1(self.sl(S_SAT_HP), rx, row(6.0), cw, ROW_H, "HP");
        self.cell1(self.sl(S_SAT_LP), rx, row(7.0), cw, ROW_H, "LP");
        self.cell_mix(self.sl(S_SAT_MIX), c2, row(6.0), cw, ROW_P + ROW_H, "SAT MIX");
        self.set_dk(prev);
    }

    /// The tab row: SATURATE | MODULATE | COLOR. Each tab's label shows it, its square switches that module of the edited scene
    /// (filled = on, outline = off; MODULATE: outline = on with no modulator running, X = all modulators bypassed).
    fn tab_row(&mut self) {
        let tw = ((LW + 2.0) / 3.0).floor();
        for (i, name) in TAB_NAMES.iter().enumerate() {
            let x = X0 + i as f32 * (tw - 1.0);
            let w = if i == 2 { X0 + LW - x } else { tw };
            let sw = [S_SAT_ON, S_MOD_ON, S_FX_ON][i];
            let n = self.sl(sw);
            self.sq_tog(n, x + 6.0, SY + 6.0, 8.0);
            if self.btn_sel(x, SY, w, ROW_H, name, (self.tab == i) as u8) {
                self.tab = i;
            }
            let hv = self.hit(x, SY, w, ROW_H);
            let v = self.sget(n) > 0.5;
            let (filled, byp) = match i {
                1 => (v && self.sget(self.sl(S_LFO_ON)) > 0.5, !v),
                _ => (v, false),
            };
            self.sqind(x + 6.0, SY + 6.0, 8.0, filled, self.tab == i || hv, byp);
            self.help_area(["tab_sat", "tab_mod", "tab_color"][i], x, SY, w, ROW_H);
        }
    }

    /// The COLOR tab (pass 5): SatDiff's colour FX per scene. Column 0: the type and PRE-FILT / POST-FILT; columns 1-3: the view
    /// over four rows; under it six full cells for the type's parameter space (column-major, an X where the type has fewer),
    /// HP / LP and COLOR MIX in column 3. The tab's square switches it; the section dims while it is off.
    fn color_panel(&mut self) {
        let row = |k: f32| TY + k * ROW_P;
        let tall = ROW_P + ROW_H;
        let on = self.sget(self.sl(S_FX_ON)) > 0.5;
        let prev = self.kit.dk;
        self.set_dk(prev * if on { 1.0 } else { 0.4 });
        let ty = self.ival(self.sl(S_FX_TYPE)).clamp(0, 4);
        self.combo(self.sl(S_FX_TYPE), colx(0), row(0.0), KW, tall, "COLOR FX", &FX_NAMES);
        let pos = self.ival(self.sl(S_FX_POS)).clamp(0, 1);
        for (i, l) in ["PRE-FILT", "POST-FILT"].iter().enumerate() {
            if self.btn_sel(colx(0), row(2.0 + i as f32), KW, ROW_H, l, (pos == i as i32) as u8) {
                self.click_set(self.sl(S_FX_POS), i as f32);
            }
        }
        self.help_area("fx_pos", colx(0), row(2.0), KW, tall);
        let (vx, vw) = (colx(1), X0 + LW - colx(1));
        self.fx_view(ty, on, vx, row(0.0), vw, row(4.0) - 3.0 - row(0.0));
        self.help_area("fx_view", vx, row(0.0), vw, row(4.0) - 3.0 - row(0.0));
        // the type's parameter space: SatDiff's cells, flattened (its dual cells become two)
        let cells: &[(usize, &str)] = match ty {
            1 => &[(S_FX_FREQ, "FREQ"), (S_FX_RATE, "RATE"), (S_FX_DEPTH, "DEPTH"), (S_FX_STAGES, "STAGES"), (S_FX_FB, "FDBK"), (S_FX_SPREAD, "WIDTH")],
            2 => &[(S_FX_DELAY, "DLY"), (S_FX_RATE, "RATE"), (S_FX_DEPTH, "DEPTH"), (S_FX_FB, "FDBK"), (S_FX_SPREAD, "WIDTH")],
            3 => &[(S_FX_FREQ, "FREQ"), (S_FX_SHAPE, "SHAPE"), (S_FX_DEPTH, "AMOUNT")],
            4 => &[(S_FX_SHIFT, "SHIFT"), (S_FX_DELAY, "DLY"), (S_FX_FB, "FDBK"), (S_FX_SPREAD, "WIDTH")],
            _ => &[(S_FX_FREQ, "FREQ"), (S_FX_Q, "Q"), (S_FX_STAGES, "STAGES"), (S_FX_SPREAD, "SPREAD")],
        };
        for k in 0..6usize {
            let (c, r) = (k / 2, 4.0 + 2.0 * (k % 2) as f32);
            let (x, y) = (colx(c), row(r));
            match cells.get(k) {
                Some(&(n, l)) if n == S_FX_SHAPE => {
                    self.combo(self.sl(n), x, y, KW, tall, l, &FX_SHAPE_NAMES);
                    self.help_area(&format!("fx:{ty}:{l}"), x, y, KW, tall);
                }
                Some(&(n, l)) => {
                    self.cell(self.sl(n), x, y, KW, tall, l);
                    self.help_area(&format!("fx:{ty}:{l}"), x, y, KW, tall);
                }
                // an unused slot; a column with both slots unused is one tall X
                None if k % 2 == 0 && cells.get(k + 1).is_none() => self.blank_cell(x, y, KW, row(8.0) - 3.0 - y),
                None if k % 2 == 1 && cells.get(k - 1).is_none() => {}
                None => self.blank_cell(x, y, KW, tall),
            }
        }
        self.cell1(self.sl(S_FX_HP), colx(3), row(4.0), KW, ROW_H, "HP");
        self.cell1(self.sl(S_FX_LP), colx(3), row(5.0), KW, ROW_H, "LP");
        self.cell_mix(self.sl(S_FX_MIX), colx(3), row(6.0), KW, tall, "COLOR MIX");
        self.set_dk(prev);
    }

    /// The colour view (SatDiff's): the colour output's mid (UI colour) and side (accent) spectra, translucent, behind the type's
    /// curve. DIFFUSOR: the group delay of the stage cascade, a tick per stage centre, a dot at FREQ. PHASER: dry + wet at the
    /// centre of the sweep, the sweep range along the bottom. FLANGER: the comb at the centre delay. RINGMOD: the carrier as it
    /// modulates. FREQ SHIFT: a harmonic comb and its shifted copies.
    fn fx_view(&mut self, ty: i32, on: bool, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        sh.fx_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        sh.fx_sc.store(self.eb as u64, Ordering::Relaxed);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let sr = sh.sample_rate.load(Ordering::Relaxed).max(8000.0);
        let cols = (w - 2.0) as usize;
        let prev = self.kit.dk;
        let now = self.kit.now;
        let (dm, ds) = {
            let st = &mut *self.s;
            let (tm, ts) = (&sh.tap_fx_m, &sh.tap_fx_s);
            st.spec_fx.update(now, tm.w.load(Ordering::Acquire), |i| tm.get(i));
            st.spec_fx_s.update(now, ts.w.load(Ordering::Acquire), |i| ts.get(i));
            (st.spec_fx.columns(cols, sr), st.spec_fx_s.columns(cols, sr))
        };
        for (db, accent) in [(dm, false), (ds, true)] {
            self.set_dk(prev * 0.3);
            self.setc(accent);
            for (i, v) in db.iter().enumerate() {
                let bar = (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 3.0)).floor();
                if bar > 0.0 {
                    self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - bar, 1.0, bar);
                }
            }
        }
        self.set_dk(prev * if on { 1.0 } else { 0.5 });
        self.setc(false);
        let srd = sr as f64;
        let g = |s: &Self, n: usize| s.sget(s.sl(n)) as f64;
        let mix = (g(self, S_FX_MIX) * 0.01).clamp(0.0, 1.0);
        let amp = h - 9.0;
        let fcol = |i: usize| 20.0 * (i as f64 / cols as f64 * 6.9077553).exp();
        let xi = |f: f64| (((f.max(20.0) / 20.0).ln() / 6.9077553 * cols as f64) as f32).clamp(0.0, cols as f32 - 1.0);
        let mut vals: Vec<f64> = Vec::with_capacity(cols);
        match ty {
            0 => {
                let (f0, q) = (g(self, S_FX_FREQ), g(self, S_FX_Q).clamp(0.3, 8.0));
                let (pct, spread) = (g(self, S_FX_STAGES), g(self, S_FX_SPREAD));
                let n = satdiff_dsp::diffuse::stages_from_pct(pct) as usize;
                let stage_gd = |fc: f64, om: f64| -> f64 {
                    let w0 = 2.0 * std::f64::consts::PI * fc / srd;
                    let alpha = w0.sin() / (2.0 * q);
                    let a0 = 1.0 + alpha;
                    let (a1, a2) = (-2.0 * w0.cos() / a0, (1.0 - alpha) / a0);
                    let phase = |om: f64| -> f64 {
                        let (c1, s1, c2, s2) = (om.cos(), om.sin(), (2.0 * om).cos(), (2.0 * om).sin());
                        let (nr, ni) = (a2 + a1 * c1 + c2, -(a1 * s1 + s2));
                        let (dr, di) = (1.0 + a1 * c1 + a2 * c2, -(a1 * s1 + a2 * s2));
                        ni.atan2(nr) - di.atan2(dr)
                    };
                    let d = om * 0.002;
                    let mut dp = phase(om + d) - phase(om - d);
                    while dp > std::f64::consts::PI {
                        dp -= 2.0 * std::f64::consts::PI;
                    }
                    while dp < -std::f64::consts::PI {
                        dp += 2.0 * std::f64::consts::PI;
                    }
                    (-dp / (2.0 * d)).max(0.0)
                };
                let centres: Vec<f64> = (0..n).map(|k| satdiff_dsp::diffuse::stage_freq(f0, spread, k, n)).collect();
                let stacked = spread < 0.01 || n == 1;
                for i in 0..cols {
                    let om = 2.0 * std::f64::consts::PI * fcol(i) / srd;
                    vals.push(if stacked { stage_gd(centres[0], om) * n as f64 } else { centres.iter().map(|&fc| stage_gd(fc, om)).sum() });
                }
                let top = vals.iter().cloned().fold(1.0, f64::max);
                vals.iter_mut().for_each(|v| *v /= top);
                for fc in &centres {
                    self.cv.fill(x + 1.0 + xi(*fc).floor(), y + h - 3.0, 1.0, 2.0);
                    if stacked {
                        break;
                    }
                }
                let fi = (xi(f0) as usize).min(cols - 1);
                let my = y + h - 4.0 - (amp * vals[fi] as f32).floor();
                self.setc(on);
                self.cv.fill(x + 1.0 + fi as f32 - 1.0, my - 1.0, 3.0, 3.0);
                self.setc(false);
            }
            1 => {
                let n = satdiff_dsp::color::phaser_stages(satdiff_dsp::diffuse::stages_from_pct(g(self, S_FX_STAGES)));
                let (fc, depth) = (g(self, S_FX_FREQ), g(self, S_FX_DEPTH) * 0.01 * 4.0);
                for i in 0..cols {
                    let ph = -(n as f64) * 2.0 * (fcol(i) / fc).atan();
                    let (re, im) = ((1.0 - mix) + mix * ph.cos(), mix * ph.sin());
                    vals.push((re * re + im * im).sqrt());
                }
                let (lo, hi) = (xi(fc / 2f64.powf(depth)), xi(fc * 2f64.powf(depth)));
                self.cv.fill(x + 1.0 + lo, y + h - 3.0, (hi - lo).max(1.0), 2.0);
            }
            2 => {
                let tau = g(self, S_FX_DELAY) * 0.001;
                let fb = (g(self, S_FX_FB) * 0.01).clamp(-0.95, 0.95);
                for i in 0..cols {
                    let w = std::f64::consts::TAU * fcol(i) * tau;
                    let (dr, di) = (1.0 - fb * w.cos(), fb * w.sin());
                    let den = dr * dr + di * di;
                    let (wr, wi) = ((w.cos() * dr + (-w.sin()) * di) / den, ((-w.sin()) * dr - w.cos() * di) / den);
                    let (re, im) = ((1.0 - mix) + mix * wr, mix * wi);
                    vals.push((re * re + im * im).sqrt());
                }
                let top = vals.iter().cloned().fold(1.0, f64::max);
                vals.iter_mut().for_each(|v| *v /= top);
            }
            4 => {
                let (shift, fb) = (g(self, S_FX_SHIFT), (g(self, S_FX_FB) * 0.01).abs());
                let fill = |s: &mut Self, f: f64, a: f64| {
                    if f >= 20.0 && f < 20000.0 && a > 0.02 {
                        let bar = (amp as f64 * a.clamp(0.0, 1.0)).floor() as f32;
                        s.cv.plot(x + 1.0 + xi(f).floor(), y + h - 4.0 - bar, 1.0, bar.max(1.0));
                    }
                };
                for k in 1..=8 {
                    let f = 300.0 * k as f64;
                    self.set_dk(prev * if on { 0.35 } else { 0.2 });
                    fill(self, f, (1.0 - mix).max(0.25));
                    self.set_dk(prev * if on { 1.0 } else { 0.5 });
                    for n in 0..4 {
                        fill(self, f + shift * (n + 1) as f64, mix * fb.powi(n));
                    }
                }
            }
            _ => {
                let (shape, a) = (self.ival(self.sl(S_FX_SHAPE)), (g(self, S_FX_DEPTH) * 0.01).clamp(0.0, 1.0));
                for i in 0..cols {
                    let p = (i as f64 / cols as f64 * 1.5).rem_euclid(1.0);
                    let c = match shape {
                        1 => 4.0 * (p - 0.5).abs() - 1.0,
                        2 => {
                            if p < 0.5 {
                                1.0
                            } else {
                                -1.0
                            }
                        }
                        3 => 2.0 * p - 1.0,
                        _ => (std::f64::consts::TAU * p).sin(),
                    };
                    vals.push(0.5 + 0.5 * ((1.0 - a) + a * c).clamp(-1.0, 1.0));
                }
            }
        }
        let mut last: Option<(f32, f32)> = None;
        for (i, v) in vals.iter().enumerate() {
            let (px, py) = (x + 1.0 + i as f32, y + h - 4.0 - (amp * v.clamp(0.0, 1.0) as f32).floor());
            if let Some((lx, ly)) = last {
                self.cv.line(lx, ly, px, py);
            }
            last = Some((px, py));
        }
        self.set_dk(prev);
        self.setc(false);
    }

    // ------------------------------------------------------------------ EQ (SatComp's two stages, global)
    /// First slot of EQ stage `st` (0 pre, 1 post): band b = +4b (type, freq, gain, q), tilt +12, pivot +13, out gain +14.
    fn eq_base(st: usize) -> usize {
        if st == 0 {
            S_PRE_B1_TYPE
        } else {
            S_POST_B1_TYPE
        }
    }

    /// (pre, post) stage active: a band doing something, the tilt, or the out gain.
    fn eq_active(&self) -> (bool, bool) {
        let p = self.snapshot();
        let act = |st: usize| {
            let e = &p.eq[st];
            (0..3).any(|b| decode_band(e, b).on) || decode_tilt(e).0 != 0.0 || e.out_gain.clamp(-12.0, 12.0) != 0.0
        };
        (act(0), act(1))
    }

    /// The EQ stage glyphs (SatXComp's): 0 HPF, 1 LPF, 2 low shelf, 3 high shelf, else bell; centred on (cx, cy).
    fn eq_glyph(&mut self, kind: u8, cx: f32, cy: f32) {
        let gk = 0.75;
        let (gx0, gy0) = (cx - 9.0 * gk, cy - 5.5 * gk);
        let segs: &[(f32, f32, f32, f32)] = match kind {
            0 => &[(0.85, 8.0, 5.23, 1.0), (5.23, 1.0, 18.85, 1.0)],
            1 => &[(0.0, 1.0, 13.6, 1.0), (13.6, 1.0, 18.0, 8.0)],
            2 => &[(0.0, 1.0, 6.88, 1.0), (6.88, 1.0, 11.5, 9.0), (11.5, 9.0, 18.0, 9.0)],
            3 => &[(0.0, 9.0, 6.5, 9.0), (6.5, 9.0, 11.1, 1.0), (11.1, 1.0, 18.0, 1.0)],
            _ => &[(0.0, 10.45, 5.69, 10.45), (5.69, 10.45, 9.27, 2.45), (9.27, 2.45, 12.84, 10.45), (12.84, 10.45, 18.0, 10.45)],
        };
        for &(ax, ay, bx, by) in segs {
            self.cv.line(gx0 + ax * gk, gy0 + ay * gk, gx0 + bx * gk, gy0 + by * gk);
        }
    }

    /// A band's type picker: three glyph tiles in one box (SatComp's choices per band), the picked one filled.
    fn eq_type(&mut self, n: usize, b: usize, x: f32, y: f32, w: f32, h: f32) {
        let sel = ui_idx(b, self.sget(n) as f64);
        let def = if b == 1 { 2 } else { 1 };
        self.help_slot(n, x, y, w, h);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        for i in 0..3usize {
            let tx = (x + w * i as f32 / 3.0).floor();
            let tw = (x + w * (i + 1) as f32 / 3.0).floor() - tx;
            let hv = self.hit(tx, y, tw, h);
            if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                self.click_set(n, ((i + 3 - def) % 3) as f32);
                self.kit.press = false;
            }
            self.setc(false);
            if i == sel || hv {
                self.cv.fill(tx + 1.0, y + 1.0, tw - 2.0, h - 2.0);
                self.cv.setbg();
            }
            self.eq_glyph(kind_of(b, i), tx + tw * 0.5, y + h * 0.5);
            self.setc(false);
        }
    }

    /// The EQ rows (they replace the filter rows in EQ view): per band its type, Q, FREQ, GAIN; PIVOT, TILT and OUT GAIN in the
    /// fourth column. The stage's rows dim while it (or the module) is bypassed.
    fn eq_rows(&mut self) {
        let st = self.eqv;
        let base = Self::eq_base(st);
        let kw = KW;
        let row = |k: f32| KY + k * ROW_P;
        let byp = self.sget(S_EQ_MODULE_BYPASS) > 0.5 || self.sget(if st == 0 { S_EQ_PRE_BYPASS } else { S_EQ_POST_BYPASS }) > 0.5;
        let prev = self.kit.dk;
        self.set_dk(prev * if byp { 0.5 } else { 1.0 });
        let p = self.snapshot();
        for b in 0..3usize {
            let n = base + b * 4;
            let x = colx(b);
            self.eq_type(n, b, x, row(0.0), kw, ROW_H);
            self.cell1(n + 3, x, row(1.0), kw, ROW_H, "Q");
            self.cell1(n + 1, x, row(2.0), kw, ROW_H, "FREQ");
            if decode_band(&p.eq[st], b).kind <= 1 {
                self.dead_cell(x, row(3.0), kw, ROW_H, "GAIN", "---");
            } else {
                self.cell1(n + 2, x, row(3.0), kw, ROW_H, "GAIN");
            }
        }
        let x = colx(3);
        self.cell1(base + 13, x, row(0.0), kw, ROW_H, "PIVOT");
        self.cell1(base + 12, x, row(1.0), kw, ROW_H, "TILT");
        self.cell_o(base + 14, x, row(2.0), kw, ROW_P + ROW_H, "OUT GAIN");
        self.set_dk(prev);
    }

    /// EQ view (SatComp's gestures): the spectrum behind, the stage's response, the three band nodes; the bottom strip picks
    /// the stage (PRE-FILTER | POST-FILTER, each with its bypass square).
    /// [Drag node] freq (+ gain on shelf / bell), [Wheel] Q, [Drag a bracket of the last band clicked] Q, [Drag the dashed
    /// line] pivot, [Drag empty space sideways] tilt, [Double-click] resets the band / pivot / tilt.
    fn draw_eq(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let st = self.eqv;
        let base = Self::eq_base(st);
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        let (x0, pw) = (x + 1.0, w - 2.0);
        let (ey0, eph) = (y + 1.0, h - 14.0);
        let gy = move |g: f32| ey0 + (eph - 2.0) * 0.5 * (1.0 - g / 18.0);
        let yg = move |py: f32| (1.0 - (py - ey0) / ((eph - 2.0) * 0.5)) * 18.0;
        let fx = move |f: f32| freq_to_x(f, x0, pw);
        let xf = move |px: f32| x_to_freq(px, x0, pw);
        let qd = |k: &Kit, n: usize, v: f32| {
            let (qmin, qmax) = (k.meta[n].min, k.meta[n].max);
            EQ_QB_MIN + EQ_QB_SPAN * ((qmax / v.clamp(qmin, qmax)).ln() / (qmax / qmin).ln())
        };
        // the stage as the engine sees it (decoded), for the nodes and the curve
        let prep = |g: &Self| {
            let e = g.snapshot().eq[st];
            let mut nodes = [(0.0f32, 0.0f32, 0u8); 3];
            let mut filt = [([0.0f64; 5], false); 5];
            for b in 0..3 {
                let d = decode_band(&e, b);
                filt[b] = (eq_coef(d.kind, d.freq, d.gain, d.q, sr), d.on);
                nodes[b] = (fx(d.freq as f32), if d.kind <= 1 { gy(0.0) } else { gy(d.gain as f32) }, d.kind);
            }
            let (t, pv) = decode_tilt(&e);
            filt[3] = (eq_coef(2, pv, -t * 0.5, 0.4, sr), t != 0.0);
            filt[4] = (eq_coef(3, pv, t * 0.5, 0.4, sr), t != 0.0);
            (nodes, filt, t as f32, pv as f32)
        };
        let (nodes, _, _, pv) = prep(self);
        let hv = self.hit(x, y, w, eph) && self.menu.is_none();
        let (mx, my) = (self.kit.mx, self.kit.my);
        let mut best: Option<usize> = None;
        let mut bd = 80.0;
        for (b, nd) in nodes.iter().enumerate() {
            let d2 = (mx - nd.0).powi(2) + (my - nd.1).powi(2);
            if d2 < bd {
                bd = d2;
                best = Some(b);
            }
        }
        let pvx = fx(pv);
        // Q brackets of the band clicked last: drag one sideways, closed = max Q, open = min Q
        let sel = self.eq_sel[st];
        if hv && sel >= 0 && self.kit.press && self.kit.act == 0 {
            let b = sel as usize;
            let nq = base + b * 4 + 3;
            let d = qd(&self.kit, nq, self.sget(nq));
            let vis = |bx: f32| bx >= x + 1.0 && bx <= x + w - 2.0;
            let (nx, ny, _) = nodes[b];
            let on_node = (0..3).any(|k| k != b && (mx - nodes[k].0).abs() <= 4.5 && (my - nodes[k].1).abs() <= 4.5);
            if !on_node && (my - ny).abs() <= 8.0 && [nx - d, nx + d].iter().any(|&bx| vis(bx) && (mx - bx).abs() <= 3.0) {
                self.kit.act = ACT_EQ_Q;
                self.eq_touch = [nq, 0];
                self.kit.press = false;
            }
        }
        if self.kit.act == ACT_EQ_Q && self.kit.down && sel >= 0 {
            let nq = base + sel as usize * 4 + 3;
            let (qmin, qmax) = (self.kit.meta[nq].min, self.kit.meta[nq].max);
            let t = ((mx - nodes[sel as usize].0).abs() - EQ_QB_MIN) / EQ_QB_SPAN;
            self.setv(nq, qmax * (qmin / qmax).powf(t.clamp(0.0, 1.0)));
        }
        if hv && self.kit.wheel != 0 {
            if let Some(b) = best {
                self.wheel_adj(base + b * 4 + 3);
            }
        }
        if hv && self.kit.press && self.kit.act == 0 {
            if let Some(b) = best {
                let n = base + b * 4;
                self.eq_sel[st] = b as i32;
                if self.dbl(9400 + (st * 3 + b) as i32) {
                    let d = self.kit.meta[n + 1].def;
                    self.click_set(n + 1, d);
                    self.click_set(n + 2, 0.0);
                } else {
                    self.kit.act = ACT_EQ_NODE + b as i32;
                    self.eq_touch = [n + 1, if nodes[b].2 > 1 { n + 2 } else { 0 }];
                    self.eq_gd = (nodes[b].0 - mx, nodes[b].1 - my);
                }
            } else if (mx - pvx).abs() <= 3.0 {
                if self.dbl(9410) {
                    let d = self.kit.meta[base + 13].def;
                    self.click_set(base + 13, d);
                } else {
                    self.kit.act = ACT_EQ_PIVOT;
                    self.eq_touch = [base + 13, 0];
                    self.eq_gd = (pvx - mx, 0.0);
                }
            } else if self.dbl(9411) {
                self.click_set(base + 12, 0.0);
            } else {
                self.kit.act = ACT_EQ_TILT;
                self.eq_touch = [base + 12, 0];
                self.eq_tacc = self.sget(base + 12);
                self.eq_tlast = mx;
            }
            self.kit.press = false;
        }
        let act = self.kit.act;
        if (ACT_EQ_NODE..ACT_EQ_NODE + 3).contains(&act) && self.kit.down {
            let b = (act - ACT_EQ_NODE) as usize;
            let n = base + b * 4;
            self.setv(n + 1, xf(mx + self.eq_gd.0));
            if nodes[b].2 > 1 {
                self.setv(n + 2, yg(my + self.eq_gd.1));
            }
        }
        if act == ACT_EQ_PIVOT && self.kit.down {
            self.setv(base + 13, xf(mx + self.eq_gd.0));
        }
        if act == ACT_EQ_TILT && self.kit.down {
            self.eq_tacc += (mx - self.eq_tlast) * (24.0 / pw) * if self.kit.shift { 0.15 } else { 1.0 };
            self.eq_tlast = mx;
            self.eq_tacc = self.eq_tacc.clamp(-12.0, 12.0);
            let t = self.eq_tacc;
            self.setv(base + 12, t);
        }
        // ---- drawing (after the edits, so the frame shows them)
        let (nodes, filt, tilt, pv) = prep(self);
        let pvx = fx(pv);
        self.draw_spectrum(x, y, w, eph);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + 1.0, gy(0.0).floor(), w - 2.0, 1.0);
        for i in 0..((eph - 2.0) / 3.0).floor() as i32 {
            self.cv.fill(pvx.floor(), ey0 + i as f32 * 3.0, 1.0, if self.kit.act == ACT_EQ_PIVOT { 3.0 } else { 2.0 });
        }
        let n = (pw / 2.0).floor() as i32;
        let (mut lx, mut ly) = (0.0, 0.0);
        for i in 0..=n {
            let px = x0 + i as f32 * (pw - 1.0) / n as f32;
            let f = xf(px) as f64;
            let wk = 2.0 * std::f64::consts::PI * f.min(sr * 0.49) / sr;
            let db: f64 = filt.iter().filter(|c| c.1).map(|c| mag_db(&c.0, wk)).sum();
            let py = gy((db as f32).clamp(-18.0, 18.0));
            if i > 0 {
                self.cv.line(lx, ly, px, py);
            }
            lx = px;
            ly = py;
        }
        for (b, nd) in nodes.iter().enumerate() {
            self.cv.setbg();
            self.cv.fill(nd.0 - 4.0, nd.1 - 4.0, 9.0, 9.0);
            self.setc(false);
            self.cv.fill(nd.0 - 3.0, nd.1 - 3.0, 7.0, 7.0);
            if self.kit.act == ACT_EQ_NODE + b as i32 {
                self.setc(true);
                self.cv.fill(nd.0 - 1.0, nd.1 - 1.0, 3.0, 3.0);
            }
        }
        let sel = self.eq_sel[st];
        if sel >= 0 {
            // a bracket outside the plot is not drawn (nor grabbable)
            let b = sel as usize;
            let nq = base + b * 4 + 3;
            let d = qd(&self.kit, nq, self.sget(nq));
            let (px, py) = (nodes[b].0, nodes[b].1.floor());
            let (top, bot) = ((py - 7.0).max(y + 1.0), (py + 8.0).min(ey0 + eph - 2.0));
            self.setc(self.kit.act == ACT_EQ_Q);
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
                if py + 8.0 <= ey0 + eph - 2.0 {
                    self.cv.fill(tx, bot - 1.0, tw, 1.0);
                }
            }
        }
        self.setc(false);
        self.cv.set_font(1);
        let s = if tilt.abs() < 0.05 { "TILT 0.0dB".to_string() } else { format!("TILT {:+.1}dB", tilt) };
        self.cv.text_n(x + 3.0, y + 2.0, &s);
        // ---- stage tabs: the label picks the stage, the square bypasses it
        let sw = (w / 2.0).floor();
        let ey = y + eph;
        self.sq_tog(S_EQ_PRE_BYPASS, x + 6.0, ey + 3.0, 8.0);
        self.sq_tog(S_EQ_POST_BYPASS, x + sw + 6.0, ey + 3.0, 8.0);
        if self.btn_sel(x, ey, sw, 14.0, "PRE-FILTER", (st == 0) as u8) {
            self.eqv = 0;
        }
        if self.btn_sel(x + sw, ey, w - sw, 14.0, "POST-FILTER", (st == 1) as u8) {
            self.eqv = 1;
        }
        let (a0, a1) = self.eq_active();
        let (p0, p1) = (self.sget(S_EQ_PRE_BYPASS) > 0.5, self.sget(S_EQ_POST_BYPASS) > 0.5);
        let (h0, h1) = (self.hit(x, ey, sw, 14.0), self.hit(x + sw, ey, w - sw, 14.0));
        let eqv = self.eqv;
        self.sqind(x + 6.0, ey + 3.0, 8.0, a0, eqv == 0 || h0, p0);
        self.sqind(x + sw + 6.0, ey + 3.0, 8.0, a1, eqv == 1 || h1, p1);
        self.help_area("eq_stage", x, ey, w, 14.0);
    }

    // ------------------------------------------------------------------ filter rows (knobs, shape group, family cells)
    fn filter_rows(&mut self) {
        let fam = self.ival(self.sl(S_FAMILY)).clamp(0, 12);
        let famf = self.family();
        let (mlabel, plabels) = FAMILY_CELLS[fam as usize];
        let kw = KW;
        self.cell(self.sl(S_CUTOFF), colx(0), KY, kw, KH, "CUTOFF");
        self.cell(self.sl(S_RES), colx(1), KY, kw, KH, "RES");
        self.cell(self.sl(S_GAIN), colx(2), KY, kw, KH, "GAIN");
        // fourth slot: SLOPE where the family has one (a crossed cell for K35, which is fixed), else the first family cell
        let mut slot4_p: Option<usize> = None;
        if fam <= 5 {
            if famf == Family::K35 {
                self.blank_cell(colx(3), KY, kw, KH);
            } else {
                let n = max_slope(famf) + 1;
                self.combo(self.sl(S_SLOPE), colx(3), KY, kw, KH, "SLOPE", &SLOPE_NAMES[..n]);
            }
        } else if let Some(i) = plabels.iter().position(|l| !l.is_empty()) {
            self.cell([self.sl(S_P1), self.sl(S_P2), self.sl(S_P3)][i], colx(3), KY, kw, KH, plabels[i]);
            self.help_fam(fam, plabels[i], colx(3), KY, kw, KH);
            slot4_p = Some(i);
        } else {
            self.blank_cell(colx(3), KY, kw, KH);
        }
        // row 3: the shape group (the mode slider with its shortcuts) fills the width the family cells leave; the mode class
        // dropdown is gone (NOTCH is not reachable from the editor)
        let mut extras: Vec<Option<usize>> = Vec::new(); // None = FB TAP, Some(i) = p(i + 1)
        if fam == 0 {
            extras.push(None);
        }
        for i in 0..3 {
            if !plabels[i].is_empty() && slot4_p != Some(i) {
                extras.push(Some(i));
            }
        }
        if fam == 12 {
            // TANK: HPF (the mode slider) | LPF | DIFFUSION | WIDTH
            extras = vec![Some(3), Some(1), Some(2)];
        }
        let btns = mode_buttons(fam);
        let has_mode = !mlabel.is_empty();
        let ncols = if has_mode && btns.is_empty() { 1 } else { 4 - extras.len() };
        let shw = ncols as f32 * kw + (ncols as f32 - 1.0) * 4.0;
        if has_mode {
            if btns.is_empty() {
                // a plain mode slider (ALLPASS stages, TANK low cut): one cell on the left
                self.cell(self.sl(S_MODE), X0, R3Y, kw, R3H, mlabel);
                self.help_fam(fam, "mode", X0, R3Y, kw, R3H);
            } else {
                self.cell1(self.sl(S_MODE), X0, R3Y, shw, ROW_H, mlabel);
                let n = btns.len();
                let bw = ((shw + (n as f32 - 1.0)) / n as f32).floor();
                let m = self.sget(self.sl(S_MODE));
                let lit = if fam <= 3 { btns.iter().position(|(_, v, _)| (m - v).abs() < 2.0) } else { btns.iter().enumerate().min_by(|a, b| (m - a.1 .1).abs().total_cmp(&(m - b.1 .1).abs())).map(|(i, _)| i) };
                if btns.iter().all(|b| !b.2.is_empty()) {
                    // the shape glyphs (LP BP HP, dual pairs, triple sets): one borderless group
                    let kinds: Vec<Vec<u8>> = btns.iter().map(|b| b.2.chars().map(|c| match c { 'L' => 0, 'B' => 1, _ => 2 }).collect()).collect();
                    let tiles: Vec<&[u8]> = kinds.iter().map(|k| k.as_slice()).collect();
                    if let Some(i) = self.glyph_group(X0, R3Y + ROW_P, shw, ROW_H, n, &tiles, lit) {
                        self.click_set(self.sl(S_MODE), btns[i].1);
                    }
                } else {
                    for (i, (l, v, _)) in btns.iter().enumerate() {
                        let bx = X0 + i as f32 * (bw - 1.0);
                        let w = if i + 1 == n { shw - i as f32 * (bw - 1.0) } else { bw };
                        if self.btn_sel(bx, R3Y + ROW_P, w, ROW_H, l, (lit == Some(i)) as u8) {
                            self.click_set(self.sl(S_MODE), *v);
                        }
                    }
                }
                self.help_fam(fam, "mode", X0, R3Y, shw, ROW_P + ROW_H);
            }
        } else {
            self.blank_cell(X0, R3Y, kw, R3H);
        }
        // the cells right of the shape group; whatever is left is padded with a crossed cell
        let mut col = if has_mode && btns.is_empty() { 1 } else { 4 - extras.len() };
        for e in &extras {
            let ex = colx(col);
            match e {
                Some(i) => {
                    self.cell([self.sl(S_P1), self.sl(S_P2), self.sl(S_P3), self.sl(S_P4)][*i], ex, R3Y, kw, R3H, plabels[*i]);
                    self.help_fam(fam, plabels[*i], ex, R3Y, kw, R3H);
                }
                None => self.combo(self.sl(S_FBTAP), ex, R3Y, kw, R3H, "FB TAP", &TAP_NAMES),
            }
            col += 1;
        }
        if col < 4 {
            let ex = colx(col);
            self.blank_cell(ex, R3Y, X0 + LW - ex, R3H);
        }
    }

    // ------------------------------------------------------------------ right strip: limiter, meters, MIX, OUT GAIN
    fn strip(&mut self) {
        let sh = self.env.shared;
        let taken = sh.gr.swap(0.0, Ordering::Relaxed);
        self.gr_hold = taken.max(self.gr_hold * 0.96);
        let on = self.sget(S_LIMIT_ON) > 0.5;
        // one group like a dropdown cell (SLOPE beside it): the button on the top half, the readout under it sharing the edge
        let hh = (KH * 0.5).floor();
        if self.btn(SX, LIM_Y, SW, hh, "LIMIT", on as u8) {
            self.click_set(S_LIMIT_ON, if on { 0.0 } else { 1.0 });
        }
        self.setc(false);
        let (gy, gh) = (LIM_Y + hh - 1.0, KH - hh + 1.0);
        self.cv.boxr(SX, gy, SW, gh);
        self.cv.set_font(1);
        let t = if on { format!("-{:.1}", self.gr_hold) } else { "---".into() };
        self.cv.textc_n(SX, gy + ((gh - 8.0) * 0.5).floor(), SW, &t);
        self.help_area("gr_box", SX, gy, SW, gh);
        // SATURATE tab rows: PHASE row 3, BIAS row 4, SAT MIX row 6 (two rows tall)
        let row = |k: f32| TY + k * ROW_P;
        let my = R3Y;
        let mh = row(3.0) + ROW_H - my;
        self.in_vu(SX, my, 29.0, mh);
        self.out_vu(SX + 33.0, my, 29.0, mh);
        self.help_area("meters", SX, my, SW, mh);
        self.cell_mix(S_MIX, SX, row(4.0), SW, ROW_P + ROW_H, "MIX");
        self.cell_o(S_OUT_GAIN, SX, row(6.0), SW, ROW_P + ROW_H, "OUT GAIN");
    }

    /// Dry input level, vertical, hatched (every other row); click the bars to cycle the range, the IN lamp lights for 1 s after
    /// any sample over 0 dBFS.
    fn in_vu(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let (pa, pb) = (sh.ipk[0].swap(0.0, Ordering::Relaxed), sh.ipk[1].swap(0.0, Ordering::Relaxed));
        let now = self.kit.now;
        if pa.max(pb) >= 1.0 {
            self.vu.iclip_t = now;
        }
        let lamp = 18.0;
        let (by, bh) = (y + lamp + 1.0, h - lamp - 1.0);
        if self.hit(x, by, w, bh) && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.vu.ri = (self.vu.ri + 1) % VU_RANGES.len();
            self.kit.press = false;
        }
        for (i, p) in [pa, pb].into_iter().enumerate() {
            self.vu.iv[i] = p.max(self.vu.iv[i] * 0.85);
            if p >= self.vu.ih[i] {
                self.vu.ih[i] = p;
                self.vu.ih_t[i] = now;
            } else if now - self.vu.ih_t[i] > 1.0 {
                self.vu.ih[i] *= 0.9;
            }
        }
        let (rng, labels) = VU_RANGES[self.vu.ri];
        let bw = ((w - 3.0) * 0.5).floor();
        let lvf = |v: f32| ((8.6858896 * v.max(0.0000001).ln() + rng) / rng).clamp(0.0, 1.0);
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for i in 0..2 {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * lvf(self.vu.iv[i])).floor();
            let mut ry = by + bh - 2.0;
            let top = by + bh - 1.0 - fh;
            while ry >= top {
                self.cv.fill(bx, ry, bw, 1.0);
                ry -= 2.0;
            }
            if self.vu.ih[i] > 0.0001 {
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * lvf(self.vu.ih[i])).floor(), bw, 1.0);
            }
        }
        for &db in labels {
            let ty = by + bh - 1.0 - ((bh - 2.0) * ((db as f32 + rng) / rng)).floor();
            self.setc(false);
            self.cv.fill(x + w, ty, 3.0, 1.0);
        }
        let clip = now - self.vu.iclip_t < 1.0;
        self.setc(clip);
        if clip {
            self.cv.fill(x, y, w, lamp);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, lamp);
        }
        self.cv.set_font(1);
        self.cv.textc(x, y + ((lamp - 8.0) * 0.5).floor(), w, "IN");
        self.setc(false);
    }

    /// Stereo output level, vertical, with peak holds and a clip lamp on top (click it to reset the lamp and the PK readout).
    fn out_vu(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let (pa, pb) = (sh.opk[0].swap(0.0, Ordering::Relaxed), sh.opk[1].swap(0.0, Ordering::Relaxed));
        let now = self.kit.now;
        if sh.clip.swap(false, Ordering::Relaxed) {
            self.clip_lat = true;
        }
        self.pk_hold = self.pk_hold.max(pa.max(pb));
        let lamp = 18.0;
        let (by, bh) = (y + lamp + 1.0, h - lamp - 1.0);
        if self.hit(x, y, w, lamp) && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.pk_hold = 0.0;
            self.clip_lat = false;
            self.vu.oh = [0.0; 2];
            self.kit.press = false;
        }
        if self.hit(x, by, w, bh) && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.vu.ri = (self.vu.ri + 1) % VU_RANGES.len();
            self.kit.press = false;
        }
        for (i, p) in [pa, pb].into_iter().enumerate() {
            self.vu.ov[i] = p.max(self.vu.ov[i] * 0.85);
            if p >= self.vu.oh[i] {
                self.vu.oh[i] = p;
                self.vu.oh_t[i] = now;
            } else if now - self.vu.oh_t[i] > 1.0 {
                self.vu.oh[i] *= 0.9;
            }
        }
        let (rng, labels) = VU_RANGES[self.vu.ri];
        let bw = ((w - 3.0) * 0.5).floor();
        let lvf = |v: f32| ((8.6858896 * v.max(0.0000001).ln() + rng) / rng).clamp(0.0, 1.0);
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for i in 0..2 {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * lvf(self.vu.ov[i])).floor();
            if fh > 0.0 {
                self.cv.fill(bx, by + bh - 1.0 - fh, bw, fh);
            }
            if self.vu.oh[i] > 0.0001 {
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * lvf(self.vu.oh[i])).floor(), bw, 1.0);
            }
        }
        self.cv.set_font(1);
        for &db in labels {
            let ty = by + bh - 1.0 - ((bh - 2.0) * ((db as f32 + rng) / rng)).floor();
            self.setc(false);
            self.cv.fill(x + w, ty, 3.0, 1.0);
            self.cv.setbg();
            self.cv.text_n(x + 2.0, (ty - 4.0).min(by + bh - 11.0), &format!("{}", -db));
        }
        let clip = self.clip_lat;
        self.setc(clip);
        if clip {
            self.cv.fill(x, y, w, lamp);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, lamp);
        }
        self.cv.set_font(1);
        self.cv.textc(x, y + ((lamp - 8.0) * 0.5).floor(), w, "OUT");
        self.setc(false);
    }

    // ------------------------------------------------------------------ LFO module
    /// The cutoff LFO: power toggle (dims the section) over FREE | SYNC, the six shapes, DEPTH / RATE and WIDTH / PHASE.
    // ------------------------------------------------------------------ MODULATE tab (stage 4)
    /// Scene `sc`'s slot of modulator `k`'s field `f`.
    fn msl(&self, sc: usize, k: usize, f: usize) -> usize {
        let n = MOD_IDS[k][f];
        if sc == 1 {
            bslot(n)
        } else {
            n
        }
    }

    /// Does modulator `k` of scene `sc` play now (the engine's rule: MODULATE on, slot on, LFO source, not ENVELOPE)?
    fn mod_plays(&self, sc: usize, k: usize) -> bool {
        let on = |n: usize| self.sget(n) > 0.5;
        let mod_on = on(if sc == 1 { bslot(S_MOD_ON) } else { S_MOD_ON });
        // the engine's rule: ENVELOPE needs a trigger source (MIDI or a detector)
        mod_on && on(self.msl(sc, k, MF_ON)) && (self.ival(self.msl(sc, k, MF_SRC)) != 0 || self.ival(self.msl(sc, k, MF_CYCLE)) != 2)
    }

    /// Scene `sc`'s cutoff sweep in octaves (low, high) from its playing CUTOFF slots, and whether any of them spreads L / R.
    fn cut_range(&self, sc: usize) -> (f64, f64, bool) {
        let (mut lo, mut hi, mut wide) = (0.0f64, 0.0f64, false);
        for k in 0..4 {
            if !self.mod_plays(sc, k) || self.ival(self.msl(sc, k, MF_DEST)) != 0 {
                continue;
            }
            let d = self.sget(self.msl(sc, k, MF_DEPTH)) as f64 * 0.04;
            match self.ival(self.msl(sc, k, MF_DIR)) {
                0 => lo -= d,
                2 => hi += d,
                _ => {
                    lo -= d;
                    hi += d;
                }
            }
            wide |= self.sget(self.msl(sc, k, MF_WIDTH)) > 0.5;
        }
        (lo, hi, wide)
    }

    /// Each frame: mark the edited scene's modulated sliders with their live values (the engine's, per target).
    fn update_modv(&mut self) {
        for v in self.kit.modv.iter_mut() {
            *v = f32::NAN;
        }
        let sc = self.eb as usize;
        let fam = self.family();
        let fx_ty = self.ival(self.sl(S_FX_TYPE));
        for d in 0..9 {
            let v = self.env.shared.mod_live[sc][d].load(Ordering::Relaxed);
            if v.is_nan() {
                continue;
            }
            let slot = match d {
                0 => S_CUTOFF,
                1 => S_RES,
                2 => S_GAIN,
                3 => match fam {
                    Family::Allpass | Family::Comb | Family::Tank => S_P1,
                    Family::Crush => S_P2,
                    _ => S_MODE,
                },
                4 => S_SAT_DRIVE,
                5 => S_BIAS,
                6 => S_SAT_MIX,
                7 => match fx_ty {
                    1 | 3 => S_FX_FREQ,
                    2 => S_FX_DELAY,
                    4 => S_FX_SHIFT,
                    _ => S_FX_SPREAD,
                },
                _ => S_FX_MIX,
            };
            let n = self.sl(slot);
            self.kit.modv[n] = v;
        }
    }

    /// Slot menu: INIT the slot, or copy it over another slot of the same scene.
    fn mod_slot_action(&mut self, k: usize, id: i32) {
        let sc = self.eb as usize;
        let mut m = self.env.params.mod_curves_snapshot();
        m[sc][if id == 0 { k } else { (id - 1) as usize }] = if id == 0 { satfilt_dsp::ModCurve::default() } else { m[sc][k] };
        self.env.params.store_mod_curves(&m);
        for f in 0..MOD_IDS[0].len() {
            let n = self.msl(sc, k, f);
            if id == 0 {
                let d = self.kit.meta[n].def;
                self.click_set(n, d);
            } else {
                let t = (id - 1) as usize;
                let v = self.sget(n);
                let m = self.msl(sc, t, f);
                self.click_set(m, v);
            }
        }
    }

    /// The MODULATE tab (pass 5): slot tabs A..D (square = the slot on, right-click = INIT / COPY TO) and MOD SRC in column 0,
    /// the slot's curve in columns 1-3; under it MOD DEST, the shapes, MOD CYCLE and the detector column (stage 5); DEPTH with
    /// its direction, RATE (or the division) with PHASE, ROUND with WIDTH.
    fn mod_panel(&mut self) {
        let row = |k: f32| TY + k * ROW_P;
        let tall = ROW_P + ROW_H;
        let sc = self.eb as usize;
        let k = self.mod_slot;
        let prev = self.kit.dk;
        let mod_on = self.sget(self.sl(S_MOD_ON)) > 0.5;
        self.set_dk(prev * if mod_on { 1.0 } else { 0.4 });
        // slot tabs: 2 x 2 in column 0, each a centred letter over a centre-tapped bar of its live output (depth and direction
        // included, like the I>O readout); a slot is switched by MOD DEST (OFF), right-click = INIT / COPY TO
        let hw = ((KW + 1.0) * 0.5).floor();
        for j in 0..4usize {
            let (cx, cy) = (colx(0) + (j % 2) as f32 * (hw - 1.0), row((j / 2) as f32));
            let w = if j % 2 == 1 { KW - hw + 1.0 } else { hw };
            let hv = self.hit(cx, cy, w, ROW_H);
            if hv && self.kit.rpress && self.menu.is_none() {
                let mut items = vec![MItem { label: "INIT".into(), id: 0 }];
                for t in 0..4 {
                    if t != j {
                        items.push(MItem { label: format!("COPY TO {}", ["A", "B", "C", "D"][t]), id: 1 + t as i32 });
                    }
                }
                self.menu = Some(Menu { kind: MenuKind::ModSlot(j), x: cx, y: cy + ROW_H, items, checked: -1, scroll: 0 });
                self.kit.rpress = false;
            }
            let on = self.sget(self.msl(sc, j, MF_ON)) > 0.5;
            let dk = self.kit.dk;
            self.set_dk(dk * if on { 1.0 } else { 0.5 });
            let lit = k == j;
            if self.btn_sel(cx, cy, w, ROW_H, ["A", "B", "C", "D"][j], lit as u8) {
                self.mod_slot = j;
            }
            // the bar inside the button's bottom edge (like I>O): the slot's output x depth after the direction, from the centre
            // (full half-width = full depth), drawn in the background colour on the lit (selected) tab
            let half = (w * 0.5 - 4.0).floor();
            let mid = (cx + w * 0.5).floor();
            let hov = self.hit(cx, cy, w, ROW_H);
            if lit || hov {
                self.cv.setbg();
            } else {
                self.setc(false);
            }
            if self.mod_plays(sc, j) {
                let v = self.env.shared.mod_val[sc][j].load(Ordering::Relaxed) as f64;
                let depth = self.sget(self.msl(sc, j, MF_DEPTH)) as f64 * 0.01;
                let dv = match self.ival(self.msl(sc, j, MF_DIR)) {
                    2 => (v + 1.0) * 0.5,
                    0 => -(v + 1.0) * 0.5,
                    _ => v,
                } * depth;
                let bl = ((dv.abs() as f32) * half).floor();
                if dv >= 0.0 {
                    self.cv.fill(mid, cy + ROW_H - 4.0, bl, 2.0);
                } else {
                    self.cv.fill(mid - bl, cy + ROW_H - 4.0, bl, 2.0);
                }
            }
            self.cv.fill(mid, cy + ROW_H - 5.0, 1.0, 3.0);
            self.setc(false);
            self.set_dk(dk);
            self.help_area("mod_slot", cx, cy, w, ROW_H);
        }
        let id = |s: &Self, f: usize| s.msl(sc, k, f);
        let plays = self.mod_plays(sc, k);
        let slot_on = self.sget(id(self, MF_ON)) > 0.5;
        // MOD SRC / MOD DEST stay lit (they pick and switch the slot); the rest dims while the slot is off
        let dk = self.kit.dk;
        self.combo(id(self, MF_SRC), colx(0), row(2.0), KW, tall, "MOD SRC", &SRC_NAMES);
        self.mod_dest(k, colx(0), row(4.0), KW, tall);
        self.set_dk(dk * if slot_on { 1.0 } else { 0.5 });
        let (vx, vw) = (colx(1), X0 + LW - colx(1));
        self.mod_view(sc, k, plays, vx, row(0.0), vw, row(4.0) - 3.0 - row(0.0));
        self.help_area("mod_view", vx, row(0.0), vw, row(4.0) - 3.0 - row(0.0));
        // shapes: sine tri square / saw (down; saw up shows here too) random pencil (the drawn curve: stage 6)
        let shape = self.ival(id(self, MF_SHAPE)).clamp(0, 8);
        let saw_tile: &[u8] = if shape == 3 { &[13] } else { &[14] };
        let tiles: [&[u8]; 6] = [&[10], &[11], &[12], saw_tile, &[15], &[23]];
        let lit = match shape {
            0..=2 => shape as usize,
            3 | 4 => 3,
            6 => 5,
            _ => 4,
        };
        let src = self.ival(id(self, MF_SRC)).clamp(0, 3);
        let follows = src >= 2 && self.ival(id(self, MF_CYCLE)) == 0;
        let dk2 = self.kit.dk;
        if follows {
            self.set_dk(dk2 * 0.4); // a sidechain in FREE follows the detector: the shape does not apply
        }
        if let Some(i) = self.glyph_group(colx(1), row(4.0), KW, tall, 3, &tiles, Some(lit)) {
            let v = match i {
                0..=2 => i as i32,
                3 => {
                    if shape == 3 {
                        3
                    } else {
                        4
                    }
                }
                4 => {
                    if matches!(shape, 5 | 7 | 8) {
                        shape
                    } else {
                        5
                    }
                }
                _ => 6,
            };
            let mut m = self.env.params.mod_curves_snapshot();
            if self.dbl(9500 + i as i32) && i != 4 {
                // double-click: back to the shape's own cycle (the pencil: CUSTOM starts over from the sine)
                m[sc][k] = if i == 5 { satfilt_dsp::ModCurve { curve: satfilt_dsp::lfo::template(0), base: 6 } } else { satfilt_dsp::ModCurve::default() };
                self.env.params.store_mod_curves(&m);
                self.kit.last_clk_n = 0;
            } else if i == 5 && m[sc][k].base != 6 {
                // the pencil: CUSTOM starts from the cycle that was playing (a stock shape, edited or not; the sine otherwise)
                let from = if (0..=4).contains(&shape) { if m[sc][k].plays_for(shape) { m[sc][k].curve } else { satfilt_dsp::lfo::template(shape) } } else { satfilt_dsp::lfo::template(0) };
                m[sc][k] = satfilt_dsp::ModCurve { curve: from, base: 6 };
                self.env.params.store_mod_curves(&m);
            }
            self.click_set(id(self, MF_SHAPE), v as f32);
        }
        self.help_area("mod_shape", colx(1), row(4.0), KW, tall);
        self.set_dk(dk2);
        self.combo(id(self, MF_CYCLE), colx(2), row(4.0), KW, tall, "MOD CYCLE", &CYCLE_NAMES);
        // the detector column for a sidechain source: THRES, RATIO, the GR meter in the gap under it, ATK, REL; else an X
        if src >= 2 {
            self.cell1(id(self, MF_THRES), colx(3), row(4.0), KW, ROW_H, "THRES");
            self.cell1(id(self, MF_RATIO), colx(3), row(5.0), KW, ROW_H, "RATIO");
            let gr = self.env.shared.mod_gr[sc][k].load(Ordering::Relaxed);
            let gy = row(6.0) - 3.0;
            self.setc(true);
            let gw = ((gr / 24.0).clamp(0.0, 1.0) * KW).floor();
            if gw > 0.0 {
                self.cv.fill(colx(3), gy + 1.0, gw, 2.0);
            }
            self.setc(false);
            self.help_area("mod_gr", colx(3), gy, KW, 3.0);
            self.cell1(id(self, MF_ATK), colx(3), row(6.0), KW, ROW_H, "ATK");
            self.cell1(id(self, MF_REL), colx(3), row(7.0), KW, ROW_H, "REL");
        } else {
            self.blank_cell(colx(3), row(4.0), KW, row(8.0) - 3.0 - row(4.0));
        }
        self.cell1(id(self, MF_DEPTH), colx(0), row(6.0), KW, ROW_H, "DEPTH");
        let dir = self.ival(id(self, MF_DIR)).clamp(0, 2) as usize;
        let dtiles: [&[u8]; 3] = [&[26], &[25], &[24]];
        if let Some(i) = self.glyph_group(colx(0), row(7.0), KW, ROW_H, 3, &dtiles, Some(dir)) {
            self.click_set(id(self, MF_DIR), i as f32);
        }
        self.help_area("mod_dir", colx(0), row(7.0), KW, ROW_H);
        // RATE: Hz, or in SYNC the note division on the same slider (drag steps through them, right-click = the list)
        if self.ival(id(self, MF_CYCLE)) == 1 {
            let n = id(self, MF_DIV);
            if self.hit(colx(1), row(6.0), KW, ROW_H) && self.kit.rpress && self.menu.is_none() {
                let items = DIV_NAMES.iter().enumerate().map(|(i, l)| MItem { label: l.to_string(), id: i as i32 }).collect();
                self.menu = Some(Menu { kind: MenuKind::Pick(n), x: colx(1), y: row(7.0), items, checked: self.ival(n), scroll: 0 });
                self.kit.rpress = false;
            }
            self.cell1(n, colx(1), row(6.0), KW, ROW_H, "RATE");
        } else {
            self.cell1(id(self, MF_HZ), colx(1), row(6.0), KW, ROW_H, "RATE");
        }
        self.cell1(id(self, MF_PHASE), colx(1), row(7.0), KW, ROW_H, "PHASE");
        self.cell1(id(self, MF_ROUND), colx(2), row(6.0), KW, ROW_H, "ROUND");
        self.cell1(id(self, MF_WIDTH), colx(2), row(7.0), KW, ROW_H, "WIDTH");
        self.set_dk(prev);
    }

    /// MOD DEST: OFF switches the slot off, a target switches it on and aims it (one control for both). Click = the grouped list,
    /// wheel = steps OFF / CUTOFF .. COLOR MIX.
    fn mod_dest(&mut self, k: usize, x: f32, y: f32, w: f32, h: f32) {
        let sc = self.eb as usize;
        let (on_n, d_n) = (self.msl(sc, k, MF_ON), self.msl(sc, k, MF_DEST));
        let on = self.sget(on_n) > 0.5;
        let d = self.ival(d_n).clamp(0, 8);
        let cur = if on { d } else { MOD_OFF };
        self.help_slot(d_n, x, y, w, h);
        let hh = (h * 0.5).floor();
        let hv = self.hit(x, y, w, h);
        let pos_now = if on { d + 1 } else { 0 };
        // the value half drags (steps OFF / targets like a slider), the label half opens the list
        if self.hit(x, y + hh, w, h - hh) && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.kit.act = ACT_MOD_DEST;
            self.mdrag = (pos_now, self.kit.my);
            self.kit.press = false;
        }
        if self.kit.act == ACT_MOD_DEST && self.kit.down && self.mod_slot == k {
            let pos = (self.mdrag.0 as f32 + (self.mdrag.1 - self.kit.my) / 8.0).round().clamp(0.0, 9.0) as i32;
            if pos != pos_now {
                self.set_mod_dest(k, if pos == 0 { MOD_OFF } else { pos - 1 });
            }
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let mut items = vec![MItem { label: "OFF".into(), id: MOD_OFF }];
            for (g, ts) in MOD_DEST_GROUPS {
                items.push(MItem { label: g.to_string(), id: -1 });
                for &(i, l) in ts {
                    items.push(MItem { label: l.to_string(), id: i });
                }
            }
            self.menu = Some(Menu { kind: MenuKind::ModDest(k), x, y: y + (h * 0.5).floor(), items, checked: cur, scroll: 0 });
            self.kit.press = false;
        }
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            let pos = if on { d + 1 } else { 0 } + if self.kit.wheel > 0 { -1 } else { 1 };
            let pos = pos.clamp(0, 9);
            self.set_mod_dest(k, if pos == 0 { MOD_OFF } else { pos - 1 });
        }
        let hl = self.hit(x, y, w, hh);
        self.setc(false);
        if hl {
            self.cv.fill(x, y, w, hh);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, hh);
        }
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + ((hh - 8.0) * 0.5).floor(), "MOD DEST");
        self.cv.tri((x + w - 12.0, y + 5.0), (x + w - 4.0, y + 5.0), (x + w - 8.0, y + 10.0));
        self.setc(false);
        self.setc(self.kit.act == ACT_MOD_DEST && self.mod_slot == k);
        self.cv.boxr(x, y + hh - 1.0, w, h - hh + 1.0);
        let label = if on { DEST_NAMES[d as usize] } else { "OFF" };
        self.cv.textc(x, y + hh + ((h - hh - 8.0) * 0.5).floor(), w, label);
        self.setc(false);
    }

    /// OFF (`MOD_OFF`) switches modulator `k` of the edited scene off; a target id switches it on and aims it there.
    fn set_mod_dest(&mut self, k: usize, id: i32) {
        let sc = self.eb as usize;
        let (on_n, d_n) = (self.msl(sc, k, MF_ON), self.msl(sc, k, MF_DEST));
        if id == MOD_OFF {
            self.click_set(on_n, 0.0);
        } else {
            self.click_set(d_n, id.clamp(0, 8) as f32);
            self.click_set(on_n, 1.0);
        }
    }

    /// The slot's curve: one output cycle of its shape after ROUND and the depth direction (UNI centred, POS / NEG from the
    /// centre line up / down), the engine's playhead on it, "A LFO > CUTOFF" top left, the random kinds top right.
    fn mod_view(&mut self, sc: usize, k: usize, plays: bool, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let prev = self.kit.dk;
        let id = |s: &Self, f: usize| s.msl(sc, k, f);
        let shape = self.ival(id(self, MF_SHAPE)).clamp(0, 8);
        let pingpong = self.sget(id(self, MF_PP)) > 0.5;
        let round = self.sget(id(self, MF_ROUND)) as f64 * 0.01;
        let src = self.ival(id(self, MF_SRC)).clamp(0, 3);
        let cycle = self.ival(id(self, MF_CYCLE)).clamp(0, 2);
        let random = matches!(shape, 5 | 7 | 8);
        let follower = src >= 2 && cycle == 0;
        // the top row (label left, the buttons right) sits above the plot; the plot keeps a small margin for its points
        let top = 14.0;
        let (pt, pb) = (y + top + 1.0, y + h - 2.0);
        let cy = ((pt + pb) * 0.5).floor();
        let amp = ((pb - pt) * 0.5 - 3.0).floor();
        let (x0, iw) = (x + 1.0, w - 2.0);
        // the grid: 4 x 4, dashed; the centre lines full, the inner ones dimmed
        self.dash_grid(x0, iw, pt, pb, cy, amp, prev);
        self.set_dk(prev * if plays { 1.0 } else { 0.5 });
        // the right-hand buttons of the top row: the random kinds or CRV, then PINGPONG (none for the follower)
        let (bh, by) = (12.0, y + 1.0);
        let ppw = 56.0;
        let mut gx = x + w - 2.0;
        if !follower {
            gx -= ppw;
            if self.btn(gx, by, ppw, bh, "PINGPONG", pingpong as u8) {
                self.click_set(id(self, MF_PP), if pingpong { 0.0 } else { 1.0 });
            }
            self.help_area("mod_pp", gx, by, ppw, bh);
        }
        let mcs = self.env.params.mod_curves_snapshot();
        let mc = mcs[sc][k];
        let owns = !random && mc.plays_for(shape);
        let curve = if owns { mc.curve } else { satfilt_dsp::lfo::template(shape) };
        if random && !follower {
            // SINE is the eased random (the shape list calls it SMOOTH, kept distinct from the SINE shape)
            let bw = 34.0;
            for (i, (l, v)) in [("STEP", 5), ("SINE", 7), ("DRIFT", 8)].iter().enumerate().rev() {
                let bx = gx - (3 - i) as f32 * (bw - 1.0) - 1.0;
                if self.btn_sel(bx, by, bw, bh, l, (shape == *v) as u8) {
                    self.click_set(id(self, MF_SHAPE), *v as f32);
                }
            }
            gx -= 3.0 * (bw - 1.0) + 1.0;
            self.help_area("mod_rand", gx, by, 3.0 * bw, bh);
        } else if !follower {
            let cw2 = 32.0;
            gx -= cw2 + 1.0;
            if self.btn(gx, by, cw2, bh, "CRV", (!curve.linear) as u8) {
                let mut m = self.env.params.mod_curves_snapshot();
                let mut c = curve;
                c.linear = !c.linear;
                m[sc][k] = satfilt_dsp::ModCurve { curve: c, base: if shape == 6 { 6 } else { shape } };
                self.env.params.store_mod_curves(&m);
            }
            self.help_area("mod_crv", gx, by, cw2, bh);
        }
        // the label, cut to the room the buttons leave
        self.set_dk(prev);
        self.setc(false);
        self.cv.set_font(1);
        let src_n = SRC_NAMES[src as usize];
        let dest = DEST_NAMES[self.ival(id(self, MF_DEST)).clamp(0, 8) as usize];
        let mut label = if follower { format!("{} SC FOLLOWER > {}", ["A", "B", "C", "D"][k], dest) } else { format!("{} {} > {}", ["A", "B", "C", "D"][k], src_n, dest) };
        while label.chars().count() > 3 && self.cv.text_w(&label) > gx - x - 7.0 {
            label.pop();
        }
        self.cv.text(x + 3.0, y + 3.0, &label);
        self.set_dk(prev * if plays { 1.0 } else { 0.5 });
        if follower {
            // a sidechain in FREE: the detector's output is the modulation (no shape): its live value as a level line
            let v = self.env.shared.mod_val[sc][k].load(Ordering::Relaxed) as f64;
            let dv = match self.ival(id(self, MF_DIR)).clamp(0, 2) {
                2 => (v + 1.0) * 0.5,
                0 => -(v + 1.0) * 0.5,
                _ => v,
            };
            self.setc(plays);
            self.cv.fill(x0, cy - (dv as f32 * amp).round(), iw, 1.0);
            self.setc(false);
            self.set_dk(prev);
            return;
        }
        let n = iw as usize;
        // the random shapes show a window of four cycles of the very values that play (their values come from the cycle index):
        // the playhead crosses it and the window moves on by four cycles; the others show one cycle as it is read
        let pos = f64::from_bits(self.env.shared.mod_pos[sc][k].load(Ordering::Relaxed));
        let start = if random && plays { (pos / 4.0).floor() * 4.0 } else { 0.0 };
        let raw = |t: f64| {
            if random {
                return satfilt_dsp::lfo::shape_value(shape, start + t * 4.0, 0);
            }
            let t = t.min(1.0 - 1e-9);
            if owns {
                curve.eval(2.0 * t - 1.0)
            } else {
                satfilt_dsp::lfo::shape_value(shape, t, 0)
            }
        };
        // ROUND as heard: run the slew over three passes, draw the last
        let cycles = if random { 4.0 } else { 1.0 };
        let tau = round * round * 0.25 / cycles;
        let a = if tau > 0.0 { 1.0 - (-1.0 / (tau * n as f64)).exp() } else { 1.0 };
        let mut st = raw(0.0);
        let mut pts = vec![0.0f64; n];
        for pass in 0..3 {
            for (i, p) in pts.iter_mut().enumerate() {
                st += (raw(i as f64 / n as f64) - st) * a;
                if pass == 2 {
                    *p = st;
                }
            }
        }
        // the editor (every stock shape and CUSTOM), over the whole plot
        if !random {
            self.mod_curve_edit(sc, k, shape, curve, owns, x, pt, w, pb - pt + 1.0, cy, amp);
        }
        // the cycle is drawn as read (centre line = 0); DIR and DEPTH show on the slot's bar and the target's mark
        let py = |v: f64| cy - (v.clamp(-1.0, 1.0) as f32 * amp).round();
        self.setc(false);
        for i in 1..n {
            self.cv.line(x + i as f32, py(pts[i - 1]), x + 1.0 + i as f32, py(pts[i]));
        }
        // the start phase: a dotted line
        if !random {
            let p0 = self.sget(id(self, MF_PHASE)) / 360.0;
            let px = x0 + (p0 * (iw - 1.0)).floor();
            self.set_dk(prev * 0.5);
            self.setc(false);
            let mut yy = pt;
            while yy < pb {
                self.cv.fill(px, yy, 1.0, 1.0);
                yy += 3.0;
            }
            self.set_dk(prev * if plays { 1.0 } else { 0.5 });
        }
        if src == 0 && cycle == 2 {
            self.cv.text(x + 3.0, pt + 2.0, "ENVELOPE: PICK MIDI OR SC");
        }
        if plays {
            let sh = self.env.shared;
            let ph = if random { ((pos - start) / 4.0).clamp(0.0, 1.0) as f32 } else { (pos - pos.floor()) as f32 };
            let v = sh.mod_val[sc][k].load(Ordering::Relaxed) as f64;
            let px = x0 + (ph * (iw - 1.0)).floor();
            self.setc(true);
            self.cv.fill(px, pt, 1.0, pb - pt);
            self.cv.fill(px - 2.0, py(v) - 2.0, 5.0, 5.0);
            self.setc(false);
        }
        self.set_dk(prev);
    }

    /// The cycle editor inside the MODULATE view: points (filled) and bend handles (open) of the slot's cycle. Drag a point (the
    /// end points move up / down only), drag a handle to bend its segment, double-click a handle to straighten it; on CUSTOM a
    /// click on the empty plot adds a point and a double-click on one removes it. A stock shape's first edit copies it into
    /// the slot (from then on that shape plays the edit; double-click its tile to go back).
    fn mod_curve_edit(&mut self, sc: usize, k: usize, shape: i32, curve: Curve, owns: bool, x: f32, y: f32, w: f32, h: f32, cy: f32, amp: f32) {
        let (x0, pw) = (x + 1.0, w - 3.0);
        let px = |cx: f32| x0 + (cx + 1.0) * 0.5 * pw;
        let py = |v: f32| cy - v * amp;
        let xv = |mx: f32| ((mx - x0) / pw * 2.0 - 1.0).clamp(-1.0, 1.0);
        let yv = |my: f32| ((cy - my) / amp).clamp(-1.0, 1.0);
        let custom = shape == 6;
        let (mx, my) = (self.kit.mx, self.kit.my);
        // the whole plot (its top row with the buttons is outside it)
        let inside = self.hit(x, y, w, h) && self.menu.is_none();
        let n = curve.n;
        let near_pt = (0..n).find(|&i| (mx - px(curve.p[i].0)).abs() <= 4.0 && (my - py(curve.p[i].1)).abs() <= 4.0);
        // a handle sits on the curve at its segment's middle, kept inside the plot
        let handle = |i: usize| {
            let (hx, hy) = curve.handle_base(i);
            (px(hx), py((hy + curve.bend[i]).clamp(-1.0, 1.0)))
        };
        let near_h = if near_pt.is_none() { (0..n - 1).find(|&i| (mx - handle(i).0).abs() <= 4.0 && (my - handle(i).1).abs() <= 4.0) } else { None };
        let own = |c: Curve| satfilt_dsp::ModCurve { curve: c, base: if custom { 6 } else { shape } };
        let store = |g: &mut Self, c: Curve| {
            let mut m = g.env.params.mod_curves_snapshot();
            m[sc][k] = own(c);
            g.env.params.store_mod_curves(&m);
        };
        if inside && self.kit.press && self.kit.act == 0 {
            if let Some(i) = near_pt {
                if custom && i > 0 && i + 1 < n && self.dbl(9600 + i as i32) {
                    let mut pts: Vec<(f32, f32)> = curve.pts().to_vec();
                    let mut bs: Vec<f32> = curve.bend[..n].to_vec();
                    pts.remove(i);
                    bs.remove(i);
                    bs[i - 1] = 0.0; // the merged segment is straight again
                    store(self, Curve::from_points_bends(&pts, &bs, curve.linear));
                    self.kit.last_clk_n = 0;
                } else {
                    self.kit.act = ACT_MCV_PT;
                    self.mcv_i = i;
                    if !owns {
                        store(self, curve);
                    }
                }
                self.kit.press = false;
            } else if let Some(i) = near_h {
                if self.dbl(9700 + i as i32) {
                    let mut c = curve;
                    c.bend[i] = 0.0;
                    store(self, c);
                    self.kit.last_clk_n = 0;
                } else {
                    self.kit.act = ACT_MCV_H;
                    self.mcv_i = i;
                    if !owns {
                        store(self, curve);
                    }
                }
                self.kit.press = false;
            } else if custom && n < PT_CAP {
                // a new point where the click is, dragged from there
                let (nx, ny) = (xv(mx), yv(my));
                let mut pts: Vec<(f32, f32)> = curve.pts().to_vec();
                let mut bs: Vec<f32> = curve.bend[..n].to_vec();
                let at = pts.iter().position(|p| p.0 > nx).unwrap_or(n - 1).max(1);
                if nx - pts[at - 1].0 >= MIN_GAP && pts[at].0 - nx >= MIN_GAP {
                    pts.insert(at, (nx, ny));
                    bs.insert(at, 0.0);
                    store(self, Curve::from_points_bends(&pts, &bs, curve.linear));
                    self.kit.act = ACT_MCV_PT;
                    self.mcv_i = at;
                }
                self.kit.press = false;
            }
        }
        let act = self.kit.act;
        if (act == ACT_MCV_PT || act == ACT_MCV_H) && self.kit.down {
            let mut c = self.env.params.mod_curves_snapshot()[sc][k].curve;
            let i = self.mcv_i.min(c.n.saturating_sub(1));
            if act == ACT_MCV_PT {
                let nx = if i == 0 {
                    -1.0
                } else if i + 1 == c.n {
                    1.0
                } else {
                    xv(mx).clamp(c.p[i - 1].0 + MIN_GAP, c.p[i + 1].0 - MIN_GAP)
                };
                c.p[i] = (nx, yv(my));
            } else if i + 1 < c.n {
                // the handle follows the pointer inside the plot: base + bend stays within -1..1
                let base = c.handle_base(i).1;
                c.bend[i] = (yv(my) - base).clamp(-MAX_BEND, MAX_BEND);
            }
            store(self, c);
        }
        // the points and handles
        let c = if owns { curve } else { curve };
        let prev = self.kit.dk;
        for i in 0..c.n {
            let hot = act == ACT_MCV_PT && self.mcv_i == i;
            self.setc(hot || near_pt == Some(i));
            self.cv.fill(px(c.p[i].0).floor() - 1.0, py(c.p[i].1).floor() - 1.0, 3.0, 3.0);
        }
        self.set_dk(prev * 0.7);
        for i in 0..c.n.saturating_sub(1) {
            let (hx, hy) = handle(i);
            let hot = act == ACT_MCV_H && self.mcv_i == i;
            self.setc(hot || near_h == Some(i));
            self.cv.boxr(hx.floor() - 2.0, hy.floor() - 2.0, 5.0, 5.0);
        }
        self.set_dk(prev);
        self.setc(false);
    }

    // ------------------------------------------------------------------ header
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
            let mut items = vec![MItem { label: format!("MODE: {}", if self.light { "LIGHT" } else { "DARK" }), id: 1000 }, MItem { label: String::new(), id: -1 }];
            items.extend((0..self.app.n_schemes()).map(|i| MItem { label: self.app.scheme_name(i), id: i as i32 }));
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
            self.cv.logo_art(5, x, y);
        }
        self.setc(false);
    }

    /// Push the active scheme's colours into the canvas (the editor's frames build the canvas before the scheme changes).
    fn apply_pal(&mut self) {
        let a = self.app.scheme_cols(self.pal, self.light);
        self.cv.bk = [a[0], a[1], a[2]];
        self.cv.fg = [a[3], a[4], a[5]];
        self.cv.ac = [a[6], a[7], a[8]];
    }

    /// Signal-flow diagram at the top of the About tab: IN > the scenes as the route runs them > MIX > LIMIT > OUT. Dots move
    /// along the path; their size follows the live output level.
    fn draw_flow_at(&mut self, r: Rect, byp: bool) {
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let prev = self.kit.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let route = self.ival(S_ROUTE).clamp(0, 3);
        let name = |s: &Self, b: bool| FAMILY_NAMES[s.ival(if b { bslot(S_FAMILY) } else { S_FAMILY }).clamp(0, 12) as usize];
        let (na, nb) = (name(self, false), name(self, true));
        // columns: (label lines per box) in flow order; a parallel pair shares one column
        let boxes: Vec<Vec<(String, String)>> = {
            let a = ("A".to_string(), na.to_string());
            let b = ("B".to_string(), nb.to_string());
            let mut v = vec![vec![("IN".to_string(), String::new())]];
            match route {
                0 => v.push(vec![a]),
                1 => {
                    v.push(vec![a]);
                    v.push(vec![b]);
                }
                2 => {
                    v.push(vec![b]);
                    v.push(vec![a]);
                }
                _ => v.push(vec![a, b]),
            }
            v.push(vec![("MIX".to_string(), String::new())]);
            v.push(vec![("LIMIT".to_string(), String::new())]);
            v.push(vec![("OUT".to_string(), String::new())]);
            v
        };
        let n = boxes.len() as f32;
        let bw = 44.0;
        let gap = ((w - 16.0 - bw * n) / (n - 1.0)).floor().max(6.0);
        let cy = y + h * 0.5 + 6.0;
        let bh = 24.0;
        self.set_dk(prev * if byp { 0.5 } else { 1.0 });
        let lvl = (self.vu.ov[0].max(self.vu.ov[1])).clamp(0.0, 1.0);
        let dot = 1.0 + 2.0 * lvl.sqrt();
        for (c, col) in boxes.iter().enumerate() {
            let bx = x + 8.0 + c as f32 * (bw + gap);
            let rows = col.len() as f32;
            for (k, (l1, l2)) in col.iter().enumerate() {
                let by = cy - (rows * bh + (rows - 1.0) * 6.0) * 0.5 + k as f32 * (bh + 6.0);
                self.setc(false);
                self.cv.boxr(bx, by, bw, bh);
                self.cv.textc(bx, by + if l2.is_empty() { 8.0 } else { 3.0 }, bw, l1);
                if !l2.is_empty() {
                    self.cv.textc(bx, by + 13.0, bw, l2);
                }
                if c + 1 < boxes.len() {
                    // an arrow to the next column's first box centre (parallel pairs fan in / out through the middle)
                    let (x0, x1) = (bx + bw, bx + bw + gap);
                    let ym = by + bh * 0.5;
                    self.cv.line(x0, ym, x0 + gap * 0.5, cy);
                    self.cv.line(x0 + gap * 0.5, cy, x1, cy);
                    // a dot travelling along it
                    let t = ((self.kit.now * 0.8 + c as f64 * 0.17) % 1.0) as f32;
                    self.cv.fill(x0 + gap * t - dot * 0.5, cy - dot * 0.5 + (ym - cy) * (1.0 - t.min(0.5) * 2.0).max(0.0), dot, dot);
                }
            }
        }
        self.set_dk(prev);
        self.setc(false);
        self.cv.set_font(1);
        let note = match route {
            0 => "SCENE A ALONE",
            1 => "SERIES: A INTO B",
            2 => "SERIES: B INTO A",
            _ => "PARALLEL: A + B, WET SETS THE LEVELS",
        };
        self.cv.text(x + 6.0, y + h - 15.0, note);
    }

    fn header(&mut self, byp: bool) {
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = env!("CARGO_PKG_VERSION").to_string();
        let tw = self.cv.header_title_w("SATFILT", &ver, 110.0);
        let over = self.hit(31.0, 6.0, tw + 6.0, 20.0);
        if over && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let pal = self.pal;
            self.app.toggle_about(pal); // reopens on the tab it was left on
            self.kit.press = false;
        }
        // hovering highlights the lockup (a UI-coloured plate behind it, the text in the background colour): it opens About
        self.cv.header_title(34.0, 16.0, 20.0, "SATFILT", &ver, 110.0, over);
        self.help_area("logo", 10.0, 6.0, 20.0, 20.0);
        self.help_area("title", 31.0, 6.0, tw + 6.0, 20.0);
        self.setc(false);
        // preset bar: save icon | name (dropdown, *name* once edited) | previous next. INIT is the first entry of the menu.
        // its name field starts where the family selector below does
        self.preset_bar(FAM_X - 15.0, SX + SW - (FAM_X - 15.0));
        // row 2: the A | B scenes (A>B copies the edited scene over the other, INIT resets it), the family selector (drawn
        // inverted while scene B is edited), BYPASS at the head of the right column
        let route = self.ival(S_ROUTE);
        let eb = self.eb;
        for (i, l) in ["A", "B"].iter().enumerate() {
            let prev = self.kit.dk;
            if i == 1 && route == ROUTE_A as i32 && !eb {
                self.set_dk(prev * 0.5); // B is parked until it is picked
            }
            if self.btn_sel(X0 + 21.0 * i as f32, R2Y, 22.0, ROW_H, l, (eb as usize == i) as u8) {
                self.scene_switch(i == 1);
            }
            self.set_dk(prev);
        }
        let (cp, rs) = if eb { ("B>A", "INIT B") } else { ("A>B", "INIT A") };
        if self.btn(X0 + 48.0, R2Y, 46.0, ROW_H, cp, 0) {
            self.scene_copy();
        }
        if self.btn(X0 + 93.0, R2Y, 56.0, ROW_H, rs, 0) {
            self.scene_init();
        }
        self.cycle_row(self.sl(S_FAMILY), FAM_X, R2Y, X0 + LW - FAM_X - 48.0, ROW_H, &FAMILY_NAMES, eb);
        // EQ tab (SatComp's pattern): the label opens / closes the EQ view, the square switches the EQ module
        let (ex, ew) = (X0 + LW - 44.0, 44.0);
        self.sq_tog(S_EQ_MODULE_BYPASS, ex + 5.0, R2Y + 6.0, 8.0);
        if self.btn_sel(ex, R2Y, ew, ROW_H, " EQ", self.eq_view as u8) {
            self.eq_view = !self.eq_view;
        }
        let hv = self.hit(ex, R2Y, ew, ROW_H);
        let (a0, a1) = self.eq_active();
        let mbyp = self.sget(S_EQ_MODULE_BYPASS) > 0.5;
        self.sqind(ex + 5.0, R2Y + 6.0, 8.0, a0 || a1, self.eq_view || hv, mbyp);
        self.help_area("eq_tab", ex, R2Y, ew, ROW_H);
        if self.btn(SX, R2Y, SW, ROW_H, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }
    }

    // ------------------------------------------------------------------ presets
    fn preset_name(&self) -> String {
        self.env.params.preset_name.lock().clone()
    }

    fn set_preset_name(&mut self, n: &str) {
        *self.env.params.preset_name.lock() = n.to_string();
    }

    /// Write every stored parameter of `p` (missing ids -> default) and both scenes' drawn waveshapes (missing = linear, so a preset
    /// never keeps the previous one's curve).
    fn apply_preset(&mut self, p: &Preset) {
        // the shared layer decides what a load writes (the CLI applies the same list)
        for (n, v) in p.writes() {
            self.click_set(n, v);
        }
        let d = p.drawn();
        for (sc, c) in d.shaper.iter().enumerate() {
            self.env.params.store_curve(sc, c);
        }
        self.env.params.store_mod_curves(&d.mods);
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
            let p = if key == "INIT" && self.factory.iter().all(|f| f.name != "INIT") { Some(Preset::init()) } else { self.preset_index().and_then(|i| self.preset_at(i)) };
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
        (0..2).any(|sc| Curve::from_parts(b.curve(sc), b.curve_ext(sc)) != self.env.params.curve_snapshot(sc)) || b.drawn().mods != self.env.params.mod_curves_snapshot()
    }

    fn capture(&self, name: &str) -> Preset {
        // the shared layer decides what a preset keeps (the CLI's --save-preset writes the same)
        Preset::capture(name, |n| self.sget(n), &self.env.params.drawn())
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
        let head = |t: &str| MItem { label: t.into(), id: -1 };
        let mut items = vec![MItem { label: "Initialize preset".into(), id: 1 }, MItem { label: "Load preset...".into(), id: 0 }, MItem { label: "Save preset...".into(), id: 2 }];
        // factory[0] is the built-in INIT: the "Initialize preset" entry above, so not listed twice
        if self.factory.len() > 1 {
            items.push(head("FACTORY"));
            for (i, p) in self.factory.iter().enumerate().skip(1) {
                items.push(MItem { label: p.name.clone(), id: 1000 + i as i32 });
            }
        }
        if !self.user.is_empty() {
            items.push(head("USER"));
            for (i, u) in self.user.iter().enumerate() {
                items.push(MItem { label: u.0.clone(), id: 2000 + i as i32 });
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

    /// Header preset bar: save icon | name (dropdown) | prev next, from `x` to `x + w`.
    fn preset_bar(&mut self, x: f32, w: f32) {
        let (y, h) = (HY, 16.0);
        // save 16 | name | prev 16 | next 16 | gap 3 | ? 16, over the bar's span. The save box and the name box share one border,
        // at FAM_X: the name field's edge lines up with the family selector's (two adjacent borders read one unit to the left)
        let (nx, nw) = (x + h - 1.0, w - 4.0 * h - 3.0);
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

    // ------------------------------------------------------------------ scenes
    /// Pick the scene the editor shows. Picking B while the route is A-only brings B into the chain (A > B).
    fn scene_switch(&mut self, b: bool) {
        self.eb = b;
        if b && self.ival(S_ROUTE) == ROUTE_A as i32 {
            self.click_set(S_ROUTE, ROUTE_AB as f32);
        }
    }

    /// The edited scene's parameters over the other scene's.
    fn scene_copy(&mut self) {
        let (from, to) = (self.eb, !self.eb);
        for &n in SCENE_SLOTS {
            let v = self.sget(if from { bslot(n) } else { n });
            self.click_set(if to { bslot(n) } else { n }, v);
        }
        // the modulator cycles go with the scene
        let mut m = self.env.params.mod_curves_snapshot();
        m[to as usize] = m[from as usize];
        self.env.params.store_mod_curves(&m);
    }

    /// The edited scene back to the factory sound.
    fn scene_init(&mut self) {
        for &n in SCENE_SLOTS {
            let d = self.kit.meta[n].def;
            let s = self.sl(n);
            self.click_set(s, d);
        }
        let mut m = self.env.params.mod_curves_snapshot();
        m[self.eb as usize] = [satfilt_dsp::ModCurve::default(); 4];
        self.env.params.store_mod_curves(&m);
    }

    /// The routing cell: the two lines name the route, a click steps A only > A>B > A<B > A||B, right-click lists them.
    fn route_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let r = self.ival(S_ROUTE).clamp(0, 3);
        let hv = self.hit(x, y, w, h);
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            self.click_set(S_ROUTE, ((r + 1) % 4) as f32);
            self.kit.press = false;
        }
        if hv && self.kit.rpress && self.menu.is_none() {
            let items = ROUTE_MENU.iter().enumerate().map(|(i, s)| MItem { label: s.to_string(), id: i as i32 }).collect();
            self.menu = Some(Menu { kind: MenuKind::Route, x: x - 60.0, y: y + h, items, checked: r, scroll: 0 });
            self.kit.rpress = false;
        }
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        let (l1, l2) = ROUTE_NAMES[r as usize];
        let oy = ((h - 40.0) * 0.5).floor(); // the two lines stay centred in a taller cell
        self.cv.set_font(1);
        self.cv.textc(x, y + 9.0 + oy, w, l1);
        self.cv.set_font(2);
        self.cv.textc(x, y + 21.0 + oy, w, l2);
        self.setc(false);
    }

    /// Head of the right column: window scale and oversampling, the routing, and each scene's filter wet.
    fn route_column(&mut self) {
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.btn(SX, VY, SW, ROW_H, &label, 0) {
            self.open_size_menu(SX - 30.0, VY + ROW_H);
        }
        self.help_area("ui_scale", SX, VY, SW, ROW_H);
        let os = self.ival(S_OS).clamp(0, 3);
        let eff = self.snapshot().f.eff_os().max(if self.ival(S_ROUTE) != ROUTE_A as i32 { self.snapshot().fb.eff_os() } else { 0 });
        let (ox, oy) = (SX, VY + ROW_P);
        let hv = self.hit(ox, oy, SW, ROW_H);
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let items = (0..4).map(|i| MItem { label: format!("{}x OVERSAMPLE", 1 << i), id: i }).collect();
            self.menu = Some(Menu { kind: MenuKind::Os, x: ox - 40.0, y: oy + ROW_H, items, checked: os, scroll: 0 });
            self.kit.press = false;
        }
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            self.click_set(S_OS, (os + if self.kit.wheel > 0 { -1 } else { 1 }).clamp(0, 3) as f32);
        }
        self.setc(false);
        if hv {
            self.cv.fill(ox, oy, SW, ROW_H);
            self.cv.setbg();
        } else {
            self.cv.boxr(ox, oy, SW, ROW_H);
        }
        self.cv.set_font(2);
        self.cv.textc_n(ox, oy + 6.0, SW, &format!("{}x{}", 1 << eff, if eff > os { "*" } else { "" }));
        self.setc(false);
        let ry = RTE_Y;
        self.help_area("os", ox, oy, SW, ROW_H);
        self.route_cell(SX, ry, SW, RTE_H);
        self.help_area("route", SX, ry, SW, RTE_H);
        let prev = self.kit.dk;
        self.cell1(S_A_WET, SX, ry + RTE_H + 3.0, SW, ROW_H, "A");
        self.set_dk(prev * if self.ival(S_ROUTE) == ROUTE_A as i32 { 0.4 } else { 1.0 });
        self.cell1(S_B_WET, SX, ry + RTE_H + 3.0 + ROW_P, SW, ROW_H, "B");
        self.set_dk(prev);
        self.in_out(SX, IO_Y, SW, ROW_H);
    }

    /// IN>OUT: output level against input level (slow), in dB (no unit: the column is narrow), and a bar either side of the
    /// centre (full = 12 dB).
    fn in_out(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        self.io_disp += (io - self.io_disp) * 0.25;
        let io = self.io_disp;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, "I>O");
        self.cv.textr_n(x, y + 3.0, w - 3.0, &format!("{:+.1}", if io.abs() < 0.05 { 0.0 } else { io }));
        let cx = x + (w * 0.5).floor();
        let bl = ((io.clamp(-12.0, 12.0) / 12.0).abs() * (w * 0.5 - 3.0)).floor();
        if io >= 0.0 {
            self.cv.fill(cx, y + h - 4.0, bl, 2.0);
        } else {
            self.cv.fill(cx - bl, y + h - 4.0, bl, 2.0);
        }
        self.cv.fill(cx, y + h - 6.0, 1.0, 5.0);
        self.help_area("in_out", x, y, w, h);
    }

    // ------------------------------------------------------------------ frame
    pub fn frame(&mut self) {
        // a window saved before the grid grew (0.1.0 pre-release: 486 high, now 509) would draw a quarter step small: on open,
        // ask for the height that goes with the width's scale
        if !self.size_checked {
            self.size_checked = true;
            let (w, h) = self.env.params.editor_state.size();
            let sc = ((w as f32 / super::W * 4.0).round() / 4.0).clamp(SIZES[0], SIZES[SIZES.len() - 1]);
            let want = (super::H * sc).round() as u32;
            if h.abs_diff(want) > 1 {
                self.env.params.editor_state.set_requested_size(((super::W * sc).round() as u32, want));
            }
        }
        // Theme editor: every widget draws with the input masked; only the editor cells and the picker get it.
        let editing = self.app.editing();
        self.begin_frame_editing();
        if editing {
            self.logo_pend = -1.0;
            self.curve_edit = false;
            self.menu = None;
        }
        self.poll_dialog();
        for i in 0..2 {
            let taken = self.env.shared.sat_pk[i].swap(0.0, Ordering::Relaxed);
            self.sat_pk[i] = taken.max(self.sat_pk[i] * 0.85);
        }
        self.menu_frame();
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
            for n in [self.sl(S_CUTOFF), self.sl(S_RES), self.sl(S_SLOPE), self.sl(S_GAIN)] {
                self.end_touch(n);
            }
            for n in std::mem::take(&mut self.eq_touch) {
                if n != 0 {
                    self.end_touch(n);
                }
            }
            self.kit.act = 0;
        }
        self.kit.last_my = self.kit.my;

        self.update_modv();
        let byp = self.sget(S_BYPASS) > 0.5;
        self.header(byp);

        // About / Preferences / Changelog replace the viewport and everything under it (the right column stays); the theme
        // editor keeps the viewport (its preview spectrum) and puts its cells in the tab panel
        let about = self.app.about > 0;
        self.set_dk(if byp { 0.5 } else { 1.0 });
        if about {
            let bottom = BOT;
            self.draw_about(Rect::new(X0, VY + 22.0, LW, bottom - VY - 22.0), byp);
        } else {
            if self.eq_view {
                self.help_area("eq_view", X0, VY, LW, VH - 14.0);
                self.draw_eq(X0, VY, LW, VH);
            } else {
                self.help_area("view", X0, VY, LW, VH);
                self.draw_view(X0, VY, LW, VH);
                self.help_area("icon_side", X0 + LW - 28.0, VY + 4.0, 10.0, 10.0);
                self.help_area("icon_diff", X0 + LW - 16.0, VY + 4.0, 10.0, 10.0);
            }
        }
        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.route_column();
        if !about {
            if self.eq_view {
                self.eq_rows();
            } else {
                self.filter_rows();
            }
            self.setc(false);
            let prev = self.kit.dk;
            self.set_dk(prev * 0.5);
            self.setc(false);
            self.cv.fill(X0, SY - 5.0, LW, 1.0);
            self.cv.fill(X0 + LW + 4.0, KY, 1.0, BOT - KY);
            self.set_dk(prev);
            self.tab_row();
            if editing {
                self.set_dk(1.0);
                self.theme_cells(CellGrid { x0: X0, y0: THEME_Y, cw: KW, ch: 38.0, px: KW + 4.0, py: 42.0, rows4: false });
            } else {
                match self.tab {
                    0 => self.sat_panel(),
                    1 => self.mod_panel(),
                    _ => self.color_panel(),
                }
            }
        }
        self.strip();
        self.set_dk(1.0);
        self.resize_grip();
        self.help_area("ui_scale", crate::gui::W - 16.0, crate::gui::H - 16.0, 16.0, 16.0);
        // a right-click on the bare panel: the panel menu (RESET SCALE; more items in later releases)
        if self.bg_rpress() && self.menu.is_none() && !self.app.editing() {
            let (mx, my) = (self.mx, self.my);
            let items = vec![MItem { label: "RESET SCALE".into(), id: 0 }];
            self.menu = Some(Menu { kind: MenuKind::Panel, x: mx, y: my, items, checked: -1, scroll: 0 });
        }
        self.menu_draw();
        self.help_draw();
        self.run_pending();
        if editing {
            // the colour picker / on-screen keyboard sit over the tab panel (the viewport stays visible as the preview)
            let over = Rect::new(X0 + ((LW - 266.0) * 0.5).floor(), TY + ((BOT - TY - 128.0) * 0.5).floor(), 266.0, 128.0);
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

/// Shortcuts under the mode slider: (label, mode %, glyph letters or empty). The classic families get LP / BP / HP, DUAL and TRIPLE
/// their anchor combinations (the slider interpolates between them).
fn mode_buttons(fam: i32) -> Vec<(&'static str, f32, &'static str)> {
    let steps = |l: &[&'static str]| -> Vec<(&'static str, f32, &'static str)> { l.iter().enumerate().map(|(i, s)| (*s, (i as f32 + 0.5) / l.len() as f32 * 100.0, "")).collect() };
    match fam {
        0..=3 => vec![("LP", 0.0, "L"), ("BP", 50.0, "B"), ("HP", 100.0, "H")],
        4 => ["LL", "LB", "LH", "BB", "BH", "HH"].iter().enumerate().map(|(i, s)| (*s, i as f32 / 5.0 * 100.0, *s)).collect(),
        5 => ["LBH", "HBL", "BBB"].iter().enumerate().map(|(i, s)| (*s, i as f32 / 2.0 * 100.0, *s)).collect(),
        7 => steps(&["+", "-", "+-"]),
        8 => vec![("RING", 0.0, ""), ("AM", 100.0, "")],
        9 => vec![("UP", 0.0, ""), ("BOTH", 50.0, ""), ("DOWN", 100.0, "")],
        10 => steps(&["HOLD", "HOLD-", "GLIDE"]),
        11 => vec![("A", 0.0, ""), ("E", 25.0, ""), ("I", 50.0, ""), ("O", 75.0, ""), ("U", 100.0, "")],
        _ => vec![],
    }
}

/// The family list, grouped like a preset menu (display only: the ids keep their frozen order).
const FAMILY_GROUPS: [(&str, &[i32]); 5] = [("CLASSIC", &[0, 3, 1, 2]), ("SPREAD", &[4, 5]), ("PHASE / DELAY", &[6, 7, 12]), ("MODULATION", &[8, 9]), ("TEXTURE", &[10, 11])];

fn family_menu_items() -> Vec<MItem> {
    let mut v = Vec::new();
    for (g, ids) in FAMILY_GROUPS {
        v.push(MItem { label: g.to_string(), id: -1 });
        for &i in ids {
            v.push(MItem { label: FAMILY_NAMES[i as usize].to_string(), id: i });
        }
    }
    v
}
