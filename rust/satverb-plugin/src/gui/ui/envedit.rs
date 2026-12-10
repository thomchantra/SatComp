//! The GATE page's ENVELOPE operation (pass 7): the drawn envelope over LENGTH, the shape list, the GRID, and the small
//! preview. Ported from SatGate's ENV tab; the drawing, its shape bank and the grid are saved state (`SatVerbParams::gate_env`,
//! `gate_grid`), not host parameters.

use super::*;
use satgate_dsp::env_shapes::{template, EnvBank, ENV_COUNT, ENV_MENU, ENV_SHAPES};

/// The steps GRID offers (0 = off).
pub(super) const GRIDS: [i32; 10] = [0, 2, 3, 4, 6, 8, 12, 16, 24, 32];
/// SQR cells with GRID off.
const SQR_CELLS: usize = 16;
/// the grid modes: LOCK forces points onto the grid, SNAP snaps near a line, FREE draws freely
const GRID_MODES: [&str; 3] = ["LOCK", "SNAP", "FREE"];

/// The drawing's level at the middle of each of `cells` equal cells.
fn step_levels(c: &Curve, cells: usize) -> Vec<f32> {
    (0..cells).map(|i| c.eval(-1.0 + (2 * i + 1) as f64 / cells as f64) as f32).collect()
}

/// A step curve of cell levels: a point where the level changes, the end point holding the last level. None when it would
/// need more points than a curve holds.
fn steps_of(levels: &[f32]) -> Option<Curve> {
    let n = levels.len();
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n + 1);
    for (i, &l) in levels.iter().enumerate() {
        if i == 0 || (l - levels[i - 1]).abs() > 1e-4 {
            pts.push((-1.0 + 2.0 * i as f32 / n as f32, l));
        }
    }
    pts.push((1.0, levels[n - 1]));
    if pts.len() > PT_CAP {
        return None;
    }
    let mut c = Curve::from_points(&pts);
    c.set_step(true);
    Some(c)
}

/// Keeps every segment's handle (its unbent mid value plus the bend) within closed..open.
fn clamp_bends(c: &mut Curve) {
    for k in 0..c.n - 1 {
        let (_, by) = c.handle_base(k);
        c.bend[k] = c.bend[k].clamp(-1.0 - by, 1.0 - by);
    }
}

impl<'a> Gui<'a> {
    pub(super) fn env_curve(&self) -> Curve {
        crate::params::env_curve_of(&self.env.params.gate_env.lock())
    }

    fn store_env_curve(&self, c: &Curve) {
        let mut g = self.env.params.gate_env.lock();
        g.1 = c.pts().to_vec();
        g.2 = c.ext();
    }

    fn env_bank(&self) -> EnvBank {
        let g = self.env.params.gate_env.lock();
        EnvBank::from_parts(g.0, &g.3)
    }

    fn set_env_bank(&self, b: &EnvBank) {
        let mut g = self.env.params.gate_env.lock();
        g.0 = b.shape;
        g.3 = b.parts();
    }

    /// The grid as (steps, mode).
    fn env_grid(&self) -> (i32, usize) {
        let v = self.env.params.gate_grid.load(Ordering::Relaxed);
        (GRIDS.iter().copied().find(|&g| g == (v & 255)).unwrap_or(8), ((v >> 8) & 3).min(2) as usize)
    }

    fn set_env_grid(&self, steps: i32, mode: usize) {
        self.env.params.gate_grid.store(steps | ((mode as i32) << 8), Ordering::Relaxed);
    }

    /// Switch the drawing to shape `k`: the current drawing stays with its shape, `k`'s last form (or its factory one) plays.
    pub(super) fn pick_env_shape(&mut self, k: i32) {
        let mut b = self.env_bank();
        if k == b.shape {
            return;
        }
        let c = b.select(k, self.env_curve());
        self.store_env_curve(&c);
        self.set_env_bank(&b);
    }

    /// The menu picks of the two saved-state lists.
    pub(super) fn pick_env_grid(&mut self, i: usize) {
        let (_, m) = self.env_grid();
        self.set_env_grid(GRIDS[i.min(GRIDS.len() - 1)], m);
    }

