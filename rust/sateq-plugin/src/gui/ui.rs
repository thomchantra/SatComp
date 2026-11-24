//! SatEQ editor, first pass: header, spectrum + response viewport with draggable band nodes, the 7-band selector row, the
//! inspector for the selected band (filter, saturator, saturation stage) and the output column. Widgets (cells, buttons, drag
//! logic) come from `satcomp_ui::kit`. Not in this pass: dynamics, tilt, A/B, presets, About page, window resize.

use crate::params::{SatEqParams, SLOTS, TABLE};
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::biquad::{mag_db, Coef};
use sateq_dsp::band::{chain_coefs, tilt_coefs};
use satcomp_dsp::shapers::{shaper, Curve, CUSTOM, MAX_PTS, MIN_GAP, SHAPER_NAMES};
use satcomp_ui::appearance::AppState;
use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::spectrum::{freq_to_x, x_to_freq, Spectrum};
use sateq_dsp::NB;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;

// ---- layout (logical units; the mockup is drawn at 125 %, docs/feedbacknotes/sateqlayoutblock1.png)
/// left inspector sidebar
const LX: f32 = 10.0;
const LW: f32 = 108.0;
/// viewport
const VX: f32 = 126.0;
const VY: f32 = 56.0;
const VW: f32 = 530.0;
const VH: f32 = 190.0;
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
/// custom-curve editor: the point being dragged
const ACT_CURVE: i32 = 1200;
/// vertical pixels per slope step when a cut node is dragged
const SLOPE_STEP_PX: f32 = 14.0;
/// pixel span of a Q bracket between closed (max Q) and open (min Q)
const BR_SPAN: f32 = 70.0;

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
const SIZES: [f32; 6] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5];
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
const STAGE_NAMES: [&str; 6] = ["DELTA-H", "DELTA", "RESID", "EXCITE", "PRE", "POST"];

/// Whether the filter kind has a gain.
fn has_gain(kind: i32) -> bool {
    matches!(kind, 2..=4)
}

