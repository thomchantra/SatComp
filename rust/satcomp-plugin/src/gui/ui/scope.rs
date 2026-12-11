//! Waveform scope ("transient meter"): an alternate view of the compressor plot. Half or full wave peak display of the
//! output in the UI colour, with the gain reduction the compressor removed stacked on top in the accent colour. What the
//! upward compressor lifted is the top of the output, drawn in the gain colour (the inverse of the accent).

use super::*;

const SRC: [&str; 3] = ["OUT+GR", "OUT", "GR"];
const WAVE: [&str; 2] = ["HALF", "FULL"];
/// time window steps (seconds) and their labels
const WIN_S: [f32; 10] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
const WIN_L: [&str; 10] = ["250ms", "0.5s", "0.75s", "1s", "1.5s", "2s", "3s", "4s", "6s", "8s"];
/// ceiling steps: +2 dB (0 dBFS sits at about 79 % of the height: room to watch inter-sample overshoots) down to -14 dB
/// (the top edge is 20 % of full scale)
const CEIL_N: usize = 17;

fn ceil_db(i: usize) -> i32 {
    2 - i as i32
}

/// (output peak, peak without the upward lift, peak before the reduction) of absolute column `j` on a grid of `k` buckets per
/// column, read from a ring whose newest bucket index is `head - 1`. Pure in (ring contents, j, k): once a column is complete
/// it never changes.
fn scope_col(ring: &satcomp_dsp::ScopeRing, head: usize, j: i64, k: f64) -> (f32, f32, f32) {
    let len = satcomp_dsp::ScopeRing::LEN as i64;
    let b0 = j as f64 * k;
    let i0 = b0.floor() as i64;
    let i1 = ((b0 + k).floor() as i64).max(i0 + 1);
    let (mut o, mut m, mut p) = (0.0f32, 0.0f32, 0.0f32);
    for i in i0..i1 {
        if i < 0 || head as i64 - i >= len {
            continue;
        }
        let (a, c, b) = ring.get3(i as usize);
        o = o.max(fin(a));
        m = m.max(fin(c));
        p = p.max(fin(b));
    }
    (o, m.min(o), p.max(o))
}

