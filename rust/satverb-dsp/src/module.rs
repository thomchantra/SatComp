//! What the three chain modules (DELAY, REVERB, TEXTURE) share: the context they are set with, the TAIL freeze state they
//! tick with, the fade used to swap a mode / algo, and the module MIX.

use satgate_dsp::params::DIV_BEATS;

/// Set-time context.
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub sr: f64,
    pub bpm: f64,
    /// the OS dropdown (0 off, 1 x2, 2 x4) for every sat stage
    pub os: i32,
    /// TAIL freeze targets: loop gain (FRZ DECAY) and the loop high-pass coefficient (FRZ FILTER, 0 = none)
    pub frz_tg: f64,
    pub frz_hp: f64,
}

impl Ctx {
    pub fn new(sr: f64) -> Self {
        Self { sr, bpm: 120.0, os: 0, frz_tg: 1.0, frz_hp: 0.0 }
    }

    /// A time in ms, FREE or a SYNC division at the tempo.
    pub fn time_ms(&self, sync: bool, ms: f64, div: usize) -> f64 {
        if sync {
            DIV_BEATS[div.min(DIV_BEATS.len() - 1)] * 60000.0 / self.bpm
        } else {
            ms
        }
    }
}

/// Fade out, swap (the caller clears), fade back in: 10 ms each way.
pub struct Swap {
    pub cur: u8,
    pending: Option<u8>,
    g: f64,
    step: f64,
    /// nothing played yet: a change lands at once
    pub fresh: bool,
}

impl Swap {
    pub fn new(cur: u8, sr: f64) -> Self {
        Self { cur, pending: None, g: 1.0, step: 1.0 / (0.01 * sr), fresh: true }
    }

    pub fn request(&mut self, v: u8) -> bool {
        if v == self.cur && self.pending.is_none() {
            return false;
        }
        if self.fresh {
            self.cur = v;
            self.pending = None;
            return true;
        }
        self.pending = Some(v);
        false
    }

    /// Per sample: the gain to apply, and whether the swap happened now (the caller clears and reconfigures).
    #[inline]
    pub fn step(&mut self) -> (f64, bool) {
        self.fresh = false;
        if let Some(n) = self.pending {
            self.g -= self.step;
            if self.g <= 0.0 {
                self.g = 0.0;
                self.cur = n;
                self.pending = None;
                return (0.0, true);
            }
        } else if self.g < 1.0 {
            self.g = (self.g + self.step).min(1.0);
        }
        (self.g, false)
    }
}

/// Equal-power dry / wet gains for a module MIX 0..1.
pub fn mix_gains(mix: f64) -> (f64, f64) {
    let m = mix.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
    (m.cos(), m.sin())
}

/// A module's OUT (dB) as a gain.
pub fn out_gain(db: f64) -> f64 {
    10f64.powf(db.clamp(-60.0, 24.0) / 20.0)
}

/// The module output's per-side peaks since the editor last read them (its stereo meter), kept by every module.
#[derive(Clone, Copy, Default)]
pub struct OutPeaks(pub [f64; 2]);

impl OutPeaks {
    #[inline]
    pub fn feed(&mut self, y: [f64; 2]) {
        self.0[0] = self.0[0].max(y[0].abs());
        self.0[1] = self.0[1].max(y[1].abs());
    }

    pub fn take(&mut self) -> [f64; 2] {
        std::mem::take(&mut self.0)
    }
}

/// Mid / side width on a stereo pair (0 = mono, 1 = as is).
#[inline]
pub fn width(w: [f64; 2], amt: f64) -> [f64; 2] {
    let (m, s) = (0.5 * (w[0] + w[1]), 0.5 * (w[0] - w[1]) * amt.clamp(0.0, 1.0));
    [m + s, m - s]
}

/// Loop gain toward the freeze target as TAIL freeze `frz` rises.
#[inline]
pub fn frz_g(g: f64, frz: f64, tg: f64) -> f64 {
    if frz <= 0.0 {
        g
    } else {
        g + (tg - g) * frz
    }
}
