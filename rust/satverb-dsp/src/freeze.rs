//! The LOOP freeze (FreezeDelay.jsfx, docs/referenceJSFX): a recorder always runs; FREEZE captures the last WINDOW and loops
//! it, each pass through FRZ FILTER (a high-pass blended in, 200 Hz .. 3.2 kHz, thinning it pass after pass) and FRZ DECAY
//! (100 % = forever). Differences from the JSFX:
//! - no copy at the freeze edge (it copied up to 4 s in one sample): the first pass reads the recorder in place (safe: the
//!   recorder is longer than any window, so it overwrites a captured sample only after it was read) and fills the loop buffer;
//! - 2 ms fades at the loop's ends against the seam click, 3 ms in and out on freeze and release.

use crate::blocks::{coef, OnePole};

pub struct Looper {
    rec: [Vec<f32>; 2],
    rmask: usize,
    w: usize,
    lp: [Vec<f32>; 2],
    active: bool,
    first: bool,
    start: usize,
    len: usize,
    pos: usize,
    edge: f64,
    g: f64,
    g_step: f64,
    hp: [OnePole; 2],
    sr: f64,
}

impl Looper {
    /// Windows up to 4 s.
    pub fn new(sr: f64) -> Self {
        let rn = ((4.5 * sr) as usize).next_power_of_two();
        let ln = (4.0 * sr) as usize + 8;
        Self {
            rec: [vec![0.0; rn], vec![0.0; rn]],
            rmask: rn - 1,
            w: 0,
            lp: [vec![0.0; ln], vec![0.0; ln]],
            active: false,
            first: false,
            start: 0,
            len: 1,
            pos: 0,
            edge: 1.0,
            g: 0.0,
            g_step: 1.0 / (0.003 * sr),
            hp: [OnePole::default(); 2],
            sr,
        }
    }

    pub fn clear(&mut self) {
        self.rec.iter_mut().for_each(|b| b.fill(0.0));
        self.active = false;
        self.g = 0.0;
    }

    /// The loop's level 0..1 (it ramps in and out): what the dry / verb input give up to it.
    pub fn level(&self) -> f64 {
        self.g
    }

    /// Loop position 0..1 while it plays (the viz marker).
    pub fn playing(&self) -> Option<f64> {
        self.active.then(|| self.pos as f64 / self.len as f64)
    }

    /// One sample: `x` is recorded; `frozen` holds the loop (a rising edge captures `window_ms`). Returns the loop's output
    /// (already scaled by its level).
    #[inline]
    pub fn tick(&mut self, x: [f64; 2], frozen: bool, window_ms: f64, filter: f64, decay: f64) -> [f64; 2] {
        // the window that ends just before the freeze edge
        if frozen && !self.active {
            self.len = ((window_ms * 0.001 * self.sr) as usize).clamp(64, self.lp[0].len() - 1);
            self.start = (self.w + self.rmask + 1 - self.len) & self.rmask;
            self.pos = 0;
            self.first = true;
            self.active = true;
            self.edge = (0.002 * self.sr).min(self.len as f64 / 4.0);
            self.hp.iter_mut().for_each(|h| h.reset());
        }
        for c in 0..2 {
            self.rec[c][self.w] = x[c] as f32;
        }
        self.w = (self.w + 1) & self.rmask;
        if !self.active {
            return [0.0; 2];
        }
        self.g = if frozen { (self.g + self.g_step).min(1.0) } else { (self.g - self.g_step).max(0.0) };
        let f = filter.clamp(0.0, 1.0);
        let a = coef(200.0 + 3000.0 * f, self.sr);
        let mut out = [0.0; 2];
        for c in 0..2 {
            let v = if self.first {
                let p = self.pos as f64;
                let e = (p / self.edge).min((self.len as f64 - p) / self.edge).min(1.0);
                self.rec[c][(self.start + self.pos) & self.rmask] as f64 * e
            } else {
                self.lp[c][self.pos] as f64
            };
            let h = self.hp[c].hp(v, a);
            self.lp[c][self.pos] = ((v + (h - v) * f) * decay.clamp(0.0, 1.0)) as f32;
            out[c] = v * self.g;
        }
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
            self.first = false;
        }
        if !frozen && self.g <= 0.0 {
            self.active = false;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_loops_the_last_window_and_releases() {
        let sr = 48000.0;
        let mut l = Looper::new(sr);
        // a ramp: sample i = i
        for i in 0..48000 {
            l.tick([i as f64, 0.0], false, 100.0, 0.0, 1.0);
        }
        // freeze: the last 100 ms (4800 samples) come back, then again
        let mut y = Vec::new();
        for _ in 0..4800 * 3 {
            y.push(l.tick([0.0, 0.0], true, 100.0, 0.0, 1.0)[0]);
        }
        let n = 4800;
        // mid-window, full level: the captured sample, first pass and later passes alike
        for pass in 0..3 {
            let v = y[pass * n + 2400];
            assert!((v - (48000.0 - 4800.0 + 2400.0)).abs() < 1e-6 * 48000.0, "pass {pass}: {v}");
        }
        // released: it fades out in 3 ms and stops
        for _ in 0..200 {
            l.tick([0.0, 0.0], false, 100.0, 0.0, 1.0);
        }
        assert_eq!(l.level(), 0.0);
        assert!(l.playing().is_none());
    }

    #[test]
    fn decay_shrinks_each_pass() {
        let sr = 48000.0;
        let mut l = Looper::new(sr);
        for _ in 0..10000 {
            l.tick([1.0, 1.0], false, 50.0, 0.0, 0.5);
        }
        let mut peaks = [0.0f64; 3];
        for i in 0..2400 * 3 {
            let v = l.tick([0.0, 0.0], true, 50.0, 0.0, 0.5)[0];
            peaks[i / 2400] = peaks[i / 2400].max(v.abs());
        }
        assert!((peaks[1] / peaks[0] - 0.5).abs() < 0.01 && (peaks[2] / peaks[1] - 0.5).abs() < 0.01, "{peaks:?}");
    }
}