#[derive(Clone, Copy)]
enum MenuKind {
    Type(usize),
    Shape(usize),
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
    menu: Option<Menu>,
    page: Page,
    /// viewport mode: 0 off, 1 spectrum, 2 fast spectrum
    view: u8,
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
        let pal = app.restore_custom(pal, "");
        Self {
            kit,
            app,
            pal,
            light: params.light.load(Ordering::Relaxed),
            face: (params.font.load(Ordering::Relaxed).max(0) as usize).min(satcomp_ui::canvas::FONT_NAMES.len() - 1),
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
            menu: None,
            page: Page::Main,
            view: 1,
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
        self.pal = self.app.restore_custom(pal, "");
        self.light = params.light.load(Ordering::Relaxed);
        self.face = (params.font.load(Ordering::Relaxed).max(0) as usize).min(satcomp_ui::canvas::FONT_NAMES.len() - 1);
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
        if self.view == 0 {
            // viewport visualisation off: just the frame (the audio thread stops feeding the tap)
            self.setc(false);
            self.cv.boxr(x, y, w, h);
            return;
        }
        let sh = self.env.shared;
        sh.spec_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        let fast = self.view == 2;
        for sp in [&mut self.s.spec, &mut self.s.spec_dry, &mut self.s.spec_s, &mut self.s.spec_sd] {
            sp.fast = fast;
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
        let solid = self.env.params.fft_solid.load(Ordering::Relaxed) && cx.is_none();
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
                    self.cv.fill(x + 1.0 + i as f32, y + h - 1.0 - ho, 1.0, ho);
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
                self.cv.fill(x + 1.0 + i as f32, y + h - 1.0 - lo, 1.0, lo);
            }
            if hi > lo && diff_on {
                // between output and the aligned input: accent = the EQ took it away, inverted accent = the output is louder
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
            self.cv.text(x0 + 3.0, gy(db) - 10.0, l);
        }
        for (f, l) in [(20.0f32, "20"), (50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k"), (20000.0, "20k")] {
            let tw = self.cv.text_w(l);
            let lx = (freq_to_x(f, x0, pw) - tw * 0.5).clamp(x0 + 2.0, x0 + pw - tw - 2.0);
            self.cv.text(lx, y + h - 11.0, l);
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
            if self.sget(bbase(ss, b) + ON) < 0.5 {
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
                if self.dbl(140 + b as i32) {
                    self.reset_band(ss, b);
                } else {
                    if self.sget(bbase(ss, b) + ON) < 0.5 {
                        self.click_set(bbase(ss, b) + ON, 1.0);
                    }
                    self.kit.act = ACT_NODE + b as i32;
                    self.sl_y0 = self.kit.my;
                    self.sl_s0 = (self.sget(bbase(ss, b) + SLOPE) + 0.5).floor() as i32;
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
            if !on {
                // a band that is off has no point in the viewport (the band row switches it on again)
                continue;
            }
            let (px, py) = pos[b];
            let bw = 12.0;
            let sel = b == sb;
            let (nx, ny) = (px.floor() - 6.0, py.floor() - 6.0);
            // the edited band is an accent plate with UI-colour text, every other node white with background text
            self.cv.setbg();
            self.cv.fill(nx, ny, bw, bw);
            self.setc(sel);
            if on {
                self.cv.fill(nx, ny, bw, bw);
                if sel {
                    self.setc(false);
                } else {
                    self.cv.setbg();
                }
            } else {
                self.cv.boxr(nx, ny, bw, bw);
                self.setc(false);
            }
            self.cv.set_font(1);
            self.cv.textc(nx, py.floor() - 4.0, bw, &format!("{}", b + 1));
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
                lines.push(format!("DYN {:+.1}dB", self.dyn_disp[ss * NB + sb]));
            }
            self.cv.set_font(1);
            let tw = lines.iter().map(|l| self.cv.text_w(l)).fold(0.0, f32::max) + 8.0;
            let mut tx = px + d + 8.0;
            if tx + tw > x + w - 2.0 {
                tx = px - d - 8.0 - tw;
            }
            let th = 5.0 + 11.0 * lines.len() as f32;
            let ty = (py - th - 2.0).clamp(y + 2.0, y + h - th - 2.0);
            self.cv.fill_bg_alpha(tx, ty, tw, th, 0.7);
            self.setc(false);
            for (i, l) in lines.iter().enumerate() {
                self.cv.text(tx + 4.0, ty + 3.0 + 11.0 * i as f32, l);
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
            line = format!("{}  B{} {}", line, sb + 1, STAGE_NAMES[((self.sget(bbase(ss, sb) + STAGE) + 0.5).floor() as usize).min(5)]);
        }
        self.cv.text(x + 3.0, y + 2.0, &line);
    }

    // ------------------------------------------------------------------ header pieces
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
        self.cv.logo_art(1, x, y);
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
                    MenuKind::Type(n) | MenuKind::Shape(n) => self.click_set(n, id as f32),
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
    /// An inert placeholder row (feature not built yet): dimmed outline, label left, value right.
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

    /// A gain-move readout: label left, the number right in the UI colour, its sign coloured (cut = accent, lift = inverse accent).
    /// `v` is the magnitude, `dir` the sign it carries; zero shows no sign.
    fn sign_cell(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, v: f32, dir: i32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, lbl);
        let num = format!("{:.1}", v);
        let nw = self.cv.text_w(&num);
        self.cv.text(x + w - 3.0 - nw, ty, &num);
        if v > 0.0 {
            let sign = if dir < 0 { "-" } else { "+" };
            if dir < 0 {
                self.setc(true);
            } else {
                let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
                self.cv.setrgb(inv);
            }
            let sw = self.cv.text_w(sign);
            self.cv.text(x + w - 3.0 - nw - sw, ty, sign);
        }
        self.setc(false);
    }

    /// An inert placeholder button.
    fn dead_btn(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str) {
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, s);
        self.set_dk(prev);
    }

    /// Filter glyph (same shapes as SatXComp's selector). kind: 0 HPF, 1 LPF, 2 low shelf, 3 high shelf, 4 bell, 5 all-pass,
    /// 6 band-pass, 7 notch. Drawn in the current colour, centred on (cx, cy).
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

    /// 14 x 14 wrench (docs: svg/wrench.svg) with its top left at (bx, by), in the current colour; the jaw notch is cut in `notch`.
    fn wrench_glyph(&mut self, bx: f32, by: f32, ink_is_bg: bool) {
        let p = |a: f32, b: f32| (bx + a, by + b);
        self.cv.tri(p(2.4, 14.0), p(0.0, 11.6), p(7.6, 4.0));
        self.cv.tri(p(2.4, 14.0), p(7.6, 4.0), p(10.0, 6.4));
        let c = p(9.6, 4.4);
        self.cv.disc(c.0, c.1, 4.2);
        if ink_is_bg {
            self.setc(false);
        } else {
            self.cv.setbg();
        }
        self.cv.tri(c, p(14.5, 2.2), p(11.8, -0.8));
    }

    /// Square wrench button; returns true on click.
    fn wrench_btn(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let hv = self.hit(x, y, w, h);
        let clicked = self.btn(x, y, w, h, "", 0);
        self.over_btn(x, y, w, h, false);
        self.wrench_glyph(x + ((w - 14.0) * 0.5).floor(), y + ((h - 14.0) * 0.5).floor(), hv);
        self.setc(false);
        clicked
    }

    /// `< NAME >` over a 0..max integer slot: the small triangles step through the items (wrapping), the middle opens the list,
    /// the wheel steps.
    fn cycle_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str], kind: MenuKind) {
        let aw = 14.0;
        let cy = y + h * 0.5;
        let max = names.len() as i32 - 1;
        let hv = self.hit(x, y, w, h);
        let sel = ((self.sget(n) + 0.5).floor() as i32).clamp(0, max);
        if hv && self.kit.wheel != 0 && self.menu.is_none() {
            let d = if self.kit.wheel > 0 { -1 } else { 1 };
            self.click_set(n, (sel + d).clamp(0, max) as f32);
        }
        let open = |s: &mut Self| {
            let items = names.iter().enumerate().map(|(i, n)| MItem { label: n.to_string(), id: i as i32 }).collect();
            s.menu = Some(Menu { kind, x, y: y + h, items, checked: sel, scroll: 0 });
        };
        if hv && self.kit.rpress && self.menu.is_none() {
            open(self);
            self.kit.rpress = false;
        }
        if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
            if self.kit.mx < x + aw {
                self.click_set(n, if sel <= 0 { max } else { sel - 1 } as f32);
            } else if self.kit.mx >= x + w - aw {
                self.click_set(n, if sel >= max { 0 } else { sel + 1 } as f32);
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
            let items = KIND_LONG.iter().enumerate().map(|(i, n)| MItem { label: n.to_string(), id: i as i32 }).collect();
            self.menu = Some(Menu { kind: MenuKind::Type(o + TYPE), x, y: y + h, items, checked: kind, scroll: 0 });
            self.kit.press = false;
        }
        self.over_btn(ix, y, h, h, false);
        self.eq_glyph(kind.clamp(0, 7) as u8, ix + h * 0.5, y + h * 0.5);
        self.setc(false);
    }

    /// Transfer curve of the band's shaper as heard (drive as pre-gain, bias as offset, ASYM taking its share of the even part out)
    /// in a w x h window.
    fn shaper_view(&mut self, shape: i32, drive: f32, bias: f32, asym: f32, curve: &Curve, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.setc(false);
        self.cv.fill(x + (w * 0.5).floor(), y + 1.0, 1.0, h - 2.0);
        self.cv.fill(x + 1.0, y + (h * 0.5).floor(), w - 2.0, 1.0);
        self.set_dk(prev);
        self.setc(true);
        let g = 10f64.powf(drive as f64 * 0.01 * 36.0 / 20.0);
        let b = bias as f64 * 0.01;
        let r = 0.5 * (1.0 - asym as f64 * 0.01);
        let f = |v: f64| if shape == CUSTOM { curve.eval_tiled(v) } else { shaper(shape, v) };
        let (iw, ih) = (w - 2.0, h - 2.0);
        let mut last: Option<(f32, f32)> = None;
        for i in 0..=(iw as i32) {
            let xin = (i as f64 / iw as f64) * 2.0 - 1.0;
            let v = (xin * g + b).clamp(-4.0, 4.0);
            let yo = (f(v) * (1.0 - r) - r * f(-v)).clamp(-1.0, 1.0);
            let pt = (x + 1.0 + i as f32, y + 1.0 + ((1.0 - yo as f32) * 0.5 * ih).min(ih - 1.0));
            if let Some(l) = last {
                self.cv.line(l.0, l.1, pt.0, pt.1);
            }
            last = Some(pt);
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
            // type label = selector for the sidebar inspector (lit while selected); double click resets the band
            let label = KIND_SHORT[(self.kind_of(ss, b)).clamp(0, 7) as usize];
            if self.sel_tab(x + 17.0, BAND_Y, bw - 17.0, 18.0, label, b == sb) {
                self.select(ss, b);
                if self.dbl(150 + b as i32) {
                    self.reset_band(ss, b);
                }
            }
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
        // filter: type dropdown (name + glyph), FREQ, Q | dB
        self.set_dk(1.0);
        self.type_row(o, sb, kind);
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

        // dynamics (bells and shelves): toggle + wrench, the four detector cells, the gain-move meter beside them
        let yd = VY + 3.0 * ROW_P + 10.0;
        let dyn_kind = has_gain(kind);
        let dyn_on = self.sget(o + DYN_ON) > 0.5 && dyn_kind;
        self.set_dk(if byp || !on || !dyn_kind { 0.5 } else { 1.0 });
        if self.btn(LX, yd, LW - ROW_H + 1.0, ROW_H, "DYNAMIC", dyn_on as u8) && dyn_kind {
            self.click_set(o + DYN_ON, if dyn_on { 0.0 } else { 1.0 });
        }
        if self.wrench_btn(LX + LW - ROW_H, yd, ROW_H, ROW_H) {
            self.page = Page::Dynamic;
        }
        self.set_dk(if byp || !on || !dyn_on { 0.5 } else { 1.0 });
        for (i, (f, l)) in [(THRES, "THRES"), (RATIO, "RATIO"), (ATK, "ATK"), (REL, "REL")].iter().enumerate() {
            self.cell1(o + f, LX, yd + ROW_P * (i + 1) as f32, LW - 17.0, ROW_H, l);
        }
        self.dyn_meter(LX + LW - 18.0, yd + ROW_P, 18.0, ROW_P * 3.0 + ROW_H, ss, sb);

        // saturator: toggle + wrench, shape dropdown, shaper preview, DRVE / BIAS
        let ys = yd + 5.0 * ROW_P + 10.0;
        self.set_dk(dim);
        let sat = self.sget(o + SAT_ON) > 0.5;
        if self.btn(LX, ys, LW - ROW_H + 1.0, ROW_H, "SATURATE", sat as u8) {
            self.click_set(o + SAT_ON, if sat { 0.0 } else { 1.0 });
        }
        if self.wrench_btn(LX + LW - ROW_H, ys, ROW_H, ROW_H) {
            self.page = Page::Saturate;
        }
        self.set_dk(if byp || !on || !sat { 0.5 } else { 1.0 });
        self.cycle_row(o + SHAPE, LX, ys + ROW_P, LW, ROW_H, &SHAPER_NAMES, MenuKind::Shape(o + SHAPE));
        let sh = (self.sget(o + SHAPE) + 0.5).floor() as i32;
        let (drv, bias, asym) = (self.sget(o + DRIVE), self.sget(o + BIAS), self.sget(o + ASYM));
        let curve = self.band_curve(ss * NB + sb);
        self.shaper_view(sh, drv, bias, asym, &curve, LX, ys + 2.0 * ROW_P, 40.0, ROW_P + ROW_H);
        self.cell1(o + DRIVE, LX + 39.0, ys + 2.0 * ROW_P, LW - 39.0, ROW_H, "DRVE");
        self.cell1(o + AMOUNT, LX + 39.0, ys + 3.0 * ROW_P, LW - 39.0, ROW_H, "OD");
        self.set_dk(1.0);
    }

    /// The saturate inspector page: the stage's full controls (first pass).
    fn page_sat(&mut self) {
        let (ss, sb) = (self.sel_set(), self.sel_band());
        let o = bbase(ss, sb);
        let on = self.sget(o + ON) > 0.5;
        let byp = self.sget(BYPASS) > 0.5;
        let sat = self.sget(o + SAT_ON) > 0.5;
        self.set_dk(if byp || !on { 0.5 } else { 1.0 });
        // title = module on / off, cross = back to the main page
        if self.btn(LX, VY, LW - ROW_H + 1.0, ROW_H, &format!("EQ{} SATURATE", sb + 1), sat as u8) {
            self.click_set(o + SAT_ON, if sat { 0.0 } else { 1.0 });
        }
        let (cx, cy) = (LX + LW - ROW_H, VY);
        let hv = self.hit(cx, cy, ROW_H, ROW_H);
        if self.btn(cx, cy, ROW_H, ROW_H, "", 0) {
            self.page = Page::Main;
            self.curve_edit = false;
        }
        self.over_btn(cx, cy, ROW_H, ROW_H, false);
        let _ = hv;
        self.cv.line(cx + 6.0, cy + 6.0, cx + 14.0, cy + 14.0);
        self.cv.line(cx + 14.0, cy + 6.0, cx + 6.0, cy + 14.0);
        self.setc(false);
        self.set_dk(if byp || !on || !sat { 0.5 } else { 1.0 });
        self.cycle_row(o + SHAPE, LX, VY + ROW_P, LW, ROW_H, &SHAPER_NAMES, MenuKind::Shape(o + SHAPE));
        let (drv, bias, asym) = (self.sget(o + DRIVE), self.sget(o + BIAS), self.sget(o + ASYM));
        let wy = VY + 2.0 * ROW_P;
        // the shaper window takes whatever height the controls below it leave, down to the bottom of the inspector column
        let wh = COL_BOTTOM - wy - (5.0 * ROW_P + 6.0 + 11.0 + ROW_H) + 1.0;
        self.sat_window(o, ss * NB + sb, drv, bias, asym, LX, wy, LW, wh);
        let ry = wy + wh - 1.0;
        self.cell1(o + DRIVE, LX, ry, LW, ROW_H, "DRIVE");
        self.cell1(o + BIAS, LX, ry + ROW_P, LW, ROW_H, "BIAS");
        self.cell1(o + ASYM, LX, ry + 2.0 * ROW_P, LW, ROW_H, "ASYM");
        // PRE / POST shape the whole signal: no residue, so no overdrive trim and no key Q
        let stage = ((self.sget(o + STAGE) + 0.5).floor() as usize).min(5);
        let resid = stage < 4;
        let keep = self.kit.dk;
        if !resid {
            self.set_dk(keep * 0.4);
        }
        self.cell1(o + AMOUNT, LX, ry + 3.0 * ROW_P, LW, ROW_H, "OVRDRV");
        self.cell1(o + KEYQ, LX, ry + 4.0 * ROW_P, LW, ROW_H, "SAT Q");
        self.set_dk(keep);
        // stage
        let sy = ry + 5.0 * ROW_P + 6.0;
        self.setc(false);
        self.cv.set_font(1);
        self.cv.textc(LX, sy, LW, "SATURATE STAGE");
        self.cycle_row(o + STAGE, LX, sy + 11.0, LW, ROW_H, &STAGE_NAMES, MenuKind::Shape(o + STAGE));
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
        self.shaper_view(shape, drive, bias, asym, &curve, x, y, w, h);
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
        self.cv.textr(x, y + h - 11.0, w - 3.0, &format!("{}/{} PTS", c.n, MAX_PTS));
    }

    /// Vertical gain-move meter of one band: gain cut (GR) fills from the bottom in the accent, gain lift (GL) from the top in
    /// the inverse accent; full scale is the band's RANGE.
    fn dyn_meter(&mut self, x: f32, y: f32, w: f32, h: f32, s: usize, b: usize) {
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
        self.set_dk(if byp || !dyn_kind { 0.5 } else { 1.0 });
        // title = module on / off, cross = back to the main page
        if self.btn(LX, VY, LW - ROW_H + 1.0, ROW_H, &format!("EQ{} DYNAMIC", sb + 1), dyn_on as u8) && dyn_kind {
            self.click_set(o + DYN_ON, if dyn_on { 0.0 } else { 1.0 });
        }
        let (cx, cy) = (LX + LW - ROW_H, VY);
        if self.btn(cx, cy, ROW_H, ROW_H, "", 0) {
            self.page = Page::Main;
        }
        self.over_btn(cx, cy, ROW_H, ROW_H, false);
        self.cv.line(cx + 6.0, cy + 6.0, cx + 14.0, cy + 14.0);
        self.cv.line(cx + 14.0, cy + 6.0, cx + 6.0, cy + 14.0);
        self.setc(false);
        self.set_dk(if byp || !dyn_on { 0.5 } else { 1.0 });
        // live gain move: GR (cut) and GL (lift)
        let d = if dyn_on { self.dyn_rd[ss * NB + sb] } else { 0.0 };
        let hw = (LW * 0.5).floor() + 1.0;
        self.set_dk(if byp || !dyn_on { 0.5 } else { 1.0 });
        self.sign_cell(LX, VY + ROW_P, hw, ROW_H, "GR", if d < -0.05 { -d } else { 0.0 }, -1);
        self.sign_cell(LX + hw - 1.0, VY + ROW_P, LW - hw + 1.0, ROW_H, "GL", if d > 0.05 { d } else { 0.0 }, 1);
        // GR DELTA: listen to what the dynamics change (follows the band selection, like B.SOLO)
        let grd = self.sget(GR_DELTA) > 0.5;
        if self.btn(LX, VY + 2.0 * ROW_P, LW, ROW_H, "GR DELTA", grd as u8) {
            self.click_set(GR_DELTA, if grd { 0.0 } else { (ss * NB + sb + 1) as f32 });
        }
        let y = VY + 3.0 * ROW_P + 6.0;
        for (i, (f, l)) in [(THRES, "THRES"), (RATIO, "RATIO"), (ATK, "ATK"), (REL, "REL")].iter().enumerate() {
            self.cell1(o + f, LX, y + ROW_P * i as f32, LW - 17.0, ROW_H, l);
        }
        self.dyn_meter(LX + LW - 18.0, y, 18.0, ROW_P * 3.0 + ROW_H, ss, sb);
        let y = y + 4.0 * ROW_P + 8.0;
        self.setc(false);
        self.cv.set_font(1);
        self.cv.textc(LX, y, LW, "DYNAMIC MODE");
        self.cycle_row(o + DYN_MODE, LX, y + 11.0, LW, ROW_H, &DYN_MODES, MenuKind::Shape(o + DYN_MODE));
        self.cell1(o + RANGE, LX, y + 11.0 + ROW_P, LW, ROW_H, "RANGE");
        let sy = y + 11.0 + 2.0 * ROW_P + 6.0;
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
        self.cv.textr(RX, VY, RW, &pk);
        self.setc(false);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.setc(false);
        self.cv.text(RX, VY + 12.0, "RMS");
        self.cv.textr(RX, VY + 12.0, RW, "-----dB");
        self.cv.text(RX, VY + 24.0, "LIM");
        self.cv.textr(RX, VY + 24.0, RW, "-----dB");
        self.set_dk(1.0);
        self.setc(false);
        let lat = [0, 24, 28][(os_i.clamp(0, 2)) as usize];
        self.cv.text(RX, VY + 40.0, "LATENCY");
        self.cv.textr(RX, VY + 40.0, RW, &format!("{lat} smp"));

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
        self.cv.textr(x, y + 3.0, w - 3.0, &format!("{:+.1}dB", if io.abs() < 0.05 { 0.0 } else { io }));
        let cx = x + (w * 0.5).floor();
        let bl = ((io.clamp(-12.0, 12.0) / 12.0).abs() * (w * 0.5 - 3.0)).floor();
        if io >= 0.0 {
            self.cv.fill(cx, y + h - 4.0, bl, 2.0);
        } else {
            self.cv.fill(cx - bl, y + h - 4.0, bl, 2.0);
        }
        self.cv.fill(cx, y + h - 6.0, 1.0, 5.0);
        // GAIN MATCH: loudness-compensated curve (a slow gain holds the output at the input level)
        let gm = self.sget(GAIN_MATCH) > 0.5;
        if self.btn(RX, VY + 148.0 + ROW_P, RW, ROW_H, "GAIN MATCH", gm as u8) {
            self.click_set(GAIN_MATCH, if gm { 0.0 } else { 1.0 });
        }
        self.set_dk(1.0);
        // output stage under the column
        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.cell1(OUT_MIX, RX, BAND_Y, RW, 18.0, "OUT MIX");
        self.cell_o(OUT_GAIN, RX, GRID_Y, RW, GRID_H, "OUT GAIN");
        self.set_dk(1.0);
    }

    // ------------------------------------------------------------------ header
    fn tab_group(&mut self, x: f32, y: f32, w: f32, labels: &[&str], lit: Option<usize>) -> Option<usize> {
        let mut hit = None;
        let n = labels.len() as f32;
        let bw = (w / n).floor();
        for (i, l) in labels.iter().enumerate() {
            if self.btn(x + bw * i as f32 - i as f32, y, bw + if i > 0 { 1.0 } else { 0.0 }, 16.0, l, (lit == Some(i)) as u8) {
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
        let over = self.hit(31.0, 6.0, 110.0, 20.0);
        self.cv.header_title(34.0, 16.0, 20.0, "SATEQ", &ver, 110.0, over);
        self.setc(false);

        // row 1: preset bar (placeholder), INIT, window scale (placeholder), LIMIT (placeholder), output meter
        self.dead_btn(214.0, HY1, 27.0, 16.0, "");
        self.setc(false);
        let prev = self.kit.dk;
        self.set_dk(prev * 0.4);
        self.cv.boxr(223.0, HY1 + 3.0, 10.0, 10.0);
        self.cv.fill(226.0, HY1 + 3.0, 4.0, 3.0);
        self.cv.boxr(225.0, HY1 + 8.0, 6.0, 5.0);
        self.set_dk(prev);
        self.dead_btn(240.0, HY1, 172.0, 16.0, "-- INIT --");
        self.dead_btn(411.0, HY1, 26.0, 16.0, "<");
        self.dead_btn(436.0, HY1, 26.0, 16.0, ">");
        // INIT: factory reset; red with white text under the pointer in every theme
        {
            let (x, w) = (474.0, 46.0);
            let hv = self.hit(x, HY1, w, 16.0);
            if hv && self.kit.press && self.kit.act == 0 && self.menu.is_none() {
                for &(n, _, _, _, df) in TABLE {
                    self.click_set(n, df);
                }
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
        }
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.btn(528.0, HY1, 46.0, 16.0, &label, 0) {
            self.open_size_menu(528.0, HY1 + 16.0);
        }
        self.out_meter(RX, HY1, RW, 16.0);

        // row 2: scenes, viewport mode, oversampling, op mode, band solo, bypass
        self.setc(false);
        self.dead_btn(LX, HY2, 22.0, 16.0, "A");
        self.dead_btn(LX + 21.0, HY2, 22.0, 16.0, "B");
        self.dead_btn(LX + 50.0, HY2, 58.0, 16.0, "A>B");
        self.dead_btn(VX, HY2, 74.0, 16.0, "RESET A");
        let v = self.view as usize;
        // viewport: OFF / SPEC (averaged) / FAST (the same spectrum falling quickly, for transients)
        if self.tab_group(212.0, HY2, 40.0, &["OFF"], if v == 0 { Some(0) } else { None }).is_some() {
            self.view = 0;
        }
        if self.tab_group(251.0, HY2, 44.0, &["SPEC"], if v == 1 { Some(0) } else { None }).is_some() {
            self.view = 1;
        }
        if self.tab_group(294.0, HY2, 45.0, &["FAST"], if v == 2 { Some(0) } else { None }).is_some() {
            self.view = 2;
        }
        for i in 0..3 {
            let l = ["x1", "x2", "x4"][i as usize];
            if self.btn(398.0 + i as f32 * 29.0, HY2, 30.0, 16.0, l, (os_i == i) as u8) {
                self.click_set(OS, i as f32);
            }
        }
        // op mode: two tabs. The first edits set 1 and reads SUM or MID (a preference: right-click the tab to flip it for now),
        // the second edits set 2 (SIDE)
        let ms = self.mid_side();
        let first = if ms { "MID" } else { "SUM" };
        let hv = self.hit(534.0, HY2, 50.0, 16.0);
        if hv && self.kit.rpress && self.menu.is_none() {
            self.env.params.mid_side.store(!ms, Ordering::Relaxed);
            self.kit.rpress = false;
        }
        if let Some(i) = self.tab_group(534.0, HY2, 100.0, &[first, "SIDE"], Some(ss)) {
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
        // readouts refresh ~8x/s
        if self.kit.now - self.rd_last >= 0.12 {
            self.rd_last = self.kit.now;
            self.rd_pk = self.opk_max;
        }
        self.menu_frame();
        // dynamics: the gain moves the audio thread reports, smoothed for display
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        self.io_disp += (io - self.io_disp) * 0.25;
        for i in 0..2 * NB {
            let v = self.env.shared.dyn_db[i].load(Ordering::Relaxed);
            self.dyn_disp[i] += (v - self.dyn_disp[i]) * 0.4;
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
                }
            }
            self.kit.act = 0;
        }
        self.kit.last_my = self.kit.my;

        let byp = self.sget(BYPASS) > 0.5;
        let os_i = (self.sget(OS) + 0.5).floor() as i32;

        self.header(ss, os_i, byp);

        // viewport
        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.draw_eq(VX, VY, VW, VH);
        self.set_dk(1.0);

        self.right_column(os_i);
        self.band_row();
        self.sidebar();
        self.resize_grip();
        self.menu_draw();
    }
}
