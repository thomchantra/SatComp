//! SatFilt editor, lab pass: header, spectrum + small-signal response viewport with the cutoff / resonance point, the four
//! knob cells, the saturation panel (shaper, drive, bias, stage) and a LAB block that exposes every control the DSP audit
//! needs. Layout is a placeholder; widgets (cells, buttons, drag logic) come from `satcomp_ui::kit`.

use crate::params::*;
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::shapers::{shaper, SHAPER_NAMES};
use satcomp_ui::appearance::AppState;
use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::spectrum::{freq_to_x, x_to_freq, Spectrum};
use satfilt_dsp::filter::Family;
use satfilt_dsp::lfo::DIV_NAMES;
use satfilt_dsp::{response, EngineParams};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;

// ---- layout (logical units): the pass-2 frame. Left column LW wide, right strip SW wide.
const X0: f32 = 10.0;
const LW: f32 = 330.0;
const SX: f32 = 348.0;
const SW: f32 = 62.0;
const ROW_H: f32 = 20.0;
const ROW_P: f32 = 21.0;
const HY: f32 = 8.0;
const R2Y: f32 = 30.0;
const VY: f32 = 56.0;
const VH: f32 = 150.0;
const KY: f32 = 214.0;
const KH: f32 = 38.0;
const R3Y: f32 = 258.0;
const R3H: f32 = 41.0;
const SY: f32 = 308.0;
const LFY: f32 = 444.0;

const VIEW_ACT: i32 = 1000;
const ACT_NODE: i32 = 1100;
const ACT_SLOPE: i32 = 1101;
const ACT_GAIN: i32 = 1102;
const VU_RANGES: [(f32, &[i32]); 4] = [(48.0, &[-6, -12, -24, -36]), (24.0, &[-3, -6, -12, -18]), (12.0, &[-2, -4, -6, -9]), (6.0, &[-1, -2, -3, -4, -5])];
const RESP_N: usize = 16384;
const SIZES: [f32; 6] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

const FAMILY_NAMES: [&str; 13] = ["LADDER", "SVF", "WARP", "K35", "DUAL", "TRIPLE", "ALLPASS", "COMB", "RINGMOD", "FSHIFT", "CRUSH", "FORMANT", "TANK"];
/// Per family: the label of the MODE slider (empty = unused) and of p1..p3 (empty = unused).
const FAMILY_CELLS: [(&str, [&str; 3]); 13] = [
    ("MODE LP-BP-HP", ["", "", ""]),
    ("MODE LP-BP-HP", ["", "", ""]),
    ("MODE LP-BP-HP", ["", "", ""]),
    ("MODE LP-BP-HP", ["", "", ""]),
    ("PAIR", ["SPREAD", "", ""]),
    ("SET", ["SPREAD", "", ""]),
    ("STAGES", ["SPREAD", "", ""]),
    ("POLARITY", ["DAMP", "", ""]),
    ("RING-AM", ["HPF", "LPF", ""]),
    ("UP-DOWN", ["HPF", "LPF", ""]),
    ("HOLD-DIFF-GLIDE", ["BITS", "JITTER", ""]),
    ("VOWEL", ["VOICE", "", ""]),
    ("LOW CUT", ["SIZE", "DIFFUSION", "WIDTH"]),
];
const RESP_NAMES: [&str; 4] = ["LP", "HP", "BP", "NOTCH"];
const SLOPE_NAMES: [&str; 6] = ["6 dB", "12 dB", "18 dB", "24 dB", "36 dB", "48 dB"];
const STAGE_NAMES: [&str; 6] = ["PRE", "POST", "LOOP", "DELTA", "DELTA-H", "RESID"];
const TAP_NAMES: [&str; 6] = ["-P4 (Moog)", "-P3", "-P2", "+P2 (K35)", "+P3", "+P4"];

