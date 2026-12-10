//! Immediate-mode widget kit: the interaction state (`Kit`) and the widgets (`Widgets`), port of the JSFX `@gfx` helpers.
//!
//! Parameters are addressed by slot number `n` (the JSFX slider number): the host plug-in maps a slot to a nih-plug
//! `ParamPtr` and formats its value; this kit does the dragging, snapping, double-click reset, wheel and drawing.
//! A plug-in implements `Widgets` for its per-frame GUI type, which must `Deref` to its own state that in turn derefs to
//! `Kit` (so widget code and page code both read `self.mx`, `self.press`, ...).

use crate::canvas::Canvas;
use crate::help::{Help, HelpKey};
use nih_plug::prelude::{GuiContext, ParamPtr};

/// Bipolar-log taper: `|v|` in 0..max -> 0..1, fine near zero (the knee sits at 1 % of max), coarse towards the ends.
fn bipolar_fwd(a: f32, max: f32) -> f32 {
    let c = max * 0.01;
    (1.0 + a / c).ln() / (1.0 + max / c).ln()
}

fn bipolar_inv(u: f32, max: f32) -> f32 {
    let c = max * 0.01;
    c * ((u * (1.0 + max / c).ln()).exp() - 1.0)
}

/// Value range and drag behaviour of one parameter slot.
#[derive(Clone, Copy, Default)]
pub struct Meta {
    pub min: f32,
    pub max: f32,
    pub def: f32,
    /// 0 linear, 1 log, 2 sqrt, 3 bipolar log (symmetric around 0, the centre of travel; `min` = -`max`)
    pub mode: u8,
    /// bit 0: snap to min near the start of travel, bit 1: snap to max near the end
    pub snap: u8,
    pub step: f32,
}

/// Interaction state shared by all widgets.
pub struct Kit {
    pub meta: Vec<Meta>,
    pub touched: Vec<bool>,
    /// per slot: the value the editor last asked for and when (kit time); NaN = none. While it is fresh the editor shows it instead
    /// of the parameter: a host applies a UI write only inside a later audio callback (nih-plug does not set the value locally
    /// while audio runs), a delay of one or more host blocks, up to ~100 ms with PulseAudio, and a slider that only moves when the
    /// host's answer arrives lags behind the mouse. The third field is `audio` at the time of the write.
    pub pend: Vec<(f32, f64, usize)>,
    /// A counter that only moves while the host runs audio blocks (the plug-in's meter ring head, or a block count), set by
    /// the plug-in once per frame; None = unknown (a pending value then expires on the clock alone). While the host does not
    /// call the plug-in (REAPER's FX bypass, a stopped device), nih-plug holds a UI write until the next block: without this,
    /// the cell would fall back to the stale parameter after `PENDING_S` and jump to the written value when bypass lifts.
    pub audio: Option<usize>,
    /// the widget being dragged: 1..99 = slot number (vertical drag), >= 100 = viewport drags owned by the page
    pub act: i32,
    pub act_t: f32,
    pub last_my: f32,
    pub last_clk_n: i32,
    pub last_clk_t: f64,
    pub last_down: bool,
    pub last_rdown: bool,
    pub wacc: f32,
    // per-frame input (logical units)
    pub mx: f32,
    pub my: f32,
    pub down: bool,
    pub press: bool,
    pub rpress: bool,
    /// a widget's area (any help target) is under the pointer this frame: a right-click elsewhere is on the bare panel
    pub over: bool,
    pub wheel: i32,
    pub shift: bool,
    pub now: f64,
    /// 1 = normal, 0.5 = dimmed (modules dimmed while bypassed)
    pub dk: f32,
    /// help mode (the `?` button): widgets report what is under the pointer in `help_hit`
    pub help_on: bool,
    /// per slot: the live modulated value (NaN = not modulated). A modulated cell draws its value bar in the accent colour with
    /// a UI-colour mark at the live value (SatFilt's modulators; the other plug-ins never set it)
    pub modv: Vec<f32>,
    /// the help target under the pointer this frame (cleared by `set_input`; the last widget drawn there wins)
    pub help_hit: Option<HelpKey>,
    /// typed keys this frame (`read_keys`), for the on-screen keyboard; whoever reads them takes them (`take`).
    pub keys: Vec<KeyIn>,
}