    /// A saved-state choice in the combo look: label left, value right, a triangle; a click lists, the wheel steps.
    #[allow(clippy::too_many_arguments)]
    fn list_cell(&mut self, kind: MenuKind, help: &str, x: f32, y: f32, w: f32, h: f32, label: &str, shown: &str, items: Vec<String>, cur: usize) -> Option<usize> {
        self.help_id(help, x, y, w, h);
        let hv = self.hit(x, y, w, h) && self.menu.is_none();
        let mut res = None;
        if hv && self.press && self.act == 0 {
            self.open_menu(kind, x, y + h, items.clone(), cur);
            self.press = false;
        }
        if hv && self.wheel != 0 {
            let nx = (cur as i32 + if self.wheel > 0 { 1 } else { -1 }).clamp(0, items.len() as i32 - 1) as usize;
            if nx != cur {
                res = Some(nx);
            }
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
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, label);
        self.cv.textr(x, ty, w - 13.0, shown);
        let (tx, tyy) = (x + w - 8.0, y + ((h - 4.0) * 0.5).floor());
        self.cv.tri((tx - 3.0, tyy), (tx + 3.0, tyy), (tx, tyy + 4.0));
        self.setc(false);
        res
    }

    /// A two-row choice: the top row (label, triangle) opens the list on a click; the bottom row (the value) is a slider, a
    /// click-drag up / down steps through the choices (one per 12 px), the wheel steps too. Returns the new index.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn combo2(&mut self, act: i32, kind: MenuKind, help: &str, x: f32, y: f32, w: f32, h: f32, label: &str, shown: &str, items: Vec<String>, cur: usize) -> Option<usize> {
        self.help_id(help, x, y, w, h);
        let hh = (h * 0.5).floor();
        let last = items.len() as i32 - 1;
        let top = self.hit(x, y, w, hh) && self.menu.is_none();
        let bot = self.hit(x, y + hh, w, h - hh) && self.menu.is_none();
        let mut res = None;
        if top && self.press && self.act == 0 {
            self.open_menu(kind, x, y + hh, items.clone(), cur);
            self.press = false;
        }
        if bot && self.press && self.act == 0 {
            self.act = act;
            self.vt1 = 0;
            self.vt2 = 0;
            self.combo_drag = (self.my, cur);
            self.press = false;
        }
        if (top || bot) && self.wheel != 0 {
            res = Some((cur as i32 + if self.wheel > 0 { 1 } else { -1 }).clamp(0, last) as usize);
            self.wheel = 0;
        }
        let dragging = self.act == act;
        if dragging && self.down {
            res = Some((self.combo_drag.1 as i32 + ((self.combo_drag.0 - self.my) / 12.0).round() as i32).clamp(0, last) as usize);
        }
        let res = res.filter(|&i| i != cur);
        self.setc(false);
        if top {
            self.cv.fill(x, y, w, hh);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, hh);
        }
        self.cv.set_font(1);
        let ty = y + ((hh - 8.0) * 0.5).floor() + 1.0;
        self.cv.text(x + 3.0, ty, label);
        let (tx, tyy) = (x + w - 8.0, y + ((hh - 4.0) * 0.5).floor() + 1.0);
        self.cv.tri((tx - 3.0, tyy), (tx + 3.0, tyy), (tx, tyy + 4.0));
        self.setc(dragging);
        self.cv.boxr(x, y + hh - 1.0, w, h - hh + 1.0);
        let shown = res.map(|i| items[i].as_str()).unwrap_or(shown);
        self.cv.textc(x, y + hh + ((h - hh - 8.0) * 0.5).floor(), w, shown);
        self.setc(false);
        res
    }

    /// SHAPE: the ready envelopes.
    pub(super) fn env_shape_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let k = self.env_bank().shape.clamp(0, ENV_COUNT as i32 - 1);
        let cur = ENV_MENU.iter().position(|&m| m == k).unwrap_or(0);
        let names: Vec<String> = ENV_MENU.iter().map(|&m| ENV_SHAPES[m as usize].to_string()).collect();
        let shown = ENV_SHAPES[k as usize];
        if let Some(i) = self.combo2(1180, MenuKind::EnvShape, "env_shape", x, y, w, h, "SHAPE", shown, names, cur) {
            self.pick_env_shape(ENV_MENU[i]);
        }
    }

    /// The drawing, small, with the playhead; double-click = the selected shape's factory form.
    pub(super) fn env_preview(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.help_id("env_preview", x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            if self.dbl(600) {
                let k = self.env_bank().shape;
                self.store_env_curve(&template(k));
            }
            self.press = false;
        }
        let c = self.env_curve();
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let (ex, ey, ew, eh) = (x + 4.0, y + 4.0, w - 8.0, h - 8.0);
        let py = |vy: f64| (ey + (1.0 - (vy as f32 + 1.0) * 0.5) * (eh - 1.0)).round();
        let k0 = self.dk;
        self.set_dk(k0 * if hv { 0.3 } else { 0.18 });
        let bot = py(-1.0);
        for i in 0..ew as i32 {
            let top = py(c.eval(-1.0 + 2.0 * i as f64 / (ew - 1.0) as f64));
            if bot > top {
                self.cv.plot(ex + i as f32, top, 1.0, bot - top);
            }
        }
        self.set_dk(k0);
        self.setc(false);
        let mut ly = py(c.eval(-1.0));
        for i in 1..ew as i32 {
            let qy = py(c.eval(-1.0 + 2.0 * i as f64 / (ew - 1.0) as f64));
            self.cv.line(ex + i as f32 - 1.0, ly, ex + i as f32, qy);
            ly = qy;
        }
        let ph = self.meter2.value(0);
        if self.env.dsp.gate_on && ph >= 0.0 {
            self.setc(true);
            self.cv.fill((ex + ph.clamp(0.0, 1.0) * (ew - 1.0)).floor(), ey, 1.0, eh);
        }
        self.setc(false);
    }

    /// The seconds one pass of the drawing takes now: LENGTH for ONE-SHOT / RETRIG, the RATE period for LOOP / CYCLE.
    fn env_seconds(&self) -> f32 {
        let d = self.env.dsp;
        let bpm = self.env.shared.tempo.load(Ordering::Relaxed).max(20.0) as f64;
        let looped = d.env_mode >= satverb_dsp::chain::ENV_LOOP;
        let s = if d.gate_arp_sync {
            let i = if looped { d.gate_arp_div } else { d.env_len_div };
            DIV_BEATS[i.min(DIV_BEATS.len() - 1)] * 60.0 / bpm
        } else if looped {
            1.0 / d.gate_arp_hz.clamp(0.01, 100.0)
        } else {
            d.env_len_ms * 1e-3
        };
        s as f32
    }

    /// The drawn envelope over its length (x) from closed to open (y), in the scope's viewport. LIN | CRV | SQR at the top left,
    /// the point count, GRID and LOCK | SNAP | FREE at the top right; click empty space = add a point (on the grid per the mode),
    /// drag = move, double click = remove; the hollow handles bend a segment. The end points move in y only. SQR = steps: click
    /// or drag sets the level of each grid cell under the mouse. A playhead follows the envelope while it plays.
    pub(super) fn env_edit(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let keep = self.dk;
        let mut c = self.env_curve();
        let before = c;
        let (grid, gmode) = self.env_grid();
        let cells = if grid > 0 { grid as usize } else { SQR_CELLS };
        // ---------- header: LIN | CRV | SQR, then PTS, GRID, LOCK | SNAP | FREE from the right
        let mode = if c.step { 2 } else if c.linear { 0 } else { 1 };
        self.setc(false);
        if let Some(i) = self.seg(x + 4.0, y + 4.0, 105.0, 16.0, &["LIN", "CRV", "SQR"], mode) {
            if i == 2 {
                if !c.step {
                    if let Some(s) = steps_of(&step_levels(&c, cells)) {
                        c = s;
                    }
                }
            } else {
                c.step = false;
                c.linear = i == 0;
            }
            self.press = false;
        }
        let gm_w = 138.0;
        if let Some(i) = self.seg(x + w - 4.0 - gm_w, y + 4.0, gm_w, 16.0, &GRID_MODES, gmode) {
            self.set_env_grid(grid, i);
            self.press = false;
        }
        let gw = 74.0;
        let items: Vec<String> = GRIDS.iter().map(|&v| if v == 0 { "OFF".to_string() } else { format!("{v} STEPS") }).collect();
        let cur = GRIDS.iter().position(|&v| v == grid).unwrap_or(5);
        let shown = if grid == 0 { "OFF".to_string() } else { grid.to_string() };
        if let Some(i) = self.list_cell(MenuKind::Grid, "env_grid", x + w - 4.0 - gm_w - 4.0 - gw, y + 4.0, gw, 16.0, "GRID", &shown, items, cur) {
            self.pick_env_grid(i);
        }
        self.cv.set_font(1);
        self.cv.textr_n(x, y + 8.0, w - 4.0 - gm_w - 4.0 - gw - 8.0, &format!("{}/{} PTS", c.n, PT_CAP));
        let (lin, sqr) = (c.linear, c.step);
        let (ex, ey, ew, eh) = (x + 8.0, y + 26.0, w - 16.0, h - 44.0);
        let px = |vx: f32| ex + (vx + 1.0) * 0.5 * (ew - 1.0);
        let py = |vy: f32| ey + (1.0 - (vy + 1.0) * 0.5) * (eh - 1.0);
        let to_v = |mx: f32, my: f32| (((mx - ex) / (ew - 1.0)) * 2.0 - 1.0, 1.0 - ((my - ey) / (eh - 1.0)) * 2.0);
        let shift = self.shift;
        // the grid mode: LOCK always lands on a line, SNAP only within a few pixels of one, FREE never (shift = free)
        let snap = move |vx: f32| {
            if grid > 0 && !shift && gmode < 2 {
                let g = grid as f32;
                let near = (((vx + 1.0) * 0.5 * g).round() / g) * 2.0 - 1.0;
                if gmode == 0 || ((near - vx) * 0.5 * (ew - 1.0)).abs() <= 6.0 {
                    return near;
                }
            }
            vx
        };
        self.setc(false);
        self.cv.boxr(ex - 1.0, ey - 1.0, ew + 1.0, eh + 1.0);
        // grid and frame (open at the top, closed at the bottom)
        let k0 = self.dk;
        self.set_dk(k0 * 0.25);
        self.setc(false);
        // the grid stays drawn in FREE as a guide
        if grid > 0 {
            for i in 1..grid {
                let gx = px(-1.0 + 2.0 * i as f32 / grid as f32).floor();
                for k in 0..(eh / 2.0).floor() as i32 {
                    self.cv.fill(gx, ey + k as f32 * 2.0, 1.0, 1.0);
                }
            }
        }
        for k in 0..(ew / 2.0).floor() as i32 {
            self.cv.fill(ex + k as f32 * 2.0, py(0.0).floor(), 1.0, 1.0);
        }
        self.set_dk(k0);
        let (mut hv, mut hb): (Vec<(f32, f32)>, Vec<f32>) = (c.pts().to_vec(), c.bend[..c.n - 1].to_vec());
        let hands: Vec<(usize, (f32, f32), f32)> = (0..c.n - 1)
            .map(|k| {
                let (xm, by) = c.handle_base(k);
                (k, (xm, by + c.bend[k]), by)
            })
            .collect();
        let pick = |s: &Self, hv: &Vec<(f32, f32)>| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, &(vx, vy)) in hv.iter().enumerate() {
                let dd = ((s.mx - px(vx)).powi(2) + (s.my - py(vy)).powi(2)).sqrt();
                if dd <= 6.0 && best.map_or(true, |b| dd < b.1) {
                    best = Some((i, dd));
                }
            }
            best.map(|b| b.0)
        };
        let pick_hand = |s: &Self| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, hd) in hands.iter().enumerate() {
                let dd = ((s.mx - px((hd.1).0)).powi(2) + (s.my - py((hd.1).1)).powi(2)).sqrt();
                if dd <= 5.0 && best.map_or(true, |b| dd < b.1) {
                    best = Some((i, dd));
                }
            }
            best.map(|b| b.0)
        };
        let in_box = self.hit(ex, ey, ew, eh) && self.menu.is_none();
        // SQR: paint the cells' levels (a fast drag fills the cells it skipped, levels in a straight line between)
        let mut painted: Option<Curve> = None;
        if sqr && ((in_box && self.press && self.act == 0) || (self.act == 1172 && self.down)) {
            let (vx, vy) = to_v(self.mx, self.my);
            let cell = ((((vx + 1.0) * 0.5) * cells as f32).floor().max(0.0) as usize).min(cells - 1);
            let vy = vy.clamp(-1.0, 1.0);
            let (from, fy) = if self.act == 1172 { self.sqr_last } else { (cell, vy) };
            let mut lv = step_levels(&c, cells);
            let (a, b) = (from.min(cell), from.max(cell));
            for (j, l) in lv.iter_mut().enumerate().take(b + 1).skip(a) {
                let f = if b > a { (j as f32 - from as f32) / (cell as f32 - from as f32) } else { 1.0 };
                *l = fy + (vy - fy) * f;
            }
            if let Some(s) = steps_of(&lv) {
                painted = Some(s);
            }
            self.sqr_last = (cell, vy);
            if self.press {
                self.act = 1172;
                self.vt1 = 0;
                self.vt2 = 0;
                self.press = false;
            }
        }
        if !sqr && in_box && self.press && self.act == 0 {
            let n = hv.len();
            if let Some(i) = pick(self, &hv) {
                if self.dbl(1400 + i as i32) && i > 0 && i + 1 < n {
                    hv.remove(i);
                    hb[i - 1] = 0.0;
                    hb.remove(i);
                    self.last_clk_n = 0;
                } else {
                    self.act = 1170;
                    self.cpt = i;
                }
            } else if let Some(hi) = pick_hand(self) {
                if self.dbl(1500 + hi as i32) {
                    hb[hi] = 0.0;
                    self.last_clk_n = 0;
                } else {
                    self.act = 1171;
                    self.chd = hi;
                }
            } else if n < PT_CAP {
                let (vx, vy) = to_v(self.mx, self.my);
                let vx = snap(vx.clamp(-1.0, 1.0));
                if let Some(at) = (1..n).find(|&k| hv[k].0 > vx) {
                    if vx - hv[at - 1].0 >= MIN_GAP && hv[at].0 - vx >= MIN_GAP {
                        hv.insert(at, (vx, vy.clamp(-1.0, 1.0)));
                        hb[at - 1] = 0.0;
                        hb.insert(at, 0.0);
                        self.act = 1170;
                        self.cpt = at;
                        self.last_clk_n = 0;
                    }
                }
            }
            self.vt1 = 0;
            self.vt2 = 0;
            self.press = false;
        }
        if self.act == 1170 && self.down && self.cpt < hv.len() {
            let (vx, vy) = to_v(self.mx, self.my);
            let i = self.cpt;
            let n = hv.len();
            if i > 0 && i + 1 < n {
                hv[i].0 = snap(vx).clamp(hv[i - 1].0 + MIN_GAP, hv[i + 1].0 - MIN_GAP);
            }
            hv[i].1 = vy.clamp(-1.0, 1.0);
        }
        if self.act == 1171 && self.down && self.chd < hands.len() {
            let (_, vy) = to_v(self.mx, self.my);
            let hd = hands[self.chd];
            hb[hd.0] = (vy.clamp(-1.0, 1.0) - hd.2).clamp(-MAX_BEND, MAX_BEND);
        }
        if let Some(p) = painted {
            c = p;
        } else if !sqr {
            c = Curve::from_points_bends(&hv, &hb, lin);
            clamp_bends(&mut c);
        }
        if c != before {
            // a point added or removed on a stock shape: the drawing becomes CUSTOM (the shape keeps its form from before)
            if c.n != before.n {
                let mut b = self.env_bank();
                if b.edited(&before, &c) {
                    self.set_env_bank(&b);
                }
            }
            self.store_env_curve(&c);
        }
        // DUTY warps the drawing's time (pos^g): the underlay line shows the result
        let g = 2f64.powf((d.gate_duty - 0.5) * 4.0);
        // the envelope: a faint fill under it, then the line
        let cols = (ew - 1.0).floor() as i32;
        self.set_dk(k0 * 0.18);
        self.setc(false);
        for i in (0..=cols).step_by(2) {
            let vx = -1.0 + 2.0 * i as f32 / cols as f32;
            let top = py(c.eval(vx as f64) as f32).round();
            let bot = py(-1.0).round();
            if bot > top {
                self.cv.plot(ex + i as f32, top, 1.0, bot - top);
            }
        }
        self.set_dk(k0);
        self.setc(false);
        if c.step {
            let p = c.pts();
            for k in 0..c.n - 1 {
                let (x0, x1, y0, y1) = (px(p[k].0).round(), px(p[k + 1].0).round(), py(p[k].1).round(), py(p[k + 1].1).round());
                self.cv.line(x0, y0, x1, y0);
                self.cv.line(x1, y0, x1, y1);
            }
        } else {
            let n = 160;
            let (mut lx, mut ly) = (px(-1.0), py(c.eval(-1.0) as f32));
            for i in 1..=n {
                let vx = -1.0 + 2.0 * i as f32 / n as f32;
                let (qx, qy) = (px(vx), py(c.eval(vx as f64) as f32));
                self.cv.line(lx, ly, qx, qy);
                lx = qx;
                ly = qy;
            }
        }
        // the warped, smoothed result as it plays: a line over the drawing while DUTY / SMOOTH change it. SMOOTH is the player's
        // one-pole slew (up to 50 ms, squared travel; a step drawing keeps 0.5 ms), run here along one pass of the drawing
        let tau = (d.gate_smooth.clamp(0.0, 1.0).powi(2) * 0.05).max(if c.step { satgate_dsp::env::STEP_SLEW_S } else { 0.0 });
        if (g - 1.0).abs() > 0.02 || tau > 0.0005 {
            self.set_dk(k0 * 0.55);
            self.setc(true);
            let n = (ew as usize).clamp(60, 400);
            let lv = |t: f64| -> f64 {
                let pos = (t * 0.5 + 0.5).clamp(0.0, 1.0);
                let w = if g == 1.0 { pos } else { pos.powf(g) };
                (c.eval(2.0 * w - 1.0)).clamp(-1.0, 1.0)
            };
            let secs = self.env_seconds().max(0.001) as f64;
            let sub = 4;
            let a = if tau > 0.0 { 1.0 - (-(secs / (n * sub) as f64) / tau).exp() } else { 1.0 };
            // starts from where the player rests (the end value) before a trigger
            let mut o = lv(1.0);
            let (mut lx, mut ly) = (px(-1.0), py(lv(-1.0) as f32));
            for i in 1..=n {
                for s in 0..sub {
                    let t = -1.0 + 2.0 * ((i - 1) * sub + s) as f64 / (n * sub) as f64;
                    o += (lv(t) - o) * a;
                }
                let (qx, qy) = (px(-1.0 + 2.0 * i as f32 / n as f32), py(o as f32));
                self.cv.line(lx, ly, qx, qy);
                lx = qx;
                ly = qy;
            }
            self.set_dk(k0);
            self.setc(false);
        }
        // playhead
        let ph = self.meter2.value(0);
        if d.gate_on && ph >= 0.0 {
            let vx = ph.clamp(0.0, 1.0) * 2.0 - 1.0;
            self.setc(true);
            self.cv.fill(px(vx).floor(), ey, 1.0, eh);
            let vy = c.eval(vx as f64) as f32;
            self.cv.fill(px(vx).floor() - 2.0, py(vy).round() - 2.0, 5.0, 5.0);
            self.setc(false);
        }
        let hot = if sqr { None } else if self.act == 1170 { Some(self.cpt) } else { pick(self, &hv) };
        let hv: Vec<(f32, f32)> = c.pts().to_vec();
        let nh = hv.len();
        for (i, &(vx, vy)) in hv.iter().enumerate() {
            let (qx, qy) = (px(vx).round(), py(vy).round());
            self.setc(hot == Some(i));
            if i == 0 || i + 1 == nh {
                self.cv.boxr(qx - 2.0, qy - 2.0, 5.0, 5.0);
            } else {
                self.cv.fill(qx - 2.0, qy - 2.0, 5.0, 5.0);
            }
        }
        let hot_h = if self.act == 1171 { Some(self.chd) } else if hot.is_none() { pick_hand(self) } else { None };
        for k in 0..if c.step { 0 } else { c.n - 1 } {
            let (xm, by) = c.handle_base(k);
            let (qx, qy) = (px(xm).round(), py(by + c.bend[k]).round());
            self.setc(hot_h == Some(k));
            self.cv.disc(qx, qy, 3.0);
            self.cv.setbg();
            self.cv.disc(qx, qy, 1.6);
        }
        // labels: the mode at the left, the time of one pass at the right
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text(x + 4.0, y + h - 12.0, satverb_dsp::params::ENV_MODES[(d.env_mode as usize).min(3)]);
        let s = self.env_seconds();
        let looped = d.env_mode >= satverb_dsp::chain::ENV_LOOP;
        let div = if looped { d.gate_arp_div } else { d.env_len_div };
        let t = if d.gate_arp_sync { format!("{} = {:.0}ms", DIV_NAMES[div.min(19)], s * 1000.0) } else { format!("{:.0}ms", s * 1000.0) };
        self.cv.textr_n(x, y + h - 12.0, w - 4.0, &t);
        self.set_dk(keep);
        self.setc(false);
    }
}
