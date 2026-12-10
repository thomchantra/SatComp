//! The chain (spec 19, members + slots spec 21): three slots, each holding one member, and the gate, then the output column.
//!
//! ```text
//! in -> [looper: LOOP / L>VRB] -> slot 1 -> slot 2 -> slot 3 (GATE before any of them or after) -> MIX with the dry -> OUT GAIN
//! ```
//!
//! Members (21.1): DELAY, the six reverbs (ROOM .. VAST), VAPORIZE, SHIMMER, RESONATOR, each with its own parameters and
//! engine, each in at most one slot (a duplicate slot passes its input through). A member in no slot does not run. Changing
//! a slot's member crossfades (30 ms): the outgoing member fades out while the incoming one, cleared, fades in; a member that
//! only moves to another slot (a reorder) keeps its state. GATE / DUCK at the end acts on the whole chain (the classic gated
//! tail); before a slot it gates what feeds it, and that member rings out. A member off is skipped after a 10 ms fade (and
//! cleared, so it starts clean when it comes back). Global MIX is a linear crossfade between the dry and the chain's output.
//! FREEZE: TAIL holds every member's loop and fades the dry out (18.1); LOOP / L>VRB as in pass 1. CLEAR (a momentary
//! button, `clear`): fade the wet out, wipe every line, buffer and capture, fade back in.
//!
//! Pass 5 (spec 22): six more members (CHAMBER, TILE; BOUNCE, GRAIN DELAY in the DELAY family; RAIN, WATERDROP), IN GAIN at
//! the very input (the I meter reads after it), MUTE (the input into everything fades out, dry and chain alike, while the
//! tails ring on: not a bypass) and SOLO (per slot: the soloed slots run, the others pass their input through; the gate
//! still acts).
//!
//! Pass 6 (spec 23.2): the gate's key (DRY / EXT) runs through HP / LP and a peak / RMS detector; SOURCE ARP is an internal
//! square gate (FREE Hz or SYNC to the host's beat, DUTY = the open share of each period, SMOOTH tapers the edges) that
//! THRESHOLD .. RELEASE do not touch; RANGE and GATE | DUCK apply to every source. RESONATOR TRACK MIDI listens on the
//! gate's CH (one channel for both).

use crate::delay::{DelayModule, DelayParams};
use crate::freeze::Looper;
use crate::blocks::coef;
use crate::module::Ctx;
use crate::reverb::{ReverbModule, ReverbParams};
use crate::texture::{TextureModule, TextureParams};
use satcomp_dsp::keyinput::KeyInput;
use satcomp_dsp::level::one_pole;
use satcomp_dsp::shapers::Curve;
use satgate_dsp::env::{level as env_level, EnvPlayer};
use satgate_dsp::gate::{Detector, Gate};
use satgate_dsp::params::DIV_BEATS;

/// Members (spec 21.1, 22.4). The pass-4 ten keep their numbers (saved slots); pass 5's six follow. The families and the
/// menus' order come from `family` / `FAMILY_MEMBERS`, the engines from `reverb_algo` / `texture_algo`.
pub const M_DLY: u8 = 0;
pub const M_ROOM: u8 = 1;
pub const M_PLATE: u8 = 2;
pub const M_HALL: u8 = 3;
pub const M_CLOUD: u8 = 4;
pub const M_TANK: u8 = 5;
pub const M_VAST: u8 = 6;
pub const M_VAP: u8 = 7;
pub const M_SHM: u8 = 8;
pub const M_RSO: u8 = 9;
pub const M_CHAMBER: u8 = 10;
pub const M_TILE: u8 = 11;
pub const M_BOUNCE: u8 = 12;
pub const M_GDLY: u8 = 13;
pub const M_RAIN: u8 = 14;
pub const M_DROP: u8 = 15;
pub const MEMBERS: usize = 16;
/// HPF / LPF modes (`ChainParams::flt_mode`)
pub const FLT_MIX: u8 = 0;
pub const FLT_WET: u8 = 1;
pub const FLT_SIDE: u8 = 2;
pub const FLT_NAMES: [&str; 3] = ["MIX", "WET", "SIDE"];
/// An empty slot (a duplicate, or a value out of range).
pub const NONE: u8 = 255;
pub const MEMBER_NAMES: [&str; MEMBERS] = [
    "DELAY", "ROOM", "PLATE", "HALL", "CLOUD", "TANK", "VAST", "VAPORIZE", "SHIMMER", "RESONATOR", "CHAMBER", "TILE", "BOUNCE", "GRAIN DELAY",
    "RAIN", "WATERDROP",
];
/// The chips' short names.
pub const MEMBER_SHORT: [&str; MEMBERS] = ["DLY", "ROOM", "PLT", "HALL", "CLD", "TNK", "VST", "VAP", "SHM", "RSO", "CHM", "TILE", "BNC", "GDL", "RAIN", "DRP"];
/// Families: DELAY, REVERB, TEXTURE.
pub const FAM_DLY: u8 = 0;
pub const FAM_RVB: u8 = 1;
pub const FAM_TXT: u8 = 2;
pub const FAMILY_NAMES: [&str; 3] = ["DELAY", "REVERB", "TEXTURE"];

/// Each family's members in menu / stepping order.
pub const FAMILY_MEMBERS: [&[u8]; 3] = [
    &[M_DLY, M_BOUNCE, M_GDLY],
    &[M_ROOM, M_CHAMBER, M_TILE, M_PLATE, M_HALL, M_CLOUD, M_TANK, M_VAST],
    &[M_VAP, M_SHM, M_RSO, M_RAIN, M_DROP],
];

/// The family a member is shown in.
pub fn family(m: u8) -> u8 {
    match m {
        M_DLY | M_BOUNCE | M_GDLY => FAM_DLY,
        M_ROOM..=M_VAST | M_CHAMBER | M_TILE => FAM_RVB,
        _ => FAM_TXT,
    }
}