/// A typed key: a character, or one of the editing keys the on-screen keyboard knows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyIn {
    Char(char),
    Back,
    Enter,
    Esc,
}

/// The keys typed since the last frame (characters, pasted text, Backspace / Enter / Escape presses). In REAPER the plug-in
/// gets keys only with "Send all keyboard input to plug-in" on in the FX window's menu; otherwise the host keeps them.
pub fn read_keys(ctx: &nih_plug_egui::egui::Context) -> Vec<KeyIn> {
    use nih_plug_egui::egui::{Event, Key};
    ctx.input(|i| {
        let mut v = Vec::new();
        for e in &i.events {
            match e {
                Event::Text(t) => v.extend(t.chars().filter(|c| !c.is_control()).map(KeyIn::Char)),
                Event::Key { key, pressed: true, .. } => match key {
                    Key::Backspace => v.push(KeyIn::Back),
                    Key::Enter => v.push(KeyIn::Enter),
                    Key::Escape => v.push(KeyIn::Esc),
                    _ => {}
                },
                _ => {}
            }
        }
        v
    })
}

/// how long a written value is shown in place of the parameter (the host answers within a few blocks; this covers PulseAudio's
/// 100 ms plus a slow frame, and is short enough that an automation move right after is not hidden for long)
const PENDING_S: f64 = 0.6;

/// how far `audio` must move past a write before the pending value may expire (counts of the ring's 2 ms buckets: 40 ms of
/// audio, several host blocks at any usual size, so the held write has been applied)
const PENDING_AUDIO: usize = 20;

impl Kit {
    /// The value the editor wrote to slot `n` within the last `PENDING_S` seconds, if any; held past that while the host
    /// has not run audio since the write (see `audio`).
    pub fn pending(&self, n: usize) -> Option<f32> {
        let (v, t, a) = *self.pend.get(n)?;
        if !v.is_finite() {
            return None;
        }
        // (a clock that went backwards, the editor was reopened, counts as expired)
        if self.now >= t && self.now - t < PENDING_S {
            return Some(v);
        }
        match self.audio {
            // audio stalled since the write (or the counter restarted below it: expire)
            Some(now_a) if now_a >= a && now_a - a < PENDING_AUDIO && self.now >= t => Some(v),
            _ => None,
        }
    }

    /// Whether any slot has a fresh written value (the viewports then take their snapshot from a parameter set that includes it).
    pub fn any_pending(&self) -> bool {
        (0..self.pend.len()).any(|n| self.pending(n).is_some())
    }

    pub fn new(slots: usize) -> Self {
        Self {
            meta: vec![Meta::default(); slots],
            touched: vec![false; slots],
            pend: vec![(f32::NAN, 0.0, 0); slots],
            audio: None,
            act: 0,
            act_t: 0.0,
            last_my: 0.0,
            last_clk_n: 0,
            last_clk_t: 0.0,
            last_down: false,
            last_rdown: false,
            wacc: 0.0,
            mx: -1000.0,
            my: -1000.0,
            down: false,
            press: false,
            rpress: false,
            over: false,
            wheel: 0,
            shift: false,
            now: 0.0,
            dk: 1.0,
            help_on: false,
            help_hit: None,
            keys: Vec::new(),
            modv: vec![f32::NAN; slots],
        }
    }

    /// Per-frame input snapshot (positions in logical canvas units). Computes press edges like the JSFX.
    /// Returns true when the clock went backwards (the egui clock restarts from 0 whenever the editor window is reopened
    /// while the state lives on): the owner must then re-base its own stored timestamps to `now`.
    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) -> bool {
        self.mx = mx;
        self.my = my;
        self.down = down;
        self.press = down && !self.last_down;
        self.last_down = down;
        self.rpress = rdown && !self.last_rdown;
        self.last_rdown = rdown;
        self.shift = shift;
        self.help_hit = None;
        self.over = false;
        let restarted = now < self.now;
        if restarted {
            self.last_clk_t = now;
        }
        self.now = now;
        // notch the scroll: a mouse wheel reports big steps, a trackpad many small ones
        self.wacc += scroll;
        self.wheel = 0;
        if self.wacc.abs() >= 10.0 {
            self.wheel = if self.wacc > 0.0 { 1 } else { -1 };
            self.wacc = 0.0;
        }
        restarted
    }
}

