//! MIDI out (spec 4.5 / 7.2): a note per gate opening and, with MAPPED CC / AT / PB, a continuous controller while it is open.
//!
//! The note-on goes out when the hit is heard (the gate opens on the undelayed key, the audio comes L.AHEAD + the
//! oversampler later), at least 1 ms after the opening so MAPPED VEL can read the hit's peak over that window. The note ends
//! when the gate closes (also delayed to the audio) or after NOTE LEN. The controllers follow the key as the detector hears
//! it, through SMOOTH; on close they return to the bottom of the output range. Allocation-free: the block's messages go in
//! a fixed-capacity list the shell drains.

use crate::params::*;
use satcomp_dsp::level::one_pole;

/// One outgoing MIDI message. `ch` 1..16; PB `val` 0..16383 (8192 = centre).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiMsg {
    On { note: u8, ch: u8, vel: u8 },
    Off { note: u8, ch: u8 },
    Cc { ch: u8, cc: u8, val: u8 },
    At { ch: u8, val: u8 },
    Pb { ch: u8, val: u16 },
}

/// A message at a sample offset in the block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiOut {
    pub at: usize,
    pub msg: MidiMsg,
}

/// The most messages one block holds (the rest are dropped: a block never needs this many).
pub const MIDI_OUT_CAP: usize = 256;
/// The controllers are re-read every this many samples.
const CTL_EVERY: u32 = 32;

pub struct MidiOutState {
    pub out: Vec<MidiOut>,
    /// the sample clock
    now: u64,
    /// a note-on waiting for its moment (the opening + the delay), and the key's peak since the opening
    pend: Option<u64>,
    pend_pk: f64,
    pend_vel: f64,
    /// the sounding note and when it ends (None = at the gate's close)
    sounding: Option<(u8, u8)>,
    off_at: Option<u64>,
    was_open: bool,
    /// the controller: the value in use 0..1, the last one sent, the slew, the countdown to the next read
    ctl_s: f64,
    ctl_sent: i32,
    ctl_c: f64,
    ctl_n: u32,
    ctl_key: (i32, i32, i32),
}

impl Default for MidiOutState {
    fn default() -> Self {
        Self {
            out: Vec::with_capacity(MIDI_OUT_CAP),
            now: 0,
            pend: None,
            pend_pk: 0.0,
            pend_vel: 0.0,
            sounding: None,
            off_at: None,
            was_open: false,
            ctl_s: 0.0,
            ctl_sent: -1,
            ctl_c: 1.0,
            ctl_n: 0,
            ctl_key: (-1, -1, -1),
        }
    }
}

impl MidiOutState {
    fn send(&mut self, at: usize, msg: MidiMsg) {
        if self.out.len() < MIDI_OUT_CAP {
            self.out.push(MidiOut { at, msg });
        }
    }

    /// End the sounding note now.
    pub fn release(&mut self, at: usize) {
        if let Some((note, ch)) = self.sounding.take() {
            self.send(at, MidiMsg::Off { note, ch });
        }
        self.off_at = None;
        self.pend = None;
    }

    /// One sample. `at` = the offset in the block; `open` / `opened` = the gate (or ARP's square); `ka` = the key level the
    /// detector hears (linear); `vel` = the velocity source's velocity 0..1 (None for the audio sources); `delay` = the audio's
    /// latency in samples.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn tick(&mut self, p: &GateParams, at: usize, open: bool, opened: bool, ka: f64, vel: Option<f64>, delay: usize, sr: f64) {
        self.now += 1;
        let now = self.now;
        if p.out_mode == OUT_AUDIO {
            if self.sounding.is_some() || self.pend.is_some() {
                self.release(at);
            }
            self.was_open = open;
            return;
        }
        let win = ((sr * 1e-3) as u64).max(1);
        if opened {
            self.pend = Some(now + (delay as u64).max(win));
            self.pend_pk = 0.0;
            self.pend_vel = vel.unwrap_or(0.0);
        }
        if self.pend.is_some() {
            self.pend_pk = self.pend_pk.max(ka);
            if let Some(v) = vel {
                self.pend_vel = self.pend_vel.max(v);
            }
        }
        // the close, as heard
        if self.was_open && !open && p.note_len <= 0.0 && (self.sounding.is_some() || self.pend.is_some()) {
            let due = now + delay as u64;
            self.off_at = Some(self.pend.map_or(due, |d| due.max(d + 1)));
        }
        self.was_open = open;
        if let Some(d) = self.pend {
            if now >= d {
                self.pend = None;
                if let Some((note, ch)) = self.sounding.take() {
                    self.send(at, MidiMsg::Off { note, ch });
                }
                let y = if p.map_mode == MAP_MAPPED && p.map_target == TGT_VEL {
                    if vel.is_some() { p.map_unit(self.pend_vel) } else { p.map_db(20.0 * self.pend_pk.max(1e-9).log10()) }
                } else {
                    p.map_vel as f64 / 127.0
                };
                let v = (y * 127.0).round().clamp(1.0, 127.0) as u8;
                let (note, ch) = (p.out_note.clamp(0, 127) as u8, p.out_ch.clamp(1, 16) as u8);
                self.send(at, MidiMsg::On { note, ch, vel: v });
                self.sounding = Some((note, ch));
                if p.note_len > 0.0 {
                    self.off_at = Some(now + ((p.note_len * 1e-3 * sr) as u64).max(1));
                } else if self.off_at.is_some_and(|o| o <= now) {
                    self.off_at = Some(now + 1);
                }
            }
        }
        if let Some(o) = self.off_at {
            if now >= o {
                self.off_at = None;
                if let Some((note, ch)) = self.sounding.take() {
                    self.send(at, MidiMsg::Off { note, ch });
                }
            }
        }
        // MAPPED CC / AT / PB: continuous
        if p.map_mode == MAP_MAPPED && p.map_target != TGT_VEL {
            let key = (p.map_target, p.map_cc, p.out_ch);
            if key != self.ctl_key {
                self.ctl_key = key;
                self.ctl_sent = -1;
                self.ctl_c = if p.map_smooth <= 0.0 { 1.0 } else { one_pole(sr, p.map_smooth * 1e-3) };
            }
            let target = if open {
                match vel {
                    Some(v) => p.map_unit(v),
                    None => p.map_db(20.0 * ka.max(1e-9).log10()),
                }
            } else {
                p.map_unit(0.0)
            };
            self.ctl_s += (target - self.ctl_s) * self.ctl_c;
            self.ctl_n += 1;
            if self.ctl_n >= CTL_EVERY {
                self.ctl_n = 0;
                let ch = p.out_ch.clamp(1, 16) as u8;
                let (q, msg) = match p.map_target {
                    TGT_PB => {
                        let v = (self.ctl_s * 16383.0).round().clamp(0.0, 16383.0) as u16;
                        (v as i32, MidiMsg::Pb { ch, val: v })
                    }
                    TGT_AT => {
                        let v = (self.ctl_s * 127.0).round().clamp(0.0, 127.0) as u8;
                        (v as i32, MidiMsg::At { ch, val: v })
                    }
                    _ => {
                        let v = (self.ctl_s * 127.0).round().clamp(0.0, 127.0) as u8;
                        (v as i32, MidiMsg::Cc { ch, cc: p.map_cc.clamp(0, 127) as u8, val: v })
                    }
                };
                if q != self.ctl_sent {
                    self.ctl_sent = q;
                    self.send(at, msg);
                }
            }
        } else {
            self.ctl_key = (-1, -1, -1);
        }
    }
}
