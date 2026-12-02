//! The gate core: the key detector (peak or RMS) and the gate state machine (threshold + hysteresis, HOLD, ATTACK / RELEASE).
//! Its output is the gate envelope 0 (closed) .. 1 (open); REDUCTION and INVERT turn that into a gain in the engine.
//! Design: docs/internal/SatGate_spec.md, sections 2 and 4.3.
//!
//! - ATTACK is a linear ramp: from closed to fully open in exactly ATTACK ms (a retrigger ramps up from where it is).
//! - RELEASE is an exponential fall that reaches -60 dB (0.001) of the envelope after RELEASE ms.
//! - HOLD keeps the gate open while the key is under the close threshold (THRESHOLD - HYSTERESIS), restarting whenever it
//!   comes back over it.

use satcomp_dsp::level::one_pole;

/// Release of the peak detector (RMS SIZE 0), seconds: bridges the zero crossings of a low tone so the gate does not chatter.
pub const PEAK_RELEASE_S: f64 = 0.010;

#[derive(Clone, Copy, Debug)]
pub struct Detector {
    peak_mode: bool,
    pk: f64,
    pk_rel: f64,
    ms: f64,
    rms_c: f64,
}

impl Default for Detector {
    fn default() -> Self {
        Self { peak_mode: true, pk: 0.0, pk_rel: one_pole(48000.0, PEAK_RELEASE_S), ms: 0.0, rms_c: 0.0 }
    }
}

impl Detector {
    /// `rms_ms` 0 = peak.
    pub fn set(&mut self, rms_ms: f64, sr: f64) {
        self.peak_mode = rms_ms <= 0.0;
        self.pk_rel = one_pole(sr, PEAK_RELEASE_S);
        if !self.peak_mode {
            self.rms_c = one_pole(sr, rms_ms * 1e-3);
        }
    }

    /// |key| in, level out (linear, peak-referenced: a steady sine reads its peak in both modes).
    #[inline]
    pub fn step(&mut self, a: f64) -> f64 {
        if self.peak_mode {
            self.pk = if a > self.pk { a } else { self.pk + (a - self.pk) * self.pk_rel };
            self.pk
        } else {
            self.ms += (a * a - self.ms) * self.rms_c;
            self.ms.max(0.0).sqrt() * std::f64::consts::SQRT_2
        }
    }