/// The engine kind a member runs on: the DELAY module, a ReverbModule or a TextureModule (BOUNCE / GRAIN DELAY are
/// TextureModule engines although they show in the DELAY family).
pub const ENG_DLY: u8 = 0;
pub const ENG_RVB: u8 = 1;
pub const ENG_TXT: u8 = 2;
pub fn engine(m: u8) -> u8 {
    match m {
        M_DLY => ENG_DLY,
        M_ROOM..=M_VAST | M_CHAMBER | M_TILE => ENG_RVB,
        _ => ENG_TXT,
    }
}

/// A reverb member's algo (`reverb::ROOM` .. `reverb::TILE`) / a texture-engine member's algo (`texture::VAPORIZE` ..
/// `texture::GRAIN_DELAY`).
pub fn reverb_algo(m: u8) -> u8 {
    match m {
        M_ROOM..=M_VAST => m - M_ROOM,
        M_CHAMBER => crate::reverb::CHAMBER,
        M_TILE => crate::reverb::TILE,
        _ => 0,
    }
}
pub fn texture_algo(m: u8) -> u8 {
    use crate::texture as t;
    match m {
        M_VAP..=M_RSO => m - M_VAP,
        M_RAIN => t::RAIN,
        M_DROP => t::WATERDROP,
        M_BOUNCE => t::BOUNCE,
        M_GDLY => t::GRAIN_DELAY,
        _ => 0,
    }
}

/// The member for a reverb algo / a texture-engine algo (the inverse of the two above).
pub fn reverb_member(a: u8) -> u8 {
    match a {
        crate::reverb::CHAMBER => M_CHAMBER,
        crate::reverb::TILE => M_TILE,
        a => M_ROOM + a.min(5),
    }
}
pub fn texture_member(a: u8) -> u8 {
    use crate::texture as t;
    match a {
        t::RAIN => M_RAIN,
        t::WATERDROP => M_DROP,
        t::BOUNCE => M_BOUNCE,
        t::GRAIN_DELAY => M_GDLY,
        a => M_VAP + a.min(2),
    }
}

pub const FRZ_TAIL: u8 = 0;
pub const FRZ_LOOP: u8 = 1;
pub const FRZ_LOOP_VERB: u8 = 2;
pub const GATE_GATE: u8 = 0;
pub const GATE_DUCK: u8 = 1;
pub const SRC_DRY: u8 = 0;
pub const SRC_EXT: u8 = 1;
pub const SRC_MIDI: u8 = 2;
pub const SRC_ARP: u8 = 3;

/// The ARP square's level at phase `ph` (0..1): open over [0, duty), the edges tapered over `w` (a share of the period)
/// with a raised cosine.
#[inline]
pub fn arp_shape(ph: f64, duty: f64, w: f64) -> f64 {
    let e = |t: f64| 0.5 - 0.5 * (std::f64::consts::PI * t.clamp(0.0, 1.0)).cos();
    if ph >= duty {
        0.0
    } else if ph < w {
        e(ph / w)
    } else if ph > duty - w {
        e((duty - ph) / w)
    } else {
        1.0
    }
}

/// The gate page's operation: the gate (ATTACK / HOLD / RELEASE) or a drawn envelope that the gate's trigger plays.
pub const OP_GATE: u8 = 0;
pub const OP_ENV: u8 = 1;
/// ENV MODE: ONE-SHOT plays once per trigger; RETRIG loops while the gate is open, restarting on each trigger; LOOP loops on the
/// RATE clock (the beat in SYNC) while the gate is open; CYCLE loops on the RATE clock whatever the gate does.
pub const ENV_ONESHOT: u8 = 0;
pub const ENV_RETRIG: u8 = 1;
pub const ENV_LOOP: u8 = 2;
pub const ENV_CYCLE: u8 = 3;

