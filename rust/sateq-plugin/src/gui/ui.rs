//! SatEQ editor, first pass: header, spectrum + response viewport with draggable band nodes, the 7-band selector row, the
//! inspector for the selected band (filter, saturator, saturation stage) and the output column. Widgets (cells, buttons, drag
//! logic) come from `satcomp_ui::kit`. Not in this pass: dynamics, tilt, A/B, presets, About page, window resize.

use crate::params::{SatEqParams, SLOTS, TABLE};
use crate::Shared;
use nih_plug::prelude::*;
use satcomp_dsp::biquad::{eq_coef, mag_db, Coef};
use satcomp_dsp::shapers::SHAPER_NAMES;
use satcomp_ui::appearance::AppState;
use satcomp_ui::canvas::Canvas;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::spectrum::{freq_to_x, x_to_freq, Spectrum};
use sateq_dsp::NB;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;

// ---- layout (logical units)
const VX: f32 = 10.0;
const VY: f32 = 34.0;
const VW: f32 = 494.0;
const VH: f32 = 176.0;
const RX: f32 = 512.0;
const RW: f32 = 142.0;
const BAND_Y: f32 = 216.0;
const INS_Y: f32 = 242.0;
const CELL_H: f32 = 26.0;
const CELL_P: f32 = 30.0;

/// Drags owned by the page start here (slots below are vertical-drag cells).
const VIEW_ACT: i32 = 1000;
const ACT_NODE: i32 = 1100;

// ---- slots (see tools/gen_eparams.py)
const OS: usize = 1;
const OUT_GAIN: usize = 2;
const OUT_MIX: usize = 3;
const BYPASS: usize = 4;
const SET_GAIN: [usize; 2] = [5, 6];