#[derive(Clone, Copy)]
enum MenuKind {
    Pick(usize),
    Os,
    Size,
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
    app: AppState,
    pub pal: usize,
    pub light: bool,
    pub face: usize,
    spec: Spectrum,
    spec_dry: Spectrum,
    spec_s: Spectrum,
    spec_dry_s: Spectrum,
    /// viewport shows the side signal (L - R) / 2 instead of the sum
    side: bool,
    /// gain-bracket drag: the gain and the pointer y at the start
    grab: (f32, f32),
    vu: Vu,
    clip_lat: bool,
    pk_hold: f32,
    /// limiter gain reduction readout (dB, decays)
    gr_hold: f32,
    menu: Option<Menu>,
    /// cached small-signal response: the parameters it was made for, sample rate, dB per FFT bin
    resp_key: [f32; 16],
    resp_sr: f32,
    resp_db: Vec<f32>,
    pub ptr_pt: (f32, f32),
    pub win_pt: (f32, f32),
    resizing: bool,
    resize_off: (f32, f32),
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
    pub fn new(params: &SatFiltParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        for &(n, _, mn, mx, df) in TABLE {
            kit.meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: 1.0 };
        }
        let mut sp = |n: usize, mode: u8, step: f32| {
            kit.meta[n].mode = mode;
            kit.meta[n].step = step;
        };
        sp(S_CUTOFF, 1, 1.0);
        sp(S_RES, 0, 1.0);
        sp(S_GAIN, 0, 0.1);
        sp(S_SAT_DRIVE, 0, 0.1);
        for s in [S_P1, S_P2, S_P3, S_MODE] {
            sp(s, 0, 1.0);
        }
        sp(S_LFO_HZ, 1, 0.01);
        sp(S_LFO_DEPTH, 0, 1.0);
        sp(S_LFO_WIDTH, 0, 1.0);
        sp(S_LFO_PHASE, 0, 1.0);
        sp(S_BIAS, 0, 1.0);
        sp(S_MIX, 0, 1.0);
        sp(S_OUT_GAIN, 0, 0.1);
        let mut app = AppState::new();
        let pal = params.palette_v2.load(Ordering::Relaxed).max(0) as usize;
        let pal = app.restore_custom(pal, "");
        Self {
            kit,
            app,
            pal,
            light: params.light.load(Ordering::Relaxed),
            face: (params.font.load(Ordering::Relaxed).max(0) as usize).min(satcomp_ui::canvas::FONT_NAMES.len() - 1),
            spec: Spectrum::new(),
            spec_dry: Spectrum::new(),
            spec_s: Spectrum::new(),
            spec_dry_s: Spectrum::new(),
            side: false,
            grab: (0.0, 0.0),
            vu: Vu::default(),
            clip_lat: false,
            pk_hold: 0.0,
            gr_hold: 0.0,
            menu: None,
            resp_key: [f32::NAN; 16],
            resp_sr: 0.0,
            resp_db: vec![],
            ptr_pt: (0.0, 0.0),
            win_pt: (super::W, super::H),
            resizing: false,
            resize_off: (0.0, 0.0),
        }
    }

    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            // the egui clock restarts when the editor window is reopened: re-base every stored timestamp
            self.spec.rebase(now);
            self.spec_dry.rebase(now);
        }
    }

    /// nih-plug builds the editor (and so this state) BEFORE the host restores the saved parameters: re-read the saved look
    /// every time the window opens.
    pub fn sync_look(&mut self, params: &SatFiltParams) {
        let pal = params.palette_v2.load(Ordering::Relaxed).max(0) as usize;
        self.pal = self.app.restore_custom(pal, "");
        self.light = params.light.load(Ordering::Relaxed);
        self.face = (params.font.load(Ordering::Relaxed).max(0) as usize).min(satcomp_ui::canvas::FONT_NAMES.len() - 1);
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

fn fmt_slot(n: usize, v: f32) -> String {
    match n {
        S_CUTOFF => hz(v),
        S_RES | S_MIX => format!("{:.0}%", v),
        S_MODE | S_P1 | S_P2 | S_P3 => format!("{:.0}%", v),
        S_GAIN | S_SAT_DRIVE => format!("{:.1}dB", v),
        S_LFO_HZ => format!("{:.2}Hz", v),
        S_LFO_DEPTH => format!("{:.1}oct", v * 0.04),
        S_LFO_WIDTH => format!("{:.0}deg", v * 1.8),
        S_LFO_PHASE => format!("{:.0}deg", v),
        S_OUT_GAIN => format!("{:+.1}dB", v),
        S_BIAS => format!("{:+.0}%", v),
        _ => format!("{:.1}", v),
    }
}

impl<'a> Gui<'a> {
    fn ival(&self, n: usize) -> i32 {
        (self.sget(n) + 0.5).floor() as i32
    }

    fn family(&self) -> Family {
        family_of(self.ival(S_FAMILY))
    }

    fn snapshot(&self) -> EngineParams {
        engine_params(|n| self.sget(n))
    }

    // ------------------------------------------------------------------ choices and presets
    /// A click on a choice slot.
    fn choose(&mut self, n: usize, v: f32) {
        let changed = n == S_FAMILY && (v - self.sget(S_FAMILY)).abs() > 0.5;
        self.click_set(n, v);
        if changed {
            // a new family starts from its own mode / p1..p3 (the generic slots mean something else in each)
            let (m, p) = family_defaults(v.round() as i32);
            self.click_set(S_MODE, m);
            for (s, d) in [S_P1, S_P2, S_P3].into_iter().zip(p) {
                self.click_set(s, d);
            }
        }
    }

    fn resp_name(&self) -> String {
        match self.resp_tab() {
            Some(i) => RESP_NAMES[i].to_string(),
            None => format!("MORPH {:.0}%", self.sget(S_MODE)),
        }
    }

    /// The current response tab (LP HP BP NOTCH) from mode class + mode.
    fn resp_tab(&self) -> Option<usize> {
        if self.ival(S_MODE_CLS) == 1 {
            return Some(3);
        }
        let m = self.sget(S_MODE);
        // the morph is continuous: a tab lights only at its own position
        [(0.0, 0usize), (100.0, 1), (50.0, 2)].iter().find(|(p, _)| (m - p).abs() < 2.0).map(|(_, t)| *t)
    }

    fn init_all(&mut self) {
        for &(n, _, _, _, df) in TABLE {
            self.click_set(n, df);
        }
    }

    // ------------------------------------------------------------------ window scale
    fn request_scale(&mut self, scale: f32) {
        let sc = scale.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        if (sc - self.cur_scale()).abs() > 0.001 {
            self.env.params.editor_state.set_requested_size(((super::W * sc).round() as u32, (super::H * sc).round() as u32));
        }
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
                        if it.id >= 0 || !matches!(m.kind, MenuKind::Pick(S_FAMILY)) {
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
                    MenuKind::Os => self.click_set(S_OS, id as f32),
                    MenuKind::Size => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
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
            let head = it.id < 0 && it.label.starts_with("--");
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
            self.cv.text(x + 14.0, iy + 1.0, &it.label);
            if head {
                self.cv.dk = 1.0;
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
        self.cv.textr(x, ty, w - 3.0, val);
        self.set_dk(prev);
    }

    /// `< NAME >` selector over a choice slot: arrows step, the middle opens the list, wheel steps, right-click opens the list.
    fn cycle_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str]) {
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
            let items: Vec<MItem> = if n == S_FAMILY { family_menu_items() } else { names.iter().enumerate().map(|(i, n)| MItem { label: n.to_string(), id: i as i32 }).collect() };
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
        self.setc(false);
        self.cv.boxr(x, y, w, h);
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
            if self.btn(x + bw * i as f32 - i as f32, y, bw + if i > 0 { 1.0 } else { 0.0 }, ROW_H, l, (lit == Some(i)) as u8) {
                hit = Some(i);
            }
        }
        hit
    }

    // ------------------------------------------------------------------ viewport
    /// The response FFT for the current parameters (cached until they change).
    fn refresh_response(&mut self, sr: f32) {
        let ep = self.snapshot();
        let f = &ep.f;
        let key = [
            self.sget(S_FAMILY),
            self.sget(S_MODE_CLS),
            self.sget(S_MODE),
            self.sget(S_SLOPE),
            self.sget(S_CUTOFF),
            self.sget(S_RES),
            self.sget(S_FBTAP),
            self.sget(S_STAGE),
            self.sget(S_P1),
            self.sget(S_P2),
            self.sget(S_P3),
            self.sget(S_SAT_ON),
            self.sget(S_SAT_DRIVE),
            self.sget(S_SHAPE),
            self.sget(S_BIAS),
            f.fbtap as f32,
        ];
        if key != self.resp_key || sr != self.resp_sr || self.resp_db.is_empty() {
            self.resp_db = response(f, sr as f64, RESP_N);
            self.resp_key = key;
            self.resp_sr = sr;
        }
    }

    fn resp_at(&self, f: f32, sr: f32) -> f32 {
        let p = (f / sr * RESP_N as f32).clamp(0.0, (RESP_N / 2 - 1) as f32);
        let i = p.floor() as usize;
        let t = p - i as f32;
        // the filter GAIN lifts the whole curve (0 dB = the passband matches the dry input)
        self.resp_db[i] + (self.resp_db[i + 1] - self.resp_db[i]) * t + self.sget(S_GAIN)
    }

    fn draw_spectrum(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        sh.spec_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        let now = self.kit.now;
        let sr = sh.sample_rate.load(Ordering::Relaxed);
        let n = (w - 2.0) as usize;
        let (co, cd) = {
            let st = &mut *self.s;
            if st.side {
                let (ta, td) = (&sh.tap_out_s, &sh.tap_dry_s);
                st.spec_s.update(now, ta.w.load(Ordering::Acquire), |i| ta.get(i));
                st.spec_dry_s.update(now, td.w.load(Ordering::Acquire), |i| td.get(i));
                (st.spec_s.columns(n, sr), st.spec_dry_s.columns(n, sr))
            } else {
                let (ta, td) = (&sh.tap_out, &sh.tap_dry);
                st.spec.update(now, ta.w.load(Ordering::Acquire), |i| ta.get(i));
                st.spec_dry.update(now, td.w.load(Ordering::Acquire), |i| td.get(i));
                (st.spec.columns(n, sr), st.spec_dry.columns(n, sr))
            }
        };
        let diff_on = self.env.params.spec_diff.load(Ordering::Relaxed);
        let hh = |v: f32| (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 2.0)).floor();
        let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
        let solid = self.env.params.fft_solid.load(Ordering::Relaxed);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let mut prev: Option<f32> = None;
        for i in 0..n {
            let (ho, hd) = (hh(co[i]), hh(cd[i]));
            let (lo, hi) = (ho.min(hd), ho.max(hd));
            self.setc(false);
            if solid && lo > 0.0 {
                self.cv.fill(x + 1.0 + i as f32, y + h - 1.0 - lo, 1.0, lo);
            }
            if hi > lo && diff_on {
                // between output and the aligned input: accent = the filter took it away, inverted accent = the output is louder
                if hd > ho {
                    self.setc(true);
                } else {
                    self.cv.setrgb(inv);
                }
                self.cv.fill(x + 1.0 + i as f32, y + h - 1.0 - hi, 1.0, hi - lo);
            }
            if !solid {
                self.setc(false);
                let (a, b) = match prev {
                    Some(p) => (p.min(ho), p.max(ho)),
                    None => (ho, ho),
                };
                self.cv.fill(x + 1.0 + i as f32, y + h - 1.0 - b, 1.0, (b - a).max(1.0));
            }
            prev = Some(ho);
        }
        self.setc(false);
    }

    /// The response curve, shifted along the log-frequency axis by `dx` pixels (the modulation underlay reuses it: the
    /// families' shapes scale with the cutoff, so a shifted copy is the curve at the modulated cutoff).
    fn curve(&mut self, x0: f32, pw: f32, cy: f32, span: f32, sr: f32, dx: f32, thick: bool) {
        let gy = |db: f32| cy - (db / 24.0).clamp(-1.0, 1.0) * span;
        let n = pw as i32;
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=n {
            let px = x0 + i as f32 * pw / n as f32;
            let f = x_to_freq(px - dx, x0, pw);
            let p = (px, gy(self.resp_at(f, sr)));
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

    fn draw_view(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed);
        self.refresh_response(sr);
        self.draw_spectrum(x, y, w, h);
        // toggles (top right): SIDE view, diff shading
        {
            let on = self.env.params.spec_diff.load(Ordering::Relaxed);
            let (ix, iy) = (x + w - 16.0, y + 4.0);
            let hv = self.hit(ix, iy, 10.0, 10.0);
            if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                self.env.params.spec_diff.store(!on, Ordering::Relaxed);
                self.kit.press = false;
            }
            let prev = self.kit.dk;
            self.cv.setbg();
            self.cv.fill(ix, iy, 10.0, 10.0);
            self.set_dk(prev * if on || hv { 1.0 } else { 0.4 });
            self.setc(false);
            self.cv.boxr(ix, iy, 10.0, 10.0);
            self.cv.tri((ix + 2.0, iy + 8.0), (ix + 8.0, iy + 8.0), (ix + 2.0, iy + 2.0));
            self.set_dk(prev);
            let side = self.side;
            if self.btn(ix - 38.0, iy - 1.0, 34.0, 12.0, if side { "SIDE" } else { "SUM" }, side as u8) {
                self.side = !side;
            }
        }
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
            self.cv.text(x0 + 3.0, gy(db) - 10.0, l);
        }
        for (f, l) in [(20.0f32, "20"), (50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k"), (20000.0, "20k")] {
            let tw = self.cv.text_w(l);
            let lx = (freq_to_x(f, x0, pw) - tw * 0.5).clamp(x0 + 2.0, x0 + pw - tw - 2.0);
            self.cv.text(lx, y + h - 11.0, l);
        }
        self.set_dk(prev_dk);
        // the cutoff: a white dashed vertical line
        let cut = self.sget(S_CUTOFF);
        let vx = freq_to_x(cut, x0, pw).floor();
        self.setc(false);
        let mut yy = y + 1.0;
        while yy < y + h - 1.0 {
            self.cv.fill(vx, yy, 1.0, 2.0);
            yy += 4.0;
        }
        // modulation underlay: the sweep range as two dotted lines, the live curve(s) as dim copies shifted to the modulated cutoff
        if self.sget(S_LFO_ON) > 0.5 {
            let depth = self.sget(S_LFO_DEPTH) as f64 * 0.04;
            let sh = self.env.shared;
            let lv = [sh.lfo[0].load(Ordering::Relaxed) as f64, sh.lfo[1].load(Ordering::Relaxed) as f64];
            let dk = self.kit.dk;
            self.set_dk(dk * 0.3);
            self.setc(false);
            for s in [-1.0f64, 1.0] {
                let f = (cut as f64 * (s * depth).exp2()).clamp(20.0, 20000.0) as f32;
                let xx = freq_to_x(f, x0, pw).floor();
                let mut yy = y + 2.0;
                while yy < y + h - 2.0 {
                    self.cv.fill(xx, yy, 1.0, 1.0);
                    yy += 3.0;
                }
            }
            self.set_dk(dk * 0.5);
            self.setc(true);
            let two = self.sget(S_LFO_WIDTH) > 0.5;
            for c in 0..if two { 2 } else { 1 } {
                let f = (cut as f64 * (lv[c] * depth).exp2()).clamp(20.0, 20000.0) as f32;
                let dx = freq_to_x(f, x0, pw) - freq_to_x(cut, x0, pw);
                self.curve(x0, pw, cy, span, sr, dx, false);
            }
            self.set_dk(dk);
        }
        // the small-signal response curve (accent, thick)
        self.setc(true);
        self.curve(x0, pw, cy, span, sr, 0.0, true);
        // the point: cutoff along x, resonance up y
        let (ry0, ry1) = (y + h - 10.0, y + 10.0);
        let res = self.sget(S_RES);
        let (px, py) = (vx, ry0 + (ry1 - ry0) * (res / 100.0).clamp(0.0, 1.0));
        let hv = self.hit(x, y, w, h);
        let fam = self.family();
        let has_slope = matches!(fam, Family::Ladder | Family::Svf | Family::Warp | Family::Dual | Family::Triple);
        let smax = max_slope(fam) as i32;
        let sidx = self.ival(S_SLOPE).clamp(0, smax);
        let dside = 14.0 + 5.0 * sidx as f32;
        let gain = self.sget(S_GAIN);
        let gby = (py - 18.0 - gain).clamp(y + 6.0, y + h - 14.0);
        let near_l = has_slope && (self.kit.mx - (px - dside)).abs() < 5.0 && (self.kit.my - py).abs() < 10.0;
        let near_r = has_slope && (self.kit.mx - (px + dside)).abs() < 5.0 && (self.kit.my - py).abs() < 10.0;
        let near_g = (self.kit.mx - px).abs() < 12.0 && (self.kit.my - gby).abs() < 6.0;
        let near = (self.kit.mx - px).powi(2) + (self.kit.my - py).powi(2) < 14.0 * 14.0;
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            self.wheel_adj(S_RES);
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            if near_g {
                if self.dbl(141) {
                    self.click_set(S_GAIN, 0.0);
                } else {
                    self.kit.act = ACT_GAIN;
                    self.grab = (gain, self.kit.my);
                }
                self.kit.press = false;
            } else if near_l || near_r {
                self.kit.act = ACT_SLOPE;
                self.kit.press = false;
            } else if near {
                if self.dbl(140) {
                    let (dc, dr) = (self.kit.meta[S_CUTOFF].def, self.kit.meta[S_RES].def);
                    self.click_set(S_CUTOFF, dc);
                    self.click_set(S_RES, dr);
                } else {
                    self.kit.act = ACT_NODE;
                }
                self.kit.press = false;
            }
        }
        if self.kit.act == ACT_NODE && self.kit.down {
            self.setv(S_CUTOFF, x_to_freq(self.kit.mx, x0, pw));
            self.setv(S_RES, ((ry0 - self.kit.my) / (ry0 - ry1) * 100.0).clamp(0.0, 100.0));
        }
        if self.kit.act == ACT_SLOPE && self.kit.down {
            let d = (self.kit.mx - px).abs();
            self.setv(S_SLOPE, (((d - 14.0) / 5.0).round() as i32).clamp(0, smax) as f32);
        }
        if self.kit.act == ACT_GAIN && self.kit.down {
            let k = if self.kit.shift { 0.1 } else { 1.0 };
            self.setv(S_GAIN, (self.grab.0 + (self.grab.1 - self.kit.my) * k).clamp(-24.0, 36.0));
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
        // readout: what runs, and the output peak below it
        self.cv.set_font(1);
        let stage = if self.sget(S_SAT_ON) > 0.5 { STAGE_NAMES[self.ival(S_STAGE).clamp(0, 5) as usize] } else { "OFF" };
        let line = if self.ival(S_FAMILY) <= 3 { format!("{} {}  {}", FAMILY_NAMES[self.ival(S_FAMILY).clamp(0, 12) as usize], self.resp_name(), stage) } else { format!("{}  {}", FAMILY_NAMES[self.ival(S_FAMILY).clamp(0, 12) as usize], stage) };
        self.cv.text(x + 3.0, y + 2.0, &line);
        let pk = if self.pk_hold > 0.00001 { format!("PK {:+05.1}dB", 8.6858896 * self.pk_hold.ln()) } else { "PK -----dB".into() };
        self.setc(self.clip_lat);
        self.cv.text(x + 3.0, y + 12.0, &pk);
        self.setc(false);
    }

    // ------------------------------------------------------------------ saturation panel
    /// Transfer curve of the shaper (preview: drive as pre-gain, bias as offset) with the drive readout.
    fn shaper_view(&mut self, shape: i32, drive_db: f32, bias_pct: f32, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.setc(false);
        self.cv.fill(x + (w * 0.5).floor(), y + 1.0, 1.0, h - 2.0);
        self.cv.fill(x + 1.0, y + (h * 0.5).floor(), w - 2.0, 1.0);
        self.set_dk(prev);
        self.setc(true);
        let g = 10f64.powf(drive_db as f64 / 20.0);
        let b = bias_pct as f64 * 0.01;
        let (iw, ih) = (w - 2.0, h - 2.0);
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=(iw as i32) {
            let xin = (i as f64 / iw as f64) * 2.0 - 1.0;
            let yo = shaper(shape, (xin * g + b).clamp(-8.0, 8.0)).clamp(-1.0, 1.0);
            let pt = (x + 1.0 + i as f32, y + 1.0 + ((1.0 - yo as f32) * 0.5 * ih).min(ih - 1.0));
            if let Some(l) = last {
                self.cv.line(l.0, l.1, pt.0, pt.1);
            }
            last = Some(pt);
        }
        self.setc(false);
        self.cv.set_font(1);
        self.cv.textr(x, y + h - 11.0, w - 3.0, &format!("DRIVE +{:.1}dB", drive_db));
    }

    fn sat_panel(&mut self) {
        let (rx, rw) = (X0 + 136.0, LW - 136.0);
        let on = self.sget(S_SAT_ON) > 0.5;
        if self.btn(rx, SY, rw, ROW_H, "SATURATE STAGE", on as u8) {
            self.click_set(S_SAT_ON, if on { 0.0 } else { 1.0 });
        }
        let prev = self.kit.dk;
        self.set_dk(prev * if on { 1.0 } else { 0.4 });
        let shape = self.ival(S_SHAPE).clamp(0, 13);
        let (drv, bias) = (self.sget(S_SAT_DRIVE), self.sget(S_BIAS));
        self.shaper_view(shape, drv, bias, X0, SY, 128.0, 6.0 * ROW_P - 1.0);
        self.cycle_row(S_STAGE, rx, SY + ROW_P, rw, ROW_H, &STAGE_NAMES);
        self.cycle_row(S_SHAPE, rx, SY + 2.0 * ROW_P, rw, ROW_H, &SHAPER_NAMES[..14]);
        self.cell1(S_SAT_DRIVE, rx, SY + 3.0 * ROW_P, rw, ROW_H, "DRIVE");
        self.dead_cell(rx, SY + 4.0 * ROW_P, rw, ROW_H, "ASYM", "---");
        self.cell1(S_BIAS, rx, SY + 5.0 * ROW_P, rw, ROW_H, "BIAS");
        self.set_dk(prev);
    }

    // ------------------------------------------------------------------ filter rows (knobs, MODE, family cells)
    fn filter_rows(&mut self) {
        let fam = self.ival(S_FAMILY).clamp(0, 12);
        let famf = self.family();
        let (mlabel, plabels) = FAMILY_CELLS[fam as usize];
        let cls = self.ival(S_MODE_CLS);
        let classic = fam <= 3;
        let kw = (LW - 3.0 * 4.0) / 4.0;
        self.cell(S_CUTOFF, X0, KY, kw, KH, "CUTOFF");
        self.cell(S_RES, X0 + (kw + 4.0), KY, kw, KH, "RES");
        self.cell(S_GAIN, X0 + 2.0 * (kw + 4.0), KY, kw, KH, "GAIN");
        // fourth slot: SLOPE where the family has one, else the first family cell
        let sx = X0 + 3.0 * (kw + 4.0);
        let mut slot4_p: Option<usize> = None;
        if fam <= 5 {
            let on = famf != Family::K35;
            let prev = self.kit.dk;
            self.set_dk(prev * if on { 1.0 } else { 0.4 });
            self.setc(false);
            self.cv.set_font(1);
            self.cv.text(sx + 1.0, KY + 1.0, "SLOPE");
            let n = max_slope(famf) + 1;
            self.cycle_row(S_SLOPE, sx, KY + KH - ROW_H, kw, ROW_H, &SLOPE_NAMES[..n]);
            self.set_dk(prev);
        } else if let Some(i) = plabels.iter().position(|l| !l.is_empty()) {
            self.cell([S_P1, S_P2, S_P3][i], sx, KY, kw, KH, plabels[i]);
            slot4_p = Some(i);
        } else {
            self.dead_cell(sx, KY, kw, KH, "-", "---");
        }
        // row 3: MODE class dropdown, the mode slider with its shortcuts, then the remaining family cells
        let mw = 62.0;
        {
            let hv = self.hit(X0, R3Y, mw, R3H);
            if classic && hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                let items = vec![MItem { label: "LP-BP-HP".into(), id: 0 }, MItem { label: "NOTCH".into(), id: 1 }];
                self.menu = Some(Menu { kind: MenuKind::Pick(S_MODE_CLS), x: X0, y: R3Y + R3H, items, checked: cls, scroll: 0 });
                self.kit.press = false;
            }
            let prev = self.kit.dk;
            self.set_dk(prev * if classic { 1.0 } else { 0.4 });
            self.setc(false);
            if hv && classic {
                self.cv.fill(X0, R3Y, mw, R3H);
                self.cv.setbg();
            } else {
                self.cv.boxr(X0, R3Y, mw, R3H);
            }
            self.cv.set_font(1);
            self.cv.text(X0 + 3.0, R3Y + 4.0, "MODE");
            self.cv.tri((X0 + mw - 12.0, R3Y + 5.0), (X0 + mw - 4.0, R3Y + 5.0), (X0 + mw - 8.0, R3Y + 10.0));
            let lbl = if classic {
                if cls == 1 {
                    "NOTCH"
                } else {
                    "LP-BP-HP"
                }
            } else {
                "---"
            };
            self.cv.textc(X0, R3Y + 24.0, mw, lbl);
            self.setc(false);
            self.set_dk(prev);
        }
        let mut extras: Vec<Option<usize>> = Vec::new(); // None = FB TAP, Some(i) = p(i + 1)
        if fam == 0 {
            extras.push(None);
        }
        for i in 0..3 {
            if !plabels[i].is_empty() && slot4_p != Some(i) {
                extras.push(Some(i));
            }
        }
        let ew = 82.0;
        let shx = X0 + mw + 4.0;
        let shw = LW - mw - 4.0 - extras.len() as f32 * (ew + 4.0);
        if classic && cls == 1 {
            self.dead_cell(shx, R3Y, shw, R3H, "SHAPE", "---");
        } else {
            self.cell1(S_MODE, shx, R3Y, shw, ROW_H, mlabel);
            let btns = mode_buttons(fam, cls);
            if !btns.is_empty() {
                let n = btns.len();
                let bw = ((shw + (n as f32 - 1.0)) / n as f32).floor();
                let m = self.sget(S_MODE);
                let lit = if classic { btns.iter().position(|(_, v)| (m - v).abs() < 2.0) } else { Some(((m / 100.0 * n as f32) as usize).min(n - 1)) };
                for (i, (l, v)) in btns.iter().enumerate() {
                    if self.btn(shx + i as f32 * (bw - 1.0), R3Y + ROW_P, if i + 1 == n { shw - i as f32 * (bw - 1.0) } else { bw }, ROW_H, l, (lit == Some(i)) as u8) {
                        self.click_set(S_MODE, *v);
                    }
                }
            }
        }
        let mut ex = shx + shw + 4.0;
        for e in extras {
            match e {
                Some(i) => self.cell([S_P1, S_P2, S_P3][i], ex, R3Y, ew, R3H, plabels[i]),
                None => {
                    self.setc(false);
                    self.cv.set_font(1);
                    self.cv.text(ex + 1.0, R3Y + 1.0, "FB TAP");
                    self.cycle_row(S_FBTAP, ex, R3Y + R3H - ROW_H, ew, ROW_H, &TAP_NAMES);
                }
            }
            ex += ew + 4.0;
        }
    }

    // ------------------------------------------------------------------ right strip: limiter, meters, MIX, OUT GAIN
    fn strip(&mut self) {
        let sh = self.env.shared;
        let taken = sh.gr.swap(0.0, Ordering::Relaxed);
        self.gr_hold = taken.max(self.gr_hold * 0.96);
        let on = self.sget(S_LIMIT_ON) > 0.5;
        if self.btn(SX, KY, SW, ROW_H, "LIMIT", on as u8) {
            self.click_set(S_LIMIT_ON, if on { 0.0 } else { 1.0 });
        }
        self.setc(false);
        self.cv.boxr(SX, KY + ROW_P, SW, ROW_H);
        self.cv.set_font(1);
        let t = if on { format!("-{:.1}", self.gr_hold) } else { "---".into() };
        self.cv.textc(SX, KY + ROW_P + 6.0, SW, &t);
        let (mix_y, out_y) = (405.0, 447.0);
        let my = KY + 2.0 * ROW_P + 2.0;
        let mh = mix_y - 4.0 - my;
        self.in_vu(SX, my, 29.0, mh);
        self.out_vu(SX + 33.0, my, 29.0, mh);
        self.cell(S_MIX, SX, mix_y, SW, 38.0, "MIX");
        self.cell(S_OUT_GAIN, SX, out_y, SW, 38.0, "OUT GAIN");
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
            self.cv.text(x + 2.0, (ty - 4.0).min(by + bh - 11.0), &format!("{}", -db));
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
    fn lfo_panel(&mut self) {
        let prev = self.kit.dk;
        let on = self.sget(S_LFO_ON) > 0.5;
        let sync = self.sget(S_LFO_SYNC) > 0.5;
        if self.btn(X0, LFY, 66.0, ROW_H, "LFO MOD", on as u8) {
            self.click_set(S_LFO_ON, if on { 0.0 } else { 1.0 });
        }
        self.set_dk(prev * if on { 1.0 } else { 0.4 });
        if let Some(i) = self.tab_group(X0, LFY + ROW_P, 66.0, &["FREE", "SYNC"], Some(sync as usize)) {
            self.click_set(S_LFO_SYNC, i as f32);
        }
        let shape = self.ival(S_LFO_SHAPE).clamp(0, 5);
        for (i, l) in ["SIN", "TRI", "SQR", "UP", "DN", "RND"].iter().enumerate() {
            let (cx, cy) = (X0 + 70.0 + (i % 3) as f32 * 21.0, LFY + (i / 3) as f32 * ROW_P);
            if self.btn(cx, cy, 22.0, ROW_H, l, (shape == i as i32) as u8) {
                self.click_set(S_LFO_SHAPE, i as f32);
            }
        }
        let (c1, cw) = (X0 + 140.0, 93.0);
        self.cell1(S_LFO_DEPTH, c1, LFY, cw, ROW_H, "DEPTH");
        if sync {
            self.cycle_row(S_LFO_DIV, c1, LFY + ROW_P, cw, ROW_H, &DIV_NAMES);
        } else {
            self.cell1(S_LFO_HZ, c1, LFY + ROW_P, cw, ROW_H, "RATE");
        }
        self.cell1(S_LFO_WIDTH, c1 + cw + 4.0, LFY, cw, ROW_H, "WIDTH");
        self.cell1(S_LFO_PHASE, c1 + cw + 4.0, LFY + ROW_P, cw, ROW_H, "PHASE");
        self.set_dk(prev);
    }

    // ------------------------------------------------------------------ header
    fn logo(&mut self, x: f32, y: f32) {
        let hv = self.hit(x, y, 20.0, 20.0);
        self.setc(false);
        if self.light != hv {
            self.cv.fill(x, y, 20.0, 20.0);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, 20.0, 20.0);
            self.setc(false);
        }
        self.cv.logo_art(3, x, y);
        self.setc(false);
    }

    fn header(&mut self, byp: bool) {
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = env!("CARGO_PKG_VERSION").to_string();
        let over = self.hit(31.0, 6.0, 110.0, 20.0);
        self.cv.header_title(34.0, 16.0, 20.0, "SATFILT", &ver, 110.0, over);
        self.setc(false);
        // INIT (the preset bar will take this place): factory reset, red with white text under the pointer
        {
            let (x, w) = (350.0, 60.0);
            let hv = self.hit(x, HY, w, 16.0);
            if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                self.init_all();
                self.kit.press = false;
            }
            if hv {
                self.setc(true);
                self.cv.fill(x, HY, w, 16.0);
                self.cv.setrgb([1.0, 1.0, 1.0]);
            } else {
                self.setc(false);
                self.cv.boxr(x, HY, w, 16.0);
            }
            self.cv.set_font(1);
            self.cv.textc(x, HY + 4.0, w, "INIT");
            self.setc(false);
        }
        // row 2: oversampling dropdown, family selector (grouped list), window scale, BYPASS
        let os = self.ival(S_OS).clamp(0, 3);
        let eff = self.snapshot().f.eff_os();
        let (ox, ow) = (X0, 56.0);
        let hv = self.hit(ox, R2Y, ow, ROW_H);
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            let items = (0..4).map(|i| MItem { label: format!("{}x OVERSAMPLE", 1 << i), id: i }).collect();
            self.menu = Some(Menu { kind: MenuKind::Os, x: ox, y: R2Y + ROW_H, items, checked: os, scroll: 0 });
            self.kit.press = false;
        }
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            self.click_set(S_OS, (os + if self.kit.wheel > 0 { -1 } else { 1 }).clamp(0, 3) as f32);
        }
        self.setc(false);
        if hv {
            self.cv.fill(ox, R2Y, ow, ROW_H);
            self.cv.setbg();
        } else {
            self.cv.boxr(ox, R2Y, ow, ROW_H);
        }
        self.cv.set_font(2);
        self.cv.textc(ox, R2Y + 6.0, ow, &format!("{}x{}", 1 << eff, if eff > os { "*" } else { "" }));
        self.setc(false);
        self.cycle_row(S_FAMILY, X0 + 62.0, R2Y, 188.0, ROW_H, &FAMILY_NAMES);
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.btn(262.0, R2Y, 50.0, ROW_H, &label, 0) {
            self.open_size_menu(262.0, R2Y + ROW_H);
        }
        if self.btn(318.0, R2Y, 92.0, ROW_H, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }
    }

    // ------------------------------------------------------------------ frame
    pub fn frame(&mut self) {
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
            for n in [S_CUTOFF, S_RES, S_SLOPE, S_GAIN] {
                self.end_touch(n);
            }
            self.kit.act = 0;
        }
        self.kit.last_my = self.kit.my;

        let byp = self.sget(S_BYPASS) > 0.5;
        self.header(byp);

        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.draw_view(X0, VY, LW + 8.0 + SW, VH);
        self.filter_rows();
        self.setc(false);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        self.cv.fill(X0, SY - 5.0, LW, 1.0);
        self.cv.fill(X0, LFY - 5.0, LW, 1.0);
        self.cv.fill(X0 + LW + 4.0, KY, 1.0, LFY + 2.0 * ROW_P - KY - 1.0);
        self.set_dk(prev);
        self.sat_panel();
        self.strip();
        self.lfo_panel();
        self.set_dk(1.0);
        self.resize_grip();
        self.menu_draw();
    }
}