/// The drawn envelope when none was saved: a quick rise and a slow fall (SatGate's default).
pub fn default_env_curve() -> Curve {
    satgate_dsp::params::default_env_curve()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainParams {
    /// the members in slots 1..3 (M_*)
    pub slots: [u8; 3],
    /// where GATE / DUCK sits: 0 before slot 1 .. 3 after slot 3
    pub gate_pos: u8,
    pub delay: DelayParams,
    /// the reverb members, by reverb algo (ROOM .. VAST, CHAMBER, TILE)
    pub reverbs: [ReverbParams; RVB_N],
    /// the texture-engine members, by texture algo (VAPORIZE, SHIMMER, RESONATOR, RAIN, WATERDROP, BOUNCE, GRAIN DELAY)
    pub textures: [TextureParams; TXT_N],
    /// OS for every sat stage: 0 off, 1 x2, 2 x4
    pub os: i32,
    pub freeze: bool,
    pub frz_mode: u8,
    pub frz_sync: bool,
    pub frz_window_ms: f64,
    pub frz_div: usize,
    pub frz_filter: f64,
    pub frz_decay: f64,
    pub gate_on: bool,
    pub gate_mode: u8,
    pub gate_src: u8,
    pub gate_thresh_db: f64,
    pub gate_hyst_db: f64,
    pub gate_attack_ms: f64,
    pub gate_hold_ms: f64,
    pub gate_release_ms: f64,
    pub gate_range_db: f64,
    /// MIDI source filter: note (-1 = any) and channel (0 = any, 1..16)
    pub gate_note: i32,
    pub gate_channel: u8,
    /// the key detector's RMS window, ms (0 = peak); the key filters, Hz (HP <= 20.5 / LP >= 19900 = off)
    pub gate_rms_ms: f64,
    pub gate_sc_hp: f64,
    pub gate_sc_lp: f64,
    /// SOURCE ARP: FREE Hz or SYNC division, DUTY (open share, 0.05..0.95), SMOOTH (edge taper 0..1)
    pub gate_arp_sync: bool,
    pub gate_arp_hz: f64,
    pub gate_arp_div: usize,
    /// ARP RETRIG: each MIDI note (past the NOTE / CH filters) restarts the cycle instead of the host's clock holding its phase
    pub gate_arp_retrig: bool,
    pub gate_duty: f64,
    pub gate_smooth: f64,
    /// CUE: the gate stage outputs the key after its filters (DRY / EXT), to set the key by ear
    pub gate_cue: bool,
    /// OP_GATE / OP_ENV and the envelope: ENV_* mode, LENGTH (ms, or a division in SYNC), OFFSET (ms, a start delay), the drawing
    /// (x -1..1 = the length, y -1..1 = closed..open). DUTY warps its time, SMOOTH slews it, RATE (the ARP cells) clocks LOOP / CYCLE.
    pub gate_op: u8,
    pub env_mode: u8,
    pub env_len_ms: f64,
    pub env_len_div: usize,
    /// SYNC: the length in ms (`env_len_ms`) instead of the division (LEN / MS)
    pub env_len_in_ms: bool,
    pub env_offset_ms: f64,
    pub env_curve: Curve,
    /// the stage's MIX (gated against the signal going in) and GAIN (dB, after the mix)
    pub gate_mix: f64,
    pub gate_gain_db: f64,
    pub mix: f64,
    pub out_db: f64,
    /// OUT stage on the wet before MIX (Hz): HP (20 = off), LP (20000 = off), MONO SUB = a side-only high-pass (20 = off)
    pub out_hp: f64,
    pub out_lp: f64,
    pub mono_sub: f64,
    /// OUT COMP: the one-knob compressor on the wet, 0..1 (0 = off; low levels the tail, high punches)
    pub comp: f64,
    /// what HPF / LPF act on: FLT_MIX (the final blend, dry included), FLT_WET (only what the chain adds to the dry), FLT_SIDE
    /// (the side of the chain's output: tames hi sides, lows too)
    pub flt_mode: u8,
    /// IN GAIN, dB (pass 5)
    pub in_db: f64,
    /// MUTE: the input fades out of everything; the tails ring on
    pub mute: bool,
    /// SOLO per slot (bit i = slot i): any set = only those run, the others pass through. Saved with the project, not a
    /// parameter (the plug-in sets it from its persisted field).
    pub solo: u8,
}

pub const RVB_N: usize = crate::reverb::ALGOS;
pub const TXT_N: usize = crate::texture::ALGOS;

impl Default for ChainParams {
    fn default() -> Self {
        Self {
            slots: [M_DLY, M_CLOUD, M_VAP],
            gate_pos: 3,
            delay: DelayParams::default(),
            reverbs: std::array::from_fn(|a| ReverbParams::member(a as u8)),
            textures: std::array::from_fn(|a| TextureParams::member(a as u8)),
            os: 0,
            freeze: false,
            frz_mode: FRZ_LOOP,
            frz_sync: true,
            frz_window_ms: 500.0,
            frz_div: 7,
            frz_filter: 0.2,
            frz_decay: 0.7,
            gate_on: false,
            gate_mode: GATE_GATE,
            gate_src: SRC_DRY,
            gate_thresh_db: -30.0,
            gate_hyst_db: 3.0,
            gate_attack_ms: 1.0,
            gate_hold_ms: 120.0,
            gate_release_ms: 80.0,
            gate_range_db: -90.0,
            gate_note: -1,
            gate_channel: 0,
            gate_rms_ms: 5.0,
            gate_sc_hp: 20.0,
            gate_sc_lp: 20000.0,
            gate_arp_sync: true,
            gate_arp_hz: 4.0,
            gate_arp_div: 3,
            gate_arp_retrig: false,
            gate_duty: 0.5,
            gate_smooth: 0.0,
            gate_cue: false,
            gate_op: OP_GATE,
            env_mode: ENV_ONESHOT,
            env_len_ms: 250.0,
            env_len_div: 9,
            env_len_in_ms: false,
            env_offset_ms: 0.0,
            env_curve: default_env_curve(),
            gate_mix: 1.0,
            gate_gain_db: 0.0,
            mix: 1.0,
            out_db: 0.0,
            out_hp: 20.0,
            out_lp: 20000.0,
            mono_sub: 20.0,
            comp: 0.0,
            flt_mode: FLT_MIX,
            in_db: 0.0,
            mute: false,
            solo: 0,
        }
    }
}

impl ChainParams {
    /// A member's ON.
    pub fn member_on(&self, m: u8) -> bool {
        match engine(m) {
            ENG_DLY => self.delay.on,
            ENG_RVB => self.reverbs[reverb_algo(m) as usize].on,
            _ => self.textures[texture_algo(m) as usize].on,
        }
    }

    /// A member's sat strip (VAPORIZE has none in the editor; its field is unused).
    pub fn strip_mut(&mut self, m: u8) -> &mut crate::strip::StripParams {
        match engine(m) {
            ENG_DLY => &mut self.delay.sat,
            ENG_RVB => &mut self.reverbs[reverb_algo(m) as usize].sat,
            _ => &mut self.textures[texture_algo(m) as usize].sat,
        }
    }

    pub fn strip(&self, m: u8) -> crate::strip::StripParams {
        match engine(m) {
            ENG_DLY => self.delay.sat,
            ENG_RVB => self.reverbs[reverb_algo(m) as usize].sat,
            _ => self.textures[texture_algo(m) as usize].sat,
        }
    }

    /// The drawn curves (one per member, `M_*` order) onto the strips.
    pub fn set_curves(&mut self, c: &[satcomp_dsp::shapers::Curve; MEMBERS]) {
        for (m, c) in c.iter().enumerate() {
            self.strip_mut(m as u8).curve = *c;
        }
    }
}

/// The slots as the chain runs them: out-of-range members and repeats (a member already in an earlier slot) become NONE.
pub fn valid_slots(s: [u8; 3]) -> [u8; 3] {
    let mut o = [NONE; 3];
    for i in 0..3 {
        let m = s[i];
        if (m as usize) < MEMBERS && !o[..i].contains(&m) {
            o[i] = m;
        }
    }
    o
}

pub struct Chain {
    ctx: Ctx,
    p_in: ChainParams,
    p: ChainParams,
    pub delay: DelayModule,
    /// the members' engines, on the heap (the modules inline would be far too much for a host thread's stack in a debug
    /// build); index = reverb / texture algo
    pub reverbs: Vec<ReverbModule>,
    pub textures: Vec<TextureModule>,
    /// member on / off fades and their step
    fade: [f64; MEMBERS],
    fade_step: f64,
    /// the OUT stage on the wet: HP / LP, then MONO SUB (SatDiff's blocks)
    out_flt: satdiff_dsp::filters::FxFilter,
    out_side: satdiff_dsp::filters::FxFilter,
    out_sub: satdiff_dsp::filters::OutHp,
    out_comp: satcomp_dsp::onecomp::OneComp,
    /// per slot: the member in it, the one fading out of it (NONE = none) and that one's gain (1 -> 0), the crossfade step
    slot_cur: [u8; 3],
    /// each slot's output this sample (the editor's band-graph spectra)
    pub slot_y: [[f64; 2]; 3],
    slot_out: [u8; 3],
    slot_xg: [f64; 3],
    xf_step: f64,
    /// members that ran last block (a newly active one is set with snap, no smoothing from stale values)
    active: [bool; MEMBERS],
    frz: f64,
    frz_c: f64,
    looper: Looper,
    det: Detector,
    gate: Gate,
    key: KeyInput,
    /// the gate envelope as applied (any source), ARP's phase and its step per sample, its edge width (share of a period)
    genv: f64,
    /// the envelope: its player, the loop's smoothing, the previous open state (ARP's trigger edge), the playhead
    envp: EnvPlayer,
    env_out: f64,
    env_c: f64,
    env_prev_open: bool,
    env_ph: f64,
    /// the gate stage's MIX and linear GAIN: targets and the smoothed values in use
    gmix_t: f64,
    ggain_t: f64,
    gmix: f64,
    ggain: f64,
    arp_ph: f64,
    arp_inc: f64,
    arp_w: f64,
    /// the host transport (SYNC: ARP's phase follows the beat position while playing)
    playing: bool,
    notes: u32,
    range: f64,
    out_g: f64,
    /// CLEAR: 0 idle, 1 fading out, 2 fading in; its gain
    clr: u8,
    clr_g: f64,
    /// peaks since the editor last read them: the input, the signal into GATE / DUCK, out of it, the gate's key
    pk: [f64; 4],
    /// output correlation (leaky sums of L*R, L*L, R*R)
    cs: [f64; 3],
    cs_c: f64,
    snap: bool,
    /// IN GAIN, MUTE's gain (1 = open) and its step, SOLO's mask as running
    in_g: f64,
    mute_g: f64,
    solo: u8,
}

impl Chain {
    pub fn new(sr: f64) -> Self {
        let p = ChainParams::default();
        let mut c = Self {
            ctx: Ctx::new(sr),
            p_in: p,
            p,
            delay: DelayModule::new(sr),
            out_flt: satdiff_dsp::filters::FxFilter::new(sr),
            out_side: satdiff_dsp::filters::FxFilter::new(sr),
            out_sub: satdiff_dsp::filters::OutHp::new(sr),
            out_comp: satcomp_dsp::onecomp::OneComp::new(sr),
            reverbs: (0..RVB_N as u8).map(|a| ReverbModule::new(sr, a)).collect(),
            textures: (0..TXT_N as u8).map(|a| TextureModule::new(sr, a)).collect(),
            fade: [0.0; MEMBERS],
            fade_step: 1.0 / (0.01 * sr),
            slot_cur: [NONE; 3],
            slot_y: [[0.0; 2]; 3],
            slot_out: [NONE; 3],
            slot_xg: [0.0; 3],
            xf_step: 1.0 / (0.03 * sr),
            active: [false; MEMBERS],
            frz: 0.0,
            frz_c: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            looper: Looper::new(sr),
            det: Detector::default(),
            gate: Gate::default(),
            key: KeyInput::new(),
            genv: 0.0,
            envp: EnvPlayer::default(),
            env_out: 0.0,
            env_c: 1.0,
            env_prev_open: false,
            env_ph: -1.0,
            gmix_t: 1.0,
            ggain_t: 1.0,
            gmix: 1.0,
            ggain: 1.0,
            arp_ph: 0.0,
            arp_inc: 0.0,
            arp_w: 0.0,
            playing: false,
            notes: 0,
            range: 0.0,
            out_g: 1.0,
            clr: 0,
            clr_g: 1.0,
            pk: [0.0; 4],
            cs: [0.0; 3],
            cs_c: 1.0 - (-1.0 / (0.3 * sr)).exp(),
            snap: true,
            in_g: 1.0,
            mute_g: 1.0,
            solo: 0,
        };
        c.set(&p);
        c.fade = std::array::from_fn(|m| if p.member_on(m as u8) { 1.0 } else { 0.0 });
        c
    }

    pub fn params(&self) -> &ChainParams {
        &self.p
    }

    pub fn set_tempo(&mut self, bpm: f64) {
        let bpm = bpm.clamp(20.0, 999.0);
        if (bpm - self.ctx.bpm).abs() > 1e-6 {
            self.ctx.bpm = bpm;
            let p = self.p_in;
            self.set(&p);
        }
    }

    pub fn set(&mut self, p: &ChainParams) {
        self.p_in = *p;
        let mut q = *p;
        q.slots = valid_slots(p.slots);
        q.gate_pos = p.gate_pos.min(3);
        self.assign(q.slots);
        if q.frz_sync {
            q.frz_window_ms = DIV_BEATS[q.frz_div.min(DIV_BEATS.len() - 1)] * 60000.0 / self.ctx.bpm;
        }
        let sr = self.ctx.sr;
        let f = q.frz_filter.clamp(0.0, 1.0);
        self.ctx.os = q.os.clamp(0, 2);
        // FRZ DECAY 0 still fades a frozen tail slowly (2 % a pass), 100 % holds it
        self.ctx.frz_tg = 1.0 - (1.0 - q.frz_decay.clamp(0.0, 1.0)) * 0.02;
        self.ctx.frz_hp = if f > 0.0 { coef(200.0 + 3000.0 * f, sr) * f } else { 0.0 };
        let snap = self.snap;
        let ctx = self.ctx;
        // only the members that run are set (one newly running is set with snap)
        for m in 0..MEMBERS as u8 {
            let run = self.slot_cur.contains(&m) || self.slot_out.contains(&m);
            if !run {
                self.active[m as usize] = false;
                continue;
            }
            let sn = snap || !self.active[m as usize];
            self.active[m as usize] = true;
            match engine(m) {
                ENG_DLY => self.delay.set(&q.delay, &ctx, sn),
                ENG_RVB => {
                    let a = reverb_algo(m) as usize;
                    self.reverbs[a].set(&q.reverbs[a], &ctx, sn)
                }
                _ => {
                    let a = texture_algo(m) as usize;
                    self.textures[a].set(&q.textures[a], &ctx, sn)
                }
            }
        }
        self.det.set(q.gate_rms_ms.clamp(0.0, 200.0), sr);
        self.key.derive(0.0, q.gate_sc_hp, q.gate_sc_lp, sr);
        // ARP: the period, and the edges (0.5 ms at least: no click on a hard square)
        let period_s = if q.gate_arp_sync {
            DIV_BEATS[q.gate_arp_div.min(DIV_BEATS.len() - 1)] * 60.0 / self.ctx.bpm
        } else {
            1.0 / q.gate_arp_hz.clamp(0.01, 100.0)
        };
        self.arp_inc = 1.0 / (period_s * sr).max(1.0);
        let duty = q.gate_duty.clamp(0.05, 0.95);
        q.gate_duty = duty;
        self.arp_w = (q.gate_smooth.clamp(0.0, 1.0) * 0.5 * duty.min(1.0 - duty)).max(0.0005 / period_s).min(0.5 * duty.min(1.0 - duty));
        self.gate.set(q.gate_thresh_db, q.gate_hyst_db, q.gate_attack_ms, q.gate_hold_ms, q.gate_release_ms, sr);
        // the envelope: LENGTH (a division in SYNC), the delay, SMOOTH (as SatGate's ENV: up to 50 ms) and the DUTY warp
        let len_s = if q.gate_arp_sync && !q.env_len_in_ms {
            DIV_BEATS[q.env_len_div.min(DIV_BEATS.len() - 1)] * 60.0 / self.ctx.bpm
        } else {
            q.env_len_ms.clamp(1.0, 8000.0) * 1e-3
        };
        let delay = (q.env_offset_ms.clamp(0.0, 1000.0) * 1e-3 * sr).round() as u32;
        self.envp.set(len_s, delay, q.gate_smooth, &q.env_curve, sr);
        self.envp.warp = 2f64.powf((duty - 0.5) * 4.0);
        let sm = (q.gate_smooth.clamp(0.0, 1.0).powi(2) * 0.05).max(if q.env_curve.step { satgate_dsp::env::STEP_SLEW_S } else { 0.0 });
        self.env_c = if sm <= 0.0 { 1.0 } else { one_pole(sr, sm) };
        self.gmix_t = q.gate_mix.clamp(0.0, 1.0);
        self.ggain_t = 10f64.powf(q.gate_gain_db.clamp(-24.0, 12.0) / 20.0);
        self.range = if q.gate_range_db <= -89.0 { 0.0 } else { 10f64.powf(q.gate_range_db.min(0.0) / 20.0) };
        self.out_g = 10f64.powf(q.out_db / 20.0);
        self.out_flt.set(q.out_hp, q.out_lp);
        self.out_side.set(q.out_hp, q.out_lp);
        self.out_sub.set(q.mono_sub, false, true, snap);
        self.out_comp.set(q.comp);
        self.in_g = 10f64.powf(q.in_db.clamp(-60.0, 24.0) / 20.0);
        self.solo = q.solo & 7;
        self.p = q;
        self.snap = false;
    }

    /// The slots changed: a member new to the chain is cleared and crossfaded in over the one it replaces (spec 21.10); a
    /// member that only moved keeps its state; a member that left fades out in the slot it left.
    fn assign(&mut self, new: [u8; 3]) {
        if new == self.slot_cur {
            return;
        }
        let old = self.slot_cur;
        let first = self.snap;
        for i in 0..3 {
            let (o, n) = (old[i], new[i]);
            if o == n {
                continue;
            }
            // whatever was still fading out here is cut (a second change inside the fade)
            self.slot_out[i] = NONE;
            if !first && o != NONE && !new.contains(&o) {
                self.slot_out[i] = o;
                self.slot_xg[i] = 1.0;
            }
            if n != NONE && !old.contains(&n) {
                // new to the chain: no stale tail, and no on-fade on top of the crossfade
                if !first {
                    self.clear_member(n);
                }
                self.fade[n as usize] = if self.p_in.member_on(n) { 1.0 } else { 0.0 };
                if !first && self.slot_out[i] == NONE {
                    // nothing leaves this slot (it was empty, or its member moved): fade in from the slot's input
                    self.slot_xg[i] = 1.0;
                }
            }
        }
        // a member now in a slot never also fades out of another
        for i in 0..3 {
            if new.contains(&self.slot_out[i]) {
                self.slot_out[i] = NONE;
            }
        }
        self.slot_cur = new;
    }

    fn clear_member(&mut self, m: u8) {
        match engine(m) {
            ENG_DLY => self.delay.clear(),
            ENG_RVB => self.reverbs[reverb_algo(m) as usize].clear(),
            _ => self.textures[texture_algo(m) as usize].clear(),
        }
    }

    /// The slots as running (NONE = empty).
    pub fn slots(&self) -> [u8; 3] {
        self.slot_cur
    }

    /// CLEAR (the panic button): fade the wet out, wipe everything, fade back in.
    pub fn clear(&mut self) {
        self.clr = 1;
    }

    fn wipe(&mut self) {
        for m in 0..MEMBERS as u8 {
            self.clear_member(m);
        }
        self.out_flt.reset();
        self.out_side.reset();
        self.out_comp.reset();
        self.looper.clear();
    }

    pub fn reset(&mut self) {
        self.wipe();
        self.gate.reset();
        self.det.reset();
        self.notes = 0;
        self.frz = if self.p.freeze && self.p.frz_mode == FRZ_TAIL { 1.0 } else { 0.0 };
        self.clr = 0;
        self.clr_g = 1.0;
    }

    /// A MIDI note: RESONATOR's TRACK MIDI and SOURCE MIDI, both on the gate's CH (spec 23.2a); the gate's NOTE filter is
    /// the gate's alone.
    pub fn note(&mut self, on: bool, note: u8, channel: u8) {
        let p = &self.p;
        if p.gate_channel > 0 && p.gate_channel != channel {
            return;
        }
        self.textures[texture_algo(M_RSO) as usize].note(on, note);
        if p.gate_note >= 0 && p.gate_note != note as i32 {
            return;
        }
        self.notes = if on { self.notes + 1 } else { self.notes.saturating_sub(1) };
        if on && p.gate_src == SRC_ARP && p.gate_arp_retrig {
            self.arp_ph = 0.0;
            self.env_prev_open = false;
        }
    }

    pub fn notes_off(&mut self) {
        self.notes = 0;
    }

    /// OUT COMP's most gain reduction (dB) since the last call.
    pub fn take_comp_gr(&mut self) -> f64 {
        self.out_comp.take_gr()
    }

    /// The delay's PUNCH: its most gain reduction (dB) since the last call.
    pub fn take_punch_gr(&mut self) -> f64 {
        self.delay.take_punch_gr()
    }

    pub fn take_peaks(&mut self) -> [f64; 4] {
        std::mem::take(&mut self.pk)
    }

    /// Each slot's member's output peaks per side since the last call (the module meters; an empty slot reads 0).
    pub fn take_module_peaks(&mut self) -> [[f64; 2]; 3] {
        let mut all = [[0.0; 2]; MEMBERS];
        all[M_DLY as usize] = self.delay.opk.take();
        for a in 0..RVB_N {
            all[reverb_member(a as u8) as usize] = self.reverbs[a].opk.take();
        }
        for a in 0..TXT_N {
            all[texture_member(a as u8) as usize] = self.textures[a].opk.take();
        }
        self.slot_cur.map(|m| if m == NONE { [0.0; 2] } else { all[m as usize] })
    }

    /// Each slot's member's sat-strip input peak since the last call (the curve animations; an empty slot reads 0).
    pub fn take_sat_peaks(&mut self) -> [f64; 3] {
        let mut all = [0.0; MEMBERS];
        all[M_DLY as usize] = self.delay.take_sat_peak();
        for a in 0..RVB_N {
            all[reverb_member(a as u8) as usize] = self.reverbs[a].take_sat_peak();
        }
        for a in 0..TXT_N {
            all[texture_member(a as u8) as usize] = self.textures[a].take_sat_peak();
        }
        self.slot_cur.map(|m| if m == NONE { 0.0 } else { all[m as usize] })
    }

    /// VAPORIZE's live grains while it sits in a slot (see `Grains::snapshot`), else 0.
    pub fn grains(&self, out: &mut [[f32; 3]]) -> usize {
        if self.slot_cur.contains(&M_VAP) {
            self.textures[0].grains(out)
        } else {
            0
        }
    }

    /// RESONATOR's lowest mode now (TUNE, or the tracked note + its transpose), as a note.
    pub fn reso_root(&self) -> f64 {
        self.textures[texture_algo(M_RSO) as usize].reso_root().unwrap_or(48.0)
    }

    /// The output's L / R correlation, -1..1 (the correlation meter).
    pub fn correlation(&self) -> f64 {
        let d = (self.cs[1] * self.cs[2]).sqrt();
        if d > 1e-12 {
            (self.cs[0] / d).clamp(-1.0, 1.0)
        } else {
            1.0
        }
    }

    /// The drawn envelope for this sample. `gate_env` = the gate's own envelope from this sample's source step; the trigger
    /// comes from the gate (`Gate::opened` / `open`; ARP: the first half of each RATE period; MIDI: a held note).
    #[inline]
    fn env_step(&mut self, _gate_env: f64) -> f64 {
        let (opened, open) = if self.p.gate_src == SRC_ARP {
            let open = self.arp_ph < 0.5;
            let o = (open && !self.env_prev_open, open);
            self.env_prev_open = open;
            o
        } else {
            (self.gate.opened, self.gate.open)
        };
        let curve = self.p.env_curve;
        match self.p.env_mode {
            ENV_ONESHOT | ENV_RETRIG => {
                let v = self.envp.step(&curve, opened, open, self.p.env_mode == ENV_RETRIG);
                self.env_ph = self.envp.playing().unwrap_or(-1.0);
                v
            }
            m => {
                // LOOP / CYCLE: the curve over one RATE period, its phase the ARP clock
                let g = self.envp.warp;
                let ph = self.arp_ph;
                let target = if m == ENV_CYCLE || open { env_level(&curve, if g == 1.0 { ph } else { ph.powf(g) }) } else { 0.0 };
                self.env_out += (target - self.env_out) * self.env_c;
                self.env_ph = if m == ENV_CYCLE || open { ph } else { -1.0 };
                self.env_out
            }
        }
    }

    /// The envelope's playhead 0..1 along the drawing, or None at rest (the editor draws it).
    pub fn env_playhead(&self) -> Option<f64> {
        if self.p.gate_on && self.p.gate_op == OP_ENV && self.env_ph >= 0.0 { Some(self.env_ph) } else { None }
    }

    /// The gate envelope 0..1 (1 = open; any source, ARP included), for the GATE page's scope.
    pub fn gate_env(&self) -> f64 {
        self.genv
    }

    /// The host transport at the block start: SYNC ARP locks its phase to the beat position while playing (free-running
    /// otherwise). `beats` = the block's first sample in quarter notes.
    pub fn set_transport(&mut self, playing: bool, beats: Option<f64>) {
        self.playing = playing;
        let free = self.p.gate_arp_retrig && self.p.gate_src == SRC_ARP;
        if let (true, Some(b), true, false) = (playing, beats, self.p.gate_arp_sync, free) {
            let len = DIV_BEATS[self.p.gate_arp_div.min(DIV_BEATS.len() - 1)];
            self.arp_ph = (b / len).rem_euclid(1.0);
        }
    }

    /// The host tempo the SYNC times follow, BPM.
    pub fn tempo(&self) -> f64 {
        self.ctx.bpm
    }

    pub fn tail_frozen(&self) -> f64 {
        self.frz
    }

    pub fn loop_level(&self) -> f64 {
        self.looper.level()
    }

    pub fn loop_pos(&self) -> Option<f64> {
        self.looper.playing()
    }

    /// Each slot's member's on / off fade 0..1 (the router chips; an empty slot reads 0).
    pub fn activity(&self) -> [f64; 3] {
        self.slot_cur.map(|m| if m == NONE { 0.0 } else { self.fade[m as usize] })
    }

    pub fn begin_block(&mut self, _n: usize) {
        for m in 0..MEMBERS {
            if !self.active[m] {
                continue;
            }
            match engine(m as u8) {
                ENG_DLY => self.delay.begin_block(),
                ENG_RVB => self.reverbs[reverb_algo(m as u8) as usize].begin_block(),
                _ => self.textures[texture_algo(m as u8) as usize].begin_block(),
            }
        }
    }

    /// One member, with its on / off fade (a member switched off is cleared once silent). `solo_off`: its slot is muted
    /// by another slot's SOLO (it fades out as if switched off).
    #[inline]
    fn member(&mut self, m: u8, x: [f64; 2], frz: f64, solo_off: bool) -> [f64; 2] {
        let on = self.p.member_on(m) && !solo_off;
        let f = &mut self.fade[m as usize];
        if on {
            *f = (*f + self.fade_step).min(1.0);
        } else if *f > 0.0 {
            *f = (*f - self.fade_step).max(0.0);
            if *f == 0.0 {
                self.clear_member(m);
                return x;
            }
        } else {
            return x;
        }
        let g = self.fade[m as usize];
        let y = match engine(m) {
            ENG_DLY => self.delay.tick(x, frz),
            ENG_RVB => self.reverbs[reverb_algo(m) as usize].tick(x, frz),
            _ => self.textures[texture_algo(m) as usize].tick(x, frz),
        };
        if g >= 1.0 {
            y
        } else {
            [x[0] + (y[0] - x[0]) * g, x[1] + (y[1] - x[1]) * g]
        }
    }

    /// One slot: its member, crossfaded with the one leaving it.
    #[inline]
    fn slot(&mut self, i: usize, x: [f64; 2], frz: f64) -> [f64; 2] {
        let cur = self.slot_cur[i];
        let solo_off = self.solo != 0 && self.solo & (1 << i) == 0;
        let y = if cur == NONE { x } else { self.member(cur, x, frz, solo_off) };
        let g = self.slot_xg[i];
        if g <= 0.0 {
            return y;
        }
        let g = (g - self.xf_step).max(0.0);
        self.slot_xg[i] = g;
        let out = self.slot_out[i];
        let yo = if out == NONE { x } else { self.member(out, x, frz, solo_off) };
        if g == 0.0 && out != NONE {
            self.clear_member(out);
            self.slot_out[i] = NONE;
            self.active[out as usize] = false;
        }
        [y[0] + (yo[0] - y[0]) * g, y[1] + (yo[1] - y[1]) * g]
    }

    #[inline]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.tick_key(x, None)
    }

    /// GATE / DUCK on `v` (its slot), keyed by the input `x` or `key`.
    #[inline]
    fn gate_slot(&mut self, v: [f64; 2], x: [f64; 2], key: Option<[f64; 2]>) -> [f64; 2] {
        self.pk[1] = self.pk[1].max(v[0].abs().max(v[1].abs()));
        let mut w = v;
        let mut cue: Option<[f64; 2]> = None;
        if self.p.gate_on {
            let env = match self.p.gate_src {
                SRC_MIDI => self.gate.step_held(self.notes > 0),
                SRC_ARP => arp_shape(self.arp_ph, self.p.gate_duty, self.arp_w),
                src => {
                    let raw = if src == SRC_EXT { key.unwrap_or([0.0; 2]) } else { x };
                    let kx = self.key.tick(Some(raw), 0);
                    cue = Some(kx);
                    let lvl = self.det.step(kx[0].abs().max(kx[1].abs()));
                    self.pk[3] = self.pk[3].max(lvl);
                    self.gate.step_level(lvl)
                }
            };
            let env = if self.p.gate_op == OP_ENV { self.env_step(env) } else { env };
            self.genv = env;
            let gg = if self.p.gate_mode == GATE_DUCK { 1.0 - (1.0 - self.range) * env } else { self.range + (1.0 - self.range) * env };
            w = [v[0] * gg, v[1] * gg];
            // MIX (the gated signal against what went in) and GAIN: smoothed so a drag does not zipper; both at rest = untouched
            self.gmix += (self.gmix_t - self.gmix) * 0.002;
            self.ggain += (self.ggain_t - self.ggain) * 0.002;
            if (self.gmix_t - self.gmix).abs() < 1e-6 {
                self.gmix = self.gmix_t;
            }
            if (self.ggain_t - self.ggain).abs() < 1e-6 {
                self.ggain = self.ggain_t;
            }
            if self.gmix != 1.0 {
                w = [v[0] + (w[0] - v[0]) * self.gmix, v[1] + (w[1] - v[1]) * self.gmix];
            }
            if self.ggain != 1.0 {
                w = [w[0] * self.ggain, w[1] * self.ggain];
            }
            // CUE: what the detector hears (the key after HP / LP), instead of the stage's output
            if self.p.gate_cue {
                if let Some(k) = cue {
                    w = k;
                }
            }
        }
        self.pk[2] = self.pk[2].max(w[0].abs().max(w[1].abs()));
        w
    }

    /// One sample; `key` = the external sidechain (SOURCE EXT).
    #[inline]
    pub fn tick_key(&mut self, x: [f64; 2], key: Option<[f64; 2]>) -> [f64; 2] {
        // CLEAR
        match self.clr {
            1 => {
                self.clr_g -= self.fade_step;
                if self.clr_g <= 0.0 {
                    self.clr_g = 0.0;
                    self.wipe();
                    self.clr = 2;
                }
            }
            2 => {
                self.clr_g += self.fade_step;
                if self.clr_g >= 1.0 {
                    self.clr_g = 1.0;
                    self.clr = 0;
                }
            }
            _ => {}
        }
        // IN GAIN, then MUTE: the input fades out of everything (dry and chain); what is ringing rings on
        let mt = if self.p.mute { 0.0 } else { 1.0 };
        if self.mute_g != mt {
            self.mute_g = if mt > self.mute_g { (self.mute_g + self.fade_step).min(1.0) } else { (self.mute_g - self.fade_step).max(0.0) };
        }
        let g = self.in_g * self.mute_g;
        let x = [x[0] * g, x[1] * g];
        let (freeze, mode) = (self.p.freeze, self.p.frz_mode);
        let target = if freeze && mode == FRZ_TAIL { 1.0 } else { 0.0 };
        self.frz += (target - self.frz) * self.frz_c;
        if (self.frz - target).abs() < 1e-6 {
            self.frz = target;
        }
        let lo = self.looper.tick(x, freeze && mode != FRZ_TAIL, self.p.frz_window_ms, self.p.frz_filter, self.p.frz_decay);
        let lg = self.looper.level();
        let (dry, vin) = match mode {
            FRZ_LOOP => {
                let d = [x[0] * (1.0 - lg) + lo[0], x[1] * (1.0 - lg) + lo[1]];
                (d, d)
            }
            FRZ_LOOP_VERB => ([x[0] * (1.0 - lg), x[1] * (1.0 - lg)], [x[0] * (1.0 - lg) + lo[0], x[1] * (1.0 - lg) + lo[1]]),
            // TAIL: only the frozen tail is heard: the dry fades out with the freeze, and so does the live input into the
            // chain (else it would still pass through the modules' own dry shares)
            _ => {
                let d = [x[0] * (1.0 - self.frz), x[1] * (1.0 - self.frz)];
                (d, d)
            }
        };
        let frz = self.frz;
        self.arp_ph += self.arp_inc;
        if self.arp_ph >= 1.0 {
            self.arp_ph -= 1.0;
        }
        let gp = self.p.gate_pos as usize;
        self.pk[0] = self.pk[0].max(x[0].abs().max(x[1].abs()));
        let mut v = vin;
        for i in 0..3 {
            if gp == i {
                v = self.gate_slot(v, x, key);
            }
            v = self.slot(i, v, frz);
            self.slot_y[i] = v;
        }
        if gp >= 3 {
            v = self.gate_slot(v, x, key);
        }
        // the chain's own dry share counts as wet here (MIX crossfades dry against the whole chain)
        let vc = [v[0] * self.clr_g, v[1] * self.clr_g];
        let mode = self.p.flt_mode;
        let vf = match mode {
            // only what the chain adds to the dry is filtered
            FLT_WET => {
                let f = self.out_flt.tick([vc[0] - dry[0], vc[1] - dry[1]]);
                [dry[0] + f[0], dry[1] + f[1]]
            }
            // the side alone
            FLT_SIDE => {
                let (mid, side) = (0.5 * (vc[0] + vc[1]), 0.5 * (vc[0] - vc[1]));
                let s = self.out_side.tick([side, side])[0];
                [mid + s, mid - s]
            }
            _ => vc,
        };
        let wet = self.out_comp.tick(self.out_sub.tick(vf));
        let m = self.p.mix.clamp(0.0, 1.0);
        let mut y = [dry[0] * (1.0 - m) + wet[0] * m, dry[1] * (1.0 - m) + wet[1] * m];
        if mode == FLT_MIX {
            y = self.out_flt.tick(y);
        }
        let y = [y[0] * self.out_g, y[1] * self.out_g];
        let c = self.cs_c;
        self.cs[0] += (y[0] * y[1] - self.cs[0]) * c;
        self.cs[1] += (y[0] * y[0] - self.cs[1]) * c;
        self.cs[2] += (y[1] * y[1] - self.cs[2]) * c;
        y
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.begin_block(l.len());
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            let y = self.tick([*a as f64, *b as f64]);
            *a = y[0] as f32;
            *b = y[1] as f32;
        }
    }

    pub fn process_key(&mut self, l: &mut [f32], r: &mut [f32], kl: &[f32], kr: &[f32]) {
        self.begin_block(l.len());
        for i in 0..l.len() {
            let k = [kl.get(i).copied().unwrap_or(0.0) as f64, kr.get(i).copied().unwrap_or(0.0) as f64];
            let y = self.tick_key([l[i] as f64, r[i] as f64], Some(k));
            l[i] = y[0] as f32;
            r[i] = y[1] as f32;
        }
    }
}
