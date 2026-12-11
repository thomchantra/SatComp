//! The drawn envelope (ENV tab, build step 5 of docs/internal/SatGate_spec.md): with ENVELOPE MODE on it replaces the gate's
//! ATTACK / HOLD / RELEASE shape. The gate still decides when it fires (threshold, hysteresis, HOLD, or a MIDI note).
//!
//! - ONE-SHOT: each trigger plays the curve once over LENGTH, then it rests at the curve's end value until the next one.
//! - CYCLE: the curve repeats while the gate is open; when it closes the envelope falls to closed (through SMOOTH).
//! - OFFSET shifts the start against the hit as heard: the trigger comes LOOKAHEAD ms before the hit reaches the output (the key
//!   is not delayed), so the start waits LOOKAHEAD + OFFSET; OFFSET can go down to -LOOKAHEAD (the envelope starts with the key).
//! - FREE = LENGTH in ms, SYNC = a host division (from the tempo; the cycle restarts on each trigger).
//! - SMOOTH slews the output (0 = none, 100 % = 50 ms), against clicks at sharp corners; a step drawing (SQR) gets 0.5 ms
//!   at least.

use satcomp_dsp::level::one_pole;
use satcomp_dsp::shapers::Curve;

/// The least slew of a step drawing (SQR), in seconds.
pub const STEP_SLEW_S: f64 = 0.0005;

#[derive(Clone, Copy, Debug)]
pub struct EnvPlayer {
    /// position in the curve, 0..1
    pos: f64,
    running: bool,
    /// samples until a triggered start (the offset), or none pending
    wait: Option<u32>,
    inc: f64,
    delay: u32,
    sm_c: f64,
    out: f64,
    rest: f64,
    /// time warp: the curve is read at pos^warp (1 = as drawn; < 1 leans it forward, > 1 backward)
    pub warp: f64,
}

impl Default for EnvPlayer {
    fn default() -> Self {
        Self { pos: 0.0, running: false, wait: None, inc: 0.0, delay: 0, sm_c: 1.0, out: 0.0, rest: 0.0, warp: 1.0 }
    }
}

/// Curve value at `pos` (0..1) as an envelope level 0..1.
#[inline]
pub fn level(c: &Curve, pos: f64) -> f64 {
    ((c.eval(2.0 * pos.clamp(0.0, 1.0) - 1.0) + 1.0) * 0.5).clamp(0.0, 1.0)
}

impl EnvPlayer {
    /// `len_s` the envelope's length in seconds, `delay` the start delay in samples (LOOKAHEAD + OFFSET, >= 0), `smooth` 0..1.
    pub fn set(&mut self, len_s: f64, delay: u32, smooth: f64, curve: &Curve, sr: f64) {
        self.inc = 1.0 / (len_s.max(0.001) * sr);
        self.delay = delay;
        let s = smooth.clamp(0.0, 1.0);
        // steps (SQR) jump at every riser: a floor of 0.5 ms keeps them sharp without the click
        let t = (s * s * 0.05).max(if curve.step { STEP_SLEW_S } else { 0.0 });
        self.sm_c = if t <= 0.0 { 1.0 } else { one_pole(sr, t) };
        self.rest = level(curve, 1.0);
    }

    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.running = false;
        self.wait = None;
        self.out = 0.0;
    }

    /// Where it is playing: the position 0..1, or None at rest (the editor's playhead).
    pub fn playing(&self) -> Option<f64> {
        if self.running {
            Some(self.pos)
        } else {
            None
        }
    }

    /// One sample. `opened` = the gate opened on this sample (a trigger), `open` = it is open now, `cycle` = CYCLE mode.
    #[inline]
    pub fn step(&mut self, curve: &Curve, opened: bool, open: bool, cycle: bool) -> f64 {
        if opened {
            self.wait = Some(self.delay);
        }
        if let Some(w) = self.wait {
            if w == 0 {
                self.wait = None;
                self.running = true;
                self.pos = 0.0;
            } else {
                self.wait = Some(w - 1);
            }
        }
        let target = if self.running {
            let v = level(curve, if self.warp == 1.0 { self.pos } else { self.pos.powf(self.warp) });
            self.pos += self.inc;
            if self.pos >= 1.0 {
                if cycle {
                    self.pos -= 1.0;
                } else {
                    self.running = false;
                }
            }
            if cycle && !open && self.wait.is_none() {
                self.running = false;
            }
            v
        } else if cycle {
            0.0
        } else {
            self.rest
        };
        self.out += (target - self.out) * self.sm_c;
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48000.0;

    fn ramp_down() -> Curve {
        Curve::from_points_bends(&[(-1.0, 1.0), (1.0, -1.0)], &[], true)
    }

    #[test]
    fn one_shot_plays_the_curve_once_over_length_then_rests() {
        let c = ramp_down();
        let mut e = EnvPlayer::default();
        e.set(0.1, 0, 0.0, &c, SR);
        let n = (0.1 * SR) as usize;
        let first = e.step(&c, true, true, false);
        assert!((first - 1.0).abs() < 1e-9);
        let mut v = first;
        for _ in 1..n / 2 {
            v = e.step(&c, false, true, false);
        }
        assert!((v - 0.5).abs() < 0.01, "half way down: {v}");
        for _ in 0..n {
            v = e.step(&c, false, true, false);
        }
        assert!(v.abs() < 1e-9 && e.playing().is_none(), "done, resting at the end value");
    }

    #[test]
    fn the_start_waits_for_the_offset() {
        let c = ramp_down();
        let mut e = EnvPlayer::default();
        e.set(0.1, 100, 0.0, &c, SR);
        assert_eq!(e.step(&c, true, true, false), 0.0);
        for _ in 0..99 {
            assert_eq!(e.step(&c, false, true, false), 0.0);
        }
        assert!((e.step(&c, false, true, false) - 1.0).abs() < 1e-9, "starts exactly 100 samples after the trigger");
    }

    #[test]
    fn cycle_repeats_while_open_and_closes_with_the_gate() {
        let c = ramp_down();
        let mut e = EnvPlayer::default();
        e.set(0.01, 0, 0.0, &c, SR);
        let n = (0.01 * SR) as usize;
        e.step(&c, true, true, true);
        let mut tops = 0;
        let mut last = 1.0;
        for _ in 0..n * 5 + 10 {
            let v = e.step(&c, false, true, true);
            if v > last + 0.5 {
                tops += 1; // wrapped back to the top
            }
            last = v;
        }
        assert_eq!(tops, 5);
        let v = e.step(&c, false, false, true);
        assert!(v < 1.0 && e.playing().is_none());
        assert_eq!(e.step(&c, false, false, true), 0.0);
    }

    #[test]
    fn smooth_slews_the_output() {
        let c = Curve::from_points_bends(&[(-1.0, 1.0), (1.0, 1.0)], &[], true);
        let mut e = EnvPlayer::default();
        e.set(1.0, 0, 0.5, &c, SR);
        let v = e.step(&c, true, true, false);
        assert!(v > 0.0 && v < 0.01, "a jump to 1 is slewed: {v}");
    }
}