/// Stepped shortcuts under the MODE slider: (label, mode %). Classic families get LP / BP / HP at 0 / 50 / 100.
fn mode_buttons(fam: i32, cls: i32) -> Vec<(&'static str, f32)> {
    let steps = |l: &[&'static str]| -> Vec<(&'static str, f32)> { l.iter().enumerate().map(|(i, s)| (*s, (i as f32 + 0.5) / l.len() as f32 * 100.0)).collect() };
    match fam {
        0..=3 if cls == 0 => vec![("LP", 0.0), ("BP", 50.0), ("HP", 100.0)],
        0..=3 => vec![],
        4 => steps(&["LL", "LB", "LH", "BB", "BH", "HH"]),
        5 => steps(&["LBH", "HBL", "BBB"]),
        7 => steps(&["+", "-", "+-"]),
        8 => vec![("RING", 0.0), ("AM", 100.0)],
        9 => vec![("UP", 0.0), ("BOTH", 50.0), ("DOWN", 100.0)],
        10 => steps(&["HOLD", "HOLD-", "GLIDE"]),
        11 => vec![("A", 0.0), ("E", 25.0), ("I", 50.0), ("O", 75.0), ("U", 100.0)],
        _ => vec![],
    }
}

/// The family list, grouped like a preset menu (display only: the ids keep their frozen order).
const FAMILY_GROUPS: [(&str, &[i32]); 5] = [("CLASSIC", &[0, 3, 1, 2]), ("SPREAD", &[4, 5]), ("PHASE / DELAY", &[6, 7, 12]), ("MODULATION", &[8, 9]), ("TEXTURE", &[10, 11])];

fn family_menu_items() -> Vec<MItem> {
    let mut v = Vec::new();
    for (g, ids) in FAMILY_GROUPS {
        v.push(MItem { label: format!("-- {g} --"), id: -1 });
        for &i in ids {
            v.push(MItem { label: FAMILY_NAMES[i as usize].to_string(), id: i });
        }
    }
    v
}
