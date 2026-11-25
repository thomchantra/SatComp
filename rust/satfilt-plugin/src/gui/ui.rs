//! SatFilt editor, lab pass: header, spectrum + small-signal response viewport with the cutoff / resonance point, the four
//! knob cells, the saturation panel (shaper, drive, bias, stage) and a LAB block that exposes every control the DSP audit
//! needs. Layout is a placeholder; widgets (cells, buttons, drag logic) come from `satcomp_ui::kit`.

use crate::params::*;
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::halfband::latency;
use satcomp_dsp::shapers::{shaper, SHAPER_NAMES};
use satcomp_ui::appearance::AppState;
use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::spectrum::{freq_to_x, x_to_freq, Spectrum};
use satfilt_dsp::filter::{Family, Resp};
use satfilt_dsp::lfo::DIV_NAMES;
use satfilt_dsp::{response, EngineParams};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;

// ---- layout (logical units)
const X0: f32 = 10.0;
const CW: f32 = 400.0;
const ROW_H: f32 = 20.0;
const ROW_P: f32 = 21.0;
const HY: f32 = 8.0;
const R2Y: f32 = 32.0;
const VY: f32 = 58.0;
const VH: f32 = 176.0;
const KY: f32 = 242.0;
const KH: f32 = 40.0;
const SY: f32 = 298.0;
const LY: f32 = 458.0;
const LFY: f32 = 606.0;

const VIEW_ACT: i32 = 1000;
const ACT_NODE: i32 = 1100;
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
    ("DOWN-UP", ["HPF", "LPF", ""]),
    ("HOLD-DIFF-GLIDE", ["BITS", "JITTER", ""]),
    ("VOWEL", ["VOICE", "", ""]),
    ("LOW CUT", ["SIZE", "DIFFUSION", "WIDTH"]),
];
const RESP_NAMES: [&str; 4] = ["LP", "HP", "BP", "NOTCH"];
const SLOPE_NAMES: [&str; 6] = ["6 dB", "12 dB", "18 dB", "24 dB", "36 dB", "48 dB"];
const STAGE_NAMES: [&str; 6] = ["PRE", "POST", "LOOP", "DELTA", "DELTA-H", "RESID"];
const STAGE_TIPS: [[&str; 2]; 6] = [
    ["shaper before the filter,", "its harmonics are filtered"],
    ["shaper after the filter,", "harmonics unfiltered"],
    ["shaper inside the filter", "loop (ratio form)"],
    ["cut band shaped: a loud", "signal opens the filter"],
    ["cut band shaped, set", "response kept"],
    ["cleaned harmonic residue", "of the output added"],
];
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
const MENU_ROWS: usize = 14;

pub struct State {
    pub kit: Kit,
    app: AppState,
    pub pal: usize,
    pub light: bool,
    pub face: usize,
    spec: Spectrum,
    spec_dry: Spectrum,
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
                        chosen = Some((m.kind, it.id));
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
            let items = names.iter().enumerate().map(|(i, n)| MItem { label: n.to_string(), id: i as i32 }).collect();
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