/// Widgets over `Kit`. `'c` is the canvas lifetime of the implementing GUI type.
pub trait Widgets<'c> {
    fn kit(&mut self) -> &mut Kit;
    fn kit_ref(&self) -> &Kit;
    fn cv(&mut self) -> &mut Canvas<'c>;
    /// the parameter behind slot `n`
    fn param_ptr(&self, n: usize) -> Option<ParamPtr>;
    fn host(&self) -> &dyn GuiContext;
    /// widgets draw but must not write parameters (theme editor preview page)
    fn masked(&self) -> bool {
        false
    }
    /// display text of a slot's value
    fn fmt(&self, n: usize, v: f32) -> String;

    // ------------------------------------------------------------------ params (slot-number addressing)
    fn sget(&self, n: usize) -> f32 {
        if let Some(v) = self.kit_ref().pending(n) {
            return v;
        }
        match self.param_ptr(n) {
            Some(p) => {
                let m = self.kit_ref().meta[n];
                m.min + (m.max - m.min) * unsafe { p.unmodulated_normalized_value() }
            }
            None => 0.0,
        }
    }

    fn sset(&mut self, n: usize, v: f32) {
        if self.masked() {
            return; // dummy widgets never write parameters
        }
        if let Some(p) = self.param_ptr(n) {
            let m = self.kit().meta[n];
            let norm = ((v - m.min) / (m.max - m.min)).clamp(0.0, 1.0);
            let first = !self.kit().touched[n];
            let now = self.kit().now;
            let a = self.kit().audio.unwrap_or(0);
            self.kit().pend[n] = (v.clamp(m.min, m.max), now, a);
            unsafe {
                if first {
                    self.host().raw_begin_set_parameter(p);
                    self.kit().touched[n] = true;
                }
                self.host().raw_set_parameter_normalized(p, norm);
            }
        }
    }

    fn end_touch(&mut self, n: usize) {
        if self.masked() {
            return;
        }
        if n < self.kit().touched.len() && self.kit().touched[n] {
            if let Some(p) = self.param_ptr(n) {
                unsafe { self.host().raw_end_set_parameter(p) };
            }
            self.kit().touched[n] = false;
        }
    }

    /// set + release in one go (a click, not a drag)
    fn click_set(&mut self, n: usize, v: f32) {
        self.sset(n, v);
        self.end_touch(n);
    }

    fn setv(&mut self, n: usize, mut v: f32) {
        let m = self.kit().meta[n];
        if m.step > 0.0 {
            v = (v / m.step + 0.5).floor() * m.step;
        }
        v = v.clamp(m.min, m.max);
        if v != self.sget(n) {
            self.sset(n, v);
        }
    }

    fn n2t(&self, n: usize, v: f32) -> f32 {
        let m = self.kit_ref().meta[n];
        let t = match m.mode {
            1 => (v.max(m.min) / m.min).ln() / (m.max / m.min).ln(),
            2 => ((v - m.min).max(0.0) / (m.max - m.min)).sqrt(),
            3 => 0.5 + 0.5 * v.signum() * bipolar_fwd(v.abs(), m.max),
            _ => (v - m.min) / (m.max - m.min),
        };
        t.clamp(0.0, 1.0)
    }

    fn t2n(&self, n: usize, mut t: f32) -> f32 {
        let m = self.kit_ref().meta[n];
        if m.snap & 1 != 0 && t < 0.03 {
            t = 0.0;
        }
        if m.snap & 2 != 0 && t > 0.97 {
            t = 1.0;
        }
        let mut v = match m.mode {
            1 => m.min * (t * (m.max / m.min).ln()).exp(),
            2 => m.min + (m.max - m.min) * t * t,
            // a small dead zone at the centre of travel lands exactly on 0
            3 => {
                let u = (t - 0.5) * 2.0;
                if u.abs() < 0.01 { 0.0 } else { u.signum() * bipolar_inv(u.abs(), m.max) }
            }
            _ => m.min + (m.max - m.min) * t,
        };
        if m.step > 0.0 {
            v = (v / m.step + 0.5).floor() * m.step;
        }
        v.clamp(m.min, m.max)
    }

    fn commit(&mut self, n: usize, t: f32) {
        let v = self.t2n(n, t);
        if v != self.sget(n) {
            self.sset(n, v);
        }
    }

    fn hit(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let k = self.kit_ref();
        k.mx >= x && k.mx < x + w && k.my >= y && k.my < y + h
    }

    /// Help mode: report parameter slot `n` as the help target when the pointer is over (x, y, w, h).
    fn help_slot(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        if self.hit(x, y, w, h) {
            self.kit().over = true;
        }
        if self.kit_ref().help_on && self.hit(x, y, w, h) {
            self.kit().help_hit = Some(HelpKey::Slot(n));
        }
    }

    /// Help mode: report the named widget `id` (a button label, or an id the page gives an area) when the pointer is over it.
    fn help_id(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32) {
        if self.hit(x, y, w, h) {
            self.kit().over = true;
        }
        if self.kit_ref().help_on && !id.is_empty() && self.hit(x, y, w, h) {
            self.kit().help_hit = Some(HelpKey::Id(id.to_string()));
        }
    }

    /// A right-click this frame on the bare panel: no widget's area under the pointer (call at the end of the frame, after
    /// every widget has drawn).
    fn bg_rpress(&self) -> bool {
        self.kit_ref().rpress && !self.kit_ref().over
    }

    /// The help mode toggle (`?` in the preset field): lit while help is on.
    fn help_btn(&mut self, x: f32, y: f32, s: f32) {
        let on = self.kit_ref().help_on;
        if self.btn(x, y, s, s, "?", on as u8) {
            self.kit().help_on = !on;
        }
    }

    /// End of frame: the bubble for whatever the pointer is over (`copy` maps the target to its text) on a `cw` x `ch` canvas,
    /// while help mode is on and nothing else owns the pointer (`busy`: an open menu, a resize, the theme editor; a drag counts
    /// on its own).
    fn help_overlay(&mut self, busy: bool, cw: f32, ch: f32, copy: fn(&HelpKey) -> Option<Help>) {
        let k = self.kit_ref();
        if !k.help_on || busy || k.act != 0 {
            return;
        }
        let Some(help) = k.help_hit.as_ref().and_then(copy) else { return };
        let (mx, my) = (k.mx, k.my);
        self.cv().help_bubble(mx, my, &help, cw, ch);
    }

    fn dbl(&mut self, id: i32) -> bool {
        let k = self.kit();
        let r = k.last_clk_n == id && k.now - k.last_clk_t < 0.35;
        k.last_clk_n = if r { 0 } else { id };
        k.last_clk_t = k.now;
        r
    }

    fn begin_drag(&mut self, n: usize) {
        let dbl = {
            let k = self.kit();
            k.last_clk_n == n as i32 && k.now - k.last_clk_t < 0.35
        };
        if dbl {
            let d = self.kit().meta[n].def;
            self.click_set(n, d);
            let k = self.kit();
            k.act = 0;
            k.last_clk_n = 0;
        } else {
            let t = {
                let v = self.sget(n);
                self.n2t(n, v)
            };
            let k = self.kit();
            k.act = n as i32;
            k.act_t = t;
            k.last_my = k.my;
            k.last_clk_n = n as i32;
            k.last_clk_t = k.now;
        }
    }

    fn wheel_adj(&mut self, n: usize) {
        let (wheel, shift) = {
            let k = self.kit();
            (k.wheel, k.shift)
        };
        let cur = {
            let v = self.sget(n);
            self.n2t(n, v)
        };
        let t = cur + if wheel > 0 { 1.0 } else { -1.0 } * if shift { 0.005 } else { 0.03 };
        self.commit(n, t.clamp(0.0, 1.0));
        self.end_touch(n);
    }

    /// colour select: UI colour, or accent when `red`; honours the dim factor
    fn setc(&mut self, red: bool) {
        let dk = self.kit().dk;
        let cv = self.cv();
        cv.dk = dk;
        cv.setc(red);
    }

    fn set_dk(&mut self, d: f32) {
        self.kit().dk = d;
        self.cv().dk = d;
    }

    // ------------------------------------------------------------------ family output-stage style (UI sweep 06)
    /// The output-stage MIX look: a faint bar behind the cell, its width the share (SatVerb's MIX). Draw before the cell.
    /// Only for a module's output MIX (SAT MIX, EQ MIX, the plug-in's MIX); a module's output gain is `cell_o` instead.
    fn mix_fill(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        let keep = self.kit().dk;
        self.set_dk(keep * 0.26);
        self.setc(false);
        let t = self.n2t(n, self.sget(n));
        self.cv().fill(x, y, (t * w).round().max(1.0), h);
        self.set_dk(keep);
    }

    /// `cell` with the output-stage MIX fill behind it.
    fn cell_mix(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        self.mix_fill(n, x, y, w, h);
        self.cell(n, x, y, w, h, lbl);
    }

    /// `cell1` with the output-stage MIX fill behind it.
    fn cell1_mix(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        self.mix_fill(n, x, y, w, h);
        self.cell1(n, x, y, w, h, lbl);
    }

    /// A cell with nothing to set (fewer controls than the grid has cells): a dim outline, no cross (SatVerb's empty cell).
    fn blank_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let keep = self.kit().dk;
        self.set_dk(keep * 0.35);
        self.setc(false);
        self.cv().boxr(x, y, w, h);
        self.set_dk(keep);
    }

    // ------------------------------------------------------------------ widgets
    fn cell(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.kit().press && self.kit().act == 0 {
            self.begin_drag(n);
        }
        if hv && self.kit().wheel != 0 {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let isact = self.kit().act == n as i32;
        self.setc(isact);
        let s = self.fmt(n, v);
        let cv = self.cv();
        cv.boxr(x, y, w, h);
        cv.set_font(1);
        cv.text(x + 3.0, y + 3.0, lbl);
        cv.set_font(2);
        cv.textc_n(x, y + (h * 0.4 + 1.0).floor(), w, &s);
        self.value_bar(n, x + 2.0, y + h - 4.0, w - 4.0, 2.0, t, isact);
    }

    /// A cell's value bar: the plain fill, or, while the slot is modulated (`Kit::modv`), the fill in the accent colour and a
    /// UI-colour mark at the live value.
    fn value_bar(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, t: f32, isact: bool) {
        let mv = self.kit_ref().modv.get(n).copied().unwrap_or(f32::NAN);
        if mv.is_nan() {
            self.cv().fill(x, y, ((t * w).floor()).max(1.0), h);
            return;
        }
        let tm = self.n2t(n, mv);
        self.setc(true);
        self.cv().fill(x, y, ((t * w).floor()).max(1.0), h);
        self.setc(false);
        let mx = x + (tm * (w - 2.0)).floor();
        self.cv().fill(mx, y - 2.0, 2.0, h + 3.0);
        self.setc(isact);
    }

    /// inverted cell (lit block) for the gain-stage cells
    fn cell_o(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.kit().press && self.kit().act == 0 {
            self.begin_drag(n);
        }
        if hv && self.kit().wheel != 0 {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let isact = self.kit().act == n as i32;
        self.setc(isact);
        let s = self.fmt(n, v);
        {
            let cv = self.cv();
            cv.fill(x, y, w, h);
            cv.setbg();
            cv.set_font(1);
            cv.text(x + 3.0, y + 3.0, lbl);
            cv.set_font(2);
            cv.textc_n(x, y + (h * 0.4 + 1.0).floor(), w, &s);
            cv.fill(x + 2.0, y + h - 4.0, ((t * (w - 4.0)).floor()).max(1.0), 2.0);
        }
        self.setc(false);
    }

    /// one param in a single short row (label left, value right, value bar on the bottom edge)
    fn cell1(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.kit().press && self.kit().act == 0 {
            self.begin_drag(n);
        }
        if hv && self.kit().wheel != 0 {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let isact = self.kit().act == n as i32;
        self.setc(isact);
        let s = self.fmt(n, v);
        let cv = self.cv();
        cv.boxr(x, y, w, h);
        cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        cv.text(x + 3.0, ty, lbl);
        cv.textr_n(x, ty, w - 3.0, &s);
        self.value_bar(n, x + 2.0, y + h - 3.0, w - 4.0, 1.0, t, isact);
        self.setc(false);
    }

    /// two stacked params in one cell (label left, value right)
    fn cell2(&mut self, na: usize, nb: usize, x: f32, y: f32, w: f32, h: f32, la: &str, lb: &str) {
        let hh = (h * 0.5).floor();
        self.help_slot(na, x, y, w, hh);
        self.help_slot(nb, x, y + hh, w, h - hh);
        let ha = self.hit(x, y, w, hh);
        let hb = self.hit(x, y + hh, w, h - hh);
        if ha && self.kit().press && self.kit().act == 0 {
            self.begin_drag(na);
        }
        if hb && self.kit().press && self.kit().act == 0 {
            self.begin_drag(nb);
        }
        if ha && self.kit().wheel != 0 {
            self.wheel_adj(na);
        }
        if hb && self.kit().wheel != 0 {
            self.wheel_adj(nb);
        }
        let act = self.kit().act;
        self.setc(act == na as i32 || act == nb as i32);
        self.cv().boxr(x, y, w, h);
        self.setc(false);
        self.cv().fill(x, y + hh, w, 1.0);
        self.cv().set_font(1);
        self.setc(act == na as i32);
        let va = self.sget(na);
        let s = self.fmt(na, va);
        let ta = self.n2t(na, va);
        {
            let cv = self.cv();
            cv.text(x + 3.0, y + 3.0, la);
            cv.textr_n(x, y + 3.0, w - 3.0, &s);
            cv.fill(x + 2.0, y + hh - 3.0, ((ta * (w - 4.0)).floor()).max(1.0), 1.0);
        }
        self.setc(act == nb as i32);
        let vb = self.sget(nb);
        let s = self.fmt(nb, vb);
        let tb = self.n2t(nb, vb);
        {
            let cv = self.cv();
            cv.text(x + 3.0, y + hh + 3.0, lb);
            cv.textr_n(x, y + hh + 3.0, w - 3.0, &s);
            cv.fill(x + 2.0, y + h - 4.0, ((tb * (w - 4.0)).floor()).max(1.0), 2.0);
        }
        self.setc(false);
    }

    /// lit: 0 off, 1 white, 2 red. A lit button is a toggle: under the pointer it swaps colour (the click turns it off).
    fn btn(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8) -> bool {
        self.btn_x(x, y, w, h, s, lit, true)
    }

    /// A button of a choice group (tabs, mode buttons): lit = the current choice, so clicking it again changes nothing and the
    /// hover does not recolour it. The others fill under the pointer like any button.
    fn btn_sel(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8) -> bool {
        self.btn_x(x, y, w, h, s, lit, false)
    }

    /// `toggle`: whether a click on a lit button does something (then the hover shows it).
    fn btn_x(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8, toggle: bool) -> bool {
        self.help_id(s, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let clicked = hv && self.kit().press && self.kit().act == 0;
        if lit > 0 || hv {
            // an off button fills with the UI colour under the pointer; a lit toggle is already that colour, so under the pointer
            // it swaps to the accent (and a red one to the UI colour): the hover only shows where a click would do something
            self.setc((lit > 1) != (toggle && lit > 0 && hv));
            self.cv().fill(x, y, w, h);
            self.cv().setbg();
        } else {
            self.setc(false);
            self.cv().boxr(x, y, w, h);
        }
        let cv = self.cv();
        cv.set_font(1);
        cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, s);
        self.setc(false);
        clicked
    }

    /// Colour for what is drawn over a `btn` rectangle by hand (an icon on an empty-labelled button): the background colour
    /// while the pointer fills it, else the UI colour.
    fn over_btn(&mut self, x: f32, y: f32, w: f32, h: f32, lit: bool) {
        if lit || self.hit(x, y, w, h) {
            self.cv().setbg();
        } else {
            self.setc(false);
        }
    }

    /// 12x12 close cross (draw view corner); bright on hover.
    fn close_glyph(&mut self, x: f32, y: f32, hover: bool) {
        let prev = self.kit().dk;
        self.set_dk(prev * if hover { 1.0 } else { 0.6 });
        self.setc(false);
        self.cv().line(x + 1.0, y + 1.0, x + 10.0, y + 10.0);
        self.cv().line(x + 10.0, y + 1.0, x + 1.0, y + 10.0);
        self.set_dk(prev);
    }

    /// 12x12 symmetry glyph: an odd S-curve through a centre dot (the curve is mirrored through the origin).
    fn sym_glyph(&mut self, x: f32, y: f32, on: bool, hover: bool) {
        let prev = self.kit().dk;
        self.set_dk(prev * if on || hover { 1.0 } else { 0.6 });
        self.setc(on);
        let pts = [(0.0, 10.0), (3.0, 10.0), (5.0, 8.0), (6.0, 5.0), (7.0, 2.0), (9.0, 0.0), (12.0, 0.0)];
        for w in pts.windows(2) {
            self.cv().line(x + w[0].0, y + w[0].1, x + w[1].0, y + w[1].1);
        }
        self.cv().fill(x + 5.0, y + 5.0, 2.0, 2.0);
        self.set_dk(prev);
        self.setc(false);
    }

    /// 12x12 even glyph: a U-shaped curve with a dashed centre line (the curve is mirrored across the Y axis).
    fn even_glyph(&mut self, x: f32, y: f32, on: bool, hover: bool) {
        let prev = self.kit().dk;
        self.set_dk(prev * if on || hover { 1.0 } else { 0.6 });
        self.setc(on);
        let pts = [(0.0, 1.0), (2.0, 6.0), (4.0, 9.0), (6.0, 10.0), (8.0, 9.0), (10.0, 6.0), (12.0, 1.0)];
        for w in pts.windows(2) {
            self.cv().line(x + w[0].0, y + w[0].1, x + w[1].0, y + w[1].1);
        }
        for k in [0.0, 4.0, 8.0] {
            self.cv().fill(x + 6.0, y + k, 1.0, 2.0);
        }
        self.set_dk(prev);
        self.setc(false);
    }

    /// module-active square: filled = active, outline = untouched; byp = outlined with an X
    fn sqind(&mut self, x: f32, y: f32, s: f32, on: bool, lit: bool, byp: bool) {
        if lit {
            self.cv().setbg();
        } else {
            self.setc(false);
        }
        {
            let cv = self.cv();
            if byp {
                cv.boxr(x, y, s, s);
                cv.line(x, y, x + s - 1.0, y + s - 1.0);
                cv.line(x + s - 1.0, y, x, y + s - 1.0);
            } else if on {
                cv.fill(x, y, s, s);
            } else {
                cv.boxr(x, y, s, s);
            }
        }
        self.setc(false);
    }

    /// click toggle of a 0/1 slot over a small square
    fn sq_tog(&mut self, n: usize, x: f32, y: f32, s: f32) {
        if self.hit(x - 3.0, y - 3.0, s + 6.0, s + 6.0) && self.kit().press && self.kit().act == 0 {
            let v = if self.sget(n) > 0.5 { 0.0 } else { 1.0 };
            self.click_set(n, v);
            self.kit().press = false;
        }
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;

    #[test]
    fn a_written_value_is_shown_until_it_expires_and_a_new_clock_expires_it() {
        let mut k = Kit::new(4);
        k.now = 10.0;
        assert_eq!(k.pending(1), None);
        k.pend[1] = (3.5, 10.0, 0);
        assert_eq!(k.pending(1), Some(3.5));
        k.now = 10.5;
        assert_eq!(k.pending(1), Some(3.5), "still fresh");
        k.now = 10.7;
        assert_eq!(k.pending(1), None, "expired: the parameter shows again");
        // a restarted egui clock must not keep it alive
        k.now = 2.0;
        assert_eq!(k.pending(1), None);
        assert_eq!(k.pending(99), None, "unknown slot");
        // a fresh write after the first
        k.pend[1] = (4.0, 2.0, 0);
        k.now = 2.1;
        assert_eq!(k.pending(1), Some(4.0));
    }

    #[test]
    fn a_written_value_is_held_while_the_host_runs_no_audio() {
        let mut k = Kit::new(4);
        k.audio = Some(500);
        k.now = 10.0;
        k.pend[1] = (3.5, 10.0, 500);
        // DAW bypass: no blocks, the counter stands still; the clock alone would have expired it
        k.now = 30.0;
        assert_eq!(k.pending(1), Some(3.5), "held while audio is stalled");
        // bypass lifted: a few blocks run, the held write lands, the parameter shows again
        k.audio = Some(510);
        assert_eq!(k.pending(1), Some(3.5), "a few buckets in: still held");
        k.audio = Some(530);
        assert_eq!(k.pending(1), None, "audio caught up");
        // audio running normally: expires on the clock as before
        k.pend[2] = (1.0, 30.0, 530);
        k.audio = Some(900);
        k.now = 30.7;
        assert_eq!(k.pending(2), None);
        // a reopened editor (clock restarted) or a restarted counter expire it
        k.pend[3] = (2.0, 30.7, 900);
        k.now = 1.0;
        assert_eq!(k.pending(3), None);
        k.now = 31.5;
        k.audio = Some(3);
        assert_eq!(k.pending(3), None);
    }
}