/// a ring value made safe to draw: non-finite or negative peaks (only possible with broken audio upstream) read as 0
fn fin(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

fn fmt_db(db: i32) -> String {
    if db > 0 { format!("+{db}dB") } else { format!("{db}dB") }
}

// Packed settings (params.scope, default (5 << 4) | (2 << 8) = 2 s window, 0 dB ceiling): bit 0 on, bits 1-2 source,
// bit 3 full wave, bits 4-7 window step, bits 8-12 ceiling step (ceil_db), bits 13-14 DISPLAY (0 FILL, 1 LINE, 2 OFF).

impl State {
    pub fn scope_on(&self) -> bool {
        self.scope_cfg & 1 != 0 && self.app.edit.is_none()
    }
}

impl<'a> Gui<'a> {
    fn sc_get(&self, shift: u32, bits: i32) -> usize {
        ((self.scope_cfg >> shift) & bits) as usize
    }

    fn sc_set(&mut self, shift: u32, bits: i32, v: usize) {
        self.scope_cfg = (self.scope_cfg & !(bits << shift)) | ((v as i32 & bits) << shift);
        self.env.params.scope.store(self.scope_cfg, Ordering::Relaxed);
    }

    /// Toggle icon in the top right corner of the compressor plot (draw = false: handle the click only).
    pub(super) fn scope_icon(&mut self, draw: bool) {
        let (x, y) = (152.0 + 266.0 - 16.0, 56.0 + 3.0);
        let on = self.scope_cfg & 1 != 0;
        if !draw {
            if self.hit(x, y, 13.0, 12.0) && self.press && self.act == 0 {
                self.sc_set(0, 1, !on as usize);
                self.press = false;
            }
            return;
        }
        // 3 bars of different heights, like a tiny waveform
        self.setc(false);
        if on {
            self.cv.fill(x, y, 13.0, 12.0);
            self.cv.setbg();
        } else {
            self.cv.setbg();
            self.cv.fill(x, y, 13.0, 12.0);
            self.setc(false);
            self.cv.boxr(x, y, 13.0, 12.0);
        }
        for (i, bh) in [3.0f32, 7.0, 4.0, 6.0].iter().enumerate() {
            self.cv.fill(x + 2.0 + i as f32 * 3.0, y + 10.0 - bh, 2.0, *bh);
        }
        self.setc(false);
    }

    /// The scope's DISPLAY switch (forked from SatGate's DISPLAY slider): a square icon left of the scope icon, shown while
    /// the scope is on. Click cycles FILL > LINE > OFF; the glyph is a filled square, an outlined square, a crossed square.
    pub(super) fn scope_disp_icon(&mut self, draw: bool) {
        let (x, y) = (152.0 + 266.0 - 32.0, 56.0 + 3.0);
        let cur = self.sc_get(13, 3).min(2);
        let hv = self.hit(x, y, 13.0, 12.0);
        if !draw {
            if hv && self.press && self.act == 0 {
                self.sc_set(13, 3, (cur + 1) % 3);
                self.press = false;
            }
            return;
        }
        self.help_area("scope_display", x, y, 13.0, 12.0);
        // the pointer over it inverts it, like the scope icon when lit
        self.setc(false);
        if hv {
            self.cv.fill(x, y, 13.0, 12.0);
            self.cv.setbg();
        } else {
            self.cv.setbg();
            self.cv.fill(x, y, 13.0, 12.0);
            self.setc(false);
            self.cv.boxr(x, y, 13.0, 12.0);
        }
        let (gx, gy, gs) = (x + 3.0, y + 3.0, 6.0);
        match cur {
            0 => self.cv.fill(gx, gy, gs + 1.0, gs),
            1 => self.cv.boxr(gx, gy, gs + 1.0, gs),
            _ => {
                self.cv.boxr(gx, gy, gs + 1.0, gs);
                for i in 0..gs as i32 {
                    self.cv.fill(gx + 0.5 + i as f32, gy + i as f32, 1.0, 1.0); // corner to corner
                }
            }
        }
        self.setc(false);
    }

    pub(super) fn draw_scope(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (src, full) = (self.sc_get(1, 3).min(2), self.sc_get(3, 1) == 1);
        let (win, ceil) = (self.sc_get(4, 15).min(WIN_S.len() - 1), self.sc_get(8, 31).min(CEIL_N - 1));
        // viewport drag (relative, forked from SatGate): x steps through the window; y moves THRESHOLD (its line follows the
        // pointer). CEIL is the slider under the scope.
        let span = if full { ((h - 2.0) * 0.5).floor() } else { h - 2.0 };
        let zoom0 = 10f32.powf(-ceil_db(ceil) as f32 / 20.0);
        if self.hit(x, y, w, h) && self.press && self.act == 0 {
            self.act = 144;
            self.vt1 = 8;
            self.vt2 = 0;
            // the threshold's height on the scope when the drag starts (px over the baseline)
            let lvl = 10f32.powf(self.sget(8) / 20.0);
            self.scope_drag = (self.mx, self.my, win, (lvl * zoom0 * span).round() as usize);
            self.press = false;
        }
        let dragging = self.act == 144;
        if dragging && self.down {
            let (sx, sy, w0, off0) = self.scope_drag;
            let nw = (w0 as f32 + (self.mx - sx) / w * (WIN_S.len() - 1) as f32).round().clamp(0.0, (WIN_S.len() - 1) as f32);
            self.sc_set(4, 15, nw as usize);
            let off = (off0 as f32 + (sy - self.my)).clamp(0.0, span);
            let lvl = (off / (zoom0 * span)).max(1e-4);
            let (mn, mx) = (self.meta[8].min, self.meta[8].max);
            self.setv(8, (20.0 * lvl.log10()).clamp(mn, mx));
        }
        let (win, ceil) = (self.sc_get(4, 15).min(WIN_S.len() - 1), self.sc_get(8, 31).min(CEIL_N - 1));
        let zoom = 10f32.powf(-ceil_db(ceil) as f32 / 20.0); // 1 / ceiling amplitude
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let ring = self.env.shared.scope.clone();
        let head = ring.head();
        let ncol = (w - 2.0) as usize;
        let k = WIN_S[win] as f64 / satcomp_dsp::ScopeRing::BUCKET_S / ncol as f64; // buckets per column (fractional)
        // Steady scrolling: the audio thread delivers buckets in host-block chunks (up to tens of ms on Linux), so (1) the read
        // position is a free-running clock at the bucket rate, gently locked to the head (ScrollClock: constant speed whatever
        // the block size, never ahead of the written buckets), and (2) columns sit on a fixed grid in absolute bucket time and
        // only complete ones are drawn: a column's content never changes once it exists, the picture just advances.
        let dt = (self.now - self.scope_t).clamp(0.0, 0.25);
        self.scope_t = self.now;
        let pos = self.scope_clk.update(head, dt, 1.0 / satcomp_dsp::ScopeRing::BUCKET_S);
        let last = (pos / k).floor() as i64 - 1; // newest complete column
        let mut cols = vec![(0.0f32, 0.0f32, 0.0f32); ncol];
        for (c, col) in cols.iter_mut().enumerate() {
            *col = scope_col(&ring, head, last - (ncol - 1 - c) as i64, k);
        }
        let hpx = |v: f32| ((v * zoom).min(1.0) * span).floor();
        let base = if full { y + (h * 0.5).floor() } else { y + h - 1.0 };
        let disp = self.sc_get(13, 3).min(2);
        if disp == 2 {
            // DISPLAY OFF: no waveform, the THR guide stays
        } else if disp == 0 {
            // output (UI colour)
            if src < 2 {
                self.setc(false);
                for (c, &(o, _, _)) in cols.iter().enumerate() {
                    let ho = hpx(o);
                    if ho > 0.0 {
                        let cx = x + 1.0 + c as f32;
                        if full {
                            self.cv.plot(cx, base - ho, 1.0, 2.0 * ho + 1.0);
                        } else {
                            self.cv.plot(cx, base - ho, 1.0, ho + 1.0);
                        }
                    }
                }
            }
            // lift (gain colour): what the upward compressor added, the top of the output (OUT+GR), or alone from the baseline (GR)
            if src != 1 {
                let inv = self.gain_colour();
                self.cv.setrgb(inv);
                for (c, &(o, m, _)) in cols.iter().enumerate() {
                    let cx = x + 1.0 + c as f32;
                    let (lo, hi) = if src == 0 { (hpx(m), hpx(o)) } else { (0.0, hpx(o - m)) };
                    if hi > lo {
                        self.cv.plot(cx, base - hi, 1.0, hi - lo);
                        if full {
                            self.cv.plot(cx, base + lo + 1.0, 1.0, hi - lo);
                        }
                    }
                }
            }
            // reduction (accent): what the compressor took off, stacked on the output (or alone from the baseline)
            if src != 1 {
                self.setc(true);
                for (c, &(o, _, p)) in cols.iter().enumerate() {
                    let cx = x + 1.0 + c as f32;
                    let (lo, hi) = if src == 0 { (hpx(o), hpx(p)) } else { (0.0, hpx(p - o)) };
                    if hi > lo {
                        if full {
                            self.cv.plot(cx, base - hi, 1.0, hi - lo);
                            self.cv.plot(cx, base + lo + 1.0, 1.0, hi - lo);
                        } else {
                            self.cv.plot(cx, base - hi, 1.0, hi - lo);
                        }
                    }
                }
            }
        } else {
            // LINE: a 1 px stroke along each layer's top, joined to the previous column so steep edges stay connected: the
            // output in the UI colour, the level before the upward lift in the gain colour, the level before the reduction
            // in the accent
            let stroke = |s: &mut Self, rgb: Option<[f32; 3]>, accent: bool, tops: &[Option<f32>]| {
                match rgb {
                    Some(c) => s.cv.setrgb(c),
                    None => s.setc(accent),
                }
                let mut prev: Option<f32> = None;
                for (c, t) in tops.iter().enumerate() {
                    let cx = x + 1.0 + c as f32;
                    if let Some(t) = *t {
                        let p = prev.unwrap_or(t);
                        let (lo, hi) = (t.min(p), t.max(p));
                        s.cv.plot(cx, base - hi, 1.0, hi - lo + 1.0);
                        if full {
                            s.cv.plot(cx, base + lo, 1.0, hi - lo + 1.0);
                        }
                    }
                    prev = *t;
                }
            };
            if src < 2 {
                let tops: Vec<Option<f32>> = cols.iter().map(|&(o, _, _)| Some(hpx(o))).collect();
                stroke(self, None, false, &tops);
            }
            if src != 1 {
                let inv = self.gain_colour();
                let lift: Vec<Option<f32>> = cols
                    .iter()
                    .map(|&(o, m, _)| {
                        let t = if src == 0 { hpx(m) } else { hpx(o - m) };
                        if hpx(o) > hpx(m) { Some(t) } else { None }
                    })
                    .collect();
                stroke(self, Some(inv), false, &lift);
                let red: Vec<Option<f32>> = cols
                    .iter()
                    .map(|&(o, _, p)| {
                        let t = if src == 0 { hpx(p) } else { hpx(p - o) };
                        if hpx(p) > hpx(o) { Some(t) } else { None }
                    })
                    .collect();
                stroke(self, None, true, &red);
            }
        }
        self.setc(false);
        if full {
            self.cv.fill(x + 1.0, base, 1.0, 1.0); // centre tick
        }
        if zoom < 0.999 {
            // ceiling above 0 dBFS: a faint UI-colour line marks 0 dBFS (the ceiling of a normal signal); anything above it
            // is an overshoot
            let off = (zoom * span).floor();
            let keep = self.dk;
            self.set_dk(keep * 0.35);
            self.setc(false);
            self.cv.fill(x + 1.0, base - off, w - 2.0, 1.0);
            if full {
                self.cv.fill(x + 1.0, base + off, w - 2.0, 1.0);
            }
            self.set_dk(keep);
            self.setc(false);
        }
        self.scope_thr(x, w, base, span, zoom, full);
        if dragging {
            let t = format!("WIN {}  THR {:.1}dB", WIN_L[win], self.sget(8));
            let tw = self.cv.text_w_n(&t);
            self.cv.setbg();
            self.cv.fill(x + 4.0, y + 4.0, tw + 8.0, 13.0);
            self.setc(false);
            self.cv.boxr(x + 4.0, y + 4.0, tw + 8.0, 13.0);
            self.cv.set_font(1);
            self.cv.text_n(x + 8.0, y + 8.0, &t);
        }
    }

    /// THRESHOLD as a dashed accent line over the scope (SatGate's guide), labelled THR at the right. It is the detector's
    /// level, so it lines up with the waveform's peaks before the reduction (the top of OUT+GR). Left out above the ceiling.
    fn scope_thr(&mut self, x: f32, w: f32, base: f32, span: f32, zoom: f32, full: bool) {
        let lvl = 10f32.powf(self.sget(8) / 20.0);
        if lvl * zoom >= 1.0 {
            return;
        }
        let off = (lvl * zoom * span).floor();
        self.setc(true);
        let mut sx = x + 1.0;
        while sx < x + w - 1.0 {
            let sw = 3.0f32.min(x + w - 1.0 - sx);
            self.cv.fill(sx, base - off, sw, 1.0);
            if full {
                self.cv.fill(sx, base + off, sw, 1.0);
            }
            sx += 6.0;
        }
        self.cv.set_font(1);
        let ly = if off + 10.0 < span { base - off - 9.0 } else { base - off + 3.0 };
        self.cv.textr(x, ly, w - 4.0, "THR");
        self.setc(false);
    }

    /// Settings under the scope: source and wave type cycle on click; window and ceiling are drag sliders (stepped).
    pub(super) fn scope_row(&mut self, x: f32, y: f32) {
        let h = 17.0;
        let ceil_w = 266.0 - 74.0 - 64.0 - 62.0 + 3.0;
        let mut cx = x;
        // SRC and WAVE: click / wheel cycles
        for (lbl, names, shift, bits, w) in [("SRC", &SRC[..], 1u32, 3i32, 74.0f32), ("WAVE", &WAVE[..], 3, 1, 64.0)] {
            let n = names.len();
            let cur = self.sc_get(shift, bits).min(n - 1);
            self.help_id(lbl, cx, y, w, h);
            if self.hit(cx, y, w, h) {
                if self.press && self.act == 0 {
                    self.sc_set(shift, bits, (cur + 1) % n);
                    self.press = false;
                } else if self.wheel != 0 {
                    let nx = (cur as i32 + if self.wheel > 0 { 1 } else { -1 }).clamp(0, n as i32 - 1) as usize;
                    self.sc_set(shift, bits, nx);
                }
            }
            // a click-to-cycle switch: the pointer over it fills the cell
            let hv = self.hit(cx, y, w, h);
            self.setc(false);
            if hv {
                self.cv.fill(cx, y, w, h);
                self.cv.setbg();
            } else {
                self.cv.boxr(cx, y, w, h);
            }
            self.cv.set_font(1);
            self.cv.text(cx + 4.0, y + 5.0, lbl);
            self.cv.textr(cx, y + 5.0, w - 4.0, names[cur]);
            self.setc(false);
            cx += w - 1.0;
        }
        // WIN and CEIL: horizontal drag sliders over their cell, stepped
        for (k, lbl, shift, bits, n, w) in [(0usize, "WIN", 4u32, 15i32, WIN_S.len(), 62.0f32), (1, "CEIL", 8, 31, CEIL_N, ceil_w)] {
            let act = 142 + k as i32;
            let cur = self.sc_get(shift, bits).min(n - 1);
            self.help_id(lbl, cx, y, w, h);
            if self.hit(cx, y, w, h) {
                if self.press && self.act == 0 {
                    self.act = act;
                    self.vt1 = 0;
                    self.vt2 = 0;
                    self.press = false;
                } else if self.wheel != 0 {
                    let nx = (cur as i32 + if self.wheel > 0 { -1 } else { 1 }).clamp(0, n as i32 - 1) as usize;
                    self.sc_set(shift, bits, nx);
                }
            }
            if self.act == act && self.down {
                let f = ((self.mx - cx - 2.0) / (w - 4.0)).clamp(0.0, 1.0);
                self.sc_set(shift, bits, (f * (n - 1) as f32 + 0.5).floor() as usize);
            }
            let cur = self.sc_get(shift, bits).min(n - 1);
            self.setc(self.act == act);
            self.cv.boxr(cx, y, w, h);
            self.cv.set_font(1);
            self.cv.text(cx + 4.0, y + 5.0, lbl);
            let val = if k == 0 { WIN_L[cur].to_string() } else { fmt_db(ceil_db(cur)) };
            self.cv.textr_n(cx, y + 5.0, w - 4.0, &val);
            let t = cur as f32 / (n - 1) as f32;
            self.cv.fill(cx + 2.0, y + h - 3.0, ((t * (w - 4.0)).floor()).max(1.0), 1.0);
            self.setc(false);
            cx += w - 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_complete_column_does_not_change_as_new_buckets_arrive() {
        let ring = satcomp_dsp::ScopeRing::new();
        let val = |i: usize| 0.2 + 0.3 * ((i as f32 * 0.37).sin().abs());
        for i in 0..2000 {
            ring.push(val(i), val(i) * 1.5);
        }
        // k = 3.7 buckets per column (a fractional window), the same columns read at two different heads
        let k = 3.7;
        let head0 = ring.head();
        let before: Vec<_> = (400..420).map(|j| scope_col(&ring, head0, j, k)).collect();
        for i in 2000..2013 {
            ring.push(val(i), val(i) * 1.5);
        }
        let after: Vec<_> = (400..420).map(|j| scope_col(&ring, ring.head(), j, k)).collect();
        assert_eq!(before, after);
        // a column reads the maximum of the buckets it spans: column 500 covers buckets 1850..1853
        let (o, _, _) = scope_col(&ring, ring.head(), 500, k);
        let want = (1850..1853).map(val).fold(0.0f32, f32::max);
        assert!((o - want).abs() < 1e-6, "{o} vs {want}");
    }
}
