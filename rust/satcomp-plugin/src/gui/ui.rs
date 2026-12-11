//! Port of the JSFX `@gfx` section: widget kit (cell, btn, selector, ...), the sat / comp / EQ viewports,
//! meters and the main layout. Immediate mode with the same `act` / `press` drag logic as the JSFX.

use satcomp_ui::canvas::Canvas;
use satcomp_ui::fft::fft;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::appearance::{self, AppState, AppearanceUi, CellGrid, Rect};
use crate::params::{SatCompParams, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::biquad::{eq_coef, mag_db};
use satcomp_dsp::eq::{decode_band, decode_tilt, kind_of, ui_idx};
use satcomp_dsp::shapers::{shaper_name, shaper_step, shaper_step_clamped, Curve, ShaperLut, CUSTOM, MAX_PTS, MENU_ORDER, MIN_GAP, SHAPER_NAMES};
use satcomp_dsp::GainComputer;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

enum MenuKind {
    Shape,
    Palette,
    Size,
    Panel,
    Preset,
}

/// kind: 0 selectable item, 1 header (dim, not selectable), 2 separator
#[derive(Clone)]
struct MItem {
    label: String,
    kind: u8,
    id: i32,
}

/// ASYM slider drag (viewport-style act id: released with the mouse)
const MENU_ROWS: usize = 18;
const MENU_ROW_H: f32 = 14.0;

/// Window scale steps (percent of the 560x336 base size).
const SIZES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];
/// EQ view Q brackets: distance from the node at max Q, and the extra span down to min Q (pixels; SatEQ's 9 / 70 scaled to
/// this smaller plot)
const EQ_QB_MIN: f32 = 8.0;
const EQ_QB_SPAN: f32 = 40.0;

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

mod ccurve;
mod help;
mod scope;

#[cfg(test)]
pub(crate) use help::copy as help_copy;

pub struct State {
    /// widget interaction state (satcomp-ui); `State` derefs to it
    pub kit: Kit,
    /// packed scope settings (see scope.rs)
    scope_cfg: i32,
    /// packed compressor-plot view (see ccurve.rs): floor and ceiling of both axes
    cc_cfg: i32,
    /// compressor-plot floor / ceiling label drag start: (mouse y, start step)
    cc_drag: (f32, usize),
    /// steady scope scrolling: eased read position (bucket index) and the time of the last frame
    scope_clk: satcomp_ui::scroll::ScrollClock,
    /// animation values from the audio thread, replayed in audio time (see satcomp-ui/src/meter.rs)
    meter: satcomp_ui::meter::MeterReader,
    meter_t: f64,
    scope_t: f64,
    /// scope viewport drag start: (mouse x, mouse y, window step, ceiling step)
    scope_drag: (f32, f32, usize, usize),
    /// ASYM drag anchor: (mouse y, value 0..1) at the press
    /// colour themes, theme editor and About-page state (satcomp-ui)
    pub app: AppState,
    pub dummy_params: Arc<SatCompParams>,
    pub dummy_shared: Arc<Shared>,
    pub pal: usize,
    pub light: bool,
    /// UI font index (FONT_NAMES)
    pub face: usize,
    /// time of a logo click waiting out the double-click window (then it cycles the colour scheme)
    logo_pend: f64,
    // interaction
    vt1: usize,
    vt2: usize,
    gdx: f32,
    gdy: f32,
    tacc: f32,
    tlast: f32,
    menu: Option<Menu>,
    // per-frame input (logical units)
    // meters
    gr_disp: f32,
    gr_hold: f32,
    gr_hold_t: f64,
    gr_ri: usize,
    /// upward compressor lift (dB): decaying display value and its hold, like the gr_* ones
    gl_disp: f32,
    gl_hold: f32,
    gl_hold_t: f64,
    ovl: f32,
    ovr: f32,
    hl_l: f32,
    hl_r: f32,
    hl_l_t: f64,
    hl_r_t: f64,
    opk_max: f32,
    clip_lat: bool,
    /// post-saturator level meter: decaying level and the last time it clipped (accent, held 1 s)
    sat_lv: f32,
    /// the pointer's y on the last frame of a THRESH drag on the level meter (shift = fine moves from it)
    thr_my: f32,
    sat_clip_t: f64,
    /// limiter gain reduction (dB): decaying display value
    lim_disp: f32,
    // readouts (refresh ~8x/s)
    rd_last: f64,
    rd_tick: bool,
    rd_gr: f32,
    rd_gl: f32,
    rd_lim: f32,
    rd_pk: f32,
    rd_rms: f32,
    rd_diff: f32,
    rd_lk: f32,
    rd_mt: f32,
    rd_sat: f32,
    rd_ghr: f32,
    rd_lvl: f32,
    // EQ page
    eqv: usize,
    /// per stage, the band whose node was clicked last (it shows the Q brackets); -1 = none yet
    eq_sel: [i32; 2],
    eq_page: bool,
    ex0: f32,
    epw: f32,
    ey0: f32,
    eph: f32,
    enx: [f32; 3],
    eny: [f32; 3],
    ekd: [u8; 3],
    dsc: [[f64; 5]; 5],
    dsa: [bool; 5],
    et_t: f32,
    et_p: f32,
    spk: Vec<f32>,
    spec_t: f64,
    fwin: Vec<f32>,
    // sat plot
    lut: ShaperLut,
    /// custom-curve draw mode (pencil) and the point being dragged
    curve_edit: bool,
    /// draw view tool: true = symmetry (odd curve), false = free draw
    sym_mode: bool,
    /// with symmetry: true = even (Y mirror, `f(-x) = f(x)`), false = odd (point mirror)
    even: bool,
    /// shape was observed as Custom since the draw view opened (host writes land a frame or more later)
    edit_seen: bool,
    cpt: usize,
    // window resize grip
    resizing: bool,
    resize_off: (f32, f32),
    pub ptr_pt: (f32, f32),
    /// egui screen size in points (what the host window has actually become so far)
    pub win_pt: (f32, f32),
    // presets
    factory: Vec<Preset>,
    user: Vec<(String, std::path::PathBuf)>,
    /// 1 = load dialog, 2 = save dialog (run after the frame is drawn, they block)
    pending: u8,
    /// result slot of a file dialog running on a worker thread (never block the UI/host thread in a modal)
    dlg: Option<Arc<parking_lot::Mutex<Dlg>>>,
    /// preset the edit marker compares against (cached by name), and the post-load settle time
    base: Option<(String, Preset)>,
    hold_until: f64,
}

impl State {
    /// Per-frame input snapshot (positions in logical canvas units). Computes press edges like the JSFX.
    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        // The egui clock restarts from 0 whenever the editor window is reopened, but this State lives on. Re-base every
        // stored timestamp, otherwise `now - last` stays negative and the ~8 Hz readouts (PK, RMS, GR) stay frozen.
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            self.rd_last = now;
            self.scope_t = now;
            self.meter_t = now;
            self.hl_l_t = now;
            self.hl_r_t = now;
            self.gr_hold_t = now;
            self.gl_hold_t = now;
            self.sat_clip_t = -10.0;
            self.hold_until = now;
            self.spec_t = now;
        }
    }

    pub fn new(pal: usize, light: bool, face: usize, params: &SatCompParams) -> Self {
        let mut kit = Kit::new(TABLE.iter().map(|e| e.0).max().unwrap_or(0) + 1);
        let meta = &mut kit.meta;
        for &(n, _, mn, mx, df) in TABLE {
            meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: 1.0 };
        }
        let mut sp = |n: usize, mode: u8, snap: u8, step: f32| {
            meta[n].mode = mode;
            meta[n].snap = snap;
            meta[n].step = step;
        };
        sp(2, 0, 0, 0.5);
        sp(3, 0, 0, 1.0);
        sp(69, 0, 0, 1.0);
        sp(71, 0, 0, 0.1);
        sp(4, 1, 1, 1.0);
        sp(5, 1, 2, 10.0);
        sp(6, 1, 2, 10.0);
        sp(8, 0, 0, 0.1);
        sp(9, 1, 2, 0.1);
        sp(10, 1, 0, 0.01);
        sp(11, 1, 2, 1.0);
        sp(12, 0, 0, 1.0);
        sp(13, 0, 0, 0.1);
        sp(14, 0, 0, 1.0);
        sp(15, 0, 0, 1.0);
        sp(16, 2, 1, 1.0);
        sp(18, 0, 0, 1.0);
        sp(19, 0, 0, 1.0);
        sp(20, 0, 0, 0.1);
        sp(21, 0, 0, 1.0);
        sp(22, 0, 0, 0.1);
        sp(25, 0, 0, 1.0);
        sp(27, 0, 0, 0.1);
        sp(59, 0, 0, 0.1);
        sp(64, 0, 0, 0.1);
        sp(65, 1, 1, 1.0);
        sp(66, 1, 2, 10.0);
        sp(67, 0, 0, 1.0);
        for st in 0..2 {
            let base = 29 + st * 15;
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
        let fwin = (0..4096).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / 4096.0).cos()).collect();
        let mut st = Self {
            kit,
            pal,
            light,
            face,
            scope_cfg: params.scope.load(Ordering::Relaxed),
            cc_cfg: params.ccurve.load(Ordering::Relaxed),
            cc_drag: (0.0, 0),
            scope_clk: Default::default(),
            meter: satcomp_ui::meter::MeterReader::new(vec![satcomp_ui::meter::Kind::Peak(0.15), satcomp_ui::meter::Kind::Peak(0.15), satcomp_ui::meter::Kind::Peak(0.15), satcomp_ui::meter::Kind::State]),
            meter_t: 0.0,
            scope_t: 0.0,
            scope_drag: (0.0, 0.0, 0, 0),
            app: AppState::new(),
            dummy_params: Arc::new(SatCompParams::from_defaults(None)),
            dummy_shared: Arc::new(Shared::new()),
            logo_pend: -1.0,
            vt1: 0,
            vt2: 0,
            gdx: 0.0,
            gdy: 0.0,
            tacc: 0.0,
            tlast: 0.0,
            menu: None,
            gr_disp: 0.0,
            gr_hold: 0.0,
            gr_hold_t: 0.0,
            gr_ri: 0,
            gl_disp: 0.0,
            gl_hold: 0.0,
            gl_hold_t: 0.0,
            ovl: 0.0,
            ovr: 0.0,
            hl_l: 0.0,
            hl_r: 0.0,
            hl_l_t: 0.0,
            hl_r_t: 0.0,
            opk_max: 0.0,
            clip_lat: false,
            sat_lv: 0.0,
            thr_my: 0.0,
            sat_clip_t: -10.0,
            lim_disp: 0.0,
            rd_last: 0.0,
            rd_tick: false,
            rd_gr: 0.0,
            rd_gl: 0.0,
            rd_lim: 0.0,
            rd_pk: 0.0,
            rd_rms: 0.0,
            rd_diff: 0.0,
            rd_lk: 0.0,
            rd_mt: 0.0,
            rd_sat: 0.0,
            rd_ghr: 0.0,
            rd_lvl: -100.0,
            eqv: 0,
            eq_sel: [-1; 2],
            eq_page: false,
            ex0: 0.0,
            epw: 0.0,
            ey0: 0.0,
            eph: 0.0,
            enx: [0.0; 3],
            eny: [0.0; 3],
            ekd: [4; 3],
            dsc: [[0.0; 5]; 5],
            dsa: [false; 5],
            et_t: 0.0,
            et_p: 600.0,
            spk: vec![-140.0; 2049],
            spec_t: 0.0,
            fwin,
            lut: ShaperLut::new(0),
            curve_edit: false,
            sym_mode: true,
            even: false,
            edit_seen: false,
            cpt: 0,
            resizing: false,
            resize_off: (0.0, 0.0),
            ptr_pt: (0.0, 0.0),
            win_pt: (560.0, 336.0),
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
}

