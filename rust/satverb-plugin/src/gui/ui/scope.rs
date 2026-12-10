//! The GATE page's waveform scope (SatLim's transient scope): half or full wave peak display of the gated signal in the UI
//! colour, with what the gate removed stacked on top in the accent colour, the key (as the detector reads it) as a faint
//! line behind. Guides: THRESHOLD and the close level.

use super::*;

const SRC: [&str; 3] = ["OUT+GR", "OUT", "GR"];
const WAVE: [&str; 2] = ["HALF", "FULL"];
const DISPLAY: [&str; 3] = ["FILL", "LINE", "OFF"];
/// time window steps (seconds) and their labels
const WIN_S: [f32; 10] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
const WIN_L: [&str; 10] = ["250ms", "0.5s", "0.75s", "1s", "1.5s", "2s", "3s", "4s", "6s", "8s"];
/// ceiling steps: +10 dB (the saturator can push a hit over 0 dBFS) down to -14 dB; the default step is +2 dB
const CEIL_N: usize = 25;

fn ceil_db(i: usize) -> i32 {
    10 - i as i32
}

/// (output peak, peak the limiter was handed, peak before the clipper) of absolute column `j` on a grid of `k` buckets per column,
/// read from a ring whose newest bucket index is `head - 1`. Pure in (ring contents, j, k): once a column is complete it never
/// changes.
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
        let (a, b, c) = ring.get3(i as usize);
        let (a, b, c) = (fin(a), fin(b), fin(c));
        o = o.max(a);
        m = m.max(b);
        p = p.max(c);
    }
    let m = m.max(o);
    (o, m, p.max(m))
}