    pub fn reset(&mut self) {
        self.pk = 0.0;
        self.ms = 0.0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Gate {
    thr_open: f64,
    thr_close: f64,
    hold_n: u32,
    hold_cnt: u32,
    att_step: f64,
    rel_k: f64,
    /// the gate is open (the key is over the threshold, or within HOLD of it)
    pub open: bool,
    /// the gate opened on this sample (a trigger: envelope start, MIDI out)
    pub opened: bool,
    /// the gate envelope, 0 closed .. 1 open
    pub env: f64,
}

impl Default for Gate {
    fn default() -> Self {
        Self { thr_open: 0.01, thr_close: 0.007, hold_n: 0, hold_cnt: 0, att_step: 1.0, rel_k: 0.0, open: false, opened: false, env: 0.0 }
    }
}

impl Gate {
    pub fn set(&mut self, thresh_db: f64, hyst_db: f64, attack_ms: f64, hold_ms: f64, release_ms: f64, sr: f64) {
        self.thr_open = 10f64.powf(thresh_db / 20.0);
        self.thr_close = 10f64.powf((thresh_db - hyst_db.max(0.0)) / 20.0);
        self.hold_n = (hold_ms.max(0.0) * 1e-3 * sr).round() as u32;
        let a = attack_ms.max(0.0) * 1e-3 * sr;
        self.att_step = if a <= 1.0 { 1.0 } else { 1.0 / a };
        // exp(-t / tau) = 0.001 at t = RELEASE
        let r = (release_ms.max(0.01) * 1e-3 * sr).max(1.0);
        self.rel_k = (-(1000f64.ln()) / r).exp();
    }

    pub fn reset(&mut self) {
        self.open = false;
        self.opened = false;
        self.hold_cnt = 0;
        self.env = 0.0;
    }

    /// One sample from a key level (linear).
    #[inline]
    pub fn step_level(&mut self, level: f64) -> f64 {
        self.step(level > self.thr_open, level >= self.thr_close)
    }

    /// One sample from a held state (MIDI: a matching note is down). Opens and stays open while held, HOLD after it.
    #[inline]
    pub fn step_held(&mut self, held: bool) -> f64 {
        self.step(held, held)
    }

    #[inline]
    fn step(&mut self, over_open: bool, over_close: bool) -> f64 {
        self.opened = false;
        if !self.open {
            if over_open {
                self.open = true;
                self.opened = true;
                self.hold_cnt = self.hold_n;
            }
        } else if over_close {
            self.hold_cnt = self.hold_n;
        } else if self.hold_cnt > 0 {
            self.hold_cnt -= 1;
        } else {
            self.open = false;
        }
        if self.open {
            self.env = (self.env + self.att_step).min(1.0);
        } else {
            self.env *= self.rel_k;
            if self.env < 1e-9 {
                self.env = 0.0;
            }
        }
        self.env
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48000.0;

    fn gate(th: f64, hy: f64, a: f64, h: f64, r: f64) -> Gate {
        let mut g = Gate::default();
        g.set(th, hy, a, h, r, SR);
        g
    }

    #[test]
    fn opens_over_the_threshold_and_closes_under_threshold_minus_hysteresis() {
        let mut g = gate(-20.0, 6.0, 0.0, 0.0, 1.0);
        let db = |d: f64| 10f64.powf(d / 20.0);
        g.step_level(db(-21.0));
        assert!(!g.open);
        g.step_level(db(-19.0));
        assert!(g.open && g.opened);
        // between the two thresholds: stays open
        for _ in 0..1000 {
            g.step_level(db(-24.0));
        }
        assert!(g.open && !g.opened);
        g.step_level(db(-27.0));
        assert!(!g.open);
        // and does not reopen until it is over the open threshold again
        g.step_level(db(-24.0));
        assert!(!g.open);
    }

    #[test]
    fn no_chatter_on_a_level_held_at_the_threshold_with_noise() {
        let mut g = gate(-20.0, 3.0, 0.0, 0.0, 10.0);
        let mut opens = 0;
        let mut s = 1u64;
        for _ in 0..48000 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let n = ((s >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 2.0; // +-1 dB of wobble
            g.step_level(10f64.powf((-20.0 + n) / 20.0));
            if g.opened {
                opens += 1;
            }
        }
        assert_eq!(opens, 1, "hysteresis wider than the wobble: one open, no chatter");
    }

    #[test]
    fn attack_reaches_fully_open_in_exactly_attack_ms() {
        let mut g = gate(-20.0, 3.0, 10.0, 0.0, 100.0);
        let n = (0.010 * SR) as usize;
        for i in 0..n {
            let e = g.step_level(1.0);
            if i + 1 < n {
                assert!(e < 1.0, "{i}: {e}");
            }
        }
        assert!((g.env - 1.0).abs() < 1e-9);
    }

    #[test]
    fn release_falls_to_minus_60_db_in_release_ms_after_hold() {
        let mut g = gate(-20.0, 3.0, 0.0, 20.0, 100.0);
        g.step_level(1.0);
        let hold = (0.020 * SR) as usize;
        for _ in 0..hold {
            g.step_level(0.0);
        }
        assert_eq!(g.env, 1.0, "HOLD keeps it fully open");
        let rel = (0.100 * SR) as usize;
        for _ in 0..=rel {
            g.step_level(0.0);
        }
        let db = 20.0 * g.env.log10();
        assert!((db + 60.0).abs() < 0.5, "{db}");
    }

    #[test]
    fn hold_restarts_while_the_key_comes_back() {
        let mut g = gate(-20.0, 0.0, 0.0, 5.0, 1.0);
        g.step_level(1.0);
        let h = (0.005 * SR) as usize;
        for _ in 0..3 {
            for _ in 0..h - 10 {
                g.step_level(0.0);
            }
            g.step_level(1.0);
        }
        assert!(g.open && g.env == 1.0);
    }

    #[test]
    fn midi_held_opens_and_hold_follows_the_note_off() {
        let mut g = gate(0.0, 0.0, 0.0, 1.0, 1.0);
        g.step_held(true);
        assert!(g.opened);
        for _ in 0..47 {
            g.step_held(false);
        }
        assert!(g.open, "within HOLD after the note-off");
        g.step_held(false);
        g.step_held(false);
        assert!(!g.open);
    }

    #[test]
    fn peak_and_rms_read_a_sine_alike() {
        let mut p = Detector::default();
        p.set(0.0, SR);
        let mut r = Detector::default();
        r.set(5.0, SR);
        // over the last cycles: the peak reads the peak at its top and bridges the zero crossings; RMS reads it steadily
        let (mut p_hi, mut p_lo, mut r_hi, mut r_lo) = (0.0f64, 1.0f64, 0.0f64, 1.0f64);
        for i in 0..48000 {
            let x = (2.0 * std::f64::consts::PI * 200.0 * i as f64 / SR).sin() * 0.5;
            let (lp, lr) = (p.step(x.abs()), r.step(x.abs()));
            if i >= 48000 - 960 {
                (p_hi, p_lo, r_hi, r_lo) = (p_hi.max(lp), p_lo.min(lp), r_hi.max(lr), r_lo.min(lr));
            }
        }
        assert!(p_hi <= 0.5 && p_hi > 0.499 && p_lo > 0.3, "peak {p_lo}..{p_hi}");
        assert!(r_lo > 0.4 && r_hi < 0.6, "rms {r_lo}..{r_hi}");
    }
}