impl State {
    /// Colours the canvas draws with: the editor preview while editing, else the active scheme.
    pub fn colors(&self) -> [f32; 9] {
        self.app.colors(self.pal, self.light)
    }

    /// nih-plug builds the editor (and so this state) when the plug-in is created, BEFORE the host restores the project's
    /// saved parameters. Re-read the saved look every time the window opens, otherwise a project reopens on the defaults.
    pub fn sync_look(&mut self, params: &SatCompParams) {
        let (pal, light) = initial_palette(params);
        self.pal = pal;
        self.light = light;
        self.face = satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed));
        self.scope_cfg = params.scope.load(Ordering::Relaxed);
        self.cc_cfg = params.ccurve.load(Ordering::Relaxed);
        self.restore_custom(params);
    }

    /// A project that used a user theme: resolve it from the themes file or the project copy.
    pub fn restore_custom(&mut self, params: &SatCompParams) {
        let pal = self.app.restore_custom(self.pal, &params.custom_theme.lock());
        if pal != self.pal || pal >= satcomp_ui::canvas::PALETTES.len() {
            self.pal = pal;
            params.palette_v2.store(pal as i32, Ordering::Relaxed);
        }
    }

    /// Constant meter / readout values for the dummy page (set every frame, the draw code then settles on them).
    pub fn fill_dummy(&self) {
        let d = &self.dummy_shared;
        d.gr_pk.store(3.5, Ordering::Relaxed);
        d.opk[0].store(1.0, Ordering::Relaxed);
        d.opk[1].store(0.5, Ordering::Relaxed);
        d.clip.store(true, Ordering::Relaxed);
        d.vz_lv.store(0.3, Ordering::Relaxed);
        d.mn_lv.store(0.5, Ordering::Relaxed);
        d.fms.store(0.05, Ordering::Relaxed);
        d.diff_disp.store(2.0, Ordering::Relaxed);
        d.sat_db.store(2.0, Ordering::Relaxed);
        d.sat_vz.store(0.3, Ordering::Relaxed);
        d.sat_pk.store(0.4, Ordering::Relaxed);
        d.lim_gr_pk.store(1.5, Ordering::Relaxed);
        for _ in 0..16 {
            d.meter.push([0.3, 0.3, 0.5, 2.0, 0.0, 0.0]);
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
    pub params: &'a SatCompParams,
    pub setter: &'a ParamSetter<'a>,
    pub shared: &'a Shared,
    pub dsp: satcomp_dsp::Params,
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
        self.fmt_slot(n, v)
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
    fn plugin_key(&self) -> &'static str {
        "satcomp"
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
            concat!("SatComp-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/manual/SatComp/SatComp-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf")),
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

/// About page copy (docs/abouttextcopy.md). Each inner slice is one paragraph, each string one source line.
const ABOUT_TEXT: &[&[&str]] = &[
    &[
        "A waveshaping saturator with compressor and 2-stage 3-band EQ.",
        "Made with bricking intentions (:",
    ],
    &[
        "The saturator module gives the compressor more spice to squash.",
        "[Click] the top-right pencil icon to enter custom draw mode",
        "[Click] the lower-right [SAT Value] to auto-match the gain",
    ],
    &[
        "The [SAT Button] in the header switches the saturator off.",
        "The compressor then works on the clean signal, with the same latency.",
    ],
    &[
        "Compressor modes:",
        "- [DWNWARD]: squashes",
        "- [UPWARD]: lifts the quiet bits",
        "- [UP/DWN]: does both",
        "[RNGE Slider] caps how far the lift goes.",
    ],
    &[
        "The [PRE-COMP Tab] and [POST-COMP Tab] 3-band EQs refine the tone.",
        "The output module sets the final gain.",
        "[Drag] a node in the EQ view for frequency and gain",
        "[Drag] the brackets of the last clicked node for Q",
    ],
];
/// Lines under the shared Misc Controls block on the About page.
const ABOUT_MISC: &[&str] = &[
    "[Click] the [GR Meter] to cycle its range",
    "[Click] the output meter to reset its peak and clip readout",
    "[Drag] the level meter beside [THRESH Slider] to set the threshold",
    "[Shift-drag] it for fine steps",
    "[Right-click] an empty part of the panel: [RESET SCALE Option]",
];

/// Changelog, newest first. Keep each entry to two short sentences or fewer.
const CHANGELOG: &[(&str, &[&str])] = &[
    ("v0.5.5", &["UI SCALE goes down to 75%.", "SAT in the header switches the saturator on or off. Off, the signal passes untouched, with the same latency.", "Drag the level meter beside THRESH to set the threshold (Shift = fine, double-click resets).", "Lines and boxes are pixel-sharp at every UI scale (1 or 2 screen pixels).", "MIX shows its amount as a faint fill behind the value, and OUT GAIN is a lit block.", "The theme editor keeps a live preview of the display, and the keyboard popup takes typing from the computer keyboard (in REAPER, enable Send all keyboard input to plug-in in the FX window).", "Right-click an empty part of the panel for RESET SCALE: it redraws the window at the screen's current scale (after a Mac wakes, or a move to another screen).", "The saturator settles faster and cleaner after silence and uses less CPU while idle. New factory presets."]),
    ("v0.5.4", &["Compressor modes: DWNWARD as before, UPWARD lifts quiet parts below the threshold (up to RNGE), UP/DWN does both. The GR meter, the compressor plot and the scope follow the mode.", "Two new shapers, Ratio 2:1 and Ratio 4:1, and one ASYM for the saturator that evens out lopsided saturation.", "A help overlay: click ? at the end of the preset bar, then point at any control for a short description of it.", "Preferences: a sans-serif mode for the UI font (FONT MONO | SANS) with its own face for the numbers, and a STARTUP SCALE every new instance opens at. Shift + click on the logo rolls a random colour scheme and font.", "The draw view shows the stretch of the curve the signal reaches."]),
    ("v0.5.3", &["The draw view takes 20 points (was 10) and gets an EVEN tool next to ODD: it mirrors the drawn half across the Y axis.", "Buttons and switches light up under the pointer, and the header has a redrawn icon with the version next to the name.", "The saturator's oversampling filters are faster, so it uses less CPU with the same sound.", "The compressor plot has CEIL and FLOOR labels to rescale it (up to +18 dB, with a dashed 0 dB line, so a clipped signal is visible), dB legends, and a draggable curve: the line above the threshold sets the ratio, the line below it the threshold."]),
    ("v0.5.2", &["BYPASS is now a plain bypass: the dry input comes back at its own level, no longer scaled to the processed loudness (which could peak up to +10 dB with a hot saturator), and the BYP readout is gone.", "New output limiter: a true-peak brickwall at -0.2 dBTP, on by default (LIM button). Its gain reduction shows in the LIM readout, and it adds about 2 ms of latency that is always reported to the host.", "New thin level meter after the saturator that turns accent when it clips. The compressor GR number now sits at the top of the GR meter.", "The signal flow shows the limiter. INIT now starts with drive 0 and threshold 0.", "Better saturator: the even-order part of the waveshaper no longer drags DC and sub-bass pulses into the signal, so lopsided shapers and custom curves keep their grit with far calmer peaks. New ASYM slider under the plot sets how much of the even part each shaper keeps (stored per shaper, saved with presets).", "INIT sounds slightly cleaner in the lows with Tube, Diode, Rectify, Asym Fold and Custom.", "The saturator's OUT GAIN cell is now called SAT GAIN (same parameter)."]),
    ("v0.5.1", &["Fixed a loud thump when the plug-in is enabled or the window regains focus.", "New Appearance tab under About: colour mode, a scheme list with swatches, six fonts and a custom theme editor with a colour picker.", "New waveform scope (transient meter): click the icon in the compressor plot corner for a half or full wave view with the gain reduction stacked in the accent colour. Drag the view to change the window and ceiling (+2 dB to -14 dB).", "Sulfur and Matcha were replaced by Genesis and Suika.", "The oversampling OFF button now reads x1."]),
    ("v0.5", &["Added a sidechain input with key gain, HP, LP, a solo monitor and KEY MIX.", "Every colour scheme now has a light mode: double-click the icon or use the scheme menu.", "LP filters now reach down to 200 Hz."]),
    ("v0.4.1", &["Fixed the PK readout and peak reset after reopening the window."]),
    ("v0.4", &["Rebuilt as VST3 and CLAP with presets and window resize.", "Added a custom waveshaper, 20 colour schemes and this page."]),
    ("v0.3", &["Added two 3-band EQ stages with tilt and a spectrum view.", "Added lookahead and a GAIN MATCH button."]),
    ("v0.2", &["Added a grid UI, bypass, meters and a delta monitor.", "Added Sat Mix, Sat Out and 14 saturator shapes."]),
    ("v0.1", &["First prototype with a saturator and a compressor."]),
];

/// Crate version for the header: "0.4" for 0.4.0, "0.4.1" for a patch release.
/// Palette index and light flag to start with. Projects saved before 0.5 only have the legacy `palette` index (the old
/// table order), which is mapped to (new index, light) once and then stored in `palette-v2`.
pub fn initial_palette(p: &crate::params::SatCompParams) -> (usize, bool) {
    // old index -> (new index, light): old White is Mono's light mode, old Bananas/Apricot/Berry/Matcha were light-BG schemes
    const MIGRATE: [(usize, bool); 20] = [
        (0, false), (0, true), (2, false), (3, false), (4, false), (5, false), (6, false), (8, false), (9, false), (10, false),
        (7, true), (11, false), (12, false), (13, false), (14, false), (15, false), (16, true), (17, true), (18, false), (19, true),
    ];
    let v2 = p.palette_v2.load(Ordering::Relaxed);
    if v2 >= 0 {
        return (v2 as usize, p.light.load(Ordering::Relaxed)); // >= 20 = a user theme, resolved in State::restore_custom
    }
    let old = p.palette.load(Ordering::Relaxed).clamp(0, 19) as usize;
    let (i, l) = MIGRATE[old];
    p.palette_v2.store(i as i32, Ordering::Relaxed);
    p.light.store(l, Ordering::Relaxed);
    (i, l)
}

fn version_short() -> String {
    if cfg!(test) {
        return "TEST".into(); // keeps the UI golden independent of release version bumps
    }
    let v = env!("CARGO_PKG_VERSION");
    v.strip_suffix(".0").unwrap_or(v).to_string()
}

use appearance::blink;

impl<'a> Gui<'a> {
    /// Push the active scheme's colours into the canvas.
    fn apply_pal(&mut self) {
        let a = self.app.scheme_cols(self.pal, self.light);
        self.cv.bk = [a[0], a[1], a[2]];
        self.cv.fg = [a[3], a[4], a[5]];
        self.cv.ac = [a[6], a[7], a[8]];
    }

    // ------------------------------------------------------------------ params (slider-number addressing)
    fn refresh_dsp(&mut self) {
        self.env.dsp = self.s.live_dsp(self.env.params);
    }

    // ------------------------------------------------------------------ formatting
    fn fmt_slot(&self, n: usize, v: f32) -> String {
        if (29..=58).contains(&n) {
            let o = (n - 29) % 15;
            return if o < 12 {
                match o % 4 {
                    1 => {
                        if v >= 10000.0 {
                            format!("{:.0}kHz", v * 0.001)
                        } else if v >= 1000.0 {
                            format!("{:.1}kHz", v * 0.001)
                        } else {
                            format!("{:.0}Hz", v)
                        }
                    }
                    2 => {
                        if v.abs() < 0.05 {
                            "0.0dB".into()
                        } else {
                            format!("{:+.1}dB", v)
                        }
                    }
                    _ => format!("{:.2}", v),
                }
            } else if o == 13 {
                if v >= 1000.0 {
                    format!("{:.1}kHz", v * 0.001)
                } else {
                    format!("{:.0}Hz", v)
                }
            } else if v.abs() < 0.05 {
                "0.0dB".into()
            } else {
                format!("{:+.1}dB", v)
            };
        }
        match n {
            59 => {
                if v < 0.05 {
                    "OFF".into()
                } else {
                    format!("{:.1}ms", v)
                }
            }
            2 | 12 | 14 | 15 | 17 | 18 | 19 | 21 | 25 | 67 | 69 => format!("{:.0}%", v),
            3 => format!("{:+.0}%", v),
            4 | 16 | 65 => {
                if v <= if n == 4 || n == 65 { 20.5 } else { 15.0 } {
                    "OFF".into()
                } else {
                    format!("{:.0}Hz", v)
                }
            }
            5 | 6 | 66 => {
                if v >= 19900.0 {
                    "OFF".into()
                } else if n != 6 && v < 1000.0 {
                    format!("{:.0}Hz", v)
                } else {
                    format!("{:.1}k", v * 0.001)
                }
            }
            8 => format!("{:.1}dB", v),
            9 => {
                if v >= 19.9 {
                    "INF".into()
                } else {
                    format!("{:.1}:1", v)
                }
            }
            10 => {
                if v < 1.0 {
                    format!("{:.2}ms", v)
                } else {
                    format!("{:.1}ms", v)
                }
            }
            11 => {
                if v >= 1990.0 {
                    "AUTO".into()
                } else if v >= 1000.0 {
                    format!("{:.2}s", v * 0.001)
                } else {
                    format!("{:.0}ms", v)
                }
            }
            13 | 71 => format!("{:.1}", v), // the compact KNEE / RNGE rows: the unit does not fit
            20 => format!("{:.1}dB", v),
            22 | 27 | 64 => format!("{:+.1}dB", v),
            _ => format!("{:.1}", v),
        }
    }

    // ------------------------------------------------------------------ widgets
    fn open_menu(&mut self, kind: MenuKind, x: f32, y: f32, items: Vec<String>, checked: usize) {
        let items = items.into_iter().enumerate().map(|(i, label)| MItem { label, kind: 0, id: i as i32 }).collect();
        self.menu = Some(Menu { kind, x, y, items, checked: checked as i32, scroll: 0 });
    }

    /// shape selector: [<] NAME [>]
    fn selector(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        let aw = 16.0;
        let cy = y + h * 0.5;
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let mut sel = (self.sget(n) + 0.5).floor() as i32;
        if hv && self.wheel != 0 {
            self.click_set(n, shaper_step_clamped(sel, if self.wheel > 0 { -1 } else { 1 }) as f32);
        }
        if hv && self.press && self.act == 0 {
            if self.mx < x + aw {
                self.click_set(n, shaper_step(sel, -1) as f32);
            } else if self.mx >= x + w - aw {
                self.click_set(n, shaper_step(sel, 1) as f32);
            } else {
                let items = MENU_ORDER.iter().map(|&i| MItem { label: SHAPER_NAMES[i as usize].to_string(), kind: 0, id: i }).collect();
                self.menu = Some(Menu { kind: MenuKind::Shape, x, y: y + h, items, checked: sel, scroll: 0 });
            }
            self.press = false;
        }
        sel = (self.sget(n) + 0.5).floor() as i32;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(2);
        let name = shaper_name(sel).to_uppercase();
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, &name);
    }

    /// filter glyphs traced from svg/*.svg. kind: 0 HPF, 1 LPF, 2 low shelf, 3 high shelf, 4 bell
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

    /// header logo: left click = next colour scheme, right click = scheme dropdown
    fn logo(&mut self, x: f32, y: f32) {
        let hv = self.hit(x, y, 20.0, 20.0);
        if hv && self.shift && self.press && self.act == 0 {
            // shift + click: the dice, a random colour scheme and font
            self.roll_dice();
            self.logo_pend = -1.0;
            self.press = false;
        }
        if hv && self.press && self.act == 0 {
            // single click = next scheme (after the double-click window), double click = light/dark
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
        // plug-in icon in a 20 x 20 plate: fill = BG, stroke = UI (so light mode inverts it with the scheme)
        self.setc(false);
        // hovering inverts the icon (a plate in the UI colour, or back to the outline in light mode): it is clickable
        // (the dice plate is always the filled one: a die face in the background colour)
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
            self.cv.logo_art(0, x, y);
        }
        self.setc(false);
    }

    fn diff_box(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, "IN>OUT");
        self.cv.set_font(2);
        let s = format!("{:+.1}dB", self.rd_diff);
        self.cv.textc_n(x, y + (h * 0.4 + 1.0).floor(), w, &s);
        let cx = x + (w * 0.5).floor();
        let d = self.mval(3).clamp(-12.0, 12.0) / 12.0;
        let bw = (d.abs() * (w * 0.5 - 3.0)).floor();
        if d >= 0.0 {
            self.cv.fill(cx, y + h - 4.0, bw, 2.0);
        } else {
            self.cv.fill(cx - bw, y + h - 4.0, bw, 2.0);
        }
        self.cv.fill(cx, y + h - 6.0, 1.0, 5.0);
    }

    // ------------------------------------------------------------------ meters
    /// Compressor meter; click cycles the range (3 / 6 / 12 / 18 dB). Its look follows Comp Mode: DWNWARD = the gain reduction
    /// falling from the top (accent), UPWARD = the lift rising from the bottom (gain colour), UP/DWN = centre-tapped (as SatXComp).
    fn draw_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let g = self.env.shared.gr_pk.swap(0.0, Ordering::Relaxed);
        self.gr_disp = g.max(self.gr_disp * 0.9);
        let lg = self.env.shared.lim_gr_pk.swap(0.0, Ordering::Relaxed);
        self.lim_disp = lg.max(self.lim_disp * 0.9);
        if g >= self.gr_hold {
            self.gr_hold = g;
            self.gr_hold_t = self.now;
        } else if self.now - self.gr_hold_t > 1.0 {
            self.gr_hold = (self.gr_hold - 0.4).max(0.0);
        }
        let l = self.env.shared.gl_pk.swap(0.0, Ordering::Relaxed);
        self.gl_disp = l.max(self.gl_disp * 0.9);
        if l >= self.gl_hold {
            self.gl_hold = l;
            self.gl_hold_t = self.now;
        } else if self.now - self.gl_hold_t > 1.0 {
            self.gl_hold = (self.gl_hold - 0.4).max(0.0);
        }
        if self.hit(x, y, w, h) && self.press && self.act == 0 {
            self.gr_ri = if self.gr_ri >= 3 { 0 } else { self.gr_ri + 1 };
            self.press = false;
        }
        let mode = (self.sget(70) + 0.5).floor().clamp(0.0, 2.0) as i32;
        if mode == 1 {
            self.draw_lift_meter(x, y, w, h);
            return;
        } else if mode == 2 {
            self.draw_updown_meter(x, y, w, h);
            return;
        }
        let rng = |i: usize| [3.0f32, 6.0, 12.0, 18.0][i.min(3)];
        while self.gr_ri < 3 && self.gr_disp > rng(self.gr_ri) {
            self.gr_ri += 1;
        }
        let rg = rng(self.gr_ri);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.setc(true);
        self.cv.fill(x + 1.0, y + 1.0, w - 2.0, ((h - 2.0) * (self.gr_disp / rg).min(1.0)).floor());
        self.setc(false);
        let hp = y + 1.0 + ((h - 3.0) * (self.gr_hold / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, hp, w - 2.0, 1.0);
        self.cv.set_font(1);
        // compressor GR as a number in a window at the top of the bar (positive, like the bar)
        self.cv.setbg();
        self.cv.fill(x + 1.0, y + 1.0, w - 2.0, 11.0);
        self.setc(false);
        self.cv.fill(x + 1.0, y + 12.0, w - 2.0, 1.0);
        let gs = format!("{:.1}", self.rd_gr);
        self.cv.textc_n(x, y + 3.0, w, &gs);
        let mj = if rg == 3.0 { 1.0 } else if rg == 6.0 { 2.0 } else if rg == 12.0 { 3.0 } else { 6.0 };
        let stp = if rg <= 6.0 { 0.5 } else { 1.0 };
        let cnt = (rg / stp) as i32;
        for j in 1..=cnt {
            let v = j as f32 * stp;
            let ty = y + 1.0 + (h - 2.0) * (v / rg);
            let major = v == v.floor() && (v.floor() % mj) == 0.0;
            if major {
                self.cv.fill(x + w - 5.0, ty, 4.0, 1.0);
                let s = format!("{}", v as i32);
                self.cv.text_n(x + 2.0, (ty - 4.0).min(y + h - 11.0), &s);
            } else {
                self.cv.fill(x + w - 3.0, ty, 2.0, 1.0);
            }
        }
    }

    /// Colour of gain that is ADDED (the upward compressor's lift): the inverse of the accent, as SatXComp.
    pub(super) fn gain_colour(&self) -> [f32; 3] {
        satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac)
    }

    /// the lift as the meters' number window shows it
    fn lift_str(l: f32) -> String {
        if l >= 9.95 { format!("+{:.0}", l) } else if l > 0.04 { format!("+{:.1}", l) } else { "0.0".to_string() }
    }

    /// UPWARD: the lift rises from the bottom in the gain colour, its number (gain colour) in the window at the top.
    fn draw_lift_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let rng = |i: usize| [3.0f32, 6.0, 12.0, 18.0][i.min(3)];
        while self.gr_ri < 3 && self.gl_disp > rng(self.gr_ri) {
            self.gr_ri += 1;
        }
        let rg = rng(self.gr_ri);
        let inv = self.gain_colour();
        let bot = y + h - 1.0;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.setrgb(inv);
        let up = ((h - 2.0) * (self.gl_disp / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, bot - up, w - 2.0, up);
        self.setc(false);
        let hp = bot - 1.0 - ((h - 3.0) * (self.gl_hold / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, hp, w - 2.0, 1.0);
        self.cv.set_font(1);
        self.cv.setbg();
        self.cv.fill(x + 1.0, y + 1.0, w - 2.0, 11.0);
        self.setc(false);
        self.cv.fill(x + 1.0, y + 12.0, w - 2.0, 1.0);
        let gs = Self::lift_str(self.rd_gl);
        self.cv.setrgb(inv);
        self.cv.textc_n(x, y + 3.0, w, &gs);
        self.setc(false);
        let mj = if rg == 3.0 { 1.0 } else if rg == 6.0 { 2.0 } else if rg == 12.0 { 3.0 } else { 6.0 };
        let stp = if rg <= 6.0 { 0.5 } else { 1.0 };
        for j in 1..=((rg / stp) as i32) {
            let v = j as f32 * stp;
            let ty = bot - (h - 2.0) * (v / rg);
            if ty < y + 13.0 {
                continue; // under the number window
            }
            if v == v.floor() && (v.floor() % mj) == 0.0 {
                self.cv.fill(x + w - 5.0, ty, 4.0, 1.0);
                let s = format!("{}", v as i32);
                self.cv.text_n(x + 2.0, (ty + 2.0).clamp(y + 14.0, y + h - 11.0), &s);
            } else {
                self.cv.fill(x + w - 3.0, ty, 2.0, 1.0);
            }
        }
    }

    /// UP/DWN: centre-tapped, as SatXComp. The lift grows up from the centre line (gain colour, number window at the top), the
    /// reduction grows down from it (accent, number window at the bottom).
    fn draw_updown_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let rng = |i: usize| [3.0f32, 6.0, 12.0, 18.0][i.min(3)];
        let peak = self.gl_disp.max(self.gr_disp);
        while self.gr_ri < 3 && peak > rng(self.gr_ri) {
            self.gr_ri += 1;
        }
        let rg = rng(self.gr_ri);
        let inv = self.gain_colour();
        let cy = y + (h * 0.5).floor();
        let half = ((h - 2.0) * 0.5).floor();
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.setrgb(inv);
        let up_px = (half * (self.gl_disp / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, cy - up_px, w - 2.0, up_px);
        self.setc(true);
        let dn_px = (half * (self.gr_disp / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, cy + 1.0, w - 2.0, dn_px);
        self.setc(false);
        let hu = cy - (half * (self.gl_hold / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, hu, w - 2.0, 1.0);
        let hd = cy + 1.0 + (half * (self.gr_hold / rg).min(1.0)).floor();
        self.cv.fill(x + 1.0, hd, w - 2.0, 1.0);
        self.cv.fill(x + 1.0, cy, w - 2.0, 1.0);
        self.cv.set_font(1);
        // number windows: the lift at the top (gain colour), the reduction at the bottom (accent)
        for (top, ny) in [(true, y + 1.0), (false, y + h - 12.0)] {
            self.cv.setbg();
            self.cv.fill(x + 1.0, ny, w - 2.0, 11.0);
            self.setc(false);
            self.cv.fill(x + 1.0, if top { y + 12.0 } else { y + h - 13.0 }, w - 2.0, 1.0);
        }
        let gs = Self::lift_str(self.rd_gl);
        self.cv.setrgb(inv);
        self.cv.textc_n(x, y + 3.0, w, &gs);
        let r = self.rd_gr;
        let rs = if r > 0.04 { format!("-{:.1}", r) } else { "0.0".to_string() };
        self.setc(true);
        self.cv.textc_n(x, y + h - 10.0, w, &rs);
        self.setc(false);
        let mj = if rg == 3.0 { 1.0 } else if rg == 6.0 { 2.0 } else if rg == 12.0 { 3.0 } else { 6.0 };
        let stp = if rg <= 6.0 { 0.5 } else { 1.0 };
        for j in 1..=((rg / stp) as i32) {
            let v = j as f32 * stp;
            let off = (half + 1.0) * (v / rg);
            for ty in [cy + off, cy - off] {
                if ty < y + 13.0 || ty > y + h - 13.0 {
                    continue; // under a number window
                }
                if v == v.floor() && (v.floor() % mj) == 0.0 {
                    self.cv.fill(x + w - 5.0, ty, 4.0, 1.0);
                    let s = format!("{}", v as i32);
                    self.cv.text_n(x + 2.0, (ty - 4.0).clamp(y + 14.0, y + h - 24.0), &s);
                } else {
                    self.cv.fill(x + w - 3.0, ty, 2.0, 1.0);
                }
            }
        }
    }

    /// Thin summed post-saturator level (solid fill, -48..0 dB). The whole meter turns accent while the saturator output
    /// is over 0 dBFS, held for 1 s after the last clip.
    fn sat_vu(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let pk = self.env.shared.sat_pk.swap(0.0, Ordering::Relaxed);
        self.sat_lv = pk.max(self.sat_lv * 0.85);
        if pk >= 1.0 {
            self.sat_clip_t = self.now;
        }
        let clip = self.now - self.sat_clip_t < 1.0;
        let lvf = |v: f32| ((8.6858896 * v.max(0.0000001).ln() + 48.0) / 48.0).clamp(0.0, 1.0);
        self.setc(clip);
        self.cv.boxr(x, y, w, h);
        let lh = ((h - 2.0) * lvf(self.sat_lv)).floor();
        if lh > 0.0 {
            self.cv.fill(x + 1.0, y + h - 1.0 - lh, w - 2.0, lh);
        }
        // THRESH across it (accent, past the edges): the level here is what the compressor hears
        let thr = self.sget(8);
        let ty = y + h - 2.0 - ((h - 3.0) * ((thr + 48.0) / 48.0).clamp(0.0, 1.0)).floor();
        self.setc(true);
        self.cv.fill(x - 2.0, ty, w + 4.0, 1.0);
        self.setc(false);
    }

    /// The level meter as THRESH's big handle (SatGate's input meters): press on it and the threshold jumps to the pointer,
    /// drag up / down moves it (shift = fine, from where the drag is), double-click resets it. Same -48..0 dB scale as the meter.
    fn thresh_drag(&mut self, x: f32, y: f32, w: f32, h: f32) {
        const ACT: i32 = 1220;
        let (mn, mx) = (self.meta[8].min, self.meta[8].max);
        let db_at = |my: f32| (((y + h - 2.0 - my) / (h - 3.0)).clamp(0.0, 1.0) * 48.0 - 48.0).clamp(mn, mx);
        if self.hit(x, y, w, h) && self.press && self.act == 0 && self.menu.is_none() {
            self.press = false;
            if self.dbl(ACT) {
                let df = self.meta[8].def;
                self.click_set(8, df);
                return;
            }
            self.act = ACT;
            self.vt1 = 8;
            self.vt2 = 0;
            if !self.shift {
                let v = db_at(self.my);
                self.setv(8, v);
            }
        }
        if self.act == ACT && self.down {
            let v = if self.shift { (self.sget(8) + (self.thr_my - self.my) * 0.05).clamp(mn, mx) } else { db_at(self.my) };
            if (v - self.sget(8)).abs() > 1e-4 {
                self.setv(8, v);
            }
        }
        self.thr_my = self.my;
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
        if self.hit(x, y, w, h) && self.press && self.act == 0 {
            self.opk_max = 0.0;
            self.clip_lat = false;
            self.hl_l = 0.0;
            self.hl_r = 0.0;
            self.press = false;
        }
        self.ovl = pa.max(self.ovl * 0.85);
        self.ovr = pb.max(self.ovr * 0.85);
        if pa >= self.hl_l {
            self.hl_l = pa;
            self.hl_l_t = self.now;
        } else if self.now - self.hl_l_t > 1.0 {
            self.hl_l *= 0.9;
        }
        if pb >= self.hl_r {
            self.hl_r = pb;
            self.hl_r_t = self.now;
        } else if self.now - self.hl_r_t > 1.0 {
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
    /// Compressor mode switch (DWNWARD / UPWARD / UP/DWN; click or wheel steps through them) over the RANGE slider (the most the
    /// upward part lifts; dim in the plain downward mode). As SatXComp's per-band group.
    fn up_group(&mut self, x: f32, y: f32) {
        let mode = (self.sget(70) + 0.5).floor().clamp(0.0, 2.0) as i32;
        let label = ["DWNWARD", "UPWARD", "UP/DWN"][mode as usize];
        if self.btn(x, y, 62.0, 19.0, label, (mode > 0) as u8) {
            self.click_set(70, ((mode + 1) % 3) as f32);
        } else if self.hit(x, y, 62.0, 19.0) && self.wheel != 0 {
            let nx = (mode + if self.wheel > 0 { 1 } else { -1 }).clamp(0, 2);
            if nx != mode {
                self.click_set(70, nx as f32);
            }
            self.wheel = 0;
        }
        let keep = self.dk;
        if mode == 0 {
            self.set_dk(keep * 0.5);
        }
        self.cell1(71, x, y + 18.0, 62.0, 20.0, "RNGE");
        self.set_dk(keep);
        self.setc(false);
    }

    fn draw_plot(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let dsp = self.env.dsp;
        let sat_on = dsp.drive > 0.0 || dsp.bias != 0.0;
        let pre = (dsp.drive * 0.01 * 36.0 * 0.11512925).exp() as f32;
        let bias = (dsp.bias * 0.01) as f32;
        self.lut.sync(dsp.shape, &dsp.curve);
        // static curve as heard: the shaper minus the share of its even part about the operating point (the bias) that ASYM
        // removes, y = f(v) - (1 - k) (f(v) + f(2b - v)) / 2 (the DSP's high-passes pass the whole audio band)
        let ak = dsp.asym.clamp(0.0, 100.0) * 0.01;
        let b2 = 2.0 * dsp.bias * 0.01;
        let eff = move |l: &ShaperLut, v: f64| {
            let r = 0.5 * (1.0 - ak);
            l.eval(v) * (1.0 - r) - r * l.eval(b2 - v)
        };
        // pencil (top right): toggles the custom-curve draw view; entering selects the Custom shaper so edits are audible
        let pen = self.hit(x + w - 14.0, y + 2.0, 12.0, 12.0);
        if pen && self.press && self.act == 0 {
            self.curve_edit = !self.curve_edit;
            self.edit_seen = false;
            if self.curve_edit {
                self.click_set(1, CUSTOM as f32);
                // symmetry is the default tool, unless the stored curve is lopsided: opening must not alter it
                self.sym_mode = self.env.params.curve_snapshot().is_odd();
                self.even = false;
            }
            self.press = false;
        }
        if self.curve_edit {
            if (self.sget(1) + 0.5).floor() as i32 == CUSTOM {
                self.edit_seen = true;
            } else if self.edit_seen {
                self.curve_edit = false; // another shaper was chosen
            }
        }
        let hv = self.hit(x, y, w, h) && !self.curve_edit;
        let tb = self.hit(x + w - 84.0, y + h - 14.0, 82.0, 12.0);
        if hv && self.press && self.act == 0 {
            if tb {
                sh.sat_req.store(true, Ordering::Relaxed);
                self.press = false;
            } else {
                self.begin_drag(27);
            }
        }
        if hv && self.wheel != 0 {
            self.wheel_adj(27);
        }
        self.setc(self.act == 27);
        self.cv.boxr(x, y, w, h);
        for i in 0..(w / 2.0).floor() as i32 {
            self.cv.fill(x + i as f32 * 2.0, y + (h / 2.0).floor(), 1.0, 1.0);
        }
        for i in 0..(h / 2.0).floor() as i32 {
            self.cv.fill(x + (w / 2.0).floor(), y + i as f32 * 2.0, 1.0, 1.0);
        }
        if self.curve_edit {
            self.close_glyph(x + w - 14.0, y + 2.0, pen);
        } else {
            self.pencil_glyph(x + w - 14.0, y + 2.0, false, pen);
        }
        if self.curve_edit {
            self.draw_curve_edit(x, y, w, h);
            return;
        }
        let pk = self.mval(0).min(1.0);
        let n = 64;
        let (mut lx, mut ly) = (0.0, 0.0);
        for i in 0..=n {
            let vx = -1.0 + 2.0 * i as f32 / n as f32;
            let mut vy = if sat_on { eff(&self.lut, (vx * pre + bias) as f64) as f32 } else { vx };
            vy = vy.clamp(-1.0, 1.0);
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
            let vy = (eff(&self.lut, (pk * pre + bias) as f64) as f32).clamp(-1.0, 1.0);
            self.cv.fill(x + (pk + 1.0) * 0.5 * (w - 1.0) - 1.0, y + (1.0 - (vy + 1.0) * 0.5) * (h - 1.0) - 1.0, 3.0, 3.0);
            let vy = (eff(&self.lut, (-pk * pre + bias) as f64) as f32).clamp(-1.0, 1.0);
            self.cv.fill(x + (1.0 - pk) * 0.5 * (w - 1.0) - 1.0, y + (1.0 - (vy + 1.0) * 0.5) * (h - 1.0) - 1.0, 3.0, 3.0);
            self.setc(false);
        }
        // SAT OUT level marker on the left edge (-24..+12 dB)
        let tot = self.sget(27);
        let ty = y + (1.0 - (tot.clamp(-24.0, 12.0) + 24.0) / 36.0) * (h - 3.0);
        self.setc(self.act == 27);
        self.cv.fill(x + 1.0, ty, 7.0, 2.0);
        if self.act == 27 {
            for i in 0..(w / 3.0).floor() as i32 {
                self.cv.fill(x + i as f32 * 3.0, ty, 1.0, 1.0);
            }
        }
        self.setc(false);
        self.cv.set_font(1);
        let s = format!("OUT {:+.1}dB", tot);
        self.cv.text_n(x + 3.0, y + 3.0, &s);
        let s = if sh.sat_meas.load(Ordering::Relaxed) {
            self.setc(blink(self.now));
            format!("MEAS {:.1}s", sh.sat_mt.load(Ordering::Relaxed))
        } else {
            format!("SAT {:+.1}dB", self.rd_sat)
        };
        self.cv.textr_n(x, y + h - 14.0, w - 3.0, &s);
        self.setc(false);
    }

    /// 12x12 pencil icon; lit while the draw view is open, bright on hover.
    fn pencil_glyph(&mut self, x: f32, y: f32, on: bool, hover: bool) {
        let prev = self.dk; // keep the bypass dimming of the surrounding module
        self.set_dk(prev * if on || hover { 1.0 } else { 0.6 });
        self.setc(on);
        let l = |s: &Self, a: f32, b: f32, c: f32, d: f32| s.cv.line(x + a, y + b, x + c, y + d);
        l(self, 8.0, 1.0, 10.0, 3.0); // eraser cap
        l(self, 8.0, 1.0, 1.0, 8.0); // body
        l(self, 10.0, 3.0, 3.0, 10.0);
        l(self, 1.0, 8.0, 0.0, 11.0); // tip
        l(self, 3.0, 10.0, 0.0, 11.0);
        self.set_dk(prev);
        self.setc(false);
    }

    /// Draw view of the custom curve (unity input, independent of drive/bias). Tools (top right, left of the close cross):
    /// symmetry (default) draws the right half and mirrors it through the origin, `f(-x) = -f(x)`, the pencil draws free.
    /// Left click empty space = add a point (and drag it), drag = move, double click = remove.
    /// The two end points are fixed in x and cannot be removed.
    fn draw_curve_edit(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let mut c = self.env.params.curve_snapshot();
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
                if self.dbl(200 + i as i32) && interior(i, n) {
                    hv.remove(i);
                    self.last_clk_n = 0;
                } else {
                    self.act = 160;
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
                    self.act = 160;
                    self.cpt = at;
                    self.last_clk_n = 0; // a creating click never counts towards a double click
                }
            }
            self.vt1 = 0;
            self.vt2 = 0;
            self.press = false;
        }
        if self.act == 160 && self.down && self.cpt < hv.len() {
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
            *self.env.params.custom_curve.lock() = c.pts().to_vec();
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
            let (g, b, pk, on): (f64, f64, f64, bool) = { let d = self.env.dsp; ((d.drive * 0.01 * 36.0 * 0.11512925).exp(), d.bias * 0.01, self.mval(0).min(1.0) as f64, d.drive > 0.0 || d.bias != 0.0) };
            if on && pk > 0.0005 {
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
                    self.setc(false);
                }
            }
        }
        let hot = if self.act == 160 { Some(self.cpt) } else { pick(self, &hv) };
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

    // ------------------------------------------------------------------ comp plot
    /// Sidechain control row under the compressor plot: SC gain | HP | LP | SOLO (solo = hear the key as the detector
    /// sees it, i.e. after gain/HP/LP).
    fn sc_row(&mut self, x: f32, y: f32) {
        let h = 17.0;
        let cells = [(64usize, "SC", 71.0f32), (65, "HP", 66.0), (66, "LP", 66.0)];
        let mut cx = x;
        for (n, lbl, w) in cells {
            self.help_slot(n, cx, y, w, h);
            let hv = self.hit(cx, y, w, h);
            if hv && self.press && self.act == 0 {
                self.begin_drag(n);
            }
            if hv && self.wheel != 0 {
                self.wheel_adj(n);
            }
            let act = self.act == n as i32;
            self.setc(act);
            self.cv.boxr(cx, y, w, h);
            self.cv.set_font(1);
            self.cv.text(cx + 4.0, y + 5.0, lbl);
            let v = self.sget(n);
            let t = self.fmt(n, v);
            self.cv.textr_n(cx, y + 5.0, w - 4.0, &t);
            let tn = self.n2t(n, v);
            self.cv.fill(cx + 2.0, y + h - 3.0, ((tn * (w - 4.0)).floor()).max(1.0), 1.0);
            self.setc(false);
            cx += w - 1.0;
        }
        let solo = self.env.shared.sc_solo.load(Ordering::Relaxed);
        if self.btn(cx, y, x + 266.0 - cx, h, "SOLO", if solo { 2 } else { 0 }) {
            self.env.shared.sc_solo.store(!solo, Ordering::Relaxed);
        }
    }

    // ------------------------------------------------------------------ EQ page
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
        let stage = self.env.dsp.eq[st];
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

    fn spec_update(&mut self) {
        if self.now - self.spec_t < 0.03 {
            return;
        }
        self.spec_t = self.now;
        let tap = &self.env.shared.tap;
        let fw = tap.w.load(Ordering::Acquire);
        let mut re = vec![0.0f32; 4096];
        let mut im = vec![0.0f32; 4096];
        let ix = fw.wrapping_sub(4096);
        for i in 0..4096 {
            re[i] = tap.get(ix.wrapping_add(i)) * self.fwin[i];
        }
        fft(&mut re, &mut im);
        for k in 0..2049 {
            let db = 8.6858896 * ((re[k] * re[k] + im[k] * im[k]).sqrt() * 0.0009765625 + 0.0000001).ln();
            let sp = &mut self.spk[k];
            *sp += (db - *sp) * if db > *sp { 0.6 } else { 0.12 };
        }
    }

    fn draw_spec(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let n = (w - 2.0) as i32;
        let bw2 = self.env.shared.sample_rate.load(Ordering::Relaxed) / 4096.0;
        self.setc(true);
        for i in 0..n {
            let flo = 20.0 * (i as f32 / n as f32 * 6.9077553).exp();
            let fhi = 20.0 * ((i + 1) as f32 / n as f32 * 6.9077553).exp();
            let bl = (flo / bw2).min(2046.0);
            let bh = (fhi / bw2).min(2047.0);
            let mut v;
            if bh - bl < 1.0 {
                let k = bl.floor() as usize;
                let fr = bl - k as f32;
                v = self.spk[k] + (self.spk[k + 1] - self.spk[k]) * fr;
            } else {
                v = -140.0;
                let (mut k, kk) = (bl.floor() as usize, bh.floor() as usize);
                let mut cnt = 0;
                while k <= kk && cnt < 512 {
                    v = v.max(self.spk[k]);
                    k += 1;
                    cnt += 1;
                }
            }
            v += 6.4921 * ((flo * fhi).sqrt() / 1000.0).ln();
            let hh = (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 2.0)).floor();
            if hh > 0.0 {
                self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - hh, 1.0, hh);
            }
        }
        self.setc(false);
    }

    /// one band's type strip (3 filter glyphs) over its Q cell. n = the band's Type slider, Q = n+3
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

    fn draw_eq(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.ex0 = x + 1.0;
        self.epw = w - 2.0;
        self.ey0 = y + 1.0;
        self.eph = h - 14.0;
        let sh = self.env.shared;
        sh.eq_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        sh.eq_vs.store(self.eqv, Ordering::Relaxed);
        self.spec_update();
        let sb = 29 + self.eqv * 15;
        let tn = sb + 12;
        let hv = self.hit(x, y, w, self.eph);
        self.eq_disp_prep(self.eqv);
        // ---- interaction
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
        // Q brackets of the band clicked last (SatEQ's): drag one sideways, closed = max Q, open = min Q
        let sel = self.eq_sel[self.eqv];
        if hv && sel >= 0 && self.press && self.act == 0 {
            let b = sel as usize;
            let d = self.eq_qd(sb + b * 4 + 3);
            let vis = |bx: f32| bx >= x + 1.0 && bx <= x + w - 2.0;
            let (nx, ny) = (self.enx[b], self.eny[b]);
            // another band's node under the pointer wins (the plot is small: a bracket often lands on a neighbour)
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
                let v = self.eqv;
                self.eq_sel[v] = best;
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
        self.eq_disp_prep(self.eqv);
        pvx = self.eq_fx(self.et_p);
        // ---- drawing
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.draw_spec(x, y, w, self.eph);
        self.setc(false);
        self.cv.fill(x + 1.0, self.eq_gy(0.0).floor(), w - 2.0, 1.0);
        for i in 0..((self.eph - 2.0) / 3.0).floor() as i32 {
            self.cv.fill(pvx, self.ey0 + i as f32 * 3.0, 1.0, if self.act == 110 { 3.0 } else { 2.0 });
        }
        let n = (self.epw / 2.0).floor() as i32;
        let (mut lx, mut ly) = (0.0, 0.0);
        for i in 0..=n {
            let px = self.ex0 + i as f32 * (self.epw - 1.0) / n as f32;
            let d = self.eq_curve_db(self.eq_xf(px));
            let py = self.eq_gy(d.clamp(-18.0, 18.0));
            if i > 0 {
                self.cv.line(lx, ly, px, py);
            }
            lx = px;
            ly = py;
        }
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
        let sel = self.eq_sel[self.eqv];
        if sel >= 0 {
            // a bracket outside the plot is not drawn (nor grabbable)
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
        // ---- stage tabs
        let sw = (w / 2.0).floor();
        let ey = y + self.eph;
        self.sq_tog(60, x + 24.0, ey + 3.0, 8.0);
        self.sq_tog(61, x + sw + 20.0, ey + 3.0, 8.0);
        if self.btn_sel(x, ey, sw, 14.0, "PRE-COMP", (self.eqv == 0) as u8) {
            self.eqv = 0;
        }
        if self.btn_sel(x + sw, ey, w - sw, 14.0, "POST-COMP", (self.eqv == 1) as u8) {
            self.eqv = 1;
        }
        let (a0, a1) = self.eq_active();
        let (p0, p1) = (self.sget(60) > 0.5, self.sget(61) > 0.5);
        let (h0, h1) = (self.hit(x, ey, sw, 14.0), self.hit(x + sw, ey, w - sw, 14.0)); // the pointer fills a tab
        self.sqind(x + 24.0, ey + 3.0, 8.0, a0, self.eqv == 0 || h0, p0);
        self.sqind(x + sw + 20.0, ey + 3.0, 8.0, a1, self.eqv == 1 || h1, p1);
    }

    /// (pre, post) stage active: any band on, tilt, or out gain != 0
    fn eq_active(&self) -> (bool, bool) {
        let act = |st: usize| {
            let p = &self.env.dsp.eq[st];
            (0..3).any(|b| decode_band(p, b).on) || decode_tilt(p).0 != 0.0 || p.out_gain.clamp(-12.0, 12.0) != 0.0
        };
        (act(0), act(1))
    }

    fn draw_eq_cells(&mut self) {
        let sb = 29 + self.eqv * 15;
        for b in 0..3usize {
            let n = sb + b * 4;
            let x = 152.0 + b as f32 * 68.0;
            self.typeq(n, b, x, 196.0, 62.0, 38.0);
            self.cell(n + 1, x, 240.0, 62.0, 38.0, "FREQ");
            let d = decode_band(&self.env.dsp.eq[self.eqv], b);
            if d.kind <= 1 {
                self.setc(false);
                self.cv.boxr(x, 284.0, 62.0, 38.0);
                self.cv.set_font(1);
                self.cv.text(x + 3.0, 287.0, "GAIN");
                self.cv.set_font(2);
                self.cv.textc_n(x, 300.0, 62.0, "---");
            } else {
                self.cell(n + 2, x, 284.0, 62.0, 38.0, "GAIN");
            }
        }
        self.cell(sb + 13, 356.0, 196.0, 62.0, 38.0, "PIVOT");
        self.cell(sb + 12, 356.0, 240.0, 62.0, 38.0, "TILT");
        self.cell_o(sb + 14, 356.0, 284.0, 62.0, 38.0, "OUT GAIN");
    }

    // ------------------------------------------------------------------ window size
    /// RESET SCALE (right-click on the bare panel): ask the host for the current size again, even unchanged, so the window
    /// and its pixel buffer are rebuilt at the screen's current backing scale (after a Mac wakes, or a move between screens).
    fn reset_scale(&mut self) {
        let sz = self.env.params.editor_state.size();
        self.env.params.editor_state.set_requested_size(sz);
    }

    fn cur_scale(&self) -> f32 {
        self.env.params.editor_state.size().0 as f32 / 560.0
    }

    /// Ask the host to resize the editor to `scale` x the 560x336 base size (aspect locked).
    fn request_scale(&mut self, scale: f32) {
        let sc = scale.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        if (sc - self.cur_scale()).abs() > 0.001 {
            self.env.params.editor_state.set_requested_size(((560.0 * sc).round() as u32, (336.0 * sc).round() as u32));
        }
    }

    /// Bottom-right grip: drag = aspect-locked resize in 25% steps, right-click = size menu.
    fn resize_grip(&mut self) {
        let (gx, gy, gw, gh) = (544.0, 320.0, 16.0, 16.0);
        let hv = self.hit(gx, gy, gw, gh);
        if hv && self.press && self.act == 0 {
            self.resizing = true;
            // distance from the pointer to the window's bottom-right corner, in window points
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
                // Absolute target (pointer + fixed corner offset), independent of the lagging render
                // scale. Only issue a new request once the host window has caught up with the last one,
                // otherwise stale pointer/size pairs make the target overshoot and the window loops.
                let (cw, _) = self.env.params.editor_state.size();
                let caught_up = (self.win_pt.0 - cw as f32).abs() < 1.5;
                if caught_up {
                    let w = (self.ptr_pt.0 + self.resize_off.0) / 560.0;
                    let h = (self.ptr_pt.1 + self.resize_off.1) / 336.0;
                    self.request_scale((w.min(h) * 4.0).round() / 4.0);
                }
            } else {
                self.resizing = false;
            }
        }
        self.set_dk(1.0);
        self.setc(self.resizing);
        for o in [4.0, 8.0, 12.0] {
            self.cv.line(559.0, 335.0 - o, 559.0 - o, 335.0);
        }
        self.setc(false);
    }

    // ------------------------------------------------------------------ popup menu (replaces gfx_showmenu)
    /// (x, y, w, h, visible rows) of the open menu, clamped to the canvas.
    fn menu_geom(&self) -> Option<(f32, f32, f32, f32, usize)> {
        let m = self.menu.as_ref()?;
        let tw = m.items.iter().map(|i| self.cv.text_w(&i.label)).fold(0.0, f32::max);
        let rows = m.items.len().min(MENU_ROWS);
        let (mw, mh) = (tw + 26.0, MENU_ROW_H * rows as f32 + 2.0);
        let x = m.x.min(560.0 - mw).max(0.0);
        let y = m.y.min(336.0 - mh).max(0.0);
        Some((x, y, mw, mh, rows))
    }

    fn menu_frame(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let inside = self.hit(x, y, mw, mh);
        let row = ((self.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        let mut chosen: Option<(i32, u8)> = None;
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
                            chosen = Some((it.id, match m.kind {
                                MenuKind::Shape => 0,
                                MenuKind::Palette => 1,
                                MenuKind::Size => 2,
                                MenuKind::Panel => 9,
                                MenuKind::Preset => 3,
                            }));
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
                    0 => self.click_set(1, id as f32),
                    1 if id >= 1000 => self.set_light(!self.light),
                    1 => self.set_pal(id as usize),
                    2 => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
                    9 => self.reset_scale(),
                    _ => self.preset_action(id),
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
                    if it.id == checked {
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

    /// Write every stored parameter of `p` (missing ids -> default). Bypass / Gain Match are left alone.
    fn apply_preset(&mut self, p: &Preset) {
        // the shared layer decides what a load writes (the CLI applies the same list)
        for (n, v) in p.writes() {
            self.click_set(n, v);
        }
        *self.env.params.custom_curve.lock() = p.drawn().pts().to_vec();
        self.set_preset_name(&p.name);
        self.base = None;
        self.hold_until = self.now + 0.6;
    }

    /// True when the live parameters differ from the loaded preset (drives the *NAME* marker).
    fn is_modified(&mut self) -> bool {
        if self.now < self.hold_until {
            return false; // host parameter writes land a few frames late after a load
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
        Curve::from_points(&b.curve) != self.env.params.curve_snapshot()
    }

    fn capture(&self, name: &str) -> Preset {
        // the shared layer decides what a preset keeps (the CLI's --save-preset writes the same)
        Preset::capture(name, |n| self.sget(n), &self.env.params.curve_snapshot())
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
            None => if dir > 0 { 0 } else { n - 1 },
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
        // factory[0] is the built-in INIT: it is the "Initialize preset" entry above, so not listed twice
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

    /// File dialogs run on a worker thread: a modal NSSavePanel started inside our frame callback re-enters
    /// the host window's event handling (resign-key) while the editor state is borrowed, which aborted REAPER.
    /// rfd dispatches the panel to the main thread itself; the result is picked up by `poll_dialog`.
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

    /// Header preset bar (save square | name | prev next | help `?`) and the window-scale button.
    fn preset_bar(&mut self) {
        let (y, h) = (8.0, 16.0);
        // the bar spans 152..370: save 16 | name 150 | prev 16 | next 16 | gap 4 | ? 16
        let (sx, nx, nw, ax, qx) = (152.0, 168.0, 150.0, 318.0, 354.0);
        // save icon
        if self.btn(sx, y, h, h, "", 0) {
            self.pending = 2;
        }
        self.help_area("save", sx, y, h, h);
        self.over_btn(sx, y, h, h, false);
        self.cv.boxr(sx + 3.0, y + 3.0, 10.0, 10.0);
        self.cv.fill(sx + 6.0, y + 3.0, 4.0, 3.0);
        self.cv.boxr(sx + 5.0, y + 8.0, 6.0, 5.0);
        // name -> dropdown
        let name = self.preset_name();
        let shown = if name.is_empty() || name == "INIT" { "-- INIT --".to_string() } else { name };
        let hv = self.hit(nx, y, nw, h);
        if hv && self.press && self.act == 0 {
            self.open_preset_menu(nx, y + h);
            self.press = false;
        }
        self.help_area("preset", nx, y, nw, h);
        self.setc(false);
        self.cv.boxr(nx, y, nw, h);
        self.cv.set_font(2);
        let modified = self.is_modified();
        let mut t = shown;
        while self.cv.text_w(&t) > if modified { nw - 18.0 } else { nw - 6.0 } && t.chars().count() > 3 {
            t.pop();
        }
        if modified {
            t = format!("*{t}*");
        }
        self.cv.textc(nx, y + ((h - 8.0) * 0.5).floor(), nw, &t);
        // help mode toggle: lit while on (hovering a control then shows its bubble)
        self.help_btn(qx, y, h);
        // prev / next
        for (i, dir) in [(0, -1), (1, 1)] {
            let x = ax + i as f32 * h;
            if self.btn(x, y, h, h, "", 0) {
                self.step_preset(dir);
            }
            self.help_area("prev_next", x, y, h, h);
            self.over_btn(x, y, h, h, false);
            let (cx, cy) = (x + h * 0.5, y + h * 0.5);
            if dir < 0 {
                self.cv.tri((cx + 2.0, cy - 3.0), (cx + 2.0, cy + 3.0), (cx - 2.0, cy));
            } else {
                self.cv.tri((cx - 2.0, cy - 3.0), (cx - 2.0, cy + 3.0), (cx + 2.0, cy));
            }
        }
        // window scale
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.btn(376.0, y, 42.0, h, &label, 0) {
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            self.open_menu(MenuKind::Size, 376.0, y + h, items, cur);
        }
        self.help_area("ui_scale", 376.0, y, 42.0, h);
    }

    // ------------------------------------------------------------------ about page
    /// Signal-flow diagram: SAT > PRE EQ > COMP > MIX (dry path) > POST EQ > OUT. Dots move along the path; their size
    /// follows the live output level (pre-compressor segments add the gain reduction back, so they read hotter).
    fn draw_flow_at(&mut self, x: f32, y: f32, w: f32, h: f32, byp: bool) {
        let prev = self.dk;
        let sh = self.env.shared;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let lvf = |v: f32| ((8.6858896 * v.max(1e-7).ln() + 48.0) / 48.0).clamp(0.0, 1.0);
        let lo = lvf(self.ovl.max(self.ovr));
        let gr = self.gr_disp;
        let lp = (lo + gr / 48.0).min(1.0);
        let sig = lo > 0.01;
        let eq_mod = self.sget(62) > 0.5;
        let (a0, a1) = self.eq_active();
        let pre_on = a0 && !eq_mod && self.sget(60) < 0.5;
        let post_on = a1 && !eq_mod && self.sget(61) < 0.5;
        let sat_on = sh.sat_vz.load(Ordering::Relaxed) > 0.02;
        let names = ["IN", "SAT", "PRE EQ", "COMP", "MIX", "POST EQ", "LIM", "OUT"];
        let bw = [24.0, 32.0, 48.0, 38.0, 30.0, 50.0, 26.0, 28.0];
        let lim_on = self.sget(68) > 0.5;
        let lit = [false, sat_on, pre_on, gr > 0.1, false, post_on, lim_on && self.lim_disp > 0.1, false];
        // an unused stage is drawn dim: the EQ stages when bypassed, the limiter when switched off
        let eq_off = [false, false, eq_mod || self.sget(60) > 0.5, false, false, eq_mod || self.sget(61) > 0.5, !lim_on, false];
        let gap = (w - 24.0 - bw.iter().sum::<f32>()) / 7.0;
        let (cy, bh) = (y + 50.0, 22.0);
        let mut bx = [0.0f32; 8];
        let mut cx = x + 12.0;
        for i in 0..8 {
            bx[i] = cx;
            cx += bw[i] + gap;
        }
        // flow lines, arrows and dots
        let phase = ((self.now * 26.0) as f32) % 6.0;
        let dot = |c: &Canvas, px: f32, py: f32, lv: f32| {
            if sig && lv > 0.02 {
                let s = (1.0 + lv * 2.99).floor();
                c.fill((px - s * 0.5).floor(), (py - s * 0.5).floor() + 0.5, s, s);
            }
        };
        self.setc(false);
        for i in 0..7 {
            let (g0, g1) = (bx[i] + bw[i], bx[i + 1]);
            self.cv.fill(g0, cy, g1 - g0 - 3.0, 1.0);
            self.cv.tri((g1 - 4.0, cy - 3.0), (g1 - 4.0, cy + 4.0), (g1, cy + 0.5));
            let lv = if i < 3 { lp } else { lo };
            let mut px = g0 + phase;
            while px < g1 - 4.0 {
                dot(&self.cv, px, cy, lv);
                px += 6.0;
            }
        }
        // dry path around COMP: from the PRE EQ output down, across, and up into MIX
        let (xa, xb, yd) = (bx[3] - gap * 0.5, bx[4] - gap * 0.5, cy + 36.0);
        self.cv.fill(xa, cy, 1.0, yd - cy);
        self.cv.fill(xa, yd, xb - xa, 1.0);
        self.cv.fill(xb, cy, 1.0, yd - cy + 1.0);
        let dry = (1.0 - self.sget(21) * 0.01).clamp(0.0, 1.0);
        let lvd = if dry > 0.001 { (lp + 8.6858896 * dry.ln() / 48.0).max(0.0) } else { 0.0 };
        let (l1, l2) = (yd - cy, xb - xa);
        let mut sd = phase;
        while sd < 2.0 * l1 + l2 {
            let (px, py) = if sd < l1 {
                (xa, cy + sd)
            } else if sd < l1 + l2 {
                (xa + sd - l1, yd)
            } else {
                (xb, yd - (sd - l1 - l2))
            };
            dot(&self.cv, px, py, lvd);
            sd += 6.0;
        }
        self.cv.textc(xa, yd + 4.0, xb - xa, "DRY");
        // blocks
        for i in 0..8 {
            self.set_dk(if eq_off[i] { prev * 0.5 } else { prev });
            let (bxl, byt) = (bx[i], cy - bh * 0.5 + 0.5);
            // PRE EQ, POST EQ and LIM are switches: click one to bypass it or bring it back
            let hov = (i == 2 || i == 5 || i == 6) && self.hit(bxl, byt, bw[i], bh);
            if hov && self.kit.press && self.kit.act == 0 {
                self.kit.press = false;
                match i {
                    2 | 5 => {
                        let slot = if i == 2 { 60 } else { 61 };
                        if eq_off[i] {
                            // switching it on also clears the whole-EQ bypass
                            self.click_set(slot, 0.0);
                            self.click_set(62, 0.0);
                        } else {
                            self.click_set(slot, 1.0);
                        }
                    }
                    _ => self.click_set(68, if lim_on { 0.0 } else { 1.0 }),
                }
            }
            if lit[i] {
                self.setc(hov);
                self.cv.fill(bxl, byt, bw[i], bh);
                self.cv.setbg();
            } else {
                self.setc(false);
                self.cv.fill(bxl + 1.0, byt + 1.0, bw[i] - 2.0, bh - 2.0); // clear the line under the box
                self.cv.setbg();
                self.cv.fill(bxl + 1.0, byt + 1.0, bw[i] - 2.0, bh - 2.0);
                self.setc(hov);
                self.cv.boxr(bxl, byt, bw[i], bh);
            }
            self.cv.textc(bxl, byt + 7.0, bw[i], names[i]);
            self.setc(false);
        }
        self.set_dk(prev);
        let s = format!("GR {:.1}", gr);
        if self.sget(63) > 0.5 {
            // sidechain chain: SIDECHAIN IN > SC GAIN/LP/HP, dropping into COMP
            let ccx = (bx[3] + bw[3] * 0.5).floor();
            let (wa, wb, sy, sh_) = (66.0, 90.0, y + 4.0, 22.0);
            let b1 = ccx - 24.0;
            let a1 = b1 - 14.0;
            self.setc(false);
            for (bxl, wd, t) in [(a1 - wa, wa, "SIDECHAIN"), (b1, wb, "SC GAIN/LP/HP")] {
                self.cv.boxr(bxl, sy, wd, sh_);
                self.cv.textc(bxl, sy + 7.0, wd, t);
            }
            self.cv.fill(a1, sy + 11.0, 10.0, 1.0);
            self.cv.tri((a1 + 6.0, sy + 8.0), (a1 + 6.0, sy + 15.0), (a1 + 10.0, sy + 11.5));
            let ytop = cy - bh * 0.5 + 0.5;
            self.cv.fill(ccx, sy + sh_, 1.0, ytop - sy - sh_ - 3.0);
            self.cv.tri((ccx - 3.0, ytop - 4.0), (ccx + 4.0, ytop - 4.0), (ccx + 0.5, ytop));
            self.cv.text_n(ccx + 8.0, sy + sh_ + 3.0, &s);
        } else {
            self.cv.textc_n(bx[3] - 10.0, cy - bh * 0.5 - 14.0, bw[3] + 20.0, &s);
        }
        self.cv.text(x + 6.0, y + h - 15.0, if sig { "DOT SIZE = LEVEL. CLICK PRE EQ, POST EQ OR LIM TO SWITCH IT" } else { "CLICK PRE EQ, POST EQ OR LIM TO SWITCH IT" });
        let _ = byp;
    }

    // ------------------------------------------------------------------ main frame
    pub fn frame(&mut self) {
        self.meter_tick();
        let sh = self.env.shared;
        // Theme editor: every widget draws as a dummy with the input masked; only the editor cells and the picker get it.
        let editing = self.app.editing();
        self.begin_frame_editing();
        if editing {
            self.logo_pend = -1.0;
            self.eq_page = false;
            self.curve_edit = false;
            self.menu = None;
        }
        // readouts refresh ~8x/s
        self.rd_tick = self.now - self.rd_last >= 0.12;
        if self.rd_tick {
            self.rd_last = self.now;
            self.rd_gr = self.gr_disp;
            self.rd_gl = self.gl_disp;
            self.rd_lim = self.lim_disp;
            self.rd_pk = self.opk_max;
            self.rd_rms = sh.fms.load(Ordering::Relaxed);
            self.rd_diff = sh.diff_disp.load(Ordering::Relaxed);
            self.rd_lk = self.env.params.match_trim.load(Ordering::Relaxed);
            self.rd_mt = sh.out_mt.load(Ordering::Relaxed);
            self.rd_sat = sh.sat_db.load(Ordering::Relaxed);
        }
        // a finished sat level-match writes Sat Out (the audio thread cannot set parameters)
        if sh.sat_result_new.swap(false, Ordering::Acquire) {
            let v = sh.sat_result.load(Ordering::Relaxed);
            self.click_set(27, v);
        }
        self.refresh_dsp();
        self.menu_frame();

        // drag update (single active widget). act 1..99 = slider number (vertical drag); act >= 100 = viewport drags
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

        let byp = self.sget(26) > 0.5;
        let eq_mod_byp = self.sget(62) > 0.5;

        // ---------- header
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        // title: the name large with the version dimmed on its baseline, both centred on the icon (see Canvas::header_title)
        let ver = version_short();
        let tw = self.cv.header_title_w("SATCOMP", &ver, 114.0);
        let over = self.hit(31.0, 6.0, tw + 6.0, 20.0);
        if over && self.press && self.act == 0 {
            let pal = self.pal;
            self.app.toggle_about(pal); // reopens on the tab it was left on
            self.press = false;
        }
        // hovering highlights the lockup (a UI-coloured plate behind it, the text in the background colour): it opens About
        self.cv.header_title(34.0, 16.0, 20.0, "SATCOMP", &ver, 114.0, over);
        self.help_area("logo", 10.0, 6.0, 20.0, 20.0);
        self.help_area("title", 31.0, 6.0, tw + 6.0, 20.0);
        self.setc(false);
        self.preset_bar();
        // LIM switch + output peak meter
        if self.btn(430.0, 8.0, 30.0, 16.0, "LIM", (self.sget(68) > 0.5) as u8) {
            let on = self.sget(68) > 0.5;
            self.click_set(68, if on { 0.0 } else { 1.0 });
        }
        self.out_meter(464.0, 8.0, 86.0, 16.0);
        self.help_area("out_meter", 464.0, 8.0, 86.0, 16.0);

        // ---------- tab row
        let ab = self.app.about > 0;
        self.set_dk(if byp { 0.5 } else { 1.0 });
        if ab {
            self.draw_about(Rect::new(10.0, 56.0, 408.0, 266.0), byp);
        }
        if !ab {
        let sat_off = self.sget(72) < 0.5;
        let base = self.dk;
        self.set_dk(base * if sat_off { 0.5 } else { 1.0 });
        self.selector(1, 10.0, 34.0, 130.0, 16.0);
        self.set_dk(base);
        self.setc(false);
        // SAT on / off (UI sweep 06), then the oversampling: x1 x2 x4 narrower to make room
        if self.btn(152.0, 34.0, 32.0, 16.0, "SAT", (!sat_off) as u8) {
            self.click_set(72, if sat_off { 1.0 } else { 0.0 });
        }
        let os_i = (self.sget(7) + 0.5).floor() as i32;
        for i in 0..3 {
            let l = ["x1", "x2", "x4"][i as usize];
            if self.btn_sel(188.0 + i as f32 * 28.0, 34.0, 28.0, 16.0, l, (os_i == i) as u8) {
                self.click_set(7, i as f32);
            }
        }
        // sidechain key: white = detector keyed from the aux input, red = on but the host gave no sidechain bus
        let sc_on = self.sget(63) > 0.5;
        let sc_lit = if !sc_on { 0 } else if sh.sc_bus.load(Ordering::Relaxed) { 1 } else { 2 };
        if self.btn(276.0, 34.0, 76.0, 16.0, "SIDECHAIN", sc_lit) {
            self.click_set(63, if sc_on { 0.0 } else { 1.0 });
        }
        self.sq_tog(62, 366.0, 38.0, 8.0);
        if self.btn(356.0, 34.0, 62.0, 16.0, "EQ", self.eq_page as u8) {
            self.eq_page = !self.eq_page;
        }
        let (a0, a1) = self.eq_active();
        let hot = self.eq_page || self.hit(356.0, 34.0, 62.0, 16.0);
        self.sqind(366.0, 38.0, 8.0, a0 || a1, hot, eq_mod_byp);
        }
        self.set_dk(1.0);
        if self.sget(63) < 0.5 && sh.sc_solo.load(Ordering::Relaxed) {
            sh.sc_solo.store(false, Ordering::Relaxed); // solo never outlives the sidechain switch
        }
        let delta = sh.delta_on.load(Ordering::Relaxed);
        if self.btn(430.0, 34.0, 60.0, 16.0, "DELTA", if delta { 2 } else { 0 }) {
            sh.delta_on.store(!delta, Ordering::Relaxed);
        }
        if self.btn(490.0, 34.0, 60.0, 16.0, "BYPASS", byp as u8) {
            self.click_set(26, if byp { 0.0 } else { 1.0 });
        }

        // ---------- viz row
        if !ab {
            let sat_off = self.sget(72) < 0.5;
            self.set_dk(if byp { 0.5 } else { 1.0 } * if sat_off { 0.5 } else { 1.0 });
            self.draw_plot(10.0, 56.0, 130.0, 128.0);
            self.help_area(if self.curve_edit { "draw" } else { "plot" }, 10.0, 56.0, 130.0, 128.0);
            self.help_area("draw", 126.0, 58.0, 12.0, 12.0);
            self.set_dk(if byp || (self.eq_page && eq_mod_byp) { 0.5 } else { 1.0 });
            if !self.eq_page {
                self.scope_icon(false);
                if self.scope_on() {
                    self.scope_disp_icon(false);
                }
            }
            if self.eq_page {
                self.help_area("eq_graph", 152.0, 56.0, 266.0, 114.0);
                self.draw_eq(152.0, 56.0, 266.0, 128.0);
            } else if self.scope_on() {
                self.help_area("scope", 152.0, 56.0, 266.0, 112.0);
                self.draw_scope(152.0, 56.0, 266.0, 112.0);
                self.scope_row(152.0, 167.0);
            } else if self.sget(63) > 0.5 {
                // sidechain: shorter plot + a control row for the key (SC gain, HP, LP, solo)
                self.help_area("ccurve", 152.0, 56.0, 266.0, 112.0);
                self.draw_ccurve(152.0, 56.0, 266.0, 112.0);
                self.sc_row(152.0, 167.0);
            } else {
                self.help_area("ccurve", 152.0, 56.0, 266.0, 128.0);
                self.draw_ccurve(152.0, 56.0, 266.0, 128.0);
            }
            if !self.eq_page {
                self.scope_icon(true);
                self.help_area("scope_icon", 402.0, 59.0, 13.0, 12.0);
                if self.scope_on() {
                    self.scope_disp_icon(true);
                }
            }
        }
        self.set_dk(1.0);
        self.draw_meter(430.0, 56.0, 28.0, 266.0);
        self.help_area("gr_meter", 430.0, 56.0, 28.0, 266.0);
        self.set_dk(if byp { 0.5 } else { 1.0 });

        // ---------- SAT cells (dimmed while SAT is off)
        if !ab {
        let sat_dk = self.dk;
        if self.sget(72) < 0.5 {
            self.set_dk(sat_dk * 0.5);
        }
        self.cell(2, 10.0, 196.0, 62.0, 38.0, "DRIVE");
        self.cell2(3, 69, 78.0, 196.0, 62.0, 38.0, "BIAS", "ASYM");
        self.cell2(4, 5, 10.0, 240.0, 62.0, 38.0, "HP", "LP");
        self.cell(6, 78.0, 240.0, 62.0, 38.0, "TONE");
        self.cell_mix(25, 10.0, 284.0, 62.0, 38.0, "SAT MIX");
        self.cell_o(27, 78.0, 284.0, 62.0, 38.0, "SAT GAIN");
        self.set_dk(sat_dk);
        // the level after the saturator = the compressor's input: THRESH is marked on it and drags from it (not dimmed with SAT)
        self.sat_vu(144.0, 196.0, 5.0, 126.0);
        if !self.eq_page && !editing {
            self.thresh_drag(141.0, 196.0, 11.0, 126.0);
        }
        self.help_area("sat_vu", 141.0, 196.0, 11.0, 126.0);

        // ---------- COMP cells (or the EQ page's cells)
        if self.eq_page {
            let stage_byp = self.sget(if self.eqv == 0 { 60 } else { 61 }) > 0.5;
            self.set_dk(if byp || eq_mod_byp || stage_byp { 0.5 } else { 1.0 });
            self.draw_eq_cells();
        } else if editing {
            self.theme_cells(CellGrid { x0: 152.0, y0: 196.0, cw: 62.0, ch: 38.0, px: 68.0, py: 44.0, rows4: false });
        } else {
            self.cell(8, 152.0, 196.0, 62.0, 38.0, "THRESH");
            self.cell(9, 220.0, 196.0, 62.0, 38.0, "RATIO");
            self.cell(10, 288.0, 196.0, 62.0, 38.0, "ATTACK");
            self.cell(11, 356.0, 196.0, 62.0, 38.0, "RELEASE");
            // the compressor mode switch over RANGE, then KNEE over K.SHAPE (two stacked groups, as SatXComp)
            self.up_group(152.0, 240.0);
            self.cell1(13, 220.0, 240.0, 62.0, 19.0, "KNEE");
            self.cell1(14, 220.0, 258.0, 62.0, 20.0, "SHPE");
            self.cell(15, 288.0, 240.0, 62.0, 38.0, "PEAK>RMS");
            self.cell(16, 356.0, 240.0, 62.0, 38.0, "LOW CUT");
            self.cell(59, 152.0, 284.0, 62.0, 38.0, "L.AHEAD");
            self.cell(12, 220.0, 284.0, 62.0, 38.0, "SPEED");
            if self.sget(63) > 0.5 {
                self.cell(67, 288.0, 284.0, 62.0, 38.0, "KEY MIX"); // stands in for FF>FB while the sidechain is on
            } else {
                self.cell(18, 288.0, 284.0, 62.0, 38.0, "FF>FB");
            }
            self.cell(19, 356.0, 284.0, 62.0, 38.0, "GR DIST");
        }
        }

        // ---------- OUT column
        self.set_dk(1.0);
        self.cv.set_font(1);
        self.setc(false);
        // limiter reduction: the only sign the limiter has engaged (the compressor's GR number lives on its meter)
        let lim_on = self.sget(68) > 0.5;
        self.setc(lim_on && self.rd_lim > 0.05);
        self.cv.text(464.0, 58.0, "LIM");
        let s = if lim_on { format!("{:04.1}dB", self.rd_lim) } else { "-----dB".to_string() };
        self.cv.textr_n(464.0, 58.0, 86.0, &s);
        self.setc(false);
        let gmatch = self.sget(23) > 0.5;
        let meas = sh.out_meas.load(Ordering::Relaxed);
        let s1 = if gmatch {
            if meas {
                self.cv.text(464.0, 70.0, "MEAS");
                format!("{:.1}/3.0s", self.rd_mt)
            } else {
                self.cv.text(464.0, 70.0, "LOCK");
                format!("{:+05.1}dB", self.rd_lk)
            }
        } else {
            self.cv.text(464.0, 70.0, "TRIM");
            "-----dB".to_string()
        };
        self.cv.textr_n(464.0, 70.0, 86.0, &s1);
        let s1 = if self.rd_pk > 0.00001 { format!("{:+05.1}dB", 8.6858896 * self.rd_pk.ln()) } else { "-----dB".into() };
        self.setc(self.rd_pk > 0.9999);
        self.cv.text(464.0, 88.0, "PK");
        self.cv.textr_n(464.0, 88.0, 86.0, &s1);
        self.setc(false);
        let s1 = if self.rd_rms > 0.000000001 { format!("{:+05.1}dB", 4.3429448 * self.rd_rms.ln()) } else { "-----dB".into() };
        self.cv.text(464.0, 100.0, "RMS");
        self.cv.textr_n(464.0, 100.0, 86.0, &s1);
        self.help_area("readouts", 464.0, 55.0, 86.0, 57.0);
        self.help_area("gm_readout", 464.0, 68.0, 86.0, 12.0);
        // GAIN MATCH: off -> click measures 3 s then locks a trim (red); click while measuring cancels; click while locked turns it off
        let gm_lit = if gmatch { if meas && blink(self.now) { 1 } else { 2 } } else { 0 };
        if self.btn(464.0, 128.0, 86.0, 14.0, "GAIN MATCH", gm_lit) {
            if gmatch {
                self.click_set(23, 0.0);
            } else {
                self.click_set(23, 1.0);
                sh.match_req.store(true, Ordering::Relaxed);
            }
        }
        self.diff_box(464.0, 146.0, 86.0, 38.0);
        self.help_area("in_out", 464.0, 146.0, 86.0, 38.0);
        self.cell(20, 464.0, 196.0, 86.0, 38.0, "MAKEUP");
        self.cell_mix(21, 464.0, 240.0, 86.0, 38.0, "MIX");
        self.cell_o(22, 464.0, 284.0, 86.0, 38.0, "OUT GAIN");

        self.resize_grip();
        self.help_area("ui_scale", 544.0, 320.0, 16.0, 16.0);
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
                self.mask_in(); // picker stays visible underneath but inert
            }
            self.theme_picker(Rect::new(152.0, 56.0, 266.0, 128.0));
            if osk {
                self.unmask_in();
                self.theme_osk(Rect::new(152.0, 56.0, 266.0, 128.0));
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
        // audio-time counter for the pending writes (kit.rs `audio`: stands still while the host bypasses us)
        self.kit.audio = Some(ring.head());
        self.meter.update(ring.head(), dt, 1.0 / satcomp_dsp::ScopeRing::BUCKET_S, |i, c| ring.get(i)[c]);
    }

    /// Animation value `c` (see the plug-in's `meter` channels), continuous in audio time.
    fn mval(&self, c: usize) -> f32 {
        self.meter.value(c)
    }
}

impl State {
    /// The parameter snapshot the viewports are drawn from. The host applies a write of the editor only inside a later audio
    /// callback, so while the editor has a fresh write pending (see the kit) the snapshot is taken from a parameter set that
    /// already includes it: the waveshaper plot, EQ and crossover follow the mouse instead of trailing it.
    pub fn live_dsp(&self, pr: &SatCompParams) -> satcomp_dsp::Params {
        if self.any_pending() {
            pr.to_dsp_over(&|n| self.pending(n))
        } else {
            pr.to_dsp()
        }
    }
}