/// a ring value made safe to draw: non-finite or negative peaks (only possible with broken audio upstream) read as 0
fn fin(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

fn fmt_db(db: i32) -> String {
    if db > 0 { format!("+{db}dB") } else { format!("{db}dB") }
}

// Packed settings (params.scope, default (5 << 4) | (8 << 8) = 2 s window, +2 dB ceiling): bit 0 on, bits 1-2 source,
// bit 3 full wave, bits 4-7 window step, bits 8-12 ceiling step (ceil_db), bits 13-14 DISPLAY (0 FILL, 1 LINE, 2 OFF).

impl<'a> Gui<'a> {
    fn sc_get(&self, shift: u32, bits: i32) -> usize {
        ((self.scope_cfg >> shift) & bits) as usize
    }

    fn sc_set(&mut self, shift: u32, bits: i32, v: usize) {
        self.scope_cfg = (self.scope_cfg & !(bits << shift)) | ((v as i32 & bits) << shift);
        self.env.params.scope.store(self.scope_cfg, Ordering::Relaxed);
    }

    pub(super) fn draw_scope(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (src, full) = (self.sc_get(1, 3).min(2), self.sc_get(3, 1) == 1);
        let (win, ceil) = (self.sc_get(4, 15).min(WIN_S.len() - 1), self.sc_get(8, 31).min(CEIL_N - 1));
        // viewport drag (relative): x steps through the window; y moves THRESHOLD (its line follows the pointer) while the
        // key is a level (DRY / EXT; MIDI and ARP have none). CEIL is the slider under the scope.
        let d = self.env.dsp;
        let key = d.gate_src != satverb_dsp::chain::SRC_MIDI && d.gate_src != satverb_dsp::chain::SRC_ARP;
        let span = if full { ((h - 2.0) * 0.5).floor() } else { h - 2.0 };
        let zoom0 = 10f32.powf(-ceil_db(ceil) as f32 / 20.0);
        if !self.scope_ro && self.hit(x, y, w, h) && self.press && self.act == 0 {
            self.act = 1144;
            self.vt1 = if key { S_THRESH } else { 0 };
            self.vt2 = 0;
            // the threshold's height on the scope when the drag starts (px over the baseline)
            let lvl = 10f32.powf(d.gate_thresh_db as f32 / 20.0);
            self.scope_drag = (self.mx, self.my, win, (lvl * zoom0 * span).round() as usize);
            self.press = false;
        }
        let dragging = self.act == 1144;
        if dragging && self.down {
            let (sx, sy, w0, off0) = self.scope_drag;
            let nw = (w0 as f32 + (self.mx - sx) / w * (WIN_S.len() - 1) as f32).round().clamp(0.0, (WIN_S.len() - 1) as f32);
            self.sc_set(4, 15, nw as usize);
            if key {
                let off = (off0 as f32 + (sy - self.my)).clamp(0.0, span);
                let lvl = (off / (zoom0 * span)).max(1e-4);
                let db = (20.0 * lvl.log10()).clamp(-80.0, 0.0);
                self.setv(S_THRESH, db);
            }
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
        let solid = disp == 0;
        // the key underlay (DRY / EXT, gate on): the level the detector reads, a faint line behind the wet, so it can be
        // set against THR (there is no key CUE to listen to)
        if key && d.gate_on {
            let kring = self.env.shared.kscope.clone();
            let kh = kring.head();
            let keep = self.dk;
            self.set_dk(keep * 0.45);
            self.setc(false);
            let mut prev: Option<f32> = None;
            for c in 0..ncol {
                let (kv, _, _) = scope_col(&kring, kh, last - (ncol - 1 - c) as i64, k);
                let t = hpx(kv);
                let p = prev.unwrap_or(t);
                let (lo, hi) = (t.min(p), t.max(p));
                let cx = x + 1.0 + c as f32;
                self.cv.plot(cx, base - hi, 1.0, hi - lo + 1.0);
                if full {
                    self.cv.plot(cx, base + lo, 1.0, hi - lo + 1.0);
                }
                prev = Some(t);
            }
            self.set_dk(keep);
        }
        // Heights of the layers per column, bottom to top: output (UI colour), then what the limiter removed (solid accent), then
        // what the clipper removed (hatched accent: every other column), stacked up to the pre-clip peak. They add up, so it does
        // not matter which of the two is larger. SRC GR shows the two removals alone from the baseline.
        let layers = |&(o, m, p): &(f32, f32, f32)| -> (f32, f32, f32) {
            if src == 0 {
                (hpx(o), hpx(m), hpx(p))
            } else {
                let l1 = hpx(m - o);
                (0.0, l1, (l1 + hpx(p - m)).min(span))
            }
        };
        if disp == 2 {
            // DISPLAY OFF: no waveform, the key underlay and the guides stay
        } else if solid {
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
            if src != 1 {
                self.setc(true);
                for (c, col) in cols.iter().enumerate() {
                    let cx = x + 1.0 + c as f32;
                    let (l0, l1, c1) = layers(col);
                    let seg = |lo: f32, hi: f32| {
                        if hi > lo {
                            if full {
                                self.cv.plot(cx, base - hi, 1.0, hi - lo);
                                self.cv.plot(cx, base + lo + 1.0, 1.0, hi - lo);
                            } else {
                                self.cv.plot(cx, base - hi, 1.0, hi - lo);
                            }
                        }
                    };
                    seg(l0, l1);
                    if c % 2 == 0 {
                        seg(l1, c1);
                    }
                }
            }
        } else {
            // outline: a 1 px stroke along each layer's top, joined to the previous column so steep edges stay connected: the
            // output in the UI colour, the limiter's removal as an accent stroke, the clipper's as a dotted accent stroke
            let stroke = |s: &mut Self, accent: bool, tops: &[Option<f32>], mirror: bool| {
                s.setc(accent);
                let mut prev: Option<f32> = None;
                for (c, t) in tops.iter().enumerate() {
                    let cx = x + 1.0 + c as f32;
                    if let Some(t) = *t {
                        let p = prev.unwrap_or(t);
                        let (lo, hi) = (t.min(p), t.max(p));
                        s.cv.plot(cx, base - hi, 1.0, hi - lo + 1.0);
                        if mirror {
                            s.cv.plot(cx, base + lo, 1.0, hi - lo + 1.0);
                        }
                    }
                    prev = *t;
                }
            };
            if src < 2 {
                let tops: Vec<Option<f32>> = cols.iter().map(|&(o, _, _)| Some(hpx(o))).collect();
                stroke(self, false, &tops, full);
            }
            if src != 1 {
                let lim: Vec<Option<f32>> = cols.iter().map(|col| { let (l0, l1, _) = layers(col); if l1 > l0 { Some(l1) } else { None } }).collect();
                stroke(self, true, &lim, full);
                let clip: Vec<Option<f32>> = cols.iter().enumerate().map(|(c, col)| { let (_, l1, c1) = layers(col); if c1 > l1 && c % 2 == 0 { Some(c1) } else { None } }).collect();
                stroke(self, true, &clip, full);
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
        self.scope_guides(x, w, base, span, zoom, full);
        if dragging {
            let t = if key { format!("WIN {}  THR {:.1}dB", WIN_L[win], self.sget(S_THRESH)) } else { format!("WIN {}", WIN_L[win]) };
            let tw = self.cv.text_w_n(&t);
            self.cv.setbg();
            self.cv.fill(x + 4.0, y + 4.0, tw + 8.0, 13.0);
            self.setc(false);
            self.cv.boxr(x + 4.0, y + 4.0, tw + 8.0, 13.0);
            self.cv.set_font(1);
            self.cv.text_n(x + 8.0, y + 8.0, &t);
        }
    }

    /// Dashed guide lines over the scope: THR = THRESHOLD (accent), where the gate opens; CLOSE = THRESHOLD - HYSTERESIS
    /// (faint), where it closes again. Both are key levels: they line up with the waveform when the key is the input (SC INT)
    /// and nothing is in the way (no key filters, no saturation before the gate). Left out under MIDI and above the scope's
    /// ceiling.
    fn scope_guides(&mut self, x: f32, w: f32, base: f32, span: f32, zoom: f32, full: bool) {
        let d = self.env.dsp;
        if d.gate_src == satverb_dsp::chain::SRC_MIDI || d.gate_src == satverb_dsp::chain::SRC_ARP || !d.gate_on {
            return;
        }
        let db = |v: f64| 10f64.powf(v / 20.0) as f32;
        let mut lines: Vec<(f32, &str, bool, f32)> = vec![(db(d.gate_thresh_db), "THR", true, 0.0)];
        if d.gate_hyst_db > 0.05 {
            lines.push((db(d.gate_thresh_db - d.gate_hyst_db), "CLOSE", false, 0.5));
        }
        let keep = self.dk;
        self.cv.set_font(1);
        for &(lvl, lbl, accent, faint) in lines.iter() {
            if lvl * zoom >= 1.0 || lvl <= 0.0 {
                continue;
            }
            let off = (lvl * zoom * span).floor();
            self.set_dk(if faint > 0.0 { keep * faint } else { keep });
            self.setc(accent);
            let mut sx = x + 1.0;
            while sx < x + w - 1.0 {
                let sw = 3.0f32.min(x + w - 1.0 - sx);
                self.cv.fill(sx, base - off, sw, 1.0);
                if full {
                    self.cv.fill(sx, base + off, sw, 1.0);
                }
                sx += 6.0;
            }
            // THR at the right above its line, CLOSE at the left under its line
            if accent {
                let ly = if off + 10.0 < span { base - off - 9.0 } else { base - off + 3.0 };
                self.cv.textr(x, ly, w - 4.0, lbl);
            } else {
                let ly = if off > 10.0 { base - off + 3.0 } else { base - off - 9.0 };
                self.cv.text(x + 4.0, ly, lbl);
            }
        }
        self.set_dk(keep);
        self.setc(false);
    }

    /// Settings under the scope, five equal sliders: DISPLAY, SRC and WAVE cycle on click (wheel steps); WIN and CEIL are drag
    /// sliders (stepped).
    pub(super) fn scope_row(&mut self, x: f32, y: f32, w_all: f32) {
        let h = 17.0;
        let sw = ((w_all + 4.0) / 5.0).floor();
        let mut cx = x;
        for (lbl, names, shift, bits) in [("DISPLAY", &DISPLAY[..], 13u32, 3i32), ("SRC", &SRC[..], 1, 3), ("WAVE", &WAVE[..], 3, 1)] {
            let w = sw;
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
            let cur = self.sc_get(shift, bits).min(n - 1);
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
        for (k, lbl, shift, bits, n) in [(0usize, "WIN", 4u32, 15i32, WIN_S.len()), (1, "CEIL", 8, 31, CEIL_N)] {
            let w = if k == 1 { x + w_all - cx } else { sw };
            let act = 1142 + k as i32;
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
        // k = 3.7 buckets per column (a fractional window), the same columns read at three different heads
        let k = 3.7;
        let head0 = ring.head();
        let before: Vec<_> = (400..420).map(|j| scope_col(&ring, head0, j, k)).collect();
        for i in 2000..2013 {
            ring.push(val(i), val(i) * 1.5);
        }
        let after: Vec<_> = (400..420).map(|j| scope_col(&ring, ring.head(), j, k)).collect();
        assert_eq!(before, after);
        // and a column reads the maximum of the buckets it spans
        let (o, _, _) = scope_col(&ring, ring.head(), 500, k);
        // column 500 spans buckets [1850, floor(1853.7)) = 1850..1853
        let want = (1850..1853).map(val).fold(0.0f32, f32::max);
        assert!((o - want).abs() < 1e-6, "{o} vs {want}");
    }
}