/// First UI slot of band `b` of set `s`.
const fn bbase(s: usize, b: usize) -> usize {
    10 + (s * NB + b) * 16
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
const NORM: usize = 11;
const KEYQ: usize = 12;

const KIND_SHORT: [&str; 8] = ["HPF", "LPF", "L-SHF", "H-SHF", "BAND", "APF", "BPF", "NOTCH"];
const KIND_LONG: [&str; 8] = ["HIGHPASS", "LOWPASS", "LO-SHELF", "HI-SHELF", "BAND", "ALLPASS", "BANDPASS", "NOTCH"];
const STAGE_NAMES: [&str; 3] = ["DELTA-H", "DELTA", "RESID"];
const STAGE_TIPS: [[&str; 2]; 3] = [["delta, cut depth", "kept (harmonics)"], ["delta, shaper gain", "change kept"], ["band key shaped,", "harmonics added"]];

/// Whether the filter kind has a gain.
fn has_gain(kind: i32) -> bool {
    matches!(kind, 2..=4)
}

#[derive(Clone, Copy)]
enum MenuKind {
    Type(usize),
    Shape(usize),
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
        for s in 0..2 {
            for b in 0..NB {
                let o = bbase(s, b);
                sp(o + FREQ, 1, 0, 1.0);
                sp(o + Q, 1, 0, 0.01);
                sp(o + GAIN, 0, 0, 0.1);
                sp(o + DRIVE, 0, 0, 0.5);
                sp(o + BIAS, 0, 0, 1.0);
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
        }
    }

    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            // the egui clock restarts when the editor window is reopened: re-base every stored timestamp
            self.rd_last = now;
            self.hl_l_t = now;
            self.hl_r_t = now;
            self.spec.rebase(now);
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
        OUT_MIX => return format!("{:.0}%", v),
        _ => {}
    }
    if n >= 10 {
        return match (n - 10) % 16 {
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
            AMOUNT => format!("{:+.1}dB", v),
            NORM => format!("{:.0}%", v),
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

    fn kind_of(&self, s: usize, b: usize) -> i32 {
        (self.sget(bbase(s, b) + TYPE) + 0.5).floor() as i32
    }

    /// The filter of band `b` of set `s` as (coefficients, on, y-gain-applies), from the values the editor shows.
    fn filters(&self, s: usize) -> Vec<(Coef, bool, bool)> {
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed) as f64;
        (0..NB)
            .map(|b| {
                let o = bbase(s, b);
                let kind = self.kind_of(s, b);
                let c = eq_coef(kind as u8, (self.sget(o + FREQ) as f64).clamp(10.0, sr * 0.45), self.sget(o + GAIN) as f64, (self.sget(o + Q) as f64).clamp(0.1, 18.0), sr);
                (c, self.sget(o + ON) > 0.5, has_gain(kind))
            })
            .collect()
    }

    fn reset_band(&mut self, s: usize, b: usize) {
        let o = bbase(s, b);
        for f in 0..13 {
            let d = self.kit.meta[o + f].def;
            self.click_set(o + f, d);
        }
    }

    fn select(&mut self, s: usize, b: usize) {
        self.env.params.sel_set.store(s as i32, Ordering::Relaxed);
        self.env.params.sel_band.store(b as i32, Ordering::Relaxed);
    }

    // ------------------------------------------------------------------ viewport
    fn draw_spectrum(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        sh.spec_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        let now = self.kit.now;
        let sr = sh.sample_rate.load(Ordering::Relaxed);
        {
            let t = &sh.tap_out;
            self.s.spec.update(now, t.w.load(Ordering::Acquire), |i| t.get(i));
        }
        let n = (w - 2.0) as usize;
        let co = self.s.spec.columns(n, sr);
        let hh = |v: f32| (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 2.0)).floor();
        let solid = self.env.params.fft_solid.load(Ordering::Relaxed);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let mut prev: Option<f32> = None;
        for i in 0..n {
            let ho = hh(co[i]);
            self.setc(false);
            if solid && ho > 0.0 {
                self.cv.fill(x + 1.0 + i as f32, y + h - 1.0 - ho, 1.0, ho);
            } else if !solid {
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

    /// Spectrum, the two response curves (the edited set bright) and the draggable band nodes of the edited set.
    fn draw_eq(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.draw_spectrum(x, y, w, h);
        let (x0, pw) = (x + 1.0, w - 2.0);
        let (cy, span) = (y + (h * 0.5).floor(), h * 0.5 - 8.0);
        let gy = move |db: f32| cy - (db / 18.0).clamp(-1.0, 1.0) * span;
        // grid: 0 dB dotted, +-12 dB fainter
        self.setc(false);
        let mut xx = x0;
        while xx < x0 + pw {
            self.cv.fill(xx, cy, 2.0, 1.0);
            xx += 4.0;
        }
        let prev_dk = self.kit.dk;
        self.set_dk(prev_dk * 0.45);
        for db in [12.0f32, -12.0] {
            let mut xx = x0;
            while xx < x0 + pw {
                self.cv.fill(xx, gy(db), 1.0, 1.0);
                xx += 6.0;
            }
        }
        self.set_dk(prev_dk);
        let ss = self.sel_set();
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
            let g = if has_gain(self.kind_of(ss, b)) { gy(self.sget(o + GAIN)) } else { cy };
            pos[b] = (freq_to_x(self.sget(o + FREQ), x0, pw), g);
        }
        let hv = self.hit(x, y, w, h);
        let mut best: Option<usize> = None;
        let mut bd = 14.0f32 * 14.0;
        for b in 0..NB {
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
                }
                self.kit.press = false;
            }
        }
        if self.kit.act >= ACT_NODE && self.kit.act < ACT_NODE + NB as i32 && self.kit.down {
            let b = (self.kit.act - ACT_NODE) as usize;
            let o = bbase(ss, b);
            let f = x_to_freq(self.kit.mx, x0, pw);
            self.setv(o + FREQ, f);
            if has_gain(self.kind_of(ss, b)) {
                let g = ((cy - self.kit.my) / span * 18.0).clamp(-18.0, 18.0);
                self.setv(o + GAIN, g);
            }
        }
        for b in 0..NB {
            let on = self.sget(bbase(ss, b) + ON) > 0.5;
            let (px, py) = pos[b];
            let bw = 12.0;
            self.setc(false);
            if on {
                self.cv.fill(px.floor() - 6.0, py.floor() - 6.0, bw, bw);
                self.cv.setbg();
            } else {
                self.cv.setbg();
                self.cv.fill(px.floor() - 6.0, py.floor() - 6.0, bw, bw);
                self.setc(false);
                self.cv.boxr(px.floor() - 6.0, py.floor() - 6.0, bw, bw);
            }
            if b == sb {
                self.setc(true);
                self.cv.boxr(px.floor() - 8.0, py.floor() - 8.0, bw + 4.0, bw + 4.0);
                if on {
                    self.setc(false);
                    self.cv.setbg();
                } else {
                    self.setc(false);
                }
            }
            self.cv.set_font(1);
            self.cv.textc(px.floor() - 6.0, py.floor() - 4.0, bw, &format!("{}", b + 1));
        }
        self.setc(false);
        self.cv.set_font(1);
        let mut line = format!("{}", self.set_name(ss));
        if self.sget(bbase(ss, sb) + SAT_ON) > 0.5 {
            line = format!("{}  B{} {}", line, sb + 1, STAGE_NAMES[((self.sget(bbase(ss, sb) + STAGE) + 0.5).floor() as usize).min(2)]);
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
    /// `< NAME >` selector over a 0..max integer slot: arrows step, the middle (or a right-click) opens the list.
    fn selector(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str], kind: MenuKind) {
        let aw = 16.0;
        let cy = y + h * 0.5;
        let max = names.len() as i32 - 1;
        let hv = self.hit(x, y, w, h);
        let sel = (self.sget(n) + 0.5).floor() as i32;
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
        let sel = (self.sget(n) + 0.5).floor().clamp(0.0, max as f32) as usize;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(2);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, &names[sel].to_uppercase());
    }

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

    // ------------------------------------------------------------------ band row and inspector
    fn band_row(&mut self, y: f32) {
        let ss = self.sel_set();
        let sb = self.sel_band();
        let bw = (VW - 6.0 * 3.0) / NB as f32;
        for b in 0..NB {
            let x = VX + (bw + 3.0) * b as f32;
            let o = bbase(ss, b);
            let on = self.sget(o + ON) > 0.5;
            // number = on / off
            if self.btn(x, y, 18.0, 16.0, &format!("{}", b + 1), on as u8) {
                self.click_set(o + ON, if on { 0.0 } else { 1.0 });
            }
            // label = selector for the inspector (lit white while selected)
            let label = KIND_SHORT[(self.kind_of(ss, b)).clamp(0, 7) as usize];
            let sat = self.sget(o + SAT_ON) > 0.5;
            let lit = (b == sb) as u8;
            if self.btn(x + 20.0, y, bw - 20.0, 16.0, label, lit) {
                self.select(ss, b);
                if self.dbl(150 + b as i32) {
                    self.reset_band(ss, b);
                }
            }
            if sat {
                // a small mark in the label's top-right corner: the saturator is in this band
                if b == sb {
                    self.cv.setbg();
                } else {
                    self.setc(false);
                }
                self.cv.fill(x + bw - 4.0, y + 2.0, 2.0, 2.0);
                self.setc(false);
            }
        }
    }

    fn inspector(&mut self, y0: f32) {
        let (ss, sb) = (self.sel_set(), self.sel_band());
        let o = bbase(ss, sb);
        let on = self.sget(o + ON) > 0.5;
        let byp = self.sget(BYPASS) > 0.5;
        self.set_dk(if byp || !on { 0.5 } else { 1.0 });
        let kind = self.kind_of(ss, sb);
        let sat0 = self.sget(o + SAT_ON) > 0.5;
        // row 1: filter
        self.selector(o + TYPE, VX, y0, 112.0, CELL_H, &KIND_LONG, MenuKind::Type(o + TYPE));
        self.cell(o + FREQ, VX + 116.0, y0, 96.0, CELL_H, "HZ");
        self.cell(o + Q, VX + 216.0, y0, 96.0, CELL_H, "Q");
        self.set_dk(if byp || !on || !sat0 { 0.5 } else { 1.0 });
        self.cell(o + KEYQ, VX + 416.0, y0, 78.0, CELL_H, "SAT Q");
        self.set_dk(if byp || !on { 0.5 } else { 1.0 });
        if has_gain(kind) {
            self.cell(o + GAIN, VX + 316.0, y0, 96.0, CELL_H, "GAIN");
        } else {
            self.setc(false);
            self.cv.boxr(VX + 316.0, y0, 96.0, CELL_H);
            self.cv.set_font(1);
            self.cv.text(VX + 319.0, y0 + 3.0, "GAIN");
            self.cv.set_font(2);
            self.cv.textc(VX + 316.0, y0 + (CELL_H * 0.4 + 1.0).floor(), 96.0, "---");
        }
        // row 2: saturator
        let y1 = y0 + CELL_P;
        let sat = self.sget(o + SAT_ON) > 0.5;
        if self.btn(VX, y1, 44.0, CELL_H, "SAT", sat as u8) {
            self.click_set(o + SAT_ON, if sat { 0.0 } else { 1.0 });
        }
        self.set_dk(if byp || !on || !sat { 0.5 } else { 1.0 });
        self.selector(o + SHAPE, VX + 48.0, y1, 92.0, CELL_H, &SHAPER_NAMES[..14], MenuKind::Shape(o + SHAPE));
        self.cell(o + DRIVE, VX + 144.0, y1, 80.0, CELL_H, "DRIVE");
        self.cell(o + BIAS, VX + 228.0, y1, 80.0, CELL_H, "BIAS");
        self.cell(o + AMOUNT, VX + 312.0, y1, 90.0, CELL_H, "AMOUNT");
        self.cell(o + NORM, VX + 406.0, y1, 88.0, CELL_H, "LEVEL");
        // row 3: stage
        let y2 = y1 + CELL_P;
        let stage = (self.sget(o + STAGE) + 0.5).floor() as usize;
        self.cv.set_font(1);
        self.setc(false);
        self.cv.text(VX, y2 + 4.0, "STAGE");
        let bw = (VW - 52.0 - 3.0 * 2.0) / 3.0;
        for i in 0..3 {
            let x = VX + 52.0 + (bw + 3.0) * i as f32;
            if self.btn(x, y2, bw, 16.0, STAGE_NAMES[i], (stage == i) as u8) {
                self.click_set(o + STAGE, i as f32);
            }
        }
        self.set_dk(1.0);
    }

    fn out_column(&mut self, y0: f32) {
        let ss = self.sel_set();
        let byp = self.sget(BYPASS) > 0.5;
        self.set_dk(if byp { 0.5 } else { 1.0 });
        let lbl = if ss == 0 { if self.mid_side() { "MID GAIN" } else { "SUM GAIN" } } else { "SIDE GAIN" };
        self.cell(SET_GAIN[ss], RX, y0, RW, CELL_H, lbl);
        self.cell(OUT_MIX, RX, y0 + CELL_P, RW, CELL_H, "OUT MIX");
        self.cell_o(OUT_GAIN, RX, y0 + 2.0 * CELL_P, RW, CELL_H, "OUT GAIN");
        self.set_dk(1.0);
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
                }
            }
            self.kit.act = 0;
        }
        self.kit.last_my = self.kit.my;

        let byp = self.sget(BYPASS) > 0.5;

        // ---------- header
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = version_short();
        let over = self.hit(31.0, 6.0, 110.0, 20.0);
        self.cv.header_title(34.0, 16.0, 20.0, "SATEQ", &ver, 110.0, over);
        self.setc(false);
        // edited set + the pair
        for s in 0..2 {
            let x = 150.0 + 48.0 * s as f32;
            let name = self.set_name(s);
            let any = (0..NB).any(|b| self.sget(bbase(s, b) + ON) > 0.5);
            if self.btn(x, 8.0, 46.0, 16.0, name, (ss == s) as u8) {
                let b = self.sel_band();
                self.select(s, b);
            }
            if any && ss != s {
                self.setc(false);
                self.cv.fill(x + 40.0, y_mark(), 3.0, 3.0);
            }
        }
        let ms = self.mid_side();
        if self.btn(250.0, 8.0, 74.0, 16.0, if ms { "MID+SIDE" } else { "SUM+SIDE" }, ms as u8) {
            self.env.params.mid_side.store(!ms, Ordering::Relaxed);
        }
        // oversampling
        let os_i = (self.sget(OS) + 0.5).floor() as i32;
        for i in 0..3 {
            let l = ["x1", "x2", "x4"][i as usize];
            if self.btn(334.0 + i as f32 * 28.0, 8.0, 26.0, 16.0, l, (os_i == i) as u8) {
                self.click_set(OS, i as f32);
            }
        }
        if self.btn(424.0, 8.0, 56.0, 16.0, "BYPASS", byp as u8) {
            self.click_set(BYPASS, if byp { 0.0 } else { 1.0 });
        }
        self.out_meter(RX, 8.0, RW, 16.0);

        // ---------- viewport and the right column beside it
        self.set_dk(if byp { 0.5 } else { 1.0 });
        self.draw_eq(VX, VY, VW, VH);
        self.set_dk(1.0);
        self.cv.set_font(1);
        self.setc(false);
        let pk = if self.rd_pk > 0.00001 { format!("{:+05.1}dB", 8.6858896 * self.rd_pk.ln()) } else { "-----dB".into() };
        self.setc(self.rd_pk > 0.9999);
        self.cv.text(RX, VY, "PK");
        self.cv.textr(RX, VY, RW, &pk);
        self.setc(false);
        let lat = [0, 24, 28][(os_i.clamp(0, 2)) as usize];
        self.cv.text(RX, VY + 12.0, "LATENCY");
        self.cv.textr(RX, VY + 12.0, RW, &format!("{lat} smp"));
        // what the stage does (two short lines), then the viewport hints
        let stage_sel = (self.sget(bbase(ss, self.sel_band()) + STAGE) + 0.5).floor().clamp(0.0, 2.0) as usize;
        self.cv.text(RX, VY + 30.0, "STAGE");
        for (i, l) in STAGE_TIPS[stage_sel].iter().enumerate() {
            self.cv.textr(RX, VY + 42.0 + 12.0 * i as f32, RW, l);
        }
        for (i, l) in ["drag node: freq, gain", "wheel on node: Q", "dbl-click: reset band"].iter().enumerate() {
            self.cv.dk = 0.55;
            self.setc(false);
            self.cv.text(RX, VY + 76.0 + 12.0 * i as f32, l);
        }
        self.cv.dk = 1.0;

        // ---------- band row, inspector, output column
        self.set_dk(1.0);
        self.band_row(BAND_Y);
        self.inspector(INS_Y);
        self.out_column(INS_Y);
        self.menu_draw();
    }
}

fn y_mark() -> f32 {
    10.0
}