    /// A labelled selector for the LAB block: the label on the left, the selector on the right; dimmed when `active` is false.
    fn lab_choice(&mut self, n: usize, x: f32, y: f32, w: f32, lbl: &str, names: &[&str], active: bool) {
        let prev = self.kit.dk;
        self.set_dk(prev * if active { 1.0 } else { 0.4 });
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text(x + 1.0, y + 6.0, lbl);
        self.cycle_row(n, x + 70.0, y, w - 70.0, ROW_H, names);
        self.set_dk(prev);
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
            let (ta, td) = (&sh.tap_out, &sh.tap_dry);
            st.spec.update(now, ta.w.load(Ordering::Acquire), |i| ta.get(i));
            st.spec_dry.update(now, td.w.load(Ordering::Acquire), |i| td.get(i));
            (st.spec.columns(n, sr), st.spec_dry.columns(n, sr))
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

    fn draw_view(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed);
        self.refresh_response(sr);
        self.draw_spectrum(x, y, w, h);
        // diff-shading toggle (top right)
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
        // the small-signal response curve (accent, thick)
        self.setc(true);
        let n = pw as i32;
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=n {
            let px = x0 + i as f32 * pw / n as f32;
            let f = x_to_freq(px, x0, pw);
            let p = (px, gy(self.resp_at(f, sr)));
            if let Some(l) = last {
                self.cv.line(l.0, l.1, p.0, p.1);
                self.cv.line(l.0, l.1 + 1.0, p.0, p.1 + 1.0);
            }
            last = Some(p);
        }
        // the point: cutoff along x, resonance up y
        let (ry0, ry1) = (y + h - 10.0, y + 10.0);
        let res = self.sget(S_RES);
        let (px, py) = (vx, ry0 + (ry1 - ry0) * (res / 100.0).clamp(0.0, 1.0));
        let hv = self.hit(x, y, w, h);
        let near = (self.kit.mx - px).powi(2) + (self.kit.my - py).powi(2) < 14.0 * 14.0;
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            self.wheel_adj(S_RES);
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() && near {
            if self.dbl(140) {
                let (dc, dr) = (self.kit.meta[S_CUTOFF].def, self.kit.meta[S_RES].def);
                self.click_set(S_CUTOFF, dc);
                self.click_set(S_RES, dr);
            } else {
                self.kit.act = ACT_NODE;
            }
            self.kit.press = false;
        }
        if self.kit.act == ACT_NODE && self.kit.down {
            self.setv(S_CUTOFF, x_to_freq(self.kit.mx, x0, pw));
            self.setv(S_RES, ((ry0 - self.kit.my) / (ry0 - ry1) * 100.0).clamp(0.0, 100.0));
        }
        self.cv.setbg();
        self.cv.fill(px.floor() - 6.0, py.floor() - 6.0, 12.0, 12.0);
        self.setc(self.kit.act == ACT_NODE);
        self.cv.fill(px.floor() - 6.0, py.floor() - 6.0, 12.0, 12.0);
        self.cv.setbg();
        self.cv.set_font(1);
        self.cv.textc(px.floor() - 6.0, py.floor() - 4.0, 12.0, "F");
        self.setc(false);
        // readout line
        let ep = self.snapshot();
        self.cv.set_font(1);
        let stage = if self.sget(S_SAT_ON) > 0.5 { STAGE_NAMES[self.ival(S_STAGE).clamp(0, 5) as usize] } else { "OFF" };
        self.cv.text(x + 3.0, y + 2.0, &format!("{} {}  {}", FAMILY_NAMES[self.ival(S_FAMILY).clamp(0, 12) as usize], self.resp_name(), stage));
        let _ = ep;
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
        let shape = self.ival(S_SHAPE).clamp(0, 13);
        let (drv, bias) = (self.sget(S_SAT_DRIVE), self.sget(S_BIAS));
        self.shaper_view(shape, drv, bias, X0, SY, 150.0, 150.0);
        let rx = X0 + 160.0;
        let rw = CW - 160.0;
        self.cycle_row(S_SHAPE, rx, SY, rw, ROW_H, &SHAPER_NAMES[..14]);
        self.cell1(S_SAT_DRIVE, rx, SY + ROW_P, rw, ROW_H, "DRIVE");
        self.dead_cell(rx, SY + 2.0 * ROW_P, rw, ROW_H, "ASYM", "---");
        self.cell1(S_BIAS, rx, SY + 3.0 * ROW_P, rw, ROW_H, "BIAS");
        self.setc(false);
        self.cv.set_font(1);
        let on = self.sget(S_SAT_ON) > 0.5;
        if self.btn(rx, SY + 4.0 * ROW_P + 2.0, 46.0, ROW_H, "SAT", on as u8) {
            self.click_set(S_SAT_ON, if on { 0.0 } else { 1.0 });
        }
        let st = self.ival(S_STAGE).clamp(0, 5) as usize;
        self.cycle_row(S_STAGE, rx + 50.0, SY + 4.0 * ROW_P + 2.0, rw - 50.0, ROW_H, &STAGE_NAMES);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.6);
        self.setc(false);
        let tips: [&str; 2] = if on { STAGE_TIPS[st] } else { ["plain filter,", "no saturation"] };
        for (i, l) in tips.iter().enumerate() {
            self.cv.textc(rx, SY + 4.0 * ROW_P + 26.0 + 10.0 * i as f32, rw, l);
        }
        self.set_dk(prev);
    }

    // ------------------------------------------------------------------ lab block
    fn lab(&mut self) {
        self.setc(false);
        self.cv.set_font(1);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        self.cv.fill(X0, LY, CW, 1.0);
        self.set_dk(prev);
        self.cv.text(X0, LY + 5.0, "LAB: audit controls");
        let fam = self.family();
        let ladder = fam == Family::Ladder;
        let ladderish = matches!(fam, Family::Ladder | Family::K35);
        let (lx, rx, cw) = (X0, X0 + 204.0, 196.0);
        let y0 = LY + 20.0;
        self.lab_choice(S_FBTAP, lx, y0, cw, "FB TAP", &TAP_NAMES, ladder);
        {
            // MODE and p1..p3 are relabelled per family (frozen generic ids); an unused one is dimmed and dead
            let (mlabel, plabels) = FAMILY_CELLS[self.ival(S_FAMILY).clamp(0, 12) as usize];
            let prev = self.kit.dk;
            if mlabel.is_empty() || (self.ival(S_MODE_CLS) == 1 && self.ival(S_FAMILY) <= 3) {
                self.dead_cell(lx, y0 + ROW_P, cw, ROW_H, if mlabel.is_empty() { "MODE" } else { mlabel }, "---");
            } else {
                self.cell1(S_MODE, lx, y0 + ROW_P, cw, ROW_H, mlabel);
            }
            for (i, slot) in [S_P1, S_P2, S_P3].into_iter().enumerate() {
                let y = y0 + (2 + i) as f32 * ROW_P;
                if plabels[i].is_empty() {
                    self.dead_cell(lx, y, cw, ROW_H, &format!("P{}", i + 1), "---");
                } else {
                    self.cell1(slot, lx, y, cw, ROW_H, plabels[i]);
                }
            }
            self.set_dk(prev);
        }
        self.cell1(S_MIX, rx, y0, cw, ROW_H, "MIX");
        self.cell1(S_OUT_GAIN, rx, y0 + ROW_P, cw, ROW_H, "OUT GAIN");
        {
            let sh = self.env.shared;
            let taken = sh.gr.swap(0.0, Ordering::Relaxed);
            self.gr_hold = taken.max(self.gr_hold * 0.96);
            let on = self.sget(S_LIMIT_ON) > 0.5;
            if self.btn(rx, y0 + 2.0 * ROW_P, 70.0, ROW_H, "LIMIT", on as u8) {
                self.click_set(S_LIMIT_ON, if on { 0.0 } else { 1.0 });
            }
            self.setc(false);
            self.cv.set_font(1);
            let t = if on { format!("GR -{:.1}dB", self.gr_hold) } else { "GR ---".into() };
            self.cv.text(rx + 78.0, y0 + 2.0 * ROW_P + 6.0, &t);
        }
        // status
        let ep = self.snapshot();
        let eff = ep.f.eff_os();
        let lat = latency(eff);
        self.setc(false);
        let sy = y0 + 3.0 * ROW_P + 5.0;
        self.cv.text(rx + 1.0, sy, &format!("EFFECTIVE OS x{}{}   LATENCY {} smp", 1 << eff, if eff > self.ival(S_OS) { "*" } else { "" }, lat));
        let prev = self.kit.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        let note = if ladderish && ep.f.stage == satfilt_dsp::filter::Stage::Loop && ep.f.res > 0.95 / (1.0 + ep.f.osc_pct * 0.01) { "viewport: small-signal response, loop oscillates" } else { "viewport: small-signal response" };
        self.cv.text(X0 + 1.0, y0 + 4.0 * ROW_P + 6.0, note);
        self.set_dk(prev);
    }

    // ------------------------------------------------------------------ LFO module
    /// The cutoff LFO: power toggle (dims the section), FREE | SYNC, shape, RATE (Hz or a note division), DEPTH, WIDTH, PHASE.
    fn lfo_panel(&mut self) {
        let prev = self.kit.dk;
        self.setc(false);
        self.set_dk(prev * 0.5);
        self.setc(false);
        self.cv.fill(X0, LFY - 6.0, CW, 1.0);
        self.set_dk(prev);
        let on = self.sget(S_LFO_ON) > 0.5;
        let sync = self.sget(S_LFO_SYNC) > 0.5;
        if self.btn(X0, LFY, 70.0, ROW_H, "LFO MOD", on as u8) {
            self.click_set(S_LFO_ON, if on { 0.0 } else { 1.0 });
        }
        self.set_dk(prev * if on { 1.0 } else { 0.4 });
        if let Some(i) = self.tab_group(X0 + 78.0, LFY, 100.0, &["FREE", "SYNC"], Some(sync as usize)) {
            self.click_set(S_LFO_SYNC, i as f32);
        }
        let shape = self.ival(S_LFO_SHAPE).clamp(0, 5) as usize;
        if let Some(i) = self.tab_group(X0 + 190.0, LFY, 210.0, &["SIN", "TRI", "SQR", "UP", "DOWN", "RND"], Some(shape)) {
            self.click_set(S_LFO_SHAPE, i as f32);
        }
        let (rx, cw) = (X0 + 204.0, 196.0);
        let y1 = LFY + ROW_P;
        if sync {
            self.lab_choice(S_LFO_DIV, X0, y1, cw, "RATE", &DIV_NAMES, true);
        } else {
            self.cell1(S_LFO_HZ, X0, y1, cw, ROW_H, "RATE");
        }
        self.cell1(S_LFO_DEPTH, rx, y1, cw, ROW_H, "DEPTH");
        self.cell1(S_LFO_WIDTH, X0, y1 + ROW_P, cw, ROW_H, "WIDTH");
        self.cell1(S_LFO_PHASE, rx, y1 + ROW_P, cw, ROW_H, "PHASE");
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
        // output peak readout
        let sh = self.env.shared;
        let pa = sh.opk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.opk[1].swap(0.0, Ordering::Relaxed);
        if sh.clip.swap(false, Ordering::Relaxed) {
            self.clip_lat = true;
        }
        self.pk_hold = self.pk_hold.max(pa.max(pb));
        let hv = self.hit(150.0, HY, 90.0, 16.0);
        if hv && self.kit.press && self.kit.act == 0 {
            self.pk_hold = 0.0;
            self.clip_lat = false;
            self.kit.press = false;
        }
        self.cv.set_font(1);
        let pk = if self.pk_hold > 0.00001 { format!("PK {:+05.1}dB", 8.6858896 * self.pk_hold.ln()) } else { "PK -----dB".into() };
        self.setc(self.clip_lat);
        self.cv.text(150.0, HY + 4.0, &pk);
        self.setc(false);
        // INIT: factory reset; red with white text under the pointer
        {
            let (x, w) = (240.0, 40.0);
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
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.btn(286.0, HY, 46.0, 16.0, &label, 0) {
            self.open_size_menu(286.0, HY + 16.0);
        }
        if self.btn(338.0, HY, 72.0, 16.0, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }
        // row 2: oversampling dropdown, family selector, response tabs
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
        let resp = self.resp_tab();
        if let Some(i) = self.tab_group(X0 + 256.0, R2Y, 144.0, &RESP_NAMES, resp) {
            // LP / BP / HP are positions 0 / 50 / 100 of class 0, NOTCH is class 1
            let (cls, mode) = [(0.0, 0.0), (0.0, 100.0), (0.0, 50.0), (1.0, 0.0)][i.min(3)];
            self.click_set(S_MODE_CLS, cls);
            self.click_set(S_MODE, mode);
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
            self.end_touch(S_CUTOFF);
            self.end_touch(S_RES);
            self.kit.act = 0;
        }
        self.kit.last_my = self.kit.my;

        let byp = self.sget(S_BYPASS) > 0.5;
        self.header(byp);

        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.draw_view(X0, VY, CW, VH);
        self.set_dk(1.0);

        // knob row: CUTOFF, RES, GAIN (the one drive), COLOR (filter-specific: the ladder's coupling)
        self.set_dk(if byp { 0.5 } else { 1.0 });
        let kw = (CW - 3.0 * 4.0) / 4.0;
        self.cell(S_CUTOFF, X0, KY, kw, KH, "CUTOFF");
        self.cell(S_RES, X0 + (kw + 4.0), KY, kw, KH, "RES");
        self.cell(S_GAIN, X0 + 2.0 * (kw + 4.0), KY, kw, KH, "GAIN");
        {
            // SLOPE in the freed COLOR slot (K35 is fixed at 12 dB)
            let sx = X0 + 3.0 * (kw + 4.0);
            let on = self.family() != Family::K35;
            let prev = self.kit.dk;
            self.set_dk(prev * if on { 1.0 } else { 0.4 });
            self.setc(false);
            self.cv.set_font(1);
            self.cv.text(sx + 1.0, KY, "SLOPE");
            let n = max_slope(self.family()) + 1;
            self.cycle_row(S_SLOPE, sx, KY + KH - ROW_H - 4.0, kw, ROW_H, &SLOPE_NAMES[..n]);
            self.set_dk(prev);
        }
        self.set_dk(1.0);
        self.setc(false);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        self.cv.fill(X0, KY + KH + 8.0, CW, 1.0);
        self.set_dk(prev);

        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.sat_panel();
        self.lab();
        self.lfo_panel();
        self.set_dk(1.0);
        self.resize_grip();
        self.menu_draw();
    }
}
