//! SatVerb editor, pass 5 (docs/internal/SatVerb_spec.md sections 20 - 22): three equal columns, one per slot, each the
//! slot's member (a delay, a reverb or a texture: [#][FAMILY][S][< MEMBER >] over its display + module VU, three rows of cells
//! and its sat strip: a curve thumbnail, [SAT][shape][=] / STAGE, DRIVE; the = opens the extended view: a big curve plot
//! with the drawn-curve editor, BIAS / TILE and ASYM). Right-click a column's head = the member menu (Initialize module,
//! the sixteen members; one from another slot swaps). MUTE over the I | O meters (faders for IN / OUT GAIN), MIX | IN | OUT
//! under them; the OUTPUT column ([#][GATE], the goniometer, FREEZE + MODE, FREE | SYNC RATE, FILTER / DECAY). The header carries the oversampling, the
//! preset bar, the ROUTING chips (the slots' members + GTE), the UI scale, CLEAR and BYPASS. [GATE] swaps the three columns
//! for the GATE page (a mini SatGate: scope, source incl. sidechain and MIDI NOTE / CH). A column's # drags onto another
//! column to swap their members, onto GATE to move the gate there. Immediate mode on the shared widget kit.

use satcomp_ui::canvas::Canvas;
use satcomp_ui::spectrum::Spectrum;
use satcomp_ui::kit::{Kit, Meta, Widgets};
use satcomp_ui::appearance::{AppState, AppearanceUi, CellGrid, Rect};
use crate::params::{SatVerbParams, SLOTS, TABLE};
use crate::presets::{self, Preset};
use crate::Shared;
use super::{H, W};
use nih_plug::prelude::*;
use satcomp_dsp::shapers::{shaper, tile_applies, Curve, ShaperLut, MAX_BEND, MIN_GAP, PT_CAP};
use satverb_dsp::strip::{comp_gain_at, comp_gain_curve, StripParams, POST};
use satverb_dsp::chain::{
    engine, family, reverb_algo, reverb_member, texture_algo, texture_member, valid_slots, ChainParams, ENG_DLY, ENG_RVB, FAMILY_MEMBERS, FAMILY_NAMES, FRZ_TAIL,
    GATE_DUCK, MEMBERS, MEMBER_NAMES, MEMBER_SHORT, M_BOUNCE, M_DLY, M_DROP, M_GDLY, M_RAIN, M_RSO, M_SHM, M_VAP, NONE, SRC_ARP, SRC_MIDI,
};
use satverb_dsp::delay::{DUAL, SPRING, SPRING_MS};
use satverb_dsp::filter::Band;
use satverb_dsp::params::{
    strip_shape, DIV_BEATS, DIV_NAMES, DLY_MODES, FRZ_MODES, GATE_MODES, GATE_POS_NAMES, GATE_SOURCES, GRAIN_SHAPES, MIDI_CHANNELS, MOD_SHAPES, MOD_TARGETS,
    GDL_RATIOS, RAIN_COLORS, RAIN_MODES, RANGE_INF_DB, SETS, SHIMMER_MODES, STAGES, SYNC_MODES, TILE_NAMES, VAP_FX,
};
use satverb_dsp::resonator::{track_transpose, TRACK_NAMES, TRACK_OFF};
use satverb_dsp::reverb::{CHAMBER, CLOUD, PLATE, ROOM, TILE};
use satverb_dsp::texture::{BOUNCE, GRAIN_DELAY, RAIN, RESONATOR, SHIMMER, VAPORIZE, WATERDROP};
use satverb_dsp::modfx::{LOOP_MODES, MODE_NAMES, RSO_MODES, TXT_MODES};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

// parameter slots (satverb-dsp/src/spec.rs, tools/gen_vparams.py). The REVERB / TEXTURE numbers (R_*, T_*, the strips'
// SAT_X + 3 / + 6) are canonical: pass 3's, kept as the keys the editor's tables use; `real(member, canonical)` gives a
// member's own slot and `canon(slot)` goes back (pass 4, spec 21: each member has its own bank).
/// SLOT 1..3 (a member each) and GATE POS
const S_SLOT: [usize; 3] = [3, 4, 5];
const S_GATE_POS: usize = 6;
const S_CLEAR: usize = 2;
const S_OS: usize = 7;
const S_FREEZE: usize = 10;
const S_FRZ_MODE: usize = 11;
const S_FRZ_SYNC: usize = 12;
const S_FRZ_MS: usize = 13;
const S_FRZ_DIV: usize = 14;
const S_FRZ_FILTER: usize = 15;
const S_FRZ_DECAY: usize = 16;
const S_OUT_HP: usize = 17;
const S_OUT_LP: usize = 18;
const S_MONO_SUB: usize = 19;
const S_COMP: usize = 8;
const S_FLT_MODE: usize = 9;
const S_GATE_ON: usize = 20;
const S_GATE_MODE: usize = 21;
const S_OUT_GAIN: usize = 22;
const S_GATE_SRC: usize = 23;
const S_THRESH: usize = 24;
const S_HYST: usize = 25;
const S_BYPASS: usize = 26;
const S_ATTACK: usize = 27;
const S_HOLD: usize = 28;
const S_RELEASE: usize = 29;
const S_RANGE: usize = 30;
const S_NOTE: usize = 31;
const S_CH: usize = 32;
// the GATE pass (spec 23.2): key detector + filters, SOURCE ARP
const S_RMS: usize = 35;
const S_SC_HP: usize = 36;
const S_SC_LP: usize = 37;
const S_ARP_SYNC: usize = 38;
const S_ARP_HZ: usize = 39;
const S_ARP_DIV: usize = 59;
const S_DUTY: usize = 60;
const S_SMOOTH: usize = 61;
// GATE page pass 7
const S_GATE_CUE: usize = 139;
/// the delay's PUNCH (on / off)
const D_PUNCH: usize = 140;
const S_GATE_MIX: usize = 148;
const S_GATE_GAIN: usize = 149;
const S_ARP_RETRIG: usize = 168;
const S_GATE_OP: usize = 163;
const S_ENV_MODE: usize = 164;
const S_ENV_LEN: usize = 165;
const S_ENV_LEN_DIV: usize = 166;
const S_ENV_LEN_MS: usize = 158;
const S_ENV_OFFSET: usize = 167;
const S_MIX: usize = 47;
// DELAY
const D_ON: usize = 40;
const D_MODE: usize = 41;
const D_SYNC: usize = 42;
const D_TIME: usize = 43;
const D_DIV: usize = 44;
const D_TIME_R: usize = 45;
const D_DIV_R: usize = 46;
const D_FB: usize = 48;
const D_XT: usize = 49;
const D_WIDTH: usize = 50;
const D_FREQ: usize = 51;
const D_BW: usize = 52;
const D_MIX: usize = 53;
const D_DUCK: usize = 54;
const D_SAT: usize = 55;
// REVERB
const R_ON: usize = 60;
const R_PRE: usize = 62;
const R_SIZE: usize = 63;
const R_FB: usize = 64;
const R_DIFF: usize = 65;
const R_WIDTH: usize = 66;
const R_MOD: usize = 67;
const R_RATE: usize = 68;
const R_FREQ: usize = 69;
const R_BW: usize = 70;
const R_MIX: usize = 71;
const R_SAT: usize = 72;
// TEXTURE
const T_ON: usize = 80;
const T_MIX: usize = 82;
const T_SAT: usize = 83;
const V_SHAPE: usize = 90;
const V_DENS: usize = 91;
const V_DET: usize = 92;
const V_REV: usize = 93;
const V_LEN: usize = 94;
const V_LEN_R: usize = 95;
const V_SEM: usize = 96;
const V_SEM_R: usize = 97;
const V_POS: usize = 98;
const V_POS_R: usize = 99;
const V_PAN: usize = 100;
const V_PAN_R: usize = 101;
const V_GAIN: usize = 102;
const V_GAIN_R: usize = 103;
const V_RATE: usize = 104;
const V_FX: usize = 105;
const V_FX_SHAPE: usize = 106;
const V_FX_DRIVE: usize = 107;
const V_FX_RAND: usize = 108;
const V_OCT: usize = 109;
const H_SHIFT: usize = 110;
const H_MODE: usize = 111;
const H_FB: usize = 112;
const H_DIFF: usize = 113;
const H_SIZE: usize = 114;
const H_SMOOTH: usize = 115;
const H_FREQ: usize = 116;
const H_BW: usize = 117;
const O_TUNE: usize = 120;
const O_INH: usize = 121;
const O_DEC: usize = 122;
const O_DET: usize = 123;
const O_BRI: usize = 124;
// pass 3 (spec 20)
const D_OFFSET: usize = 130;
const D_TAPE: usize = 131;
const D_MOD: usize = 132;
const D_MOD_RATE: usize = 133;
const D_TENSION: usize = 134;
const D_CHIRP: usize = 135;
const D_OUT: usize = 136;
const R_MOD_SHAPE: usize = 140;
const R_MOD_TGT: usize = 141;
const R_EARLY: usize = 142;
const R_BANDW: usize = 143;
const R_SPREAD: usize = 144;
const R_BLOOM: usize = 145;
const R_OUT: usize = 146;
const T_OUT: usize = 150;
const V_SCALE: usize = 151;
const H_SCALE: usize = 152;
const H_MOD: usize = 153;
const H_MOD_RATE: usize = 154;
const O_MOD: usize = 155;
const O_MOD_RATE: usize = 156;
const O_TAME: usize = 157;
const O_WIDTH: usize = 169;
const O_PAN: usize = 170;
const O_PAN_RATE: usize = 171;
const O_TRACK: usize = 430;
/// the strips' BIAS, ASYM, TILE: `SAT_X + 3 * module` (DLY, RVB, TXT)
const SAT_X: usize = 160;
/// the strips' first slot (SAT on; + 1 shape, + 2 drive, + 3 stage), per module
const SAT_BASE: [usize; 3] = [D_SAT, R_SAT, T_SAT];
/// a reverb member's bank: `rvb_bank(algo) + offset` (ROOM .. VAST at 200 + 30 * algo, CHAMBER / TILE at 500 + 30 *
/// (algo - 6)); the canonical slot of each offset (21 / 22 = the algo's character cells, see `canon`)
const RVB_STEP: usize = 30;
const RVB_CANON: [usize; 21] =
    [R_ON, R_PRE, R_SIZE, R_FB, R_DIFF, R_WIDTH, R_MOD, R_RATE, R_FREQ, R_BW, R_MIX, R_SAT, R_SAT + 1, R_SAT + 2, R_SAT + 3, R_MOD_SHAPE, R_MOD_TGT, R_OUT, SAT_X + 3, SAT_X + 4, SAT_X + 5];
/// a texture-engine member's ON / MIX / OUT / strip bank: `txt_bank(algo) + offset` (VAPORIZE .. RESONATOR at 400 + 10 *
/// algo, RAIN .. GRAIN DELAY at 440 + 10 * (algo - 3); VAPORIZE has no strip)
const TXT_STEP: usize = 10;
const TXT_CANON: [usize; 10] = [T_ON, T_MIX, T_OUT, T_SAT, T_SAT + 1, T_SAT + 2, T_SAT + 3, SAT_X + 6, SAT_X + 7, SAT_X + 8];
/// TILE's FLUTTER (a canonical key of its own: bank + 21 like ROOM's EARLY)
const R_FLUTTER: usize = 147;
/// the route token of the gate (0..2 = the slot columns)
const GTE: u8 = 3;
// pass 5 members' cells (their own slots)
const RN_MODE: usize = 600;
const RN_COLOR: usize = 601;
const RN_LEVEL: usize = 602;
const RN_RESP: usize = 603;
const RN_CRACKLE: usize = 604;
const RN_DENS: usize = 605;
const RN_WIDTH: usize = 606;
const RN_MOD: usize = 607;
const RN_MOD_RATE: usize = 608;
const RN_FREQ: usize = 609;
const RN_BW: usize = 610;
const DP_SENS: usize = 620;
const DP_SIZE: usize = 621;
const DP_SIZE_R: usize = 622;
const DP_RISE: usize = 623;
const DP_DECAY: usize = 624;
const DP_COUNT: usize = 625;
const DP_SPREAD: usize = 626;
const DP_WIDTH: usize = 627;
const DP_CAVE: usize = 628;
const DP_CAVE_SIZE: usize = 629;
const DP_FREQ: usize = 630;
const DP_BW: usize = 631;
const DP_DENS: usize = 632;
const DP_STRIKE: usize = 633;
const BN_SYNC: usize = 640;
const BN_DROP: usize = 641;
const BN_DIV: usize = 642;
const BN_ELASTIC: usize = 643;
const BN_HITS: usize = 644;
const BN_STIFF: usize = 645;
const BN_SPREAD: usize = 646;
const BN_JITTER: usize = 647;
const BN_FREQ: usize = 648;
const BN_BW: usize = 649;
const GD_SYNC: usize = 660;
const GD_TIME: usize = 661;
const GD_DIV: usize = 662;
const GD_SIZE: usize = 663;
const GD_DENS: usize = 664;
const GD_SPRAY: usize = 665;
const GD_FB: usize = 666;
const GD_REV: usize = 667;
const GD_SPREAD: usize = 668;
const GD_STACK: usize = 669;
const GD_RATIO: usize = 670;
const GD_FREQ: usize = 671;
const GD_BW: usize = 672;
const O_DAMP: usize = 431;
const O_GLIDE: usize = 432;
/// IN GAIN and MUTE (pass 5)
const S_IN_GAIN: usize = 33;
const S_MUTE: usize = 34;

fn rvb_bank(a: u8) -> usize {
    if a < 6 { 200 + RVB_STEP * a as usize } else { 500 + RVB_STEP * (a as usize - 6) }
}
fn txt_bank(a: u8) -> usize {
    if a < 3 { 400 + TXT_STEP * a as usize } else { 440 + TXT_STEP * (a as usize - 3) }
}
/// The reverb algo and bank offset of slot `n`, if it is in a reverb bank.
fn rvb_of(n: usize) -> Option<(u8, usize)> {
    match n {
        200..=379 => Some((((n - 200) / RVB_STEP) as u8, (n - 200) % RVB_STEP)),
        500..=559 => Some((6 + ((n - 500) / RVB_STEP) as u8, (n - 500) % RVB_STEP)),
        _ => None,
    }
}
/// The texture-engine algo and bank offset of slot `n`, if it is in a texture bank.
fn txt_of(n: usize) -> Option<(u8, usize)> {
    match n {
        400..=429 => Some((((n - 400) / TXT_STEP) as u8, (n - 400) % TXT_STEP)),
        440..=479 => Some((3 + ((n - 440) / TXT_STEP) as u8, (n - 440) % TXT_STEP)),
        _ => None,
    }
}

/// The canonical (pass-3) slot a member's own slot stands for (the identity outside the reverb / texture banks).
pub(crate) fn canon(n: usize) -> usize {
    if let Some((a, o)) = rvb_of(n) {
        return match o {
            21 => match a {
                ROOM | CHAMBER => R_EARLY,
                PLATE => R_BANDW,
                TILE => R_FLUTTER,
                _ => R_SPREAD,
            },
            22 => R_BLOOM,
            // the MOD department (pass 8): MODE / DEPTH read as the delay's
            23 => 137,
            24 => 138,
            o if o < RVB_CANON.len() => RVB_CANON[o],
            _ => n,
        };
    }
    if let Some((_, o)) = txt_of(n) {
        return TXT_CANON[o];
    }
    // the textures' MOD department at 700 + 4 * algo: MODE / DEPTH as the delay's, MOD / RATE as VAPORIZE's
    if (700..728).contains(&n) {
        return [137, 138, 702, 703][(n - 700) % 4];
    }
    n
}

/// Member `m`'s own slot for canonical slot `c` (DELAY's and the texture cells' slots are their own).
fn real(m: u8, c: usize) -> usize {
    match engine(m) {
        ENG_DLY => c,
        ENG_RVB => {
            let b = rvb_bank(reverb_algo(m));
            match c {
                R_EARLY | R_BANDW | R_SPREAD | R_FLUTTER => b + 21,
                R_BLOOM => b + 22,
                _ => RVB_CANON.iter().position(|&x| x == c).map(|o| b + o).unwrap_or(c),
            }
        }
        _ => {
            let b = txt_bank(texture_algo(m));
            TXT_CANON.iter().position(|&x| x == c).map(|o| b + o).unwrap_or(c)
        }
    }
}

/// The member a parameter belongs to (None: global, freeze, gate, routing).
fn member_of(n: usize) -> Option<u8> {
    if let Some((a, _)) = rvb_of(n) {
        return Some(reverb_member(a));
    }
    if let Some((a, _)) = txt_of(n) {
        return Some(texture_member(a));
    }
    Some(match n {
        40..=58 | 130..=138 | 160..=162 => M_DLY,
        700..=727 => texture_member(((n - 700) / 4) as u8),
        90..=109 | 151 => M_VAP,
        110..=117 | 152..=154 => M_SHM,
        120..=124 | 155..=157 | 430..=432 => M_RSO,
        600..=610 => M_RAIN,
        620..=633 => M_DROP,
        640..=649 => M_BOUNCE,
        660..=672 => M_GDLY,
        _ => return None,
    })
}

/// A member's MOD department (pass 8): its MODE slot (DEPTH is the next), its MOD / RATE pair and its menu's mode ids.
fn mode_slot(m: u8) -> usize {
    match engine(m) {
        ENG_DLY => 137,
        ENG_RVB => rvb_bank(reverb_algo(m)) + 23,
        _ => 700 + 4 * texture_algo(m) as usize,
    }
}
fn modrate_slots(m: u8) -> (usize, usize) {
    match engine(m) {
        ENG_DLY => (D_MOD, D_MOD_RATE),
        ENG_RVB => (real(m, R_MOD), real(m, R_RATE)),
        _ => match texture_algo(m) {
            SHIMMER => (H_MOD, H_MOD_RATE),
            RESONATOR => (O_MOD, O_MOD_RATE),
            RAIN => (RN_MOD, RN_MOD_RATE),
            a => (702 + 4 * a as usize, 703 + 4 * a as usize),
        },
    }
}
fn mode_menu(m: u8) -> &'static [u8] {
    if engine(m) == ENG_DLY || engine(m) == ENG_RVB {
        return &LOOP_MODES;
    }
    match texture_algo(m) {
        SHIMMER => &LOOP_MODES,
        RESONATOR => &RSO_MODES,
        _ => &TXT_MODES,
    }
}

/// A member's ON, and its strip's first slot and BIAS (None: VAPORIZE, whose row is MOD).
fn on_slot(m: u8) -> usize {
    real(m, [D_ON, R_ON, T_ON][engine(m) as usize])
}

fn strip_slots(m: u8) -> Option<(usize, usize)> {
    if m == M_VAP {
        return None;
    }
    let f = engine(m) as usize;
    Some((real(m, SAT_BASE[f]), real(m, SAT_X + 3 * f)))
}

/// The STAGE positions a member's strip allows (no loop to put it in: PRE / POST).
fn strip_stages(m: u8) -> &'static [&'static str] {
    if matches!(m, M_DLY | M_RSO | M_RAIN | M_DROP | M_BOUNCE | M_GDLY) {
        &STAGES[..2]
    } else {
        &STAGES
    }
}

/// The ROUTING as tokens left to right: the slot columns 0..2 with the gate (GTE) at GATE POS.
fn order4(gate_pos: u8) -> [u8; 4] {
    let g = (gate_pos as usize).min(3);
    let mut o = [0u8; 4];
    let mut c = 0u8;
    for (i, v) in o.iter_mut().enumerate() {
        if i == g {
            *v = GTE;
        } else {
            *v = c;
            c += 1;
        }
    }
    o
}

/// the strip menu's CUSTOM (the drawn curve)
const CUSTOM_MENU: i32 = 16;
/// curve editor: points per curve
const DRAW_PTS: usize = PT_CAP;

/// `hub_tab`: the modules or the GATE page.
const PAGE_GATE: i32 = 1;

// layout (logical units, the mockup's 125 % frame at 100 %): the three module columns, the meter column, the output column
/// the three module columns, left to right in ROUTING order
const COL_X: [f32; 3] = [10.0, 248.0, 486.0];
const MOD_W: f32 = 224.0;
/// The theme editor's area: the middle and right module columns together, its cells four across it.
const THEME_W: f32 = COL_X[2] + MOD_W - COL_X[1];
const THEME_CW: f32 = ((THEME_W - 18.0) / 4.0) as i32 as f32;
/// Down to the bottom of the theme cells' third row.
const THEME_H: f32 = R1 + 2.0 * 50.0 + CH - DISP_Y;
const COL_MTR: f32 = 720.0;
const COL_OUT: f32 = 772.0;
const OUT_W: f32 = 92.0;
/// a module's VU beside its display, the display's width left of it
const VU_W: f32 = 11.0;
const DISP_W: f32 = MOD_W - VU_W - 2.0;
/// the sat strip's curve thumbnail
const THUMB: f32 = 44.0;
/// a cell and the step between cells
const CW: f32 = 70.0;
const CS: f32 = 77.0;
const CH: f32 = 44.0;
const HEAD_Y: f32 = 8.0;
const TAG_Y: f32 = 38.0;
const DISP_Y: f32 = 64.0;
const DISP_H: f32 = 100.0;
const R1: f32 = 176.0;
const R2: f32 = 226.0;
const R3: f32 = 276.0;
/// pass 8: every slot is 3 x 4; row 4 = [MODE | DEPTH] [MOD | RATE] [MIX | OUT]
const R4: f32 = 326.0;
const STRIP_Y: f32 = 384.0;
const STRIP_H: f32 = 44.0;

/// The strip's shapes as the menu shows them (`params::STRIP_SHAPES`, upper case; the grain saturator has all but CUSTOM).
const STRIP_UP: [&str; 17] = [
    "TUBE", "SOFT", "RATIONAL", "ATAN", "HARD", "TRI FOLD", "SINE FOLD", "CROSSOVER", "CHEBY", "WRAP", "RECTIFY", "BITCRUSH", "ASYM FOLD", "DIODE", "RATIO 2:1", "RATIO 4:1",
    "CUSTOM",
];

/// A module's meter: level and peak hold per side, when each hold was set, the last over.
#[derive(Clone, Copy, Default)]
struct ModVu {
    v: [f32; 2],
    hold: [f32; 2],
    hold_t: [f64; 2],
    clip_t: f64,
}

#[derive(Clone, Copy)]
enum MenuKind {
    /// a choice parameter: the item id is its index from the parameter's minimum
    Param(usize),
    Palette,
    Size,
    Panel,
    Preset,
    /// VAPORIZE's MOD row: id 1..3 = a filter, 100 + menu index = SAT with that shape
    VapFx,
    /// a slot column's member menu: id = a member (M_*), MENU_INIT = Initialize module
    Member(usize),
    /// the envelope editor's SHAPE and GRID lists: id = the index in the list
    EnvShape,
    Grid,
}

/// the member menu's Initialize module
const MENU_INIT: i32 = 100;
/// the member menu's DELAY modes (DELAY's subfamily): id = MENU_DLY_MODE + mode
const MENU_DLY_MODE: i32 = 1000;

/// kind: 0 selectable item, 1 header (dim, not selectable), 2 separator
#[derive(Clone)]
struct MItem {
    label: String,
    kind: u8,
    id: i32,
}

/// Meter ranges: (dB span, dB values labelled), cycled by clicking the bars.
const VU_RANGES: [(f32, &[i32]); 4] = [(48.0, &[-6, -12, -24, -36]), (24.0, &[-3, -6, -12, -18]), (72.0, &[-12, -24, -48, -60]), (12.0, &[-2, -4, -6, -9])];

const MENU_ROWS: usize = 27;
const MENU_ROW_H: f32 = 14.0;

/// Window scale steps (percent of the W x H base size).
const SIZES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

struct Menu {
    kind: MenuKind,
    x: f32,
    y: f32,
    items: Vec<MItem>,
    checked: i32,
    scroll: usize,
}

/// Outcome of a file dialog on its worker thread.
pub enum Dlg {
    Pending,
    Cancelled,
    Loaded(Preset),
    Saved(String),
}

mod envedit;
mod help;
mod ir;
mod scope;

#[cfg(test)]
pub(crate) use help::copy as help_copy;

pub struct State {
    /// widget interaction state (satcomp-ui); `State` derefs to it
    pub kit: Kit,
    /// packed scope settings (see scope.rs)
    scope_cfg: i32,
    /// scope viewport drag start: (mouse x, mouse y, window step, ceiling step)
    scope_drag: (f32, f32, usize, usize),
    scope_clk: satcomp_ui::scroll::ScrollClock,
    /// the delay's transient scope: its own clock
    dscope_clk: satcomp_ui::scroll::ScrollClock,
    /// VAPORIZE's grain snapshots and the goniometer points, replayed in audio time (bursty host blocks: Linux + PulseAudio)
    grain_clk: satcomp_ui::scroll::ScrollClock,
    grain_t: f64,
    gonio_clk: satcomp_ui::scroll::ScrollClock,
    gonio_t: f64,
    dscope_t: f64,
    /// animation values from the audio thread, replayed in audio time (see satcomp-ui/src/meter.rs)
    meter: satcomp_ui::meter::MeterReader,
    meter2: satcomp_ui::meter::MeterReader,
    meter_t: f64,
    scope_t: f64,
    /// the IR preview per column (a reverb member's): its worker and its last render
    ir: [ir::IrView; 3],
    pub app: AppState,
    pub dummy_params: Arc<SatVerbParams>,
    pub dummy_shared: Arc<Shared>,
    pub pal: usize,
    pub light: bool,
    pub face: usize,
    logo_pend: f64,
    vt1: usize,
    vt2: usize,
    menu: Option<Menu>,
    // meters
    ivl: f32,
    /// the GATE page's meters: IN (into the gate), the EXT SC level per side, the last over
    gin: f32,
    scv: [f32; 2],
    gclip_t: f64,
    /// the MIDI monitor: the last counter seen and when it changed
    midi_seen: u32,
    midi_t: f64,
    ivr: f32,
    ihl_l: f32,
    ihl_r: f32,
    ihl_l_t: f64,
    ihl_r_t: f64,
    iclip_t: f64,
    ovl: f32,
    ovr: f32,
    hl_l: f32,
    hl_r: f32,
    hl_l_t: f64,
    hl_r_t: f64,
    clip_lat: bool,
    vu_ri: usize,
    /// the output column shows the FREEZE page (its settings) instead of FREEZE + the OUT filters (SatEQ's DYNAMIC page flow)
    frz_page: bool,
    /// the gate meters' THRESHOLD drag: the pointer's y last frame (shift = fine moves from there)
    thr_my: f32,
    /// the output column's viewport shows the spectrum instead of the goniometer (click it to switch)
    spec_view: bool,
    /// a MODE picker held: (slot, press y, index at the press, dragged) -- a drag steps the modes, a click opens the list
    mpick: Option<(usize, f32, i32, bool)>,
    /// OUT COMP's gain reduction as displayed, dB (peak, falling)
    comp_gr: f32,
    punch_gr: f32,
    /// I>O as displayed (eased)
    io_disp: f32,
    /// the correlation as displayed (eased)
    corr_disp: f32,
    /// a second checked item in the open menu, -1 = none
    menu_check2: i32,
    /// the filter VAPORIZE's MOD switches back on to (the last one picked)
    vap_last_fx: i32,
    /// router chips: the route token pressed (0..2 a slot, GTE; -1 none), where, and whether it has moved far enough to be a drag
    chip_drag: i32,
    chip_x0: f32,
    chip_moved: bool,
    /// CLEAR held down
    clear_down: bool,
    /// a route number pressed: the route token being moved (0..2 a slot column, GTE), -1 none
    route_drag: i32,
    /// per slot column: its meter, and whether its sat strip's extended view is open
    mvu: [ModVu; 3],
    ext: [bool; 3],
    /// per slot column: its sat strip's input peak, falling (the curve animations)
    sat_disp: [f32; 3],
    /// per slot column: its output's mid and side spectra (the band graph's underlay)
    spec_mid: [Spectrum; 3],
    spec_side: [Spectrum; 3],
    /// the output column's spectrum view: output mid, output side, input mid, input side
    spec_io: [Spectrum; 4],
    /// the key filter view's spectrum
    spec_key: Spectrum,
    /// the column whose drawn curve is being edited (-1 none); the shape was seen on CUSTOM since (another pick closes it)
    cedit: i32,
    edit_seen: bool,
    /// curve editor: mirror tool on (odd, or even with `even`), the dragged point, the dragged handle and whether on its ghost
    sym_mode: bool,
    even: bool,
    cpt: usize,
    /// SQR painting: the last cell and level
    sqr_last: (usize, f32),
    /// a two-row choice's drag start (y, index)
    combo_drag: (f32, usize),
    /// the GATE scope as an underlay only (the envelope operation draws over it): no drag
    scope_ro: bool,
    chd: usize,
    chg: bool,
    /// the strips' shaper tables, for the curve pictures
    luts: [ShaperLut; 3],
    // window resize grip
    resizing: bool,
    resize_off: (f32, f32),
    pub ptr_pt: (f32, f32),
    pub win_pt: (f32, f32),
    // presets
    factory: Vec<Preset>,
    user: Vec<(String, std::path::PathBuf)>,
    /// 1 = load dialog, 2 = save dialog (run after the frame is drawn)
    pending: u8,
    dlg: Option<Arc<parking_lot::Mutex<Dlg>>>,
    base: Option<(String, Preset)>,
    hold_until: f64,
}

impl State {
    /// Per-frame input snapshot (positions in logical canvas units).
    pub fn set_input(&mut self, mx: f32, my: f32, down: bool, rdown: bool, scroll: f32, shift: bool, now: f64) {
        // the egui clock restarts from 0 when the editor reopens while this State lives on: re-base the stored timestamps
        if self.kit.set_input(mx, my, down, rdown, scroll, shift, now) {
            self.hl_l_t = now;
            self.hl_r_t = now;
            self.ihl_l_t = now;
            self.ihl_r_t = now;
            self.iclip_t = -10.0;
            self.hold_until = now;
            self.scope_t = now;
            self.dscope_t = now;
            self.grain_t = now;
            self.gonio_t = now;
            self.meter_t = now;
            for v in self.ir.iter_mut() {
                v.rebase(now);
            }
            for v in self.spec_mid.iter_mut().chain(self.spec_side.iter_mut()) {
                v.rebase(now);
            }
            for v in self.mvu.iter_mut() {
                v.hold_t = [now; 2];
                v.clip_t = -10.0;
            }
        }
    }

    pub fn new(pal: usize, light: bool, face: usize, params: &SatVerbParams) -> Self {
        let mut kit = Kit::new(SLOTS);
        let meta = &mut kit.meta;
        for &(n, _, mn, mx, df) in TABLE {
            // percent cells move in 0.1 steps, ints in 1
            meta[n] = Meta { min: mn, max: mx, def: df, mode: 0, snap: 0, step: if mx - mn > 50.0 { 0.1 } else { 1.0 } };
        }
        for s in satverb_dsp::spec::SPECS {
            if s.step > 0.0 {
                meta[s.slot].step = s.step;
            }
        }
        let mut sp = |n: usize, mode: u8, snap: u8, step: f32| {
            meta[n].mode = mode;
            meta[n].snap = snap;
            meta[n].step = step;
        };
        // log travel: times, frequencies, rates (every reverb member's own slots by their canonical one)
        for n in [D_TIME, D_TIME_R, S_FRZ_MS, S_RELEASE, S_ENV_LEN] {
            sp(n, 1, 0, 1.0);
        }
        for n in [D_FREQ, H_FREQ] {
            sp(n, 1, 0, 1.0);
        }
        for n in [D_MOD_RATE, H_MOD_RATE, O_MOD_RATE] {
            sp(n, 1, 0, 0.01);
        }
        for &(n, ..) in TABLE {
            match canon(n) {
                R_FREQ => sp(n, 1, 0, 1.0),
                R_PRE => sp(n, 2, 1, 0.1),
                R_RATE | 703 => sp(n, 1, 0, 0.01),
                _ => {}
            }
        }
        sp(V_RATE, 1, 2, 0.01);
        sp(S_ATTACK, 1, 0, 0.1);
        sp(S_SC_HP, 1, 1, 1.0);
        sp(S_SC_LP, 1, 2, 1.0);
        // OUT stage: log travel, snapping to OFF at the ends as the key filters
        sp(S_OUT_HP, 1, 1, 1.0);
        sp(S_OUT_LP, 1, 2, 1.0);
        sp(S_MONO_SUB, 1, 1, 1.0);
        sp(S_ARP_HZ, 1, 0, 0.01);
        sp(S_RMS, 2, 1, 0.1);
        sp(S_HOLD, 2, 1, 1.0);
        sp(S_RANGE, 0, 1, 0.1);
        sp(H_SHIFT, 0, 0, 1.0);
        sp(O_TUNE, 0, 0, 1.0);
        sp(V_PAN, 0, 0, 1.0);
        let mut st = Self {
            kit,
            pal,
            light,
            face,
            scope_cfg: params.scope.load(Ordering::Relaxed),
            scope_drag: (0.0, 0.0, 0, 0),
            scope_clk: Default::default(),
            dscope_clk: Default::default(),
            grain_clk: Default::default(),
            grain_t: 0.0,
            gonio_clk: Default::default(),
            gonio_t: 0.0,
            dscope_t: 0.0,
            meter: satcomp_ui::meter::MeterReader::new(vec![
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::Peak(0.15),
                satcomp_ui::meter::Kind::Peak(0.15),
                satcomp_ui::meter::Kind::State,
                satcomp_ui::meter::Kind::State,
            ]),
            meter2: satcomp_ui::meter::MeterReader::new(vec![satcomp_ui::meter::Kind::State; 6]),
            meter_t: 0.0,
            scope_t: 0.0,
            ir: std::array::from_fn(|_| ir::IrView::new()),
            app: AppState::new(),
            dummy_params: Arc::new(SatVerbParams::from_defaults(None)),
            dummy_shared: Arc::new(Shared::new()),
            logo_pend: -1.0,
            vt1: 0,
            vt2: 0,
            menu: None,
            ivl: 0.0,
            gin: 0.0,
            scv: [0.0; 2],
            gclip_t: -10.0,
            midi_seen: 0,
            midi_t: -10.0,
            ivr: 0.0,
            ihl_l: 0.0,
            ihl_r: 0.0,
            ihl_l_t: 0.0,
            ihl_r_t: 0.0,
            iclip_t: -10.0,
            ovl: 0.0,
            ovr: 0.0,
            hl_l: 0.0,
            hl_r: 0.0,
            hl_l_t: 0.0,
            hl_r_t: 0.0,
            clip_lat: false,
            vu_ri: 0,
            frz_page: false,
            thr_my: 0.0,
            spec_view: false,
            mpick: None,
            comp_gr: 0.0,
            punch_gr: 0.0,
            io_disp: 0.0,
            corr_disp: 1.0,
            menu_check2: -1,
            vap_last_fx: 1,
            chip_drag: -1,
            chip_x0: 0.0,
            chip_moved: false,
            clear_down: false,
            route_drag: -1,
            mvu: [ModVu { clip_t: -10.0, ..Default::default() }; 3],
            ext: [false; 3],
            sat_disp: [0.0; 3],
            spec_mid: std::array::from_fn(|_| Spectrum::new()),
            spec_side: std::array::from_fn(|_| Spectrum::new()),
            spec_io: std::array::from_fn(|_| Spectrum::new()),
            spec_key: Spectrum::new(),
            cedit: -1,
            edit_seen: false,
            sym_mode: true,
            even: false,
            cpt: 0,
            sqr_last: (0, 0.0),
            combo_drag: (0.0, 0),
            scope_ro: false,
            chd: 0,
            chg: false,
            luts: std::array::from_fn(|_| ShaperLut::new(0)),
            resizing: false,
            resize_off: (0.0, 0.0),
            ptr_pt: (0.0, 0.0),
            win_pt: (W, H),
            factory: presets::factory(),
            user: presets::scan_user(),
            pending: 0,
            dlg: None,
            base: None,
            hold_until: 0.0,
        };
        st.restore_custom(params);
        st
    }

    /// Colours the canvas draws with: the editor preview while editing, else the active scheme.
    pub fn colors(&self) -> [f32; 9] {
        self.app.colors(self.pal, self.light)
    }

    /// The editor state is built before the host restores the project: re-read the saved look every time the window opens.
    pub fn sync_look(&mut self, params: &SatVerbParams) {
        let (pal, light) = initial_palette(params);
        self.pal = pal;
        self.light = light;
        self.face = satcomp_ui::canvas::font_sanitize(params.font.load(Ordering::Relaxed));
        self.scope_cfg = params.scope.load(Ordering::Relaxed);
        self.restore_custom(params);
    }

    /// A project that used a user theme: resolve it from the themes file or the project copy.
    pub fn restore_custom(&mut self, params: &SatVerbParams) {
        let pal = self.app.restore_custom(self.pal, &params.custom_theme.lock());
        if pal != self.pal || pal >= satcomp_ui::canvas::PALETTES.len() {
            self.pal = pal;
            params.palette_v2.store(pal as i32, Ordering::Relaxed);
        }
    }

    /// Constant meter / readout values for the theme editor's dummy page.
    pub fn fill_dummy(&self) {
        let d = &self.dummy_shared;
        d.opk[0].store(0.8, Ordering::Relaxed);
        d.opk[1].store(0.5, Ordering::Relaxed);
        d.ipk[0].store(0.7, Ordering::Relaxed);
        d.ipk[1].store(0.6, Ordering::Relaxed);
        d.clip.store(true, Ordering::Relaxed);
        if d.scope.head() == 0 {
            for i in 0..1600u32 {
                let phase = (i % 250) as f32;
                let pre = 0.08 + 0.6 * (-phase / 120.0).exp();
                let out = if phase < 90.0 { pre } else { pre * 0.05 };
                d.scope.push(out, pre);
                d.dscope.push(pre * 0.6, if phase < 20.0 { 0.7 } else { 0.0 });
            }
            for i in 0..crate::XyRing::LEN {
                let a = i as f32 * 0.37;
                d.gonio.push(0.4 * a.sin(), 0.4 * (a * 1.13).sin());
            }
        }
        for _ in 0..16 {
            d.meter.push([0.3, 1.0, 0.4, 0.3, -1.0, 0.0]);
        }
        // module meters and sat peaks (taken each frame, so set each frame)
        for k in 0..3 {
            d.mpk[k][0].store(0.45 - 0.08 * k as f32, Ordering::Relaxed);
            d.mpk[k][1].store(0.38 - 0.08 * k as f32, Ordering::Relaxed);
            d.spk[k].store(0.3, Ordering::Relaxed);
        }
    }

    /// Tests: open strip `k`'s extended view, and its curve editor with `edit`.
    #[cfg(test)]
    pub(crate) fn open_ext(&mut self, k: usize, edit: bool) {
        self.ext[k] = true;
        if edit {
            self.cedit = k as i32;
        }
    }

    /// Tests: open the About page.
    #[cfg(test)]
    pub(crate) fn open_about(&mut self) {
        let pal = self.pal;
        self.app.toggle_about(pal);
    }

    /// The parameter snapshot the viewports are drawn from (with the editor's pending writes on top, so they follow the mouse).
    pub fn live_dsp(&self, pr: &SatVerbParams) -> ChainParams {
        if self.any_pending() {
            pr.to_dsp_over(&|n| self.pending(n))
        } else {
            pr.to_dsp()
        }
    }
}

impl Deref for State {
    type Target = Kit;
    fn deref(&self) -> &Kit {
        &self.kit
    }
}
impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut Kit {
        &mut self.kit
    }
}

pub struct Env<'a> {
    pub params: &'a SatVerbParams,
    pub setter: &'a ParamSetter<'a>,
    pub shared: &'a Shared,
    pub dsp: ChainParams,
}

pub struct Gui<'a> {
    pub s: &'a mut State,
    pub cv: Canvas<'a>,
    pub env: Env<'a>,
}

impl<'a> Widgets<'a> for Gui<'a> {
    fn kit(&mut self) -> &mut Kit {
        &mut self.s.kit
    }
    fn kit_ref(&self) -> &Kit {
        &self.s.kit
    }
    fn cv(&mut self) -> &mut Canvas<'a> {
        &mut self.cv
    }
    fn param_ptr(&self, n: usize) -> Option<ParamPtr> {
        self.env.params.ptr(n)
    }
    fn host(&self) -> &dyn GuiContext {
        self.env.setter.raw_context
    }
    fn masked(&self) -> bool {
        self.s.app.edit.is_some()
    }
    fn fmt(&self, n: usize, v: f32) -> String {
        let d = &self.env.dsp;
        // SIZE reads as the loop's length in ms (the mean delay line), not a percentage
        if let Some((a, o)) = rvb_of(n) {
            if RVB_CANON.get(o) == Some(&R_SIZE) {
                return ms(satverb_dsp::reverb::size_ms(a, (v / 100.0) as f64) as f32);
            }
        }
        if n == H_SIZE {
            return ms(satverb_dsp::vast::size_ms((v / 100.0) as f64) as f32);
        }
        match canon(n) {
            // SPRING's RATE is its length, held to the spring's range
            D_TIME if d.delay.mode == SPRING => ms(v.clamp(SPRING_MS.0 as f32, SPRING_MS.1 as f32)),
            // the MOD row's filters read DRIVE as their frequency
            V_FX_DRIVE if (1..=3).contains(&d.textures[VAPORIZE as usize].vapor.fx) => hz(20.0 * 1000f32.powf(v / 100.0)),
            // while TRACK follows a note, TUNE is a transpose around TRACK_CENTER
            O_TUNE if d.textures[RESONATOR as usize].reso.track != TRACK_OFF => format!("{:+.0}st", track_transpose(v as f64)),
            c => fmt_slot(c, v),
        }
    }
}

impl<'a> AppearanceUi<'a> for Gui<'a> {
    fn app(&mut self) -> &mut AppState {
        &mut self.s.app
    }
    fn app_ref(&self) -> &AppState {
        &self.s.app
    }
    fn pal(&self) -> usize {
        self.s.pal
    }
    fn light(&self) -> bool {
        self.s.light
    }
    fn face(&self) -> usize {
        self.s.face
    }
    fn commit_scheme(&mut self, pal: usize, encoded: String) {
        self.s.pal = pal;
        self.env.params.palette_v2.store(pal as i32, Ordering::Relaxed);
        *self.env.params.custom_theme.lock() = encoded;
        self.apply_pal();
    }
    fn commit_light(&mut self, light: bool) {
        self.s.light = light;
        self.env.params.light.store(light, Ordering::Relaxed);
        self.apply_pal();
    }
    fn plugin_key(&self) -> &'static str {
        "satverb"
    }
    fn presets_dir(&self) -> Option<std::path::PathBuf> {
        crate::presets::user_dir()
    }
    fn factory_fill_solid(&self) -> bool {
        true
    }
    fn commit_face(&mut self, face: usize) {
        self.s.face = face;
        self.env.params.font.store(face as i32, Ordering::Relaxed);
        self.cv.set_face(face);
    }
    fn fft_solid(&self) -> Option<bool> {
        Some(self.env.params.fft_solid.load(Ordering::Relaxed))
    }
    fn commit_fft_solid(&mut self, solid: bool) {
        self.env.params.fft_solid.store(solid, Ordering::Relaxed);
    }
    fn fill_label(&self) -> &'static str {
        "VIZ FILL"
    }
    fn about_paras(&self) -> &'static [&'static [&'static str]] {
        ABOUT_TEXT
    }
    fn about_misc(&self) -> &'static [&'static str] {
        ABOUT_MISC
    }
    fn changelog(&self) -> &'static [(&'static str, &'static [&'static str])] {
        CHANGELOG
    }
    fn manual_pdf(&self) -> Option<(&'static str, &'static [u8])> {
        Some((
            concat!("SatVerb-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/manual/SatVerb/SatVerb-Manual-v", env!("CARGO_PKG_VERSION"), ".pdf")),
        ))
    }
    fn draw_flow(&mut self, r: Rect, byp: bool) {
        self.draw_flow_at(r.x, r.y, r.w, r.h, byp);
    }
    fn about_scroll_drag_start(&mut self) {
        self.vt1 = 0;
        self.vt2 = 0;
    }
}

impl<'a> Deref for Gui<'a> {
    type Target = State;
    fn deref(&self) -> &State {
        self.s
    }
}
impl<'a> DerefMut for Gui<'a> {
    fn deref_mut(&mut self) -> &mut State {
        self.s
    }
}

/// About page copy. Each inner slice is one paragraph, each string one source line.
const ABOUT_TEXT: &[&[&str]] = &[
    &[
        "A spatial saturation suite with 3 submodules and a built-in gate.",
        "Mix, match and route between 16 effects from Delay / Reverb / Texture",
        "In space, no one can hear you saturate <:",
    ],
    &[
        "Effect rosters:",
        "== Delay Group ==",
        "- [DELAY]: 4 different delay flavors",
        "  - [ECHO]: Straight repeats, clean or tape-worn",
        "  - [PING]: Repeats bounce between left and right",
        "  - [DUAL]: Separate L and R timings that can cross-feed",
        "  - [SPRING]: A twangy, chirping spring tank",
        "- [BOUNCE]: A delay modeled after a falling bouncing ball",
        "- [GRAIN DELAY]: A chop-and-scatter granular delay unit",
        "",
        "== Reverb Group ==",
        "- [ROOM]: A small room with clear early reflections",
        "- [CHAMBER]: A live room, dense and even",
        "- [TILE]: A hard-walled bathroom with flutter echo",
        "- [PLATE]: The classic bright, dense plate",
        "- [HALL]: A big, smooth space",
        "- [CLOUD]: A soft wash that blooms and spreads",
        "- [TANK]: A lean, colored four-line tank",
        "- [VAST]: Huge swells that can ring for minutes",
        "",
        "== Texture Group ==",
        "- [VAPORIZE]: A pitch shifting granular unit",
        "- [SHIMMER]: A pitch shifter looped inside a reverb",
        "- [RESONATOR]: A singing bowl/cymbal ringing infuser",
        "- [RAIN]: An ambient noise effect",
        "- [WATERDROP]: A water drip and splash generator",
    ],
    &[
        "The three columns are the main reverb engine slots. The number box on the left shows each one's place in the routing order.",
        "",
        "[Drag] the number button to move a module to any of the 3 column positions",
        "",
        "[Click] a column's category name to bypass the module",
        "[Shift-click] to solo that module",
        "[Right-click] for the full effect list (the arrow icons step through group members); a member from another slot swaps with it. [INITIALIZE MODULE] resets that effect.",
    ],
    &[
        "[ROUTING] shows the three slots and the gate.",
        "[Click] a chip to switch an effect or the gate on or off",
        "[Drag] a chip to change the order",
        "[Drag] a column's number onto another column to swap the two",
    ],
    &[
        "Each module's [SAT Strip] has a shape, a level-matched [DRIVE Slider] and a [STAGE Selector]:",
        "- [PRE]: before the effect",
        "- [POST]: after the effect",
        "- [LOOP]: inside the feedback loop",
        "- [WEAR]: every pass a little more worn",
        "[Click] the [= Button] to open the big view:",
        "- [BIAS Slider], [TILE Slider] and [ASYM Slider]",
        "- a custom curve, drawn with the pencil",
    ],
    &[
        "[FREEZE Button] holds the sound:",
        "- [TAIL]: holds the tails",
        "- [LOOP]: loops the last [RATE Slider] of the input in place of the dry",
        "- [L>VRB]: feeds that loop into the modules only",
        "[CLEAR Button] wipes every tail.",
    ],
    &[
        "[GATE Button], in the output column, opens the gate page.",
        "It works as a gate or ducker, wherever it sits in the chain.",
        "The key is the dry, a sidechain, [MIDI] notes or its own square [ARP].",
    ],
    &[
        "[Shift-click] a module's tag or chip to solo it; the others pass through, and the gate still applies.",
        "[MUTE Button] cuts the input and lets the tails ring out.",
    ],
    &[
        "== Meters ==",
        "[I] hatched, [O] solid; a meter per module beside its display; the correlation over the goniometer",
    ],
];
const ABOUT_MISC: &[&str] = &[
    "[Drag] the [I Meter] to set the input gain",
    "[Drag] the [O Meter] to set the output gain",
    "[Drag] a module's meter to set its output",
    "[Right-click] a meter to cycle its range",
    "[Drag] the gate scope to zoom it and set its time window",
    "[Drag] a band graph: sideways for frequency, up and down for width",
    "[Drag] the [I Meter] or [K Meter] on the gate page to set the threshold",
    "[Double-click] a key filter dot to reset it",
    "[Right-click] an empty part of the panel: [RESET SCALE Option]",
];

/// Changelog, newest first.
const CHANGELOG: &[(&str, &[&str])] = &[
    ("v0.1.1", &["Loading a preset clears the old tails (they fade out, then the new sound starts clean) instead of carrying them over."]),
    ("v0.1", &["UI SCALE goes down to 75%.", "PUNCH on the delay (top right of its display): OTT-style three-band compression that makes the repeats dense and even, with auto make-up.", "First release: three effect slots in any order (DELAY, reverbs, textures from a roster of sixteen members), each with its own sat strip, OUT and meter, plus a GATE page, FREEZE and an output section.", "Members include TANK, PLATE, HALL, SPRING, CHAMBER, VAST, CLOUD, VAPORIZE, SHIMMER, RESONATOR, TILE, BOUNCE, GRAIN DELAY, RAIN and WATERDROP. Loudness is matched across members.", "The GATE page (SatGate's): SOURCE DRY / EXT / MIDI / ARP, GATE or a drawn ENVELOPE, drag the IN / K meters for THRESHOLD, LENGTH as a division or ms (LEN / MS).", "SOLO per slot, MUTE, IN GAIN; the meters are faders (I / O = IN / OUT GAIN). Right-click an empty part of the panel for RESET SCALE."]),
];

/// Palette index and light flag to start with (`palette-v2`; -1 = not set yet = the first scheme, dark).
pub fn initial_palette(p: &SatVerbParams) -> (usize, bool) {
    let v2 = p.palette_v2.load(Ordering::Relaxed);
    if v2 >= 0 {
        return (v2 as usize, p.light.load(Ordering::Relaxed));
    }
    (0, false)
}

fn version_short() -> String {
    if cfg!(test) {
        return "TEST".into();
    }
    // "0.1.0" -> "0.1", a pre-release "0.1.0-a" -> "0.1a" (the alpha builds)
    let v = env!("CARGO_PKG_VERSION");
    let (base, pre) = v.split_once('-').unwrap_or((v, ""));
    format!("{}{}", base.strip_suffix(".0").unwrap_or(base), pre)
}

fn choice(names: &[&str], v: f32) -> String {
    names[((v + 0.5).floor().max(0.0) as usize).min(names.len() - 1)].to_string()
}

/// A frequency in at most 4 characters (the narrow OUT filter cells): 880, 7.4k, 12k.
fn hz4(v: f32) -> String {
    if v >= 9950.0 {
        format!("{:.0}k", v * 0.001)
    } else if v >= 995.0 {
        format!("{:.1}k", v * 0.001)
    } else {
        format!("{:.0}", v)
    }
}

fn hz(v: f32) -> String {
    if v >= 10000.0 {
        format!("{:.1}k", v * 0.001)
    } else if v >= 1000.0 {
        format!("{:.2}k", v * 0.001)
    } else {
        format!("{:.0}Hz", v)
    }
}

fn ms(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.2}s", v * 0.001)
    } else if v >= 10.0 {
        format!("{:.0}ms", v)
    } else {
        // under 10 ms the tenths matter (ATTACK 0.3 ms); from 10 ms whole ms (no ".0" to clip)
        format!("{:.1}ms", v)
    }
}

fn note_name(n: i32) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

fn secs(t: f32) -> String {
    if t >= 10.0 {
        format!("{:.0}s", t)
    } else if t >= 1.0 {
        format!("{:.1}s", t)
    } else {
        format!("{:.0}ms", t * 1000.0)
    }
}

/// Display text of a slot's value.
fn fmt_slot(n: usize, v: f32) -> String {
    let p = v / 100.0;
    match n {
        3..=5 => choice(&MEMBER_NAMES, v),
        S_GATE_POS => choice(&GATE_POS_NAMES, v),
        S_OS => format!("{}x", 1 << ((v + 0.5).floor().clamp(0.0, 2.0) as i32)),
        // the 44-unit squares: the unit is in their labels
        S_IN_GAIN => format!("{:+.1}", v),
        S_OUT_GAIN | S_GATE_GAIN => format!("{:+.1}dB", v),
        V_OCT => choice(&satverb_dsp::grains::OCT_NAMES, v),
        S_FLT_MODE => choice(&satverb_dsp::chain::FLT_NAMES, v),
        S_FRZ_MODE => choice(&FRZ_MODES, v),
        S_FRZ_SYNC | D_SYNC => choice(&SYNC_MODES, v),
        S_FRZ_DIV | D_DIV | D_DIV_R => choice(&DIV_NAMES, v),
        S_FRZ_MS | D_TIME | D_TIME_R | R_PRE | S_HOLD | S_RELEASE | S_ATTACK | S_ENV_LEN | S_ENV_OFFSET => ms(v),
        S_GATE_MODE => choice(&GATE_MODES, v),
        S_GATE_OP => choice(&satverb_dsp::params::GATE_OPS, v),
        S_ENV_MODE => choice(&satverb_dsp::params::ENV_MODES, v),
        S_ENV_LEN_DIV => choice(&DIV_NAMES, v),
        S_GATE_SRC => choice(&GATE_SOURCES, v),
        S_THRESH | S_HYST => format!("{:.1}dB", v),
        S_RANGE => {
            if v as f64 <= RANGE_INF_DB {
                "-INF".into()
            } else {
                format!("{:.1}dB", v)
            }
        }
        S_NOTE => {
            let k = (v + 0.5).floor() as i32;
            if k < 0 { "ANY".into() } else { note_name(k) }
        }
        S_CH => choice(&MIDI_CHANNELS, v),
        S_RMS => {
            if v < 0.05 { "PEAK".into() } else { ms(v) }
        }
        S_OUT_HP => {
            if v <= 20.5 { "OFF".into() } else { hz4(v) }
        }
        S_OUT_LP => {
            if v >= 19900.0 { "OFF".into() } else { hz4(v) }
        }
        S_SC_HP | S_MONO_SUB => {
            if v <= 20.5 { "OFF".into() } else { hz(v) }
        }
        S_SC_LP => {
            if v >= 19900.0 { "OFF".into() } else { hz(v) }
        }
        S_ARP_SYNC => choice(&SYNC_MODES, v),
        S_ARP_DIV => choice(&DIV_NAMES, v),
        S_ARP_HZ => {
            if v >= 10.0 { format!("{:.1}Hz", v) } else { format!("{:.2}Hz", v) }
        }
        S_DUTY => format!("{:.0}/{:.0}", v, 100.0 - v),
        DP_DENS => {
            let r = if p <= 0.0 { 0.0 } else { 0.5 * 160f32.powf(p) };
            if r <= 0.0 { "OFF".into() } else if r >= 10.0 { format!("{:.0}/s", r) } else { format!("{:.1}/s", r) }
        }
        D_MODE => choice(&DLY_MODES, v),
        D_FREQ | R_FREQ | H_FREQ => hz(v),
        // (703: the textures' MOD RATE, canonical)
        R_RATE | D_MOD_RATE | H_MOD_RATE | O_MOD_RATE | 703 => {
            if v >= 10.0 {
                format!("{:.0}Hz", v)
            } else if v >= 0.1 {
                format!("{:.1}Hz", v)
            } else {
                format!("{:.2}Hz", v)
            }
        }
        D_OUT | R_OUT | T_OUT => format!("{:+.1}dB", v),
        D_OFFSET => {
            if v.abs() < 0.05 {
                "0%".into()
            } else {
                format!("{}+{:.0}%", if v < 0.0 { "L" } else { "R" }, v.abs() * 0.5)
            }
        }
        R_MOD_SHAPE => choice(&MOD_SHAPES, v),
        R_MOD_TGT => choice(&MOD_TARGETS, v),
        V_SCALE | H_SCALE => choice(&SETS, v),
        n if (SAT_X..SAT_X + 9).contains(&n) && (n - SAT_X) % 3 == 2 => choice(&TILE_NAMES, v),
        n if (SAT_X..SAT_X + 9).contains(&n) && (n - SAT_X) % 3 == 0 => format!("{:+.0}%", v),
        n if n == D_SAT + 1 || n == R_SAT + 1 || n == T_SAT + 1 => choice(&STRIP_UP, v),
        V_FX_SHAPE => choice(&STRIP_UP[..16], v),
        n if n == D_SAT + 3 || n == R_SAT + 3 || n == T_SAT + 3 => choice(&STAGES, v),
        V_SHAPE => choice(&GRAIN_SHAPES, v),
        V_FX => choice(&VAP_FX, v),
        H_MODE => choice(&SHIMMER_MODES, v),
        V_DENS => {
            let d = 200f32.powf(p);
            if d >= 10.0 { format!("{:.0}/s", d) } else { format!("{:.1}/s", d) }
        }
        V_LEN => ms(10.0 * 200f32.powf(p)),
        V_POS => ms(5.0 * 400f32.powf(p)),
        V_DET => format!("{:.0}ct", 100.0 * p),
        // in semitones (the unit is left off: PITCH +12 fits its half cell next to SCALE)
        V_SEM | H_SHIFT => format!("{:+.0}", v),
        V_SEM_R => format!("{:.0}%", v),
        V_RATE => {
            if v >= 99.95 {
                "GRAIN".into()
            } else if v >= 10.0 {
                format!("{:.1}Hz", v)
            } else {
                format!("{:.2}Hz", v)
            }
        }
        V_PAN => {
            if v.abs() < 0.5 {
                "C".into()
            } else if v < 0.0 {
                format!("L{:.0}", -v)
            } else {
                format!("R{:.0}", v)
            }
        }
        O_TUNE => note_name((v + 0.5).floor() as i32),
        O_TRACK => choice(&TRACK_NAMES, v),
        O_DEC => secs(0.2 * 100f32.powf(p)),
        O_GLIDE => {
            if v >= 1000.0 { format!("{:.1}s", v * 0.001) } else { format!("{:.0}ms", v) }
        }
        BN_DROP | GD_TIME => ms(v),
        S_MUTE => choice(&["OFF", "ON"], v),
        RN_MODE => choice(&RAIN_MODES, v),
        RN_COLOR => choice(&RAIN_COLORS, v),
        RN_LEVEL | DP_SENS => format!("{:.1}dB", v),
        RN_RESP => ms(5.0 * 400f32.powf(p)),
        RN_DENS => {
            let d = 2.0 * 200f32.powf(p);
            if d >= 10.0 { format!("{:.0}/s", d) } else { format!("{:.1}/s", d) }
        }
        GD_DENS => {
            let d = 2.0 * 50f32.powf(p);
            if d >= 10.0 { format!("{:.0}/s", d) } else { format!("{:.1}/s", d) }
        }
        RN_FREQ | DP_FREQ | BN_FREQ | GD_FREQ => hz(v),
        O_PAN_RATE => format!("{:.2}Hz", v),
        RN_MOD_RATE => {
            if v >= 0.1 { format!("{:.1}Hz", v) } else { format!("{:.2}Hz", v) }
        }
        DP_SIZE => hz(400.0 * 10f32.powf(p)),
        DP_DECAY => ms(10.0 * 40f32.powf(p)),
        DP_SPREAD => ms(800.0 * p),
        DP_COUNT => format!("x{:.0}", v),
        BN_HITS => format!("{:.0}", v),
        BN_SYNC | GD_SYNC => choice(&SYNC_MODES, v),
        BN_DIV | GD_DIV => choice(&DIV_NAMES, v),
        GD_SIZE => ms(10.0 * 50f32.powf(p)),
        GD_STACK => choice(&["OFF", "ON"], v),
        GD_RATIO => choice(&GDL_RATIOS, v),
        _ => format!("{:.0}%", v),
    }
}

impl<'a> Gui<'a> {
    /// Push the active scheme's colours into the canvas.
    fn apply_pal(&mut self) {
        let a = self.app.scheme_cols(self.pal, self.light);
        self.cv.bk = [a[0], a[1], a[2]];
        self.cv.fg = [a[3], a[4], a[5]];
        self.cv.ac = [a[6], a[7], a[8]];
    }

    fn refresh_dsp(&mut self) {
        self.env.dsp = self.s.live_dsp(self.env.params);
    }

    /// Dim everything drawn next: `off` = the control does not apply right now (0.35 of the section's level `bd`).
    fn dim_if(&mut self, off: bool, bd: f32) {
        self.set_dk(if off { bd * 0.35 } else { bd });
    }


    // ------------------------------------------------------------------ widgets
    fn open_menu(&mut self, kind: MenuKind, x: f32, y: f32, items: Vec<String>, checked: usize) {
        let items = items.into_iter().enumerate().map(|(i, label)| MItem { label, kind: 0, id: i as i32 }).collect();
        self.menu = Some(Menu { kind, x, y, items, checked: checked as i32, scroll: 0 });
    }

    /// Button with a hover effect; lit: 0 off, 1 UI colour, 2 accent.
    fn hbtn(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8) -> bool {
        self.hbtn_x(x, y, w, h, s, lit, true)
    }

    /// `toggle`: false for a choice group's buttons (a lit one is the current choice: no hover recolour).
    fn hbtn_x(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, lit: u8, toggle: bool) -> bool {
        self.help_id(s, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let clicked = hv && self.press && self.act == 0;
        if lit > 0 || hv {
            self.setc((lit > 1) != (toggle && lit > 0 && hv));
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.setc(false);
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, s);
        self.setc(false);
        clicked
    }

    /// Segmented toggle group (one box, shared edges): returns the index that was clicked.
    fn seg(&mut self, x: f32, y: f32, w: f32, h: f32, labels: &[&str], sel: usize) -> Option<usize> {
        let n = labels.len();
        let mut res = None;
        for (i, l) in labels.iter().enumerate() {
            let bx = x + (w * i as f32 / n as f32).floor();
            let bx2 = x + (w * (i + 1) as f32 / n as f32).floor();
            let wi = bx2 - bx + if i + 1 < n { 1.0 } else { 0.0 };
            if self.hbtn_x(bx, y, wi, h, l, (sel == i) as u8, false) {
                res = Some(i);
            }
        }
        res
    }

    /// A choice parameter as a dropdown: `tall` = a full cell (label on top, the choice under it), else one row (label left,
    /// choice right). Click = the list, wheel = steps.
    #[allow(clippy::too_many_arguments)]
    fn drop(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str, names: &[&str], tall: bool) {
        self.help_slot(n, x, y, w, h);
        let mn = self.meta[n].min;
        let last = names.len() as i32 - 1;
        let cur = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            let items = names.iter().map(|s| s.to_string()).collect();
            self.open_menu(MenuKind::Param(n), x, y + h, items, cur as usize);
            self.press = false;
        }
        if hv && self.wheel != 0 {
            let nx = (cur + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last);
            self.click_set(n, nx as f32 + mn);
        }
        let s = names[cur as usize];
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        // the dropdown mark: a small down triangle at the right
        let (tx, ty) = (x + w - 9.0, if tall { y + 5.0 } else { y + ((h - 4.0) * 0.5).floor() });
        self.cv.tri((tx - 3.0, ty), (tx + 3.0, ty), (tx, ty + 4.0));
        if tall {
            self.cv.text(x + 3.0, y + 3.0, lbl);
            self.cv.set_font(2);
            if self.cv.text_w(s) > w - 4.0 {
                self.cv.set_font(1);
            }
            self.cv.textc(x, y + (h * 0.4 + 1.0).floor(), w, s);
        } else if lbl.is_empty() {
            self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w - 10.0, s);
        } else {
            let ty = y + ((h - 8.0) * 0.5).floor();
            self.cv.text(x + 3.0, ty, lbl);
            self.cv.textr(x, ty, w - 14.0, s);
        }
        self.setc(false);
    }

    /// Wheel over a choice / note slot: one step per notch (the kit's wheel moves 3 % of travel, which a short list never
    /// reaches). Consumes the wheel so the cell drawn next does not step it again.
    fn wheel_int(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        if self.hit(x, y, w, h) && self.wheel != 0 && self.menu.is_none() {
            let (mn, mx) = (self.meta[n].min, self.meta[n].max);
            let v = ((self.sget(n) + 0.5).floor() + if self.wheel > 0 { 1.0 } else { -1.0 }).clamp(mn, mx);
            self.click_set(n, v);
            self.wheel = 0;
        }
    }


    /// Right-click over a choice slot opens its list.
    fn rclick_list(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: Option<&[&str]>) {
        if !(self.hit(x, y, w, h) && self.rpress && self.menu.is_none()) {
            return;
        }
        self.rpress = false;
        let mn = self.meta[n].min as i32;
        let cur = (self.sget(n) + 0.5).floor() as i32;
        let items: Vec<MItem> = match names {
            Some(names) => names.iter().enumerate().map(|(i, s)| MItem { label: s.to_string(), kind: 0, id: i as i32 }).collect(),
            None => (mn..=self.meta[n].max as i32).map(|v| MItem { label: fmt_slot(n, v as f32), kind: 0, id: v - mn }).collect(),
        };
        self.menu = Some(Menu { kind: MenuKind::Param(n), x, y: y + h, items, checked: cur - mn, scroll: 0 });
    }

    /// A choice slot in one short row (label left, value right): drag or wheel steps, right-click = the list.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str, names: &[&str]) {
        self.rclick_list(n, x, y, w, h, Some(names));
        self.wheel_int(n, x, y, w, h);
        self.cell1(n, x, y, w, h, lbl);
    }

    /// header logo: left click = next colour scheme, double click = light / dark, right click = scheme list, shift = dice
    fn logo(&mut self, x: f32, y: f32) {
        let hv = self.hit(x, y, 20.0, 20.0);
        if hv && self.shift && self.press && self.act == 0 {
            self.roll_dice();
            self.logo_pend = -1.0;
            self.press = false;
        }
        if hv && self.press && self.act == 0 {
            if self.logo_pend >= 0.0 && self.now - self.logo_pend < 0.3 {
                self.logo_pend = -1.0;
                self.set_light(!self.light);
            } else {
                self.logo_pend = self.now;
            }
            self.press = false;
        }
        if self.logo_pend >= 0.0 && self.now - self.logo_pend >= 0.3 {
            self.logo_pend = -1.0;
            let n = self.app.n_schemes();
            self.set_pal((self.pal + 1) % n);
        }
        if hv && self.rpress {
            self.logo_pend = -1.0;
            let mut items = vec![MItem { label: format!("MODE: {}", if self.light { "LIGHT" } else { "DARK" }), kind: 0, id: 1000 }];
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
            items.extend((0..self.app.n_schemes()).map(|i| MItem { label: self.app.scheme_name(i), kind: 0, id: i as i32 }));
            self.menu = Some(Menu { kind: MenuKind::Palette, x, y: y + 22.0, items, checked: self.pal as i32, scroll: 0 });
        }
        self.setc(false);
        if self.light != hv || self.shift {
            self.cv.fill(x, y, 20.0, 20.0);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, 20.0, 20.0);
            self.setc(false);
        }
        if self.shift {
            self.cv.dice_art(x, y);
        } else {
            self.cv.logo_art(7, x, y);
        }
        self.setc(false);
    }

    /// FREE | SYNC over the value (ms, or the division at the host tempo): TIME and FRZ RATE.
    #[allow(clippy::too_many_arguments)]
    fn sync_cell(&mut self, sync: usize, free: usize, div: usize, x: f32, y: f32, w: f32, h: f32, lbl: &str) {
        let hh = (h * 0.5).floor();
        let on = self.sget(sync) > 0.5;
        if let Some(i) = self.seg(x, y, w, hh + 1.0, &SYNC_MODES, on as usize) {
            self.click_set(sync, i as f32);
            self.press = false;
        }
        self.help_slot(sync, x, y, w, hh);
        if on {
            self.choice_row(div, x, y + hh, w, h - hh, lbl, &DIV_NAMES);
        } else {
            self.cell1(free, x, y + hh, w, h - hh, lbl);
        }
    }

    /// FREEZE: the button (accent while frozen) over its mode.
    fn freeze_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = 20.0;
        let frz = self.sget(S_FREEZE) > 0.5;
        let live = self.mval(5) > 0.01;
        if self.hbtn(x, y, w - hh + 1.0, hh, "FREEZE", if frz { 2 } else { 0 }) {
            self.click_set(S_FREEZE, if frz { 0.0 } else { 1.0 });
        }
        // the cross = back to FREEZE + the OUT filters
        let cx = x + w - hh;
        if self.page_close(cx, y, hh, hh) {
            self.frz_page = false;
        }
        self.help_area("frz_page", cx, y, hh, hh);
        // still ramping out after a release: a dim accent bar under the label
        if !frz && live {
            self.setc(true);
            self.cv.fill(x + 2.0, y + hh - 3.0, ((w - 4.0) * self.mval(5).clamp(0.0, 1.0)).floor().max(1.0), 1.0);
            self.setc(false);
        }
        self.drop(S_FRZ_MODE, x, y + hh - 1.0, w, h - hh + 1.0, "MODE", &FRZ_MODES, false);
    }

    /// The output column's top cell while the FREEZE page is closed: FREEZE + the page button (its settings), and a readout of
    /// what it will do (mode, and the loop's length).
    fn freeze_main(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = 20.0;
        let frz = self.sget(S_FREEZE) > 0.5;
        let live = self.mval(5) > 0.01;
        if self.hbtn(x, y, w - hh + 1.0, hh, "FREEZE", if frz { 2 } else { 0 }) {
            self.click_set(S_FREEZE, if frz { 0.0 } else { 1.0 });
        }
        if !frz && live {
            self.setc(true);
            self.cv.fill(x + 2.0, y + hh - 3.0, ((w - hh - 3.0) * self.mval(5).clamp(0.0, 1.0)).floor().max(1.0), 1.0);
            self.setc(false);
        }
        let px = x + w - hh;
        if self.page_btn(px, y, hh, hh) {
            self.frz_page = true;
        }
        self.help_area("frz_page", px, y, hh, hh);
        // the MODE list, usable here as on the page
        self.drop(S_FRZ_MODE, x, y + hh - 1.0, w, h - hh + 1.0, "MODE", &FRZ_MODES, false);
    }

    /// Square page button with the menu glyph (SatEQ's): true on click.
    fn page_btn(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let clicked = self.btn(x, y, w, h, "", 0);
        self.over_btn(x, y, w, h, false);
        let (bx, by) = (x + ((w - 10.0) * 0.5).floor(), y + ((h - 7.0) * 0.5).floor());
        for k in 0..3 {
            self.cv.fill(bx, by + 3.0 * k as f32, 10.0, 1.0);
        }
        self.setc(false);
        clicked
    }

    /// Square close button (a cross, SatEQ's page close): true on click.
    fn page_close(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let clicked = self.btn(x, y, w, h, "", 0);
        self.over_btn(x, y, w, h, false);
        let (cx, cy) = (x + ((w - 8.0) * 0.5).floor(), y + ((h - 8.0) * 0.5).floor());
        self.cv.line(cx, cy, cx + 8.0, cy + 8.0);
        self.cv.line(cx + 8.0, cy, cx, cy + 8.0);
        self.setc(false);
        clicked
    }

    // ------------------------------------------------------------------ meters
    /// dB position 0..1 on the current meter range
    fn lvf(&self, v: f32) -> f32 {
        let rng = VU_RANGES[self.vu_ri].0;
        ((8.6858896 * v.max(1e-7).ln() + rng) / rng).clamp(0.0, 1.0)
    }

    /// dB ticks beside a meter (the range's labelled values).
    fn meter_ticks(&mut self, x: f32, by: f32, bh: f32) {
        let (rng, labels) = VU_RANGES[self.vu_ri];
        for &db in labels {
            let ty = by + bh - 1.0 - ((bh - 2.0) * ((db as f32 + rng) / rng)).floor();
            self.setc(false);
            self.cv.fill(x, ty, 3.0, 1.0);
        }
        self.setc(false);
    }

    /// A 14-unit lamp: filled while `lit` (accent if `accent`), the label centred.
    fn lamp(&mut self, x: f32, y: f32, w: f32, h: f32, lbl: &str, lit: bool, accent: bool) {
        self.setc(lit && accent);
        if lit {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, lbl);
        self.setc(false);
    }


    /// Input level, hatched L / R bars. The IN lamp lights for 1 s after any sample over 0 dBFS. Drag the bars = IN GAIN (its
    /// line), right-click = cycle the range. Dimmed while MUTE cuts the input.
    fn in_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let pa = sh.ipk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.ipk[1].swap(0.0, Ordering::Relaxed);
        if pa.max(pb) >= 1.0 {
            self.iclip_t = self.now;
        }
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        if self.hit(x, by, w, bh) && self.rpress && self.act == 0 && self.menu.is_none() {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.rpress = false;
        }
        let keep = self.dk;
        if self.sget(S_MUTE) > 0.5 {
            self.set_dk(keep * 0.35);
        }
        self.ivl = pa.max(self.ivl * 0.85);
        self.ivr = pb.max(self.ivr * 0.85);
        let now = self.now;
        if pa >= self.ihl_l {
            self.ihl_l = pa;
            self.ihl_l_t = now;
        } else if now - self.ihl_l_t > 1.0 {
            self.ihl_l *= 0.9;
        }
        if pb >= self.ihl_r {
            self.ihl_r = pb;
            self.ihl_r_t = now;
        } else if now - self.ihl_r_t > 1.0 {
            self.ihl_r *= 0.9;
        }
        let bw = ((w - 3.0) * 0.5).floor();
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for (i, (lv, hl)) in [(self.ivl, self.ihl_l), (self.ivr, self.ihl_r)].into_iter().enumerate() {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * self.lvf(lv)).floor();
            let mut ry = by + bh - 2.0;
            let top = by + bh - 1.0 - fh;
            while ry >= top {
                self.cv.fill(bx, ry, bw, 1.0);
                ry -= 2.0;
            }
            if hl > 0.0001 {
                let t = self.lvf(hl);
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * t).floor(), bw, 1.0);
            }
        }
        let clip = self.now - self.iclip_t < 1.0;
        self.lamp(x, y, w, lamp, "I", clip, true);
        self.set_dk(keep);
        self.gain_line(S_IN_GAIN, x, by, w, bh);
        self.help_area("in_meter", x, y, w, h);
    }

    /// Stereo output level with peak holds; the OUT lamp latches on an over (click it to reset). Drag the bars = OUT GAIN (its
    /// line), right-click = cycle the range.
    fn out_meter(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let pa = sh.opk[0].swap(0.0, Ordering::Relaxed);
        let pb = sh.opk[1].swap(0.0, Ordering::Relaxed);
        if sh.clip.swap(false, Ordering::Relaxed) {
            self.clip_lat = true;
        }
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        if self.hit(x, y, w, lamp) && self.press && self.act == 0 {
            self.clip_lat = false;
            self.hl_l = 0.0;
            self.hl_r = 0.0;
            self.press = false;
        }
        if self.hit(x, by, w, bh) && self.rpress && self.act == 0 && self.menu.is_none() {
            self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
            self.rpress = false;
        }
        self.ovl = pa.max(self.ovl * 0.85);
        self.ovr = pb.max(self.ovr * 0.85);
        let now = self.now;
        if pa >= self.hl_l {
            self.hl_l = pa;
            self.hl_l_t = now;
        } else if now - self.hl_l_t > 1.0 {
            self.hl_l *= 0.9;
        }
        if pb >= self.hl_r {
            self.hl_r = pb;
            self.hl_r_t = now;
        } else if now - self.hl_r_t > 1.0 {
            self.hl_r *= 0.9;
        }
        let bw = ((w - 3.0) * 0.5).floor();
        self.setc(false);
        self.cv.boxr(x, by, w, bh);
        for (i, (lv, hl)) in [(self.ovl, self.hl_l), (self.ovr, self.hl_r)].into_iter().enumerate() {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            let fh = ((bh - 2.0) * self.lvf(lv)).floor();
            if fh > 0.0 {
                self.cv.fill(bx, by + bh - 1.0 - fh, bw, fh);
            }
            if hl > 0.0001 {
                let t = self.lvf(hl);
                self.cv.fill(bx, by + bh - 2.0 - ((bh - 3.0) * t).floor(), bw, 1.0);
            }
        }
        self.meter_ticks(x + w, by, bh);
        let clip = self.clip_lat;
        self.lamp(x, y, w, lamp, "O", clip, true);
        self.gain_line(S_OUT_GAIN, x, by, w, bh);
        self.help_area("out_meter", x, y, w, h);
    }


    fn grid10(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let prev = self.dk;
        self.set_dk(prev * 0.2);
        self.setc(false);
        for i in 1..10 {
            if i == 5 {
                continue;
            }
            let gx = (x + w * i as f32 / 10.0).floor();
            let gy = (y + h * i as f32 / 10.0).floor();
            for k in 0..(h / 2.0).floor() as i32 {
                self.cv.fill(gx, y + k as f32 * 2.0, 1.0, 1.0);
            }
            for k in 0..(w / 2.0).floor() as i32 {
                self.cv.fill(x + k as f32 * 2.0, gy, 1.0, 1.0);
            }
        }
        self.set_dk(prev);
    }

    /// RESET SCALE (right-click on the bare panel): ask the host for the current size again, even unchanged, so the window
    /// and its pixel buffer are rebuilt at the screen's current backing scale (after a Mac wakes, or a move between screens).
    fn reset_scale(&mut self) {
        let sz = self.env.params.editor_state.size();
        self.env.params.editor_state.set_requested_size(sz);
    }

    fn cur_scale(&self) -> f32 {
        self.env.params.editor_state.size().0 as f32 / W
    }

    fn request_scale(&mut self, scale: f32) {
        let sc = scale.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        if (sc - self.cur_scale()).abs() > 0.001 {
            self.env.params.editor_state.set_requested_size(((W * sc).round() as u32, (H * sc).round() as u32));
        }
    }

    /// Bottom-right grip: drag = aspect-locked resize in 25% steps, right-click = size menu.
    fn resize_grip(&mut self) {
        let (gx, gy, gw, gh) = (W - 16.0, H - 16.0, 16.0, 16.0);
        let hv = self.hit(gx, gy, gw, gh);
        if hv && self.press && self.act == 0 {
            self.resizing = true;
            self.resize_off = (self.win_pt.0 - self.ptr_pt.0, self.win_pt.1 - self.ptr_pt.1);
            self.press = false;
        }
        if hv && self.rpress {
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            self.open_menu(MenuKind::Size, gx - 40.0, gy - 90.0, items, cur);
        }
        if self.resizing {
            if self.down {
                let (cw, _) = self.env.params.editor_state.size();
                let caught_up = (self.win_pt.0 - cw as f32).abs() < 1.5;
                if caught_up {
                    let w = (self.ptr_pt.0 + self.resize_off.0) / W;
                    let h = (self.ptr_pt.1 + self.resize_off.1) / H;
                    self.request_scale((w.min(h) * 4.0).round() / 4.0);
                }
            } else {
                self.resizing = false;
            }
        }
        self.set_dk(1.0);
        self.setc(self.resizing);
        for o in [4.0, 8.0, 12.0] {
            self.cv.line(W - 1.0, H - 1.0 - o, W - 1.0 - o, H - 1.0);
        }
        self.setc(false);
    }


    // ------------------------------------------------------------------ popup menu
    fn menu_geom(&self) -> Option<(f32, f32, f32, f32, usize)> {
        let m = self.menu.as_ref()?;
        let tw = m.items.iter().map(|i| self.cv.text_w(&i.label)).fold(0.0, f32::max);
        let rows = m.items.len().min(MENU_ROWS);
        let (mw, mh) = (tw + 26.0, MENU_ROW_H * rows as f32 + 2.0);
        let x = m.x.min(W - mw).max(0.0);
        let y = m.y.min(H - mh).max(0.0);
        Some((x, y, mw, mh, rows))
    }


    fn menu_frame(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let inside = self.hit(x, y, mw, mh);
        let row = ((self.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        let mut chosen: Option<(i32, MenuKind)> = None;
        let mut close = false;
        let (wheel, press, rpress) = (self.wheel, self.press, self.rpress);
        if let Some(m) = self.menu.as_mut() {
            if wheel != 0 && m.items.len() > rows {
                let max = m.items.len() - rows;
                m.scroll = (m.scroll as i32 - wheel).clamp(0, max as i32) as usize;
            }
            if press {
                if inside && row >= 0 && (row as usize) < rows {
                    if let Some(it) = m.items.get(m.scroll + row as usize) {
                        if it.kind == 0 || it.kind == 3 {
                            chosen = Some((it.id, m.kind));
                        } else {
                            return self.eat_menu_input();
                        }
                    }
                }
                close = true;
            }
            if rpress {
                close = true;
            }
        }
        if close || chosen.is_some() {
            self.menu = None;
            if let Some((id, kind)) = chosen {
                match kind {
                    MenuKind::Param(n) => {
                        let mn = self.meta[n].min;
                        self.click_set(n, id as f32 + mn);
                    }
                    MenuKind::VapFx if id >= 100 => {
                        self.click_set(V_FX, 4.0);
                        self.click_set(V_FX_SHAPE, (id - 100) as f32);
                        self.vap_last_fx = 4;
                    }
                    MenuKind::VapFx => {
                        self.click_set(V_FX, id as f32);
                        self.vap_last_fx = id;
                    }
                    MenuKind::Palette if id >= 1000 => self.set_light(!self.light),
                    MenuKind::Palette => self.set_pal(id as usize),
                    MenuKind::Size => self.request_scale(SIZES[(id as usize).min(SIZES.len() - 1)]),
                    MenuKind::Panel => self.reset_scale(),
                    MenuKind::Preset => self.preset_action(id),
                    MenuKind::Member(k) if id == MENU_INIT => self.init_member(k),
                    MenuKind::Member(k) if id >= MENU_DLY_MODE => {
                        self.pick_member(k, M_DLY);
                        self.click_set(D_MODE, (id - MENU_DLY_MODE) as f32);
                    }
                    MenuKind::Member(k) => self.pick_member(k, id as u8),
                    MenuKind::EnvShape => self.pick_env_shape(satgate_dsp::env_shapes::ENV_MENU[(id as usize).min(satgate_dsp::env_shapes::ENV_COUNT - 1)]),
                    MenuKind::Grid => self.pick_env_grid(id as usize),
                }
            }
        }
        self.eat_menu_input();
    }

    fn eat_menu_input(&mut self) {
        self.press = false;
        self.rpress = false;
        self.wheel = 0;
    }

    fn menu_draw(&mut self) {
        let Some((x, y, mw, mh, rows)) = self.menu_geom() else { return };
        let Some(m) = self.menu.as_ref() else { return };
        let items: Vec<MItem> = m.items.iter().skip(m.scroll).take(rows).cloned().collect();
        let checked = m.checked;
        let check2 = self.menu_check2;
        let (more_up, more_down) = (m.scroll > 0, m.scroll + rows < m.items.len());
        self.cv.dk = 1.0;
        self.cv.setbg();
        self.cv.fill(x, y, mw, mh);
        self.setc(false);
        self.cv.boxr(x, y, mw, mh);
        self.cv.set_font(1);
        let hov = ((self.my - y - 1.0) / MENU_ROW_H).floor() as i32;
        for (i, it) in items.iter().enumerate() {
            let iy = y + 1.0 + i as f32 * MENU_ROW_H;
            match it.kind {
                2 => {
                    self.setc(false);
                    self.cv.fill(x + 4.0, iy + 6.0, mw - 8.0, 1.0);
                }
                1 => {
                    self.cv.dk = 0.5;
                    self.setc(false);
                    self.cv.text(x + 6.0, iy + 1.0, &it.label);
                    self.cv.dk = 1.0;
                }
                _ => {
                    let hot = self.hit(x, y, mw, mh) && hov == i as i32;
                    // kind 3: an item in use (the member menu's members in a slot) in the accent
                    self.setc(it.kind == 3);
                    if hot {
                        self.cv.fill(x + 1.0, iy, mw - 2.0, MENU_ROW_H);
                        self.cv.setbg();
                    }
                    if it.id == checked || it.id == check2 {
                        self.cv.fill(x + 5.0, iy + 5.0, 4.0, 4.0);
                    }
                    self.cv.text(x + 14.0, iy + 1.0, &it.label);
                }
            }
        }
        self.setc(false);
        if more_up {
            self.cv.tri((x + mw - 10.0, y + 7.0), (x + mw - 4.0, y + 7.0), (x + mw - 7.0, y + 3.0));
        }
        if more_down {
            self.cv.tri((x + mw - 10.0, y + mh - 7.0), (x + mw - 4.0, y + mh - 7.0), (x + mw - 7.0, y + mh - 3.0));
        }
    }


    // ------------------------------------------------------------------ presets
    fn preset_name(&self) -> String {
        self.env.params.preset_name.lock().clone()
    }

    fn set_preset_name(&mut self, n: &str) {
        *self.env.params.preset_name.lock() = n.to_string();
    }


    fn apply_preset(&mut self, p: &Preset) {
        for (n, v) in p.writes() {
            self.click_set(n, v);
        }
        self.set_curves(&p.strip_curves());
        *self.env.params.gate_env.lock() = p.env_state();
        self.set_preset_name(&p.name);
        // a new sound starts from silence: no tails carried over from the old one
        self.env.shared.wipe.store(true, Ordering::Relaxed);
        self.base = None;
        self.hold_until = self.now + 0.6;
    }

    /// True when the live parameters differ from the loaded preset (drives the *NAME* marker).
    fn is_modified(&mut self) -> bool {
        if self.now < self.hold_until {
            return false;
        }
        let cur = self.preset_name();
        let key = if cur.is_empty() { "INIT".to_string() } else { cur };
        if self.base.as_ref().map(|b| b.0 != key).unwrap_or(true) {
            let p = if key == "INIT" && self.factory.iter().all(|f| f.name != "INIT") {
                Some(Preset::init())
            } else {
                self.preset_index().and_then(|i| self.preset_at(i))
            };
            self.base = p.map(|p| (key, p));
        }
        let Some((_, b)) = &self.base else { return false };
        if b.strip_curves() != self.curves() || b.env_state() != *self.env.params.gate_env.lock() {
            return true;
        }
        for &(n, id, mn, mx, df) in TABLE {
            if presets::EXCLUDED.contains(&id) {
                continue;
            }
            let want = b.params.get(id).copied().unwrap_or(df).clamp(mn, mx);
            let have = self.sget(n);
            if (want - have).abs() > 2e-4 * want.abs().max(have.abs()) + 1e-4 {
                return true;
            }
        }
        false
    }

    fn capture(&self, name: &str) -> Preset {
        Preset::capture_with(name, |n| self.sget(n), &self.curves()).with_env(&self.env.params.gate_env.lock())
    }

    /// The strips' drawn curves, one per member.
    fn curves(&self) -> [Curve; MEMBERS] {
        crate::params::curves_of(&self.env.params.strip_curves.lock())
    }

    fn set_curves(&mut self, c: &[Curve; MEMBERS]) {
        *self.env.params.strip_curves.lock() = c.iter().map(|c| (c.pts().to_vec(), c.ext())).collect();
    }

    fn preset_count(&self) -> usize {
        self.factory.len() + self.user.len()
    }

    fn preset_at(&self, i: usize) -> Option<Preset> {
        if i < self.factory.len() {
            Some(self.factory[i].clone())
        } else {
            let (name, path) = self.user.get(i - self.factory.len())?;
            presets::load_file(path).map(|mut p| {
                p.name = name.clone();
                p
            })
        }
    }

    fn preset_index(&self) -> Option<usize> {
        let cur = self.preset_name();
        let cur = if cur.is_empty() { "INIT".to_string() } else { cur };
        self.factory
            .iter()
            .position(|p| p.name == cur)
            .or_else(|| self.user.iter().position(|u| u.0 == cur).map(|i| i + self.factory.len()))
    }

    fn step_preset(&mut self, dir: i32) {
        self.user = presets::scan_user();
        let n = self.preset_count() as i32;
        let next = match self.preset_index() {
            Some(i) => (i as i32 + dir).rem_euclid(n),
            None => {
                if dir > 0 {
                    0
                } else {
                    n - 1
                }
            }
        };
        if let Some(p) = self.preset_at(next as usize) {
            self.apply_preset(&p);
        }
    }

    fn open_preset_menu(&mut self, x: f32, y: f32) {
        self.user = presets::scan_user();
        let mut items = vec![
            MItem { label: "Initialize preset".into(), kind: 0, id: 1 },
            MItem { label: "Load preset...".into(), kind: 0, id: 0 },
            MItem { label: String::new(), kind: 2, id: -1 },
            MItem { label: "FACTORY".into(), kind: 1, id: -1 },
        ];
        for (i, p) in self.factory.iter().enumerate().skip(1) {
            items.push(MItem { label: p.name.clone(), kind: 0, id: 1000 + i as i32 });
        }
        if !self.user.is_empty() {
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
            items.push(MItem { label: "USER".into(), kind: 1, id: -1 });
            for (i, u) in self.user.iter().enumerate() {
                items.push(MItem { label: u.0.clone(), kind: 0, id: 2000 + i as i32 });
            }
        }
        let checked = match self.preset_index() {
            Some(0) => 1,
            Some(i) if i < self.factory.len() => 1000 + i as i32,
            Some(i) => 2000 + (i - self.factory.len()) as i32,
            None => -1,
        };
        self.menu = Some(Menu { kind: MenuKind::Preset, x, y, items, checked, scroll: 0 });
    }

    fn preset_action(&mut self, id: i32) {
        match id {
            0 => self.pending = 1,
            1 => self.apply_preset(&Preset::init()),
            1000..=1999 => {
                if let Some(p) = self.preset_at((id - 1000) as usize) {
                    self.apply_preset(&p);
                }
            }
            2000.. => {
                if let Some(p) = self.preset_at(self.factory.len() + (id - 2000) as usize) {
                    self.apply_preset(&p);
                }
            }
            _ => {}
        }
    }

    /// File dialogs run on a worker thread (a modal panel inside the frame callback re-enters the host's event handling).
    fn run_pending(&mut self) {
        let what = std::mem::take(&mut self.pending);
        if what == 0 || self.dlg.is_some() {
            return;
        }
        let slot = Arc::new(parking_lot::Mutex::new(Dlg::Pending));
        self.dlg = Some(slot.clone());
        match what {
            1 => {
                std::thread::spawn(move || {
                    let r = presets::open_dialog().and_then(|path| {
                        presets::load_file(&path).map(|mut p| {
                            if let Some(stem) = path.file_stem() {
                                p.name = stem.to_string_lossy().into_owned();
                            }
                            p
                        })
                    });
                    *slot.lock() = r.map_or(Dlg::Cancelled, Dlg::Loaded);
                });
            }
            2 => {
                let cur = self.preset_name();
                let def = if cur.is_empty() || cur == "INIT" { "My preset".to_string() } else { cur };
                let snapshot = self.capture(&def);
                std::thread::spawn(move || {
                    let r = presets::save_dialog(&def).and_then(|path| {
                        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(def);
                        let mut p = snapshot;
                        p.name = name.clone();
                        presets::save_file(&path, &p).ok().map(|_| name)
                    });
                    *slot.lock() = r.map_or(Dlg::Cancelled, Dlg::Saved);
                });
            }
            _ => self.dlg = None,
        }
    }

    fn poll_dialog(&mut self) {
        let Some(slot) = self.dlg.clone() else { return };
        let r = std::mem::replace(&mut *slot.lock(), Dlg::Pending);
        match r {
            Dlg::Pending => return,
            Dlg::Loaded(p) => self.apply_preset(&p),
            Dlg::Saved(name) => {
                self.set_preset_name(&name);
                self.base = None;
                self.user = presets::scan_user();
            }
            Dlg::Cancelled => {}
        }
        self.dlg = None;
    }


    /// Preset bar (header), `w` wide from `x`: save | name dropdown | prev next | ?
    fn preset_bar(&mut self, x: f32, w: f32, y: f32, h: f32) {
        let qx = x + w - h;
        let ax = qx - 4.0 - 2.0 * h;
        let (sx, nx) = (x, x + h);
        let nw = ax - 2.0 - nx;
        if self.hbtn(sx, y, h, h, "", 0) {
            self.pending = 2;
        }
        self.help_area("save", sx, y, h, h);
        let hv = self.hit(sx, y, h, h);
        if hv {
            self.cv.setbg();
        } else {
            self.setc(false);
        }
        self.cv.boxr(sx + 4.0, y + 3.0, 11.0, 11.0);
        self.cv.fill(sx + 7.0, y + 3.0, 5.0, 4.0);
        self.cv.boxr(sx + 6.0, y + 8.0, 7.0, 6.0);
        self.setc(false);
        let name = self.preset_name();
        let shown = if name.is_empty() || name == "INIT" { "-- INIT --".to_string() } else { name };
        let hv = self.hit(nx, y, nw, h);
        if hv && self.press && self.act == 0 {
            self.open_preset_menu(nx, y + h);
            self.press = false;
        }
        self.help_area("preset", nx, y, nw, h);
        self.setc(false);
        self.cv.boxr(nx, y, nw + 1.0, h);
        self.cv.set_font(2);
        let modified = self.is_modified();
        let mut t = shown;
        while self.cv.text_w(&t) > if modified { nw - 18.0 } else { nw - 8.0 } && t.chars().count() > 3 {
            t.pop();
        }
        if modified {
            t = format!("*{t}*");
        }
        self.cv.textc(nx, y + ((h - 8.0) * 0.5).floor(), nw, &t);
        for (i, dir) in [(0, -1), (1, 1)] {
            let x = ax + i as f32 * h;
            if self.hbtn(x, y, h, h, "", 0) {
                self.step_preset(dir);
            }
            self.help_area("prev_next", x, y, h, h);
            if self.hit(x, y, h, h) {
                self.cv.setbg();
            } else {
                self.setc(false);
            }
            let (cx, cy) = (x + h * 0.5, y + h * 0.5);
            if dir < 0 {
                self.cv.tri((cx + 2.0, cy - 3.0), (cx + 2.0, cy + 3.0), (cx - 2.0, cy));
            } else {
                self.cv.tri((cx - 2.0, cy - 3.0), (cx - 2.0, cy + 3.0), (cx + 2.0, cy));
            }
            self.setc(false);
        }
        self.help_btn(qx, y, h);
        self.setc(false);
    }

    /// Oversampling dropdown (header): 1x 2x 4x for every sat stage.
    fn os_dropdown(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let os = ((self.sget(S_OS) + 0.5).floor() as i32).clamp(0, 2);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 {
            let items = (0..3).map(|i| format!("{}x OVERSAMPLE", 1 << i)).collect();
            self.open_menu(MenuKind::Param(S_OS), x, y + h, items, os as usize);
            self.press = false;
        }
        if hv && self.wheel != 0 {
            self.click_set(S_OS, (os + if self.wheel > 0 { -1 } else { 1 }).clamp(0, 2) as f32);
        }
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(2);
        self.cv.textc_n(x, y + ((h - 8.0) * 0.5).floor(), w, &format!("{}x", 1 << os));
        self.setc(false);
    }
}

impl<'a> Gui<'a> {
    // ------------------------------------------------------------------ module pieces
    /// [<] NAME [>] over a choice slot: the arrows step (wrapping), the name opens the list, wheel steps.
    fn arrow_sel(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, names: &[&str]) {
        let aw = 16.0;
        let cy = y + h * 0.5;
        self.help_slot(n, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let mn = self.meta[n].min;
        let last = names.len() as i32 - 1;
        let sel = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        if hv && self.wheel != 0 && self.menu.is_none() {
            let nx = (sel + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last);
            self.click_set(n, nx as f32 + mn);
            self.wheel = 0;
        }
        if hv && (self.press || self.rpress) && self.act == 0 && self.menu.is_none() {
            if self.press && self.mx < x + aw {
                self.click_set(n, ((sel + last) % (last + 1)) as f32 + mn);
            } else if self.press && self.mx >= x + w - aw {
                self.click_set(n, ((sel + 1) % (last + 1)) as f32 + mn);
            } else {
                let items = names.iter().map(|s| s.to_string()).collect();
                self.open_menu(MenuKind::Param(n), x + aw, y + h, items, sel as usize);
            }
            self.press = false;
            self.rpress = false;
        }
        let sel = ((self.sget(n) - mn + 0.5).floor() as i32).clamp(0, last);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, names[sel as usize]);
        self.setc(false);
    }

    /// A slot column's head: [#] (its place in ROUTING; drag it onto another column to swap the two), [TAG] (the family; lit
    /// while the member is on; click = on / off; shift+click = SOLO, accent while soloed, the label reads SOLO while shift
    /// is held) and [< NAME >] (DELAY: the arrows step its mode; others: the arrows step to the next member of the family
    /// not in another slot). Click the name or right-click the head = the member menu (Initialize module, then the sixteen
    /// members).
    fn module_head(&mut self, k: usize, m: u8, x: f32, bd: f32, order: [u8; 4]) {
        self.set_dk(bd);
        self.route_num(k as u8, x, TAG_Y, order);
        let (x, w) = (x + 23.0, MOD_W - 23.0);
        self.cv.set_font(1);
        if m == NONE {
            // a slot left empty (a member repeated by automation): the menu fills it
            self.help_area("member", x, TAG_Y, w, 20.0);
            if self.hbtn(x, TAG_Y, w, 20.0, "EMPTY", 0) || (self.hit(x, TAG_Y, w, 20.0) && self.rpress && self.menu.is_none()) {
                self.rpress = false;
                self.open_member_menu(k, m, x, TAG_Y + 20.0);
            }
            return;
        }
        let on_s = on_slot(m);
        let on = self.sget(on_s) > 0.5;
        let tag = FAMILY_NAMES[family(m) as usize];
        let tw = (self.cv.text_w(tag) + 12.0).ceil();
        if self.hit(x, TAG_Y, w, 20.0) && self.rpress && self.act == 0 && self.menu.is_none() {
            self.rpress = false;
            self.open_member_menu(k, m, x, TAG_Y + 20.0);
        }
        // shift+click: SOLO this slot (a mute macro over the other two; the gate still applies; saved with the project)
        let solo = self.env.params.solo.load(Ordering::Relaxed);
        let soloed = solo & (1 << k) != 0;
        let lbl = if self.shift { "SOLO" } else { tag };
        if self.hbtn(x, TAG_Y, tw, 20.0, lbl, if soloed { 2 } else { on as u8 }) {
            if self.shift {
                self.env.params.solo.store((solo ^ (1 << k)) & 7, Ordering::Relaxed);
            } else {
                self.click_set(on_s, if on { 0.0 } else { 1.0 });
            }
        }
        self.dim_if(!on, bd);
        let (mx, mw) = (x + tw + 2.0, w - tw - 2.0);
        if m == M_DLY {
            // the name opens the member menu (the whole roster); the arrows step DELAY's modes
            let aw = 16.0;
            if self.hit(mx + aw, TAG_Y, mw - 2.0 * aw, 20.0) && self.press && self.act == 0 && self.menu.is_none() {
                self.press = false;
                self.open_member_menu(k, m, mx + aw, TAG_Y + 20.0);
            }
            self.arrow_sel(D_MODE, mx, TAG_Y, mw, 20.0, &DLY_MODES);
        } else {
            self.member_sel(k, m, mx, TAG_Y, mw, 20.0);
        }
        self.set_dk(bd);
    }

    /// The slots as the chain runs them (a repeated member leaves its later slot empty).
    fn cols(&self) -> [u8; 3] {
        valid_slots(self.env.dsp.slots)
    }

    /// [<] MEMBER [>]: the arrows step through the family's members not in another slot (wrapping), wheel too; the name opens
    /// the member menu.
    fn member_sel(&mut self, k: usize, m: u8, x: f32, y: f32, w: f32, h: f32) {
        let aw = 16.0;
        let cy = y + h * 0.5;
        let id = format!("member:{}", MEMBER_NAMES[m as usize]);
        self.help_area(&id, x, y, w, h);
        let hv = self.hit(x, y, w, h);
        let cols = self.cols();
        let fam: Vec<u8> = FAMILY_MEMBERS[family(m) as usize].iter().copied().filter(|&v| v == m || !cols.contains(&v)).collect();
        let at = fam.iter().position(|&v| v == m).unwrap_or(0);
        let step = |d: i32| fam[((at as i32 + d).rem_euclid(fam.len() as i32)) as usize];
        if hv && self.wheel != 0 && self.menu.is_none() {
            let nm = step(if self.wheel > 0 { -1 } else { 1 });
            self.wheel = 0;
            self.pick_member(k, nm);
        }
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            if self.mx < x + aw {
                self.pick_member(k, step(-1));
            } else if self.mx >= x + w - aw {
                self.pick_member(k, step(1));
            } else {
                self.open_member_menu(k, m, x + aw, y + h);
            }
            self.press = false;
        }
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.fill(x + aw, y, 1.0, h);
        self.cv.fill(x + w - aw - 1.0, y, 1.0, h);
        self.cv.tri((x + aw * 0.5 + 2.0, cy - 3.0), (x + aw * 0.5 + 2.0, cy + 3.0), (x + aw * 0.5 - 2.0, cy));
        self.cv.tri((x + w - aw * 0.5 - 2.0, cy - 3.0), (x + w - aw * 0.5 - 2.0, cy + 3.0), (x + w - aw * 0.5 + 2.0, cy));
        self.cv.set_font(1);
        self.cv.textc(x + aw, y + ((h - 8.0) * 0.5).floor(), w - 2.0 * aw, MEMBER_NAMES[m as usize]);
        self.setc(false);
    }

    /// The member menu for column `k`: Initialize module, then the members by family; one in another slot carries that
    /// slot's number (picking it swaps the two).
    fn open_member_menu(&mut self, k: usize, m: u8, x: f32, y: f32) {
        let cols = self.cols();
        let mut items = Vec::new();
        if m != NONE {
            items.push(MItem { label: "INITIALIZE MODULE".into(), kind: 0, id: MENU_INIT });
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
        }
        for f in 0..3u8 {
            if f > 0 {
                items.push(MItem { label: String::new(), kind: 2, id: -1 });
            }
            items.push(MItem { label: FAMILY_NAMES[f as usize].into(), kind: 1, id: -1 });
            for &v in FAMILY_MEMBERS[f as usize] {
                let used = cols.iter().position(|&c| c == v);
                let label = match used {
                    Some(j) => format!("{}  [{}]", MEMBER_NAMES[v as usize], j + 1),
                    None => MEMBER_NAMES[v as usize].to_string(),
                };
                items.push(MItem { label, kind: if used.is_some() { 3 } else { 0 }, id: v as i32 });
                // DELAY's subfamily: its modes, indented (one engine, so modes, not members); picking one puts DELAY here
                if v == M_DLY {
                    for (i, name) in DLY_MODES.iter().enumerate() {
                        let lit = used.is_some() && i == self.env.dsp.delay.mode as usize;
                        items.push(MItem { label: format!("  {name}"), kind: if lit { 3 } else { 0 }, id: MENU_DLY_MODE + i as i32 });
                    }
                }
            }
        }
        // the dot: the member here, or (DELAY) its mode
        let checked = if m == M_DLY { MENU_DLY_MODE + self.env.dsp.delay.mode as i32 } else { m as i32 };
        self.menu = Some(Menu { kind: MenuKind::Member(k), x, y, items, checked, scroll: 0 });
    }

    /// Member `nm` into slot column `k`; from another slot it swaps with the member here. Its stored ON stays (spec 21.10).
    fn pick_member(&mut self, k: usize, nm: u8) {
        let raw = self.env.dsp.slots;
        let cur = self.cols()[k];
        if nm == cur || nm as usize >= MEMBERS {
            return;
        }
        if let Some(j) = (0..3).find(|&j| j != k && raw[j] == nm) {
            self.click_set(S_SLOT[j], if cur == NONE { raw[k] as f32 } else { cur as f32 });
        }
        self.click_set(S_SLOT[k], nm as f32);
        self.env.dsp.slots[k] = nm;
    }

    /// Initialize module: every parameter of column `k`'s member back to its default (its ON stays), its drawn curve straight.
    fn init_member(&mut self, k: usize) {
        let m = self.cols()[k];
        if m == NONE {
            return;
        }
        let on = on_slot(m);
        for &(n, _, _, _, df) in TABLE {
            if n != on && member_of(n) == Some(m) {
                self.click_set(n, df);
            }
        }
        let mut c = self.curves();
        c[m as usize] = Curve::linear();
        self.set_curves(&c);
        if self.cedit == k as i32 {
            self.cedit = -1;
        }
    }

    /// Write a new ROUTING (route tokens left to right) as SLOT 1..3 + GATE POS.
    fn set_order(&mut self, o: [u8; 4]) {
        let raw = self.env.dsp.slots;
        let mut slots = raw;
        let mut i = 0;
        for &t in o.iter().filter(|&&t| t != GTE) {
            slots[i] = raw[t as usize];
            i += 1;
        }
        let g = o.iter().position(|&t| t == GTE).unwrap_or(3);
        for j in 0..3 {
            if slots[j] != raw[j] {
                self.click_set(S_SLOT[j], slots[j] as f32);
            }
        }
        if g as u8 != self.env.dsp.gate_pos {
            self.click_set(S_GATE_POS, g as f32);
        }
        self.env.dsp.slots = slots;
        self.env.dsp.gate_pos = g as u8;
    }

    /// A route token's place in ROUTING (1..4) in a 20-unit box; hovered or held it shows the move arrows. Press = pick it
    /// up; it is dropped in `route_drop`.
    fn route_num(&mut self, tok: u8, x: f32, y: f32, order: [u8; 4]) {
        let pos = order.iter().position(|&m| m == tok).unwrap_or(0);
        let (w, h) = (20.0, 20.0);
        self.help_area("route", x, y, w, h);
        let hv = self.hit(x, y, w, h) && self.menu.is_none();
        if hv && self.press && self.act == 0 {
            self.route_drag = tok as i32;
            self.act = 1131;
            self.vt1 = 0;
            self.vt2 = 0;
            self.press = false;
        }
        let held = self.route_drag == tok as i32;
        self.setc(held);
        if held || hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
            // <->
            let cy = y + (h * 0.5).floor();
            self.cv.fill(x + 5.0, cy, w - 10.0, 1.0);
            self.cv.tri((x + 3.0, cy + 0.5), (x + 7.0, cy - 3.0), (x + 7.0, cy + 4.0));
            self.cv.tri((x + w - 3.0, cy + 0.5), (x + w - 7.0, cy - 3.0), (x + w - 7.0, cy + 4.0));
        } else {
            self.cv.boxr(x, y, w, h);
            self.cv.set_font(2);
            self.cv.textc_n(x, y + ((h - 8.0) * 0.5).floor(), w, &format!("{}", pos + 1));
        }
        self.setc(false);
    }

    /// Where a picked-up route number is dropped: on a slot column (anywhere in it) the two slots' members swap; on the
    /// output column's GATE row the column and the gate swap places. The target is framed while it would take the drop.
    fn route_drop(&mut self, order: [u8; 4], modules_shown: bool) {
        if self.route_drag < 0 {
            return;
        }
        let from = self.route_drag as u8;
        let (top, bot) = (TAG_Y - 3.0, STRIP_Y + STRIP_H + 3.0);
        let mut target: Option<(u8, f32, f32, f32, f32)> = None;
        if modules_shown {
            for i in 0..3 {
                if self.hit(COL_X[i] - 3.0, top, MOD_W + 6.0, bot - top) {
                    target = Some((i as u8, COL_X[i] - 3.0, top, MOD_W + 6.0, bot - top));
                }
            }
        }
        if self.hit(COL_OUT - 3.0, top, OUT_W + 6.0, 26.0) {
            target = Some((GTE, COL_OUT - 3.0, top, OUT_W + 6.0, 26.0));
        }
        let target = target.filter(|t| t.0 != from);
        if let Some((_, x, y, w, h)) = target {
            self.setc(true);
            self.cv.boxr(x, y, w, h);
            self.setc(false);
        }
        if !self.down {
            if let Some((to, ..)) = target {
                let mut o = order;
                let (a, b) = (o.iter().position(|&m| m == from), o.iter().position(|&m| m == to));
                if let (Some(a), Some(b)) = (a, b) {
                    o.swap(a, b);
                    self.set_order(o);
                }
            }
            self.route_drag = -1;
        }
    }

    /// A box with nothing in it (a module with fewer controls than cells), dimmed.
    fn empty_cell(&mut self, x: f32, y: f32) {
        self.blank_cell(x, y, CW, CH);
    }

    /// RATE: ms when FREE, the division (drag / wheel steps, right-click = the list) when SYNC.
    fn rate_cell(&mut self, free: usize, div: usize, x: f32, y: f32, lbl: &str, sync: bool) {
        if sync {
            self.rclick_list(div, x, y, CW, CH, Some(&DIV_NAMES));
            self.wheel_int(div, x, y, CW, CH);
            self.cell(div, x, y, CW, CH, lbl);
        } else {
            self.cell(free, x, y, CW, CH, lbl);
        }
    }

    /// The band as a small response graph (Serum's HPF-BPF-LPF combo): x = FREQ, y = BW (top = open, bottom = a narrow
    /// band-pass). Drag moves both, wheel = BW, double-click resets both.
    #[allow(clippy::too_many_arguments)]
    fn band_graph(&mut self, nf: usize, nb: usize, x: f32, y: f32, w: f32, h: f32, act: i32) {
        self.help_area("band", x, y, w, h);
        let hv = self.hit(x, y, w, h);
        if hv && self.press && self.act == 0 && self.menu.is_none() {
            if self.dbl(act) {
                let (df, db) = (self.meta[nf].def, self.meta[nb].def);
                self.click_set(nf, df);
                self.click_set(nb, db);
            } else {
                self.act = act;
                self.vt1 = nf;
                self.vt2 = nb;
            }
            self.press = false;
        }
        if hv && self.wheel != 0 && self.act == 0 {
            self.wheel_adj(nb);
        }
        let (px, pw) = (x + 3.0, w - 6.0);
        if self.act == act && self.down {
            let tx = ((self.mx - px) / pw).clamp(0.0, 1.0);
            let ty = ((y + h - 3.0 - self.my) / (h - 6.0)).clamp(0.0, 1.0);
            self.setv(nf, 20.0 * 1000f32.powf(tx));
            self.setv(nb, ty * 100.0);
        }
        let (f, b) = (self.sget(nf), self.sget(nb));
        let band = Band { freq: f as f64, bw: b as f64 / 100.0 };
        // the slot's output under it (SatDiff's colour viewport): the sum in the UI colour, the side in the accent, faint
        let k = (act - 1120).clamp(0, 2) as usize;
        {
            let sh = self.env.shared;
            let sr = sh.sample_rate.load(Ordering::Relaxed).max(8000.0);
            let now = self.now;
            let (rm, rs) = (sh.slot_mid[k].clone(), sh.slot_side[k].clone());
            self.s.spec_mid[k].update(now, rm.w.load(Ordering::Acquire), |i| rm.get(i));
            self.s.spec_side[k].update(now, rs.w.load(Ordering::Acquire), |i| rs.get(i));
            let cols = (w - 2.0) as usize;
            let keep = self.dk;
            for accent in [false, true] {
                let db = if accent { self.s.spec_side[k].columns(cols, sr) } else { self.s.spec_mid[k].columns(cols, sr) };
                self.set_dk(keep * 0.3);
                self.setc(accent);
                for (i, v) in db.iter().enumerate() {
                    let bar = (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 3.0)).floor();
                    if bar > 0.0 {
                        self.cv.plot(x + 1.0 + i as f32, y + h - 1.0 - bar, 1.0, bar);
                    }
                }
            }
            self.set_dk(keep);
        }
        self.setc(self.act == act);
        self.cv.boxr(x, y, w, h);
        // the response: 0 dB near the top, -30 dB at the bottom
        let (top, span) = (y + 5.0, h - 8.0);
        let mut prev: Option<(f32, f32)> = None;
        for c in 0..=(pw as usize) {
            let fr = 20.0 * 1000f64.powf(c as f64 / pw as f64);
            let db = band.response_db(fr).max(-30.0) as f32;
            let p = (px + c as f32, top + (-db / 30.0) * span);
            if let Some(o) = prev {
                self.cv.line(o.0, o.1, p.0, p.1);
            }
            prev = Some(p);
        }
        let nx = px + ((f / 20.0).max(1.0).ln() / 1000f32.ln()).clamp(0.0, 1.0) * pw;
        let ny = y + h - 3.0 - (b / 100.0).clamp(0.0, 1.0) * (h - 6.0);
        self.cv.disc(nx, ny, 2.5);
        self.setc(false);
    }

    /// The shaper's curve, small (the strip's icon), in the accent colour.
    fn curve_icon(&mut self, x: f32, y: f32, w: f32, h: f32, shape: i32, drive: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let g = 0.5 * 10f64.powf(36.0 * drive as f64 / 20.0);
        let n = 20;
        let ys: Vec<f64> = (0..=n).map(|i| shaper(shape, ((-1.0 + 2.0 * i as f64 / n as f64) * g).clamp(-8.0, 8.0))).collect();
        let m = ys.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        if m < 1e-9 {
            return;
        }
        let (ix, iy, iw, ih) = (x + 3.0, y + 3.0, w - 6.0, h - 6.0);
        self.setc(true);
        for i in 1..=n {
            let p = |k: usize| (ix + iw * k as f32 / n as f32, iy + ih * 0.5 - (ys[k] / m) as f32 * ih * 0.5);
            let (a, b) = (p(i - 1), p(i));
            self.cv.line(a.0, a.1, b.0, b.1);
        }
        self.setc(false);
    }

    /// A filter's shape, small (VAPORIZE's MOD icon): 1 LPF, 2 BPF, 3 HPF.
    fn filter_icon(&mut self, x: f32, y: f32, w: f32, h: f32, kind: i32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let (l, r, t, b) = (x + 3.0, x + w - 3.0, y + 5.0, y + h - 4.0);
        let m = (l + r) * 0.5;
        self.setc(true);
        match kind {
            1 => {
                self.cv.line(l, t, m, t);
                self.cv.line(m, t, r, b);
            }
            2 => {
                self.cv.line(l, b, m, t);
                self.cv.line(m, t, r, b);
            }
            3 => {
                self.cv.line(l, b, m, t);
                self.cv.line(m, t, r, t);
            }
            _ => {}
        }
        self.setc(false);
    }

    /// STAGE in one short row, limited to the positions the module allows: click cycles, wheel steps, right-click = the list.
    fn stage_row(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32, stages: &[&str]) {
        self.help_slot(n, x, y, w, h);
        let last = stages.len() as i32 - 1;
        let cur = ((self.sget(n) + 0.5).floor() as i32).clamp(0, last);
        let hv = self.hit(x, y, w, h);
        if hv && self.menu.is_none() {
            if self.press && self.act == 0 {
                self.click_set(n, ((cur + 1) % (last + 1)) as f32);
                self.press = false;
            } else if self.rpress {
                let items = stages.iter().map(|s| s.to_string()).collect();
                self.open_menu(MenuKind::Param(n), x, y + h, items, cur as usize);
                self.rpress = false;
            } else if self.wheel != 0 {
                self.click_set(n, (cur + if self.wheel > 0 { -1 } else { 1 }).clamp(0, last) as f32);
                self.wheel = 0;
            }
        }
        let cur = ((self.sget(n) + 0.5).floor() as i32).clamp(0, last);
        self.setc(false);
        if hv {
            self.cv.fill(x, y, w, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w, h);
        }
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 3.0, ty, "STAGE");
        self.cv.textr(x, ty, w - 3.0, stages[cur as usize]);
        self.setc(false);
    }

    /// A module's sat strip: the curve thumbnail, then [SAT][SHAPE][=] over [STAGE][DRIVE] (`stages`: the positions this
    /// module allows). [=] opens / closes the extended view (`sat_ext`).
    #[allow(clippy::too_many_arguments)]
    fn strip(&mut self, k: usize, m: u8, x: f32, y: f32, w: f32, bd: f32) {
        let Some((base, _)) = strip_slots(m) else { return };
        let stages = strip_stages(m);
        let on = self.sget(base) > 0.5;
        let rh = (STRIP_H * 0.5).floor();
        self.dim_if(!on, bd);
        self.sat_curve(k, x, y, THUMB, STRIP_H, false);
        self.help_slot(base + 1, x, y, THUMB, STRIP_H);
        let (rx, rw) = (x + THUMB - 1.0, w - THUMB + 1.0);
        let mw = 18.0;
        // the dimmed boxes first, SAT and [=] over them: their shared 1-unit edges stay lit (pass 5)
        self.dim_if(!on, bd);
        self.drop(base + 1, rx + 29.0, y, rw - 29.0 - mw + 1.0, rh + 1.0, "", &STRIP_UP, false);
        let hw = (rw * 0.5).floor();
        self.stage_row(base + 3, rx, y + rh, hw + 1.0, STRIP_H - rh, stages);
        self.cell1(base + 2, rx + hw, y + rh, rw - hw, STRIP_H - rh, "DRIVE");
        self.set_dk(bd);
        if self.hbtn(rx, y, 30.0, rh + 1.0, "SAT", on as u8) {
            self.click_set(base, if on { 0.0 } else { 1.0 });
        }
        // [=]: the extended view (works with the strip off too: the curve can be set up first)
        let ex = rx + rw - mw;
        let open = self.ext[k];
        if self.hbtn(ex, y, mw, rh + 1.0, "", open as u8) {
            self.ext[k] = !open;
            if open && self.cedit == k as i32 {
                self.cedit = -1;
            }
        }
        self.help_area("ext", ex, y, mw, rh + 1.0);
        if open || self.hit(ex, y, mw, rh + 1.0) {
            self.cv.setbg();
        } else {
            self.setc(false);
        }
        for i in 0..3 {
            self.cv.fill(ex + 5.0, y + 7.0 + 4.0 * i as f32, mw - 10.0, 1.0);
        }
        self.setc(false);
        self.set_dk(bd);
    }

    /// The strip of column `k`'s member as it runs.
    fn strip_view(&self, k: usize) -> StripParams {
        let m = self.cols()[k];
        if m == NONE {
            StripParams::default()
        } else {
            self.env.dsp.strip(m)
        }
    }

    /// The strip's curve as heard (accent): the shaper at DRIVE around BIAS with ASYM's share of the even part taken out
    /// (SatDiff's plot formula), across the input +-1. `big`: the extended view's plot (grid and centre cross).
    fn sat_curve(&mut self, k: usize, x: f32, y: f32, w: f32, h: f32, big: bool) {
        let sp = self.strip_view(k);
        self.s.luts[k].sync(sp.shape, &sp.tiled_curve());
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let (ix, iy, iw, ih) = if big { (x + 1.0, y + 1.0, w - 2.0, h - 2.0) } else { (x + 3.0, y + 3.0, w - 6.0, h - 6.0) };
        if big {
            self.grid10(ix, iy, iw, ih);
            self.setc(false);
            for i in 0..(w / 2.0).floor() as i32 {
                self.cv.fill(x + i as f32 * 2.0, y + (h / 2.0).floor(), 1.0, 1.0);
            }
            for i in 0..(h / 2.0).floor() as i32 {
                self.cv.fill(x + (w / 2.0).floor(), y + i as f32 * 2.0, 1.0, 1.0);
            }
        }
        let pre = 10f64.powf(36.0 * sp.drive.clamp(0.0, 1.0) / 20.0);
        let b = sp.bias.clamp(-1.0, 1.0);
        let r = 0.5 * (1.0 - sp.asym.clamp(0.0, 1.0));
        // one point per pixel column: a tiled or folding curve under drive turns many times across the plot
        let n = (iw as usize).max(24);
        let pts: Vec<(f32, f32)> = {
            let l = &self.s.luts[k];
            (0..=n)
                .map(|i| {
                    let vx = -1.0 + 2.0 * i as f64 / n as f64;
                    let v = vx * pre + b;
                    let vy = (l.eval(v) * (1.0 - r) - r * l.eval(2.0 * b - v)).clamp(-1.0, 1.0);
                    (ix + (vx as f32 + 1.0) * 0.5 * (iw - 1.0), iy + (1.0 - (vy as f32 + 1.0) * 0.5) * (ih - 1.0))
                })
                .collect()
        };
        // the curve in the UI colour; the stretch the signal covers now (the strip's input peak) in the accent (SatEQ's
        // thumbnail: doubled; SatDiff's plot: a dot at each end)
        let pk = if sp.on { self.s.sat_disp[k].min(1.0) } else { 0.0 };
        let live = pk > 0.002;
        for (i, p) in pts.windows(2).enumerate() {
            let vx = -1.0 + 2.0 * (i as f32 + 0.5) / n as f32;
            let hot = live && vx.abs() <= pk;
            self.setc(hot);
            self.cv.line(p[0].0, p[0].1, p[1].0, p[1].1);
            if hot && !big {
                self.cv.line(p[0].0, p[0].1 + 1.0, p[1].0, p[1].1 + 1.0);
            }
        }
        if live && big {
            self.setc(true);
            let l = &self.s.luts[k];
            let dot = |vx: f64| {
                let v = vx * pre + b;
                let vy = (l.eval(v) * (1.0 - r) - r * l.eval(2.0 * b - v)).clamp(-1.0, 1.0);
                (ix + (vx as f32 + 1.0) * 0.5 * (iw - 1.0), iy + (1.0 - (vy as f32 + 1.0) * 0.5) * (ih - 1.0))
            };
            let (a, c) = (dot(pk as f64), dot(-(pk as f64)));
            self.cv.fill(a.0 - 1.0, a.1 - 1.0, 3.0, 3.0);
            self.cv.fill(c.0 - 1.0, c.1 - 1.0, 3.0, 3.0);
        }
        self.setc(false);
    }

    /// The make-up gain the strip applies at its DRIVE, dB (the level matching).
    fn strip_makeup_db(&self, k: usize) -> f64 {
        let sp = self.strip_view(k);
        let post = sp.stage == POST;
        let g = if sp.drive <= 0.0 {
            1.0
        } else if sp.shape == satcomp_dsp::shapers::CUSTOM {
            comp_gain_curve(&sp.tiled_curve(), sp.drive, post)
        } else {
            comp_gain_at(sp.shape, sp.drive, post)
        };
        20.0 * g.max(1e-9).log10()
    }

    /// VAPORIZE's MOD row in place of a sat strip: the icon, then [MOD][FX] over DRIVE (FREQ for the filters) and RAND.
    fn vap_mod_row(&mut self, x: f32, y: f32, w: f32, bd: f32) {
        let fx = ((self.sget(V_FX) + 0.5).floor() as i32).clamp(0, 4);
        let on = fx > 0;
        let rh = (STRIP_H * 0.5).floor();
        let menu = ((self.sget(V_FX_SHAPE) + 0.5).floor() as i32).clamp(0, 15);
        self.dim_if(!on, bd);
        if fx == 4 {
            self.curve_icon(x, y, THUMB, STRIP_H, strip_shape(menu), self.sget(V_FX_DRIVE) / 100.0);
        } else {
            self.filter_icon(x, y, THUMB, STRIP_H, fx);
        }
        self.help_slot(V_FX, x, y, THUMB, STRIP_H);
        let (rx, rw) = (x + THUMB - 1.0, w - THUMB + 1.0);
        self.dim_if(!on, bd);
        let label = match fx {
            1..=3 => VAP_FX[fx as usize].to_string(),
            4 => format!("SAT:{}", STRIP_UP[menu as usize]),
            _ => "OFF".to_string(),
        };
        let (dx, dw, dh) = (rx + 29.0, rw - 29.0, rh + 1.0);
        self.help_slot(V_FX, dx, y, dw, dh);
        let hv = self.hit(dx, y, dw, dh);
        if hv && (self.press || self.rpress) && self.act == 0 && self.menu.is_none() {
            let mut items = vec![MItem { label: "FILTER".into(), kind: 1, id: -1 }];
            for k in 1..=3 {
                items.push(MItem { label: VAP_FX[k].into(), kind: 0, id: k as i32 });
            }
            items.push(MItem { label: String::new(), kind: 2, id: -1 });
            items.push(MItem { label: "SATURATE".into(), kind: 1, id: -1 });
            for (i, s) in STRIP_UP[..16].iter().enumerate() {
                items.push(MItem { label: format!("SAT:{s}"), kind: 0, id: 100 + i as i32 });
            }
            let checked = if fx == 4 { 100 + menu } else { fx };
            self.menu = Some(Menu { kind: MenuKind::VapFx, x: dx, y: y + dh, items, checked, scroll: 0 });
            self.press = false;
            self.rpress = false;
        }
        self.setc(false);
        self.cv.boxr(dx, y, dw, dh);
        let (tx, ty) = (dx + dw - 9.0, y + ((dh - 4.0) * 0.5).floor());
        self.cv.tri((tx - 3.0, ty), (tx + 3.0, ty), (tx, ty + 4.0));
        self.cv.set_font(1);
        self.cv.textc(dx, y + ((dh - 8.0) * 0.5).floor(), dw - 10.0, &label);
        let hw = (rw * 0.5).floor();
        self.cell1(V_FX_DRIVE, rx, y + rh, hw + 1.0, STRIP_H - rh, if fx == 4 { "DRIVE" } else { "FREQ" });
        self.cell1(V_FX_RAND, rx + hw, y + rh, rw - hw, STRIP_H - rh, "RAND");
        // MOD over the dimmed boxes (its shared edges stay lit)
        self.set_dk(bd);
        if self.hbtn(rx, y, 30.0, rh + 1.0, "MOD", on as u8) {
            if on {
                self.vap_last_fx = fx;
                self.click_set(V_FX, 0.0);
            } else {
                let last = self.vap_last_fx.clamp(1, 4);
                self.click_set(V_FX, last as f32);
            }
        }
        self.set_dk(bd);
    }

    // ------------------------------------------------------------------ displays
    /// The delay times (L, R) in ms as the module runs them.
    fn delay_times(&self) -> (f64, f64) {
        let d = self.env.dsp.delay;
        let tempo = (self.env.shared.tempo.load(Ordering::Relaxed) as f64).max(20.0);
        let t = |sync: bool, ms: f64, div: usize| if sync { DIV_BEATS[div.min(DIV_BEATS.len() - 1)] * 60000.0 / tempo } else { ms };
        if d.mode == SPRING {
            let s = d.time_ms.clamp(SPRING_MS.0, SPRING_MS.1);
            return (s, s);
        }
        let l = t(d.sync, d.time_ms, d.div);
        (l, if d.mode == DUAL { t(d.sync, d.time_r_ms, d.div_r) } else { l })
    }

    /// The DELAY's display: DUCK across the top, the transient scope (the input faint, the repeats over it, the delay time
    /// ticked along the edges: L on top, R at the bottom), FREE | SYNC under it.
    fn delay_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp.delay;
        // SPRING has no FREE / SYNC (its RATE is the spring's length): the scope takes the row
        let spring = d.mode == SPRING;
        let sh = if spring { h } else { h - 15.0 };
        // the display's bubble first: PUNCH (drawn inside it) registers after it and wins over its corner
        self.help_area("dscope", x, y, w, sh);
        self.delay_scope(x, y, w, sh);
        if !spring {
            if let Some(i) = self.seg(x, y + h - 16.0, w, 16.0, &SYNC_MODES, d.sync as usize) {
                self.click_set(D_SYNC, i as f32);
                self.press = false;
            }
        }
    }

    fn delay_scope(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let bucket = satcomp_dsp::ScopeRing::BUCKET_S;
        let (tl, tr) = self.delay_times();
        let win = (5.0 * tl.max(tr) / 1000.0).clamp(0.25, 8.0);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let ring = self.env.shared.dscope.clone();
        let head = ring.head();
        let ncol = (w - 2.0).max(1.0) as usize;
        let k = win / bucket / ncol as f64;
        let dt = (self.now - self.dscope_t).clamp(0.0, 0.25);
        self.dscope_t = self.now;
        let pos = self.dscope_clk.update(head, dt, 1.0 / bucket);
        let last = (pos / k).floor() as i64 - 1;
        let len = satcomp_dsp::ScopeRing::LEN as i64;
        let col = |j: i64| -> (f32, f32) {
            let b0 = j as f64 * k;
            let i0 = b0.floor() as i64;
            let i1 = ((b0 + k).floor() as i64).max(i0 + 1);
            let (mut o, mut p) = (0.0f32, 0.0f32);
            for i in i0..i1 {
                if i < 0 || head as i64 - i >= len || i >= head as i64 {
                    continue;
                }
                let (a, b) = ring.get(i as usize);
                if a.is_finite() {
                    o = o.max(a);
                }
                if b.is_finite() {
                    p = p.max(b);
                }
            }
            (o, p)
        };
        let span = h - 2.0;
        let base = y + h - 1.0;
        let hpx = |v: f32| {
            let db = 20.0 * v.max(1e-6).log10();
            (((db + 48.0) / 48.0).clamp(0.0, 1.0) * span).floor()
        };
        let cols: Vec<(f32, f32)> = (0..ncol).map(|c| col(last - (ncol - 1 - c) as i64)).collect();
        let solid = self.env.params.fft_solid.load(Ordering::Relaxed);
        let keep = self.dk;
        for faint in [true, false] {
            self.set_dk(if faint { keep * 0.35 } else { keep });
            self.setc(false);
            let mut prev = 0.0f32;
            for (c, &(o, p)) in cols.iter().enumerate() {
                let hh = hpx(if faint { p } else { o });
                let cx = x + 1.0 + c as f32;
                if solid {
                    if hh > 0.0 {
                        self.cv.plot(cx, base - hh, 1.0, hh);
                    }
                } else {
                    let (lo, hi) = (hh.min(prev), hh.max(prev));
                    if hi > 0.0 {
                        self.cv.plot(cx, base - hi, 1.0, hi - lo + 1.0);
                    }
                }
                prev = hh;
            }
        }
        self.set_dk(keep);
        // the delay time back from the newest edge: L ticks along the top, R along the bottom
        self.setc(false);
        for (t, top) in [(tl, true), (tr, false)] {
            let step = (t / 1000.0 / win) as f32 * (w - 2.0);
            if step < 3.0 {
                continue;
            }
            let mut tx = x + w - 1.0 - step;
            while tx > x + 1.0 {
                self.cv.fill(tx.floor(), if top { y + 1.0 } else { base - 4.0 }, 1.0, 4.0);
                tx -= step;
            }
        }
        self.cv.set_font(1);
        let d = self.env.dsp.delay;
        let lbl = |sync: bool, ms: f64, div: usize| if sync { DIV_NAMES[div.min(DIV_NAMES.len() - 1)].to_string() } else { self::ms(ms as f32) };
        let s = match d.mode {
            SPRING => self::ms(tl as f32),
            DUAL => format!("L {}  R {}", lbl(d.sync, d.time_ms, d.div), lbl(d.sync, d.time_r_ms, d.div_r)),
            _ => lbl(d.sync, d.time_ms, d.div),
        };
        self.cv.text_n(x + 4.0, y + 6.0, &s);
        self.punch_btn(x + w - 47.0, y + 2.0, 45.0, 13.0);
    }

    /// PUNCH at the top right of the delay's display (OTT-style 3-band upward + downward compression on the repeats): on / off;
    /// accent while it moves a band by more than 1 dB.
    fn punch_btn(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let on = self.sget(D_PUNCH) > 0.5;
        let g = self.env.shared.punch_gr.swap(0.0, Ordering::Relaxed);
        self.punch_gr = if on { g.max(self.punch_gr * 0.85) } else { 0.0 };
        let lit = if !on { 0 } else if self.punch_gr > 1.0 { 2 } else { 1 };
        if self.hbtn(x, y, w, h, "PUNCH", lit) {
            self.click_set(D_PUNCH, if on { 0.0 } else { 1.0 });
            self.press = false;
        }
        self.help_slot(D_PUNCH, x, y, w, h);
    }

    /// VAPORIZE's grains from the middle out: now is the centre line, further back in the buffer further out; forward grains
    /// to the right, reversed ones to the left; pan up / down; a grain's dot swells with its window. POS is the dotted line
    /// (both sides), POS RAND's reach the faint one.
    fn grain_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let v = self.env.dsp.textures[VAPORIZE as usize].vapor;
        let buf = satverb_dsp::grains::BUF_S as f32;
        let (cx, half_w) = (x + (w * 0.5).floor(), (w * 0.5).floor() - 3.0);
        let pos = 0.005 * 400f32.powf(v.pos as f32);
        let keep = self.dk;
        self.set_dk(keep * 0.35);
        self.setc(false);
        self.cv.fill(cx, y + 1.0, 1.0, h - 2.0);
        for (s, faint) in [(pos, 0.6f32), (pos * (1.0 + v.pos_rand as f32), 0.3)] {
            self.set_dk(keep * faint);
            self.setc(false);
            let off = ((s / buf).clamp(0.0, 1.0) * half_w).floor();
            for px in [cx + off, cx - off] {
                let mut yy = y + 2.0;
                while yy < y + h - 2.0 {
                    self.cv.fill(px, yy, 1.0, 1.0);
                    yy += 3.0;
                }
            }
        }
        self.set_dk(keep);
        let ring = self.env.shared.grains.clone();
        let head = ring.head();
        let dt = (self.now - self.grain_t).clamp(0.0, 0.25);
        self.grain_t = self.now;
        let rate = 1.0 / (satcomp_dsp::ScopeRing::BUCKET_S * crate::GRAIN_EVERY as f64);
        let gpos = self.grain_clk.update(head, dt, rate);
        // the newest snapshot the clock has reached (head - 1 at most, never one being written)
        let snap = ((gpos.floor() as i64) - 1).clamp(head as i64 - crate::GrainRing::SLOTS as i64 + 2, head as i64 - 1);
        let (cy, half) = (y + h * 0.5, h * 0.5 - 6.0);
        self.setc(false);
        let n = if snap >= 0 { ring.count(snap as usize) } else { 0 };
        for gi in 0..n {
            let [p, age, pan] = ring.grain(snap as usize, gi);
            if !(p.is_finite() && age.is_finite() && pan.is_finite()) {
                continue;
            }
            let r = 1.0 + 2.5 * (std::f32::consts::PI * age.clamp(0.0, 1.0)).sin();
            let px = cx + p.clamp(-1.0, 1.0) * half_w;
            self.cv.disc(px, cy - pan.clamp(-1.0, 1.0) * half, r);
        }
        self.cv.set_font(1);
        // the count right-aligned in a two-digit slot, so the word does not move as the count passes 10
        let slot = self.cv.text_w_n("88");
        self.cv.textr_n(x + 4.0, y + 4.0, slot, &n.to_string());
        self.cv.text_n(x + 4.0 + slot, y + 4.0, " GRAINS");
        self.cv.textr_n(x, y + 4.0, w - 4.0, &format!("POS {}", ms(pos * 1000.0)));
        self.set_dk(keep * 0.5);
        self.setc(false);
        self.cv.text(x + 4.0, y + h - 12.0, "REV");
        self.cv.textr(x, y + h - 12.0, w - 4.0, "FWD");
        self.set_dk(keep);
    }

    /// SHIMMER: the pitch ladder the loop builds. Each pass shifts again (DUAL alternates up and down), each fainter by
    /// FEEDBACK; the dry pitch is the outlined bar.
    fn shimmer_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let s = self.env.dsp.textures[SHIMMER as usize].shimmer;
        let (lo, hi) = (-36.0f32, 48.0f32);
        let sx = |st: f32| x + 3.0 + (st - lo) / (hi - lo) * (w - 6.0);
        let (base, span) = (y + h - 3.0, h - 18.0);
        // octave grid
        let keep = self.dk;
        self.set_dk(keep * 0.25);
        self.setc(false);
        for o in -3..=4 {
            let gx = sx(o as f32 * 12.0).floor();
            self.cv.fill(gx, y + 1.0, 1.0, h - 2.0);
        }
        self.set_dk(keep);
        let shift = s.shift as f32;
        let fb = (s.feedback as f32).clamp(0.0, 1.0);
        let dual = s.mode == 1 || s.mode == 3;
        let mut bars: Vec<(f32, f32)> = Vec::new();
        let mut amp = 1.0f32;
        for k in 1..=8 {
            amp *= fb;
            if amp < 0.02 {
                break;
            }
            bars.push((shift * k as f32, amp));
            if dual {
                bars.push((-shift * k as f32, amp));
            }
        }
        self.setc(false);
        self.cv.boxr(sx(0.0) - 2.0, base - span, 4.0, span);
        let bw = 4.0;
        for (st, a) in bars {
            if st < lo || st > hi {
                continue;
            }
            let hh = (a * span).floor().max(1.0);
            self.setc(true);
            self.cv.fill(sx(st) - bw * 0.5, base - hh, bw, hh);
        }
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text_n(x + 4.0, y + 4.0, &format!("{:+.0}st", shift));
        if s.mode >= 2 {
            self.cv.textr(x, y + 4.0, w - 4.0, "REVERSED");
        }
    }

    /// RESONATOR: its modes on a log frequency axis, from TUNE up (INHARM moves the ratios), taller = rings longer and louder.
    fn reso_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let r = self.env.dsp.textures[RESONATOR as usize].reso;
        // tracking: where the bank sits now (the audio thread's reading)
        let root = if r.track != TRACK_OFF { self.env.shared.reso_root.load(Ordering::Relaxed) as f64 } else { r.tune };
        let f0 = 440.0 * 2f64.powf((root - 69.0) / 12.0);
        let fx = |f: f64| x + 3.0 + ((f / 20.0).ln() / 1000f64.ln()).clamp(0.0, 1.0) as f32 * (w - 6.0);
        let (base, span) = (y + h - 3.0, h - 18.0);
        let br = r.bright.clamp(0.0, 1.0) as f32;
        let spread = 0.006 * r.detune.clamp(0.0, 1.0);
        for i in 0..satverb_dsp::resonator::MODES {
            let f = f0 * satverb_dsp::resonator::ratio(i, r.inharm);
            if f >= 20000.0 {
                break;
            }
            let a = (0.25 + 0.75 * br).powf(i as f32 * 0.6);
            let hh = (a * span).floor().max(2.0);
            self.setc(i == 0);
            self.cv.fill(fx(f * (1.0 - spread)).floor(), base - hh, 1.0, hh);
            self.cv.fill(fx(f * (1.0 + spread)).floor() + 1.0, base - hh, 1.0, hh);
        }
        self.setc(false);
        self.cv.set_font(1);
        let kind = if r.inharm < 0.25 {
            "BOWL"
        } else if r.inharm < 0.75 {
            "BELL"
        } else {
            "CYMBAL"
        };
        let lbl = if r.track != TRACK_OFF { format!("{} {}", TRACK_NAMES[(r.track as usize).min(2)], note_name(root.round() as i32)) } else { note_name(root.round() as i32) };
        self.cv.text_n(x + 4.0, y + 4.0, &lbl);
        self.cv.textr(x, y + 4.0, w - 4.0, kind);
    }

    /// The tempo-synced or free time of a pass-5 member, ms.
    fn member_ms(&self, sync: bool, ms: f64, div: usize) -> f64 {
        let tempo = (self.env.shared.tempo.load(Ordering::Relaxed) as f64).max(20.0);
        if sync { DIV_BEATS[div.min(DIV_BEATS.len() - 1)] * 60000.0 / tempo } else { ms }
    }

    /// RAIN: droplets falling (more with DENSITY, a few struck in the accent by CRACKLE) over the noise's slope (WHITE flat,
    /// PINK -3 dB / oct, BROWN -6) at its LEVEL.
    fn rain_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let r = self.env.dsp.textures[RAIN as usize].rain;
        let hash = |i: u32, s: u32| -> f32 {
            let mut v = i.wrapping_mul(0x9E37_79B9) ^ s.wrapping_mul(0x85EB_CA6B);
            v ^= v >> 15;
            v = v.wrapping_mul(0x2C1B_3C6D);
            v ^= v >> 12;
            (v & 0xFFFF) as f32 / 65535.0
        };
        // the noise slope: 0 dB at the left (20 Hz) .. down by colour toward 20 kHz, placed by LEVEL (-60 .. 0 dB)
        let lvl = ((r.level_db as f32 + 60.0) / 60.0).clamp(0.0, 1.0);
        let tilt = [0.0f32, 0.3, 0.6][(r.color as usize).min(2)];
        let (py0, ph) = (y + 3.0, h - 6.0);
        let keep = self.dk;
        self.set_dk(keep * 0.45);
        self.setc(false);
        let n = (w - 2.0) as usize;
        for c in 0..n {
            let t = c as f32 / n as f32;
            let v = (lvl - tilt * t).clamp(0.0, 1.0);
            let jag = (hash(c as u32, (self.now * 20.0) as u32) - 0.5) * 0.08;
            let hh = ((v + jag).clamp(0.0, 1.0) * ph * 0.6).floor();
            if hh > 0.0 {
                self.cv.plot(x + 1.0 + c as f32, py0 + ph - hh, 1.0, 1.0);
            }
        }
        self.set_dk(keep);
        // droplets: 2 .. 40 streaks, each on its own column and speed
        let drops = (2.0 + 38.0 * r.density.clamp(0.0, 1.0) as f32) as u32;
        let crack = r.crackle.clamp(0.0, 1.0) as f32;
        for i in 0..drops {
            let fx = x + 2.0 + (hash(i, 1) * (w - 5.0)).floor();
            let sp = 0.6 + 0.8 * hash(i, 2);
            let ph0 = (self.now as f32 * sp + hash(i, 3)).fract();
            let fy = y + 2.0 + (ph0 * (h - 8.0)).floor();
            let cycle = (self.now as f32 * sp + hash(i, 3)).floor() as u32;
            self.setc(hash(i, 100 + cycle) < crack * 0.35);
            self.cv.fill(fx, fy, 1.0, 3.0);
        }
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text_n(x + 4.0, y + 4.0, &format!("{} {:.0}dB", RAIN_MODES[(r.mode as usize).min(1)], r.level_db));
    }

    /// WATERDROP: the steady fall (drops at DENSITY landing at random places, each a stem topped by its drop: bigger =
    /// lower TONE, RAND varies them), refreshed as they fall; the attack burst's COUNT in the accent when STRIKE is up.
    fn drops_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let d = self.env.dsp.textures[WATERDROP as usize].drops;
        let rate = d.rate() as f32;
        let (bx, bw) = (x + 6.0, w - 12.0);
        let (base, span) = (y + h - 4.0, h - 22.0);
        let hash = |i: u32, s: u32| -> f32 {
            let mut v = i.wrapping_mul(0x9E37_79B9) ^ s.wrapping_mul(0x85EB_CA6B) ^ 0x5bd1_e995;
            v ^= v >> 13;
            v = v.wrapping_mul(0x2C1B_3C6D);
            v ^= v >> 15;
            (v & 0xFFFF) as f32 / 65535.0
        };
        self.cv.fill(x + 1.0, base, w - 2.0, 1.0);
        // the steady fall: up to 24 drops on view, each lives ~0.6 s at its own phase, so DENSITY reads as how many show
        let n = (rate * 0.6).ceil().min(24.0) as u32;
        let rnd = d.size_rand.clamp(0.0, 1.0) as f32;
        for i in 0..n {
            let life = (self.now as f32 / 0.6 + hash(i, 7)).fract();
            let gen = (self.now as f32 / 0.6 + hash(i, 7)).floor() as u32;
            let px = (bx + hash(i, 11 + gen) * bw).floor();
            let a = (0.35 + 0.65 * hash(i, 23 + gen)) * (1.0 - life);
            let hh = (a * span).floor().max(2.0);
            let tone = (d.size as f32 + (hash(i, 31 + gen) - 0.5) * rnd).clamp(0.0, 1.0);
            let rad = (1.5 + 3.0 * (1.0 - tone)).floor();
            self.setc(false);
            self.cv.fill(px, base - hh, 1.0, hh);
            self.cv.disc(px + 0.5, base - hh, rad);
        }
        self.cv.set_font(1);
        let r = if rate <= 0.0 { "OFF".to_string() } else if rate < 10.0 { format!("{rate:.1}/s") } else { format!("{rate:.0}/s") };
        self.cv.text_n(x + 4.0, y + 4.0, &r);
        if d.strike > 0.0 {
            self.setc(true);
            self.cv.textr_n(x, y + 4.0, w - 4.0, &format!("x{} / {}", d.count.clamp(1, 12), ms(d.spread_s() as f32 * 1000.0)));
        }
        self.setc(false);
    }

    /// BOUNCE: the hits of the ball, each sooner and quieter by ELASTIC, the drop time first.
    fn bounce_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let b = self.env.dsp.textures[BOUNCE as usize].bounce;
        let drop = self.member_ms(b.sync, b.drop_ms, b.div).clamp(5.0, 3000.0) / 1000.0;
        let mut t = [0.0; satverb_dsp::bounce::MAX_HITS];
        let n = b.hit_times(drop, &mut t);
        if n == 0 {
            return;
        }
        let end = (t[n - 1] * 1.08) as f32;
        let r = b.ratio() as f32;
        let (bx, bw) = (x + 3.0, w - 6.0);
        let (base, span) = (y + h - 3.0, h - 18.0);
        // the ball's arcs between hits: half parabolas scaled by each hit's height
        let keep = self.dk;
        self.set_dk(keep * 0.35);
        self.setc(false);
        let mut prev = 0.0f32;
        let mut amp = 1.0f32;
        for &ti in &t[..n] {
            let (x0, x1) = (bx + prev / end * bw, bx + ti as f32 / end * bw);
            let steps = ((x1 - x0) / 2.0).ceil().max(1.0) as i32;
            let mut lp: Option<(f32, f32)> = None;
            for s in 0..=steps {
                let u = s as f32 / steps as f32;
                let yy = base - amp * span * if prev == 0.0 { 1.0 - u * u } else { 4.0 * u * (1.0 - u) };
                let p = (x0 + (x1 - x0) * u, yy);
                if let Some(o) = lp {
                    self.cv.line(o.0, o.1, p.0, p.1);
                }
                lp = Some(p);
            }
            prev = ti as f32;
            amp *= r;
        }
        self.set_dk(keep);
        self.setc(false);
        let mut a = 1.0f32;
        for &ti in &t[..n] {
            let px = (bx + ti as f32 / end * bw).floor();
            let hh = (a * span).floor().max(1.0);
            self.cv.fill(px, base - hh, 1.0, hh);
            a *= r.sqrt();
        }
        self.cv.set_font(1);
        self.cv.text_n(x + 4.0, y + 4.0, &ms(drop as f32 * 1000.0));
        self.cv.textr_n(x, y + 4.0, w - 4.0, &format!("{} HITS", n));
    }

    /// GRAIN DELAY: the grains around TIME (spread by SPRAY, their width by SIZE), the repeats fading by FEEDBACK; STACK's
    /// second delay at TIME x RATIO in the lower half.
    fn gdly_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let g = self.env.dsp.textures[GRAIN_DELAY as usize].gdly;
        let ta = self.member_ms(g.sync, g.time_ms, g.div).clamp(2.0, 2500.0) as f32 / 1000.0;
        let tb = (ta * g.ratio_f() as f32).clamp(0.002, 3.5);
        let fb = (g.feedback as f32).clamp(0.0, 1.0);
        let reps = if fb < 0.05 { 1 } else { (1.0 + (0.05f32.ln() / fb.ln())).clamp(1.0, 6.0) as usize };
        let end = (if g.stack { ta.max(tb) } else { ta } * (reps as f32 + 0.3)).max(0.05);
        let (bx, bw) = (x + 3.0, w - 6.0);
        let size = 0.01 * 50f32.powf(g.size.clamp(0.0, 1.0) as f32);
        let spray = g.spray.clamp(0.0, 1.0) as f32;
        let dens = (2.0 + 10.0 * g.density.clamp(0.0, 1.0) as f32) as u32;
        let hash = |i: u32, s: u32| -> f32 {
            let mut v = i.wrapping_mul(0x9E37_79B9) ^ s.wrapping_mul(0x85EB_CA6B);
            v ^= v >> 15;
            v = v.wrapping_mul(0x2C1B_3C6D);
            (v & 0xFFFF) as f32 / 65535.0
        };
        let lanes: &[(f32, f32, f32)] = if g.stack { &[(ta, y + 3.0, h * 0.5 - 4.0), (tb, y + h * 0.5 + 1.0, h * 0.5 - 4.0)] } else { &[(ta, y + 3.0, h - 6.0)] };
        let keep = self.dk;
        for (li, &(t, ly, lh)) in lanes.iter().enumerate() {
            let mut a = 1.0f32;
            for rep in 1..=reps {
                self.set_dk(keep * (0.3 + 0.7 * a));
                self.setc(false);
                let c = bx + t * rep as f32 / end * bw;
                for i in 0..dens {
                    let off = (hash(i, rep as u32 * 7 + li as u32) - 0.5) * spray * t / end * bw;
                    let gw = (size / end * bw).clamp(1.0, 14.0);
                    let gy = ly + (hash(i, 99 + rep as u32) * (lh - 3.0)).floor();
                    self.cv.fill((c + off - gw * 0.5).floor(), gy, gw.ceil(), 2.0);
                }
                a *= fb;
            }
        }
        self.set_dk(keep);
        self.setc(false);
        self.cv.set_font(1);
        let s = if g.stack { format!("{} + {}", ms(ta * 1000.0), ms(tb * 1000.0)) } else { ms(ta * 1000.0) };
        self.cv.text_n(x + 4.0, y + 4.0, &s);
    }

    /// A grain window's shape, small (VAPORIZE's SHAPE icon), in the accent colour.
    fn window_icon(&mut self, x: f32, y: f32, w: f32, h: f32, shape: i32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let n = 16;
        let win = |t: f32| -> f32 {
            match shape {
                1 => 1.0 - (2.0 * t - 1.0).abs(),
                2 => t,
                3 => 1.0 - t,
                4 => 1.0,
                5 => (3.0 * (1.0 - (2.0 * t - 1.0).abs())).min(1.0),
                6 => (4.0 * (t - 1.0)).exp(),
                7 => (-4.0 * t).exp(),
                _ => 0.5 - 0.5 * (std::f32::consts::TAU * t).cos(),
            }
        };
        let (ix, iy, iw, ih) = (x + 3.0, y + 3.0, w - 6.0, h - 6.0);
        self.setc(true);
        for i in 1..=n {
            let p = |k: usize| (ix + iw * k as f32 / n as f32, iy + ih - win(k as f32 / n as f32) * ih);
            let (a, b) = (p(i - 1), p(i));
            self.cv.line(a.0, a.1, b.0, b.1);
        }
        self.setc(false);
    }

    /// The correlation bar (-1 left .. +1 right; accent while out of phase) over the goniometer (mid up, side across).
    fn corr_gonio(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let c = self.mval(0);
        if c.is_finite() {
            self.corr_disp += (c.clamp(-1.0, 1.0) - self.corr_disp) * 0.2;
        }
        let t = self.corr_disp;
        self.setc(false);
        self.cv.boxr(x, y, w, 9.0);
        let cx = x + (w * 0.5).floor();
        let len = (t.abs() * (w * 0.5 - 2.0)).floor();
        self.setc(t < 0.0);
        if t >= 0.0 {
            self.cv.fill(cx, y + 2.0, len.max(1.0), 5.0);
        } else {
            self.cv.fill(cx - len, y + 2.0, len, 5.0);
        }
        self.setc(false);
        self.cv.fill(cx, y + 1.0, 1.0, 7.0);
        self.help_area("corr", x, y, w, 9.0);
        let (gy, gh) = (y + 11.0, h - 11.0);
        self.cv.boxr(x, gy, w, gh);
        // click = goniometer <-> spectrum (the I>O readout strip at the bottom stays clickable for its own use)
        if self.hit(x, gy, w, gh - 12.0) && self.press && self.act == 0 && self.menu.is_none() {
            self.spec_view = !self.spec_view;
            self.press = false;
        }
        if self.spec_view {
            self.help_area("spectrum", x, gy, w, gh);
            self.io_spectrum(x, gy, w, gh);
            return;
        }
        self.help_area("gonio", x, gy, w, gh);
        let (gcx, gcy) = (x + w * 0.5, gy + gh * 0.5);
        let r = (w.min(gh) * 0.5 - 2.0) * 0.7071;
        let ring = self.env.shared.gonio.clone();
        let real = ring.head();
        let dt = (self.now - self.gonio_t).clamp(0.0, 0.25);
        self.gonio_t = self.now;
        let sr = self.env.shared.sample_rate.load(Ordering::Relaxed).max(8000.0) as f64;
        // replayed in audio time: the cloud moves evenly however the host delivers its blocks
        let pos = self.gonio_clk.update(real, dt, sr / 8.0);
        let head = (pos.floor().max(0.0) as usize).min(real);
        let n = 384.min(head).min(crate::XyRing::LEN - 64);
        let keep = self.dk;
        for i in 0..n {
            if i == n / 2 {
                self.set_dk(keep);
            } else if i == 0 {
                self.set_dk(keep * 0.45);
            }
            let (l, rr) = ring.get(head - n + i);
            if !(l.is_finite() && rr.is_finite()) {
                continue;
            }
            let px = (gcx + (l - rr) * r).clamp(x + 1.0, x + w - 2.0);
            let py = (gcy - (l + rr) * r).clamp(gy + 1.0, gy + gh - 2.0);
            self.cv.plot(px.floor(), py.floor(), 1.0, 1.0);
        }
        self.set_dk(keep);
        self.setc(false);
    }

    /// The output column's spectrum view (SatEQ's analyser): the output's mid as a line, its side as a dotted line, the gap to
    /// the input's mid shaded (inverted accent = the output is louder, accent = quieter), and on top a stripe whose opacity is
    /// the side energy the plug-in adds over the input's, per frequency (0 dB = white, -60 dB = dark).
    fn io_spectrum(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        sh.spec_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
        let sr = sh.sample_rate.load(Ordering::Relaxed).max(8000.0);
        let now = self.now;
        let rings = [sh.out_mid.clone(), sh.out_side.clone(), sh.dry_mid.clone(), sh.dry_side.clone()];
        let n = (w - 2.0) as usize;
        let mut c: [Vec<f32>; 4] = Default::default();
        for (i, r) in rings.iter().enumerate() {
            let sp = &mut self.s.spec_io[i];
            sp.speed = if i % 2 == 1 { satcomp_ui::spectrum::SPEED_SLOW } else { satcomp_ui::spectrum::SPEED_MED };
            sp.update(now, r.w.load(Ordering::Acquire), |k| r.get(k));
            c[i] = sp.columns(n, sr);
        }
        let keep = self.dk;
        // the stripe: the side energy the plug-in adds over the input's (power difference), as opacity on a dB map: 0 dB =
        // full UI colour, -60 dB and below = dark (grey in between keeps the range readable)
        let (sy, shh) = (y + 2.0, 5.0);
        self.setc(false);
        for i in 0..n {
            let (po, pd) = (10f32.powf(c[1][i] * 0.1), 10f32.powf(c[3][i] * 0.1));
            let added = po - pd;
            if added > 1e-6 {
                let a = ((10.0 * added.log10() + 60.0) / 60.0).clamp(0.0, 1.0);
                if a > 0.02 {
                    self.set_dk(keep * a * a);
                    self.cv.plot(x + 1.0 + i as f32, sy, 1.0, shh);
                }
            }
        }
        self.set_dk(keep);
        self.setc(false);
        self.cv.fill(x + 1.0, sy + shh + 1.0, w - 2.0, 1.0);
        // the spectrum under it, above the I>O readout
        let (py, ph) = (sy + shh + 3.0, h - (shh + 5.0) - 12.0);
        let hh = |v: f32| (((v + 100.0) / 95.0).clamp(0.0, 1.0) * (ph - 1.0)).floor();
        let base = py + ph;
        let inv = satcomp_ui::canvas::gain_colour(self.cv.bk, self.cv.fg, self.cv.ac);
        let mut prev: Option<f32> = None;
        for i in 0..n {
            let (ho, hd) = (hh(c[0][i]), hh(c[2][i]));
            let (lo, hi) = (ho.min(hd), ho.max(hd));
            if hi > lo {
                if hd > ho {
                    self.setc(true);
                } else {
                    self.cv.setrgb(inv);
                }
                self.set_dk(keep * 0.5);
                self.cv.plot(x + 1.0 + i as f32, base - hi, 1.0, hi - lo);
                self.set_dk(keep);
            }
            self.setc(false);
            let (a, b) = match prev {
                Some(p) => (p.min(ho), p.max(ho)),
                None => (ho, ho),
            };
            self.cv.plot(x + 1.0 + i as f32, base - b, 1.0, (b - a).max(1.0));
            prev = Some(ho);
        }
        // the side: a dotted line (every other column) over the mid and the shading
        self.setc(false);
        self.set_dk(keep * 0.8);
        for i in (0..n).step_by(2) {
            let b = hh(c[1][i]);
            if b > 0.0 {
                self.cv.plot(x + 1.0 + i as f32, base - b, 1.0, 1.0);
            }
        }
        self.set_dk(keep);
        self.setc(false);
    }

    // ------------------------------------------------------------------ module meters
    /// A module's own output meter beside its display: L | R with a falling peak hold (UI colour); the whole meter holds the
    /// accent for a second after an over (> 0 dBFS), the only accent on it. Drag it = the member's OUT (its level line).
    fn module_vu(&mut self, k: usize, x: f32, y: f32, w: f32, h: f32) {
        let m = self.cols()[k];
        let out_n = if m == NONE { None } else { Some(real(m, [D_OUT, R_OUT, T_OUT][engine(m) as usize])) };
        let sh = self.env.shared;
        let p = [sh.mpk[k][0].swap(0.0, Ordering::Relaxed), sh.mpk[k][1].swap(0.0, Ordering::Relaxed)];
        let now = self.now;
        {
            let vu = &mut self.s.mvu[k];
            if p[0].max(p[1]) > 1.0 {
                vu.clip_t = now;
            }
            for i in 0..2 {
                vu.v[i] = p[i].max(vu.v[i] * 0.85);
                if p[i] >= vu.hold[i] {
                    vu.hold[i] = p[i];
                    vu.hold_t[i] = now;
                } else if now - vu.hold_t[i] > 1.0 {
                    vu.hold[i] *= 0.9;
                }
            }
        }
        let vu = self.s.mvu[k];
        let clip = now - vu.clip_t < 1.0;
        self.help_area("mvu", x, y, w, h);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        let bw = ((w - 3.0) * 0.5).floor();
        let (by, bh) = (y + 1.0, h - 2.0);
        for i in 0..2 {
            let bx = x + 1.0 + i as f32 * (bw + 1.0);
            self.setc(clip);
            let fh = if clip { bh } else { (bh * self.lvf(vu.v[i])).floor() };
            if fh > 0.0 {
                self.cv.fill(bx, by + bh - fh, bw, fh);
            }
            if vu.hold[i] > 0.0001 && !clip {
                self.setc(false);
                let t = self.lvf(vu.hold[i]);
                self.cv.fill(bx, by + bh - 1.0 - ((bh - 1.0) * t).floor(), bw, 1.0);
            }
        }
        self.setc(false);
        if let Some(n) = out_n {
            self.gain_line(n, x, y, w, h);
        }
    }

    /// A meter as a fader for gain slot `n`: press = drag it (vertical, relative; double-click = default; wheel steps), and
    /// its level as a line across the meter (the slot's travel over the meter's height): notches at both edges, dotted
    /// across while hovered or held.
    fn gain_line(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        let hv = self.hit(x, y, w, h) && self.menu.is_none();
        if hv && self.press && self.act == 0 {
            self.begin_drag(n);
            self.press = false;
        }
        if hv && self.wheel != 0 && self.act == 0 {
            self.wheel_adj(n);
        }
        let v = self.sget(n);
        let t = self.n2t(n, v);
        let ly = (y + h - 2.0 - (h - 4.0) * t).floor();
        let held = self.act == n as i32;
        self.setc(false);
        if held || hv {
            let mut xx = x + 1.0;
            while xx < x + w - 1.0 {
                self.cv.fill(xx, ly, 1.0, 1.0);
                xx += 2.0;
            }
        }
        let nw = if held { 4.0 } else { 3.0 };
        self.cv.fill(x, ly - 1.0, nw, 3.0);
        self.cv.fill(x + w - nw, ly - 1.0, nw, 3.0);
    }

    // ------------------------------------------------------------------ cells
    /// Two choices in one cell (top / bottom halves): drag or wheel steps each, right-click = its list.
    #[allow(clippy::too_many_arguments)]
    fn choice2(&mut self, n1: usize, n2: usize, x: f32, y: f32, l1: &str, l2: &str, names1: &[&str], names2: &[&str]) {
        let hh = (CH * 0.5).floor();
        self.rclick_list(n1, x, y, CW, hh, Some(names1));
        self.wheel_int(n1, x, y, CW, hh);
        self.rclick_list(n2, x, y + hh, CW, CH - hh, Some(names2));
        self.wheel_int(n2, x, y + hh, CW, CH - hh);
        self.cell2(n1, n2, x, y, CW, CH, l1, l2);
    }

    /// A value over a choice (PITCH / SCALE): the bottom half steps by wheel and lists on right-click.
    #[allow(clippy::too_many_arguments)]
    fn val_choice(&mut self, n1: usize, n2: usize, x: f32, y: f32, l1: &str, l2: &str, names2: &[&str]) {
        let hh = (CH * 0.5).floor();
        self.rclick_list(n2, x, y + hh, CW, CH - hh, Some(names2));
        self.wheel_int(n2, x, y + hh, CW, CH - hh);
        self.cell2(n1, n2, x, y, CW, CH, l1, l2);
    }

    /// MODE over DEPTH (row 4): the mode's name with the list mark; click = the list, hold and drag up / down = step
    /// through the modes, wheel steps, right-click lists. DEPTH is a slider under it.
    fn mode_depth(&mut self, m: u8, x: f32, y: f32) {
        let ns = mode_slot(m);
        let menu = mode_menu(m);
        let names: Vec<&str> = menu.iter().map(|&md| MODE_NAMES[md as usize]).collect();
        let (w, hh) = (CW, (CH * 0.5).floor());
        let last = names.len() as i32 - 1;
        let cur = ((self.sget(ns) + 0.5).floor() as i32).clamp(0, last);
        self.help_slot(ns, x, y, w, hh);
        let hv = self.hit(x, y, w, hh) && self.menu.is_none();
        if hv && self.press && self.act == 0 {
            self.mpick = Some((ns, self.my, cur, false));
            self.press = false;
        }
        let mut held = false;
        if let Some((n, y0, c0, moved)) = self.mpick {
            if n == ns {
                if self.down {
                    held = true;
                    let steps = ((y0 - self.my) / 12.0).trunc() as i32;
                    if moved || steps != 0 {
                        let nx = (c0 + steps).clamp(0, last);
                        if nx != cur {
                            self.click_set(ns, nx as f32);
                        }
                        self.mpick = Some((n, y0, c0, true));
                    }
                } else {
                    self.mpick = None;
                    if !moved {
                        let items = names.iter().map(|s| s.to_string()).collect();
                        self.open_menu(MenuKind::Param(ns), x, y + hh, items, cur as usize);
                    }
                }
            }
        }
        if hv && self.wheel != 0 {
            let nx = (cur + if self.wheel > 0 { 1 } else { -1 }).clamp(0, last);
            self.click_set(ns, nx as f32);
            self.wheel = 0;
        }
        self.rclick_list(ns, x, y, w, hh, Some(&names));
        let cur = ((self.sget(ns) + 0.5).floor() as i32).clamp(0, last);
        self.setc(held);
        self.cv.boxr(x, y, w, hh + 1.0);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + ((hh - 8.0) * 0.5).floor() + 1.0, names[cur as usize]);
        let (tx, ty) = (x + w - 8.0, y + ((hh - 4.0) * 0.5).floor() + 1.0);
        self.cv.tri((tx - 3.0, ty), (tx + 3.0, ty), (tx, ty + 4.0));
        self.setc(false);
        self.cell1(ns + 1, x, y + hh, w, CH - hh, "DEPTH");
    }

    /// Row 4 of every slot: [MODE | DEPTH] [MOD | RATE] [MIX | OUT].
    fn mod_row(&mut self, m: u8, x: f32) {
        let c = |i: usize| x + CS * i as f32;
        self.mode_depth(m, c(0), R4);
        let (nm, nr) = modrate_slots(m);
        self.cell2(nm, nr, c(1), R4, CW, CH, "MOD", "RATE");
        let (mx, ox) = match engine(m) {
            ENG_DLY => (D_MIX, D_OUT),
            ENG_RVB => (real(m, R_MIX), real(m, R_OUT)),
            _ => (real(m, T_MIX), real(m, T_OUT)),
        };
        self.mix_out(mx, ox, c(2), R4, CW, "OUT");
    }

    /// MIX over OUT with OUT as a lit block (the gain-stage cells' inverted fill, as OUT GAIN).
    fn mix_out(&mut self, na: usize, nb: usize, x: f32, y: f32, w: f32, lb: &str) {
        let h = CH;
        let hh = (h * 0.5).floor();
        self.help_slot(na, x, y, w, hh);
        self.help_slot(nb, x, y + hh, w, h - hh);
        let (ha, hb) = (self.hit(x, y, w, hh), self.hit(x, y + hh, w, h - hh));
        if ha && self.press && self.act == 0 {
            self.begin_drag(na);
        }
        if hb && self.press && self.act == 0 {
            self.begin_drag(nb);
        }
        if ha && self.wheel != 0 {
            self.wheel_adj(na);
        }
        if hb && self.wheel != 0 {
            self.wheel_adj(nb);
        }
        let act = self.act;
        let (va, vb) = (self.sget(na), self.sget(nb));
        let (sa, sb) = (self.fmt(na, va), self.fmt(nb, vb));
        let (ta, tb) = (self.n2t(na, va), self.n2t(nb, vb));
        // MIX, the hot spot: the output-stage fill marks it out
        self.mix_fill(na, x, y, w, hh + 1.0);
        self.setc(act == na as i32);
        self.cv.boxr(x, y, w, hh + 1.0);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, "MIX");
        self.cv.textr_n(x, y + 3.0, w - 3.0, &sa);
        self.cv.fill(x + 2.0, y + hh - 3.0, ((ta * (w - 4.0)).floor()).max(1.0), 1.0);
        self.setc(act == nb as i32);
        self.cv.fill(x, y + hh, w, h - hh);
        self.cv.setbg();
        self.cv.text(x + 3.0, y + hh + 3.0, lb);
        self.cv.textr_n(x, y + hh + 3.0, w - 3.0, &sb);
        self.cv.fill(x + 2.0, y + h - 4.0, ((tb * (w - 4.0)).floor()).max(1.0), 2.0);
        self.setc(false);
    }

    /// A choice over a value (TRACK / GLIDE): the top half steps by wheel and lists on right-click.
    #[allow(clippy::too_many_arguments)]
    fn choice_val(&mut self, n1: usize, n2: usize, x: f32, y: f32, l1: &str, l2: &str, names1: &[&str]) {
        let hh = (CH * 0.5).floor();
        self.rclick_list(n1, x, y, CW, hh, Some(names1));
        self.wheel_int(n1, x, y, CW, hh);
        self.cell2(n1, n2, x, y, CW, CH, l1, l2);
    }

    // ------------------------------------------------------------------ module columns
    /// Slot column `k` (member `m`) at `x`. `theme`: the theme editor's cell grid takes this column's rows.
    fn module_col(&mut self, k: usize, m: u8, x: f32, bd: f32, theme: bool, order: [u8; 4]) {
        let d = self.env.dsp;
        self.module_head(k, m, x, bd, order);
        if m == NONE {
            self.set_dk(bd * 0.35);
            self.setc(false);
            self.cv.boxr(x, DISP_Y, MOD_W, STRIP_Y + STRIP_H - DISP_Y);
            self.set_dk(bd);
            return;
        }
        let (on, vap) = (d.member_on(m), m == M_VAP);
        let spk = self.env.shared.spk[k].swap(0.0, Ordering::Relaxed);
        self.s.sat_disp[k] = if spk.is_finite() { spk.max(self.s.sat_disp[k] * 0.88) } else { 0.0 };
        // soloed out: another slot's S is lit (it fades like off)
        let solo = self.env.params.solo.load(Ordering::Relaxed) & 7;
        self.dim_if(!on || (solo != 0 && solo & (1 << k) == 0), bd);
        let bdm = self.dk;
        // the extended view (not for VAPORIZE: its row is MOD, not a sat strip)
        let ext = self.ext[k] && !theme && !vap;
        if ext {
            self.sat_ext(k, m, x);
        } else {
            match engine(m) {
                ENG_DLY => self.delay_body(k, x, theme),
                ENG_RVB => self.reverb_body(k, m, x, theme),
                _ => self.texture_body(k, m, x, theme),
            }
            self.module_vu(k, x + MOD_W - VU_W, DISP_Y, VU_W, DISP_H);
            // the theme editor spans the middle and right columns: its cells across both (the bodies above stay as preview)
            if theme && k == 1 {
                self.theme_cells(CellGrid { x0: x, y0: R1, cw: THEME_CW, ch: CH, px: THEME_CW + 6.0, py: 50.0, rows4: false });
            }
        }
        self.set_dk(bdm);
        // row 4: the MOD department and MIX / OUT (under the extended view too)
        if !theme {
            self.mod_row(m, x);
            self.set_dk(bdm);
        }
        if vap {
            self.vap_mod_row(x, STRIP_Y, MOD_W, bdm);
        } else {
            self.strip(k, m, x, STRIP_Y, MOD_W, bdm);
        }
        self.set_dk(bd);
    }

    /// DELAY: DUCK / scope / FREE | SYNC; RATE, FEEDBACK, OFFSET (SPRING: TENSION; DUAL: RATE L, RATE R, FDBK / XTALK); the
    /// band, WIDTH, TAPE (SPRING: CHIRP); FREQ / BW, MOD / RATE, MIX / OUT.
    fn delay_body(&mut self, k: usize, x: f32, theme: bool) {
        let d = self.env.dsp.delay;
        self.delay_viz(x, DISP_Y, DISP_W, DISP_H);
        if theme {
            return;
        }
        let c = |i: usize| x + CS * i as f32;
        let spring = d.mode == SPRING;
        let sync = d.sync && !spring;
        let dual = d.mode == DUAL;
        if dual {
            self.rate_cell(D_TIME, D_DIV, c(0), R1, "RATE L", sync);
            self.rate_cell(D_TIME_R, D_DIV_R, c(1), R1, "RATE R", sync);
            self.cell(D_FB, c(2), R1, CW, CH, "FEEDBACK");
        } else {
            self.rate_cell(D_TIME, D_DIV, c(0), R1, if spring { "LENGTH" } else { "RATE" }, sync);
            self.cell(D_FB, c(1), R1, CW, CH, "FEEDBACK");
            if spring {
                self.cell(D_TENSION, c(2), R1, CW, CH, "TENSION");
            } else {
                self.cell(D_OFFSET, c(2), R1, CW, CH, "OFFSET");
            }
        }
        self.band_graph(D_FREQ, D_BW, c(0), R2, CW, CH, 1120 + k as i32);
        self.cell(D_WIDTH, c(1), R2, CW, CH, "WIDTH");
        if spring {
            self.cell(D_CHIRP, c(2), R2, CW, CH, "CHIRP");
        } else {
            self.cell(D_TAPE, c(2), R2, CW, CH, "TAPE");
        }
        self.cell2(D_FREQ, D_BW, c(0), R3, CW, CH, "FREQ", "BW");
        self.cell(D_DUCK, c(1), R3, CW, CH, "DUCK");
        if dual {
            self.cell(D_XT, c(2), R3, CW, CH, "XTALK");
        } else {
            self.empty_cell(c(2), R3);
        }
    }

    /// REVERB: the IR over SIZE / FEEDBACK; PRE-DLY, DIFFUSION, WIDTH; the band, MOD SHAPE / TARGET, the algo's character
    /// cell (ROOM EARLY, PLATE BANDWIDTH, CLOUD SPREAD / BLOOM); FREQ / BW, MOD / RATE, MIX / OUT.
    fn reverb_body(&mut self, k: usize, m: u8, x: f32, theme: bool) {
        let algo = reverb_algo(m);
        let r = |c: usize| real(m, c);
        self.draw_ir(k, algo, x, DISP_Y, DISP_W, DISP_H);
        self.help_area("ir", x, DISP_Y, DISP_W, DISP_H);
        if theme {
            return;
        }
        let c = |i: usize| x + CS * i as f32;
        self.cell(r(R_SIZE), c(0), R1, CW, CH, "SIZE");
        self.cell(r(R_FB), c(1), R1, CW, CH, "FEEDBACK");
        self.cell(r(R_PRE), c(2), R1, CW, CH, "PRE-DLY");
        self.band_graph(r(R_FREQ), r(R_BW), c(0), R2, CW, CH, 1120 + k as i32);
        self.cell(r(R_DIFF), c(1), R2, CW, CH, "DIFFUSION");
        self.cell(r(R_WIDTH), c(2), R2, CW, CH, "WIDTH");
        self.cell2(r(R_FREQ), r(R_BW), c(0), R3, CW, CH, "FREQ", "BW");
        // the algo's character (pass 8: full cells; HALL / TANK / VAST have none)
        match algo {
            ROOM | CHAMBER => self.cell(r(R_EARLY), c(1), R3, CW, CH, "EARLY"),
            TILE => self.cell(r(R_FLUTTER), c(1), R3, CW, CH, "FLUTTER"),
            PLATE => self.cell(r(R_BANDW), c(1), R3, CW, CH, "BANDWIDTH"),
            CLOUD => self.cell(r(R_SPREAD), c(1), R3, CW, CH, "SPREAD"),
            _ => self.empty_cell(c(1), R3),
        }
        if algo == CLOUD {
            self.cell(r(R_BLOOM), c(2), R3, CW, CH, "BLOOM");
        } else {
            self.empty_cell(c(2), R3);
        }
    }

    /// TEXTURE: VAPORIZE, SHIMMER or RESONATOR.
    fn texture_body(&mut self, k: usize, m: u8, x: f32, theme: bool) {
        let algo = texture_algo(m);
        let c = |i: usize| x + CS * i as f32;
        let fy = DISP_Y + DISP_H - 16.0;
        match algo {
            VAPORIZE => {
                let shape = (self.sget(V_SHAPE) + 0.5).floor() as i32;
                self.window_icon(x, DISP_Y, 18.0, 16.0, shape);
                self.help_slot(V_SHAPE, x, DISP_Y, 18.0, 16.0);
                self.drop(V_SHAPE, x + 17.0, DISP_Y, DISP_W - 17.0, 16.0, "SHAPE", &GRAIN_SHAPES, false);
                self.grain_viz(x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                self.help_area("grains", x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                let hw = (DISP_W * 0.5).floor();
                self.cell1(V_DENS, x, fy, hw + 1.0, 16.0, "DENSITY");
                self.cell1(V_DET, x + hw, fy, DISP_W - hw, 16.0, "DETUNE");
                if theme {
                    return;
                }
                self.cell2(V_LEN, V_LEN_R, c(0), R1, CW, CH, "LEN", "RAND");
                self.cell2(V_POS, V_POS_R, c(1), R1, CW, CH, "POS", "RAND");
                self.cell(V_REV, c(2), R1, CW, CH, "REV");
                self.cell2(V_PAN, V_PAN_R, c(0), R2, CW, CH, "PAN", "RAND");
                self.cell2(V_GAIN, V_GAIN_R, c(1), R2, CW, CH, "GAIN", "RAND");
                self.cell(V_RATE, c(2), R2, CW, CH, "RAND RATE");
                self.val_choice(V_SEM, V_SCALE, c(0), R3, "PITCH", "SET", &SETS);
                self.cell(V_SEM_R, c(1), R3, CW, CH, "CHANCE");
                let keep = self.dk;
                self.dim_if(self.sget(V_SEM_R) <= 0.0, keep);
                self.drop(V_OCT, c(2), R3, CW, CH, "OCTAVE", &satverb_dsp::grains::OCT_NAMES, true);
                self.set_dk(keep);
            }
            SHIMMER => {
                self.shimmer_viz(x, DISP_Y, DISP_W, DISP_H - 15.0);
                self.help_area("shimmer", x, DISP_Y, DISP_W, DISP_H - 15.0);
                self.drop(H_MODE, x, fy, DISP_W, 16.0, "MODE", &SHIMMER_MODES, false);
                if theme {
                    return;
                }
                self.val_choice(H_SHIFT, H_SCALE, c(0), R1, "PITCH", "SET", &SETS);
                self.cell(H_FB, c(1), R1, CW, CH, "FEEDBACK");
                self.cell(H_SMOOTH, c(2), R1, CW, CH, "SMOOTH");
                self.band_graph(H_FREQ, H_BW, c(0), R2, CW, CH, 1120 + k as i32);
                self.cell(H_DIFF, c(1), R2, CW, CH, "DIFFUSION");
                self.cell(H_SIZE, c(2), R2, CW, CH, "SIZE");
                self.cell2(H_FREQ, H_BW, c(0), R3, CW, CH, "FREQ", "BW");
                self.empty_cell(c(1), R3);
                self.empty_cell(c(2), R3);
            }
            RAIN => {
                let mode = self.env.dsp.textures[RAIN as usize].rain.mode as usize;
                if let Some(i) = self.seg(x, DISP_Y, DISP_W, 16.0, &RAIN_MODES, mode) {
                    self.click_set(RN_MODE, i as f32);
                    self.press = false;
                }
                self.help_slot(RN_MODE, x, DISP_Y, DISP_W, 16.0);
                self.rain_viz(x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                self.help_area("rain", x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                let color = self.env.dsp.textures[RAIN as usize].rain.color as usize;
                if let Some(i) = self.seg(x, fy, DISP_W, 16.0, &RAIN_COLORS, color) {
                    self.click_set(RN_COLOR, i as f32);
                    self.press = false;
                }
                self.help_slot(RN_COLOR, x, fy, DISP_W, 16.0);
                if theme {
                    return;
                }
                let floor = mode == 0;
                self.cell(RN_LEVEL, c(0), R1, CW, CH, if floor { "FLOOR" } else { "LEVEL" });
                let keep = self.dk;
                self.dim_if(!floor, keep);
                self.cell(RN_RESP, c(1), R1, CW, CH, "RESPONSE");
                self.set_dk(keep);
                self.cell(RN_CRACKLE, c(2), R1, CW, CH, "CRACKLE");
                self.band_graph(RN_FREQ, RN_BW, c(0), R2, CW, CH, 1120 + k as i32);
                self.cell(RN_DENS, c(1), R2, CW, CH, "DENSITY");
                self.cell(RN_WIDTH, c(2), R2, CW, CH, "WIDTH");
                self.cell2(RN_FREQ, RN_BW, c(0), R3, CW, CH, "FREQ", "BW");
                self.empty_cell(c(1), R3);
                self.empty_cell(c(2), R3);
            }
            WATERDROP => {
                // the steady fall (SENS, DENSITY ...) over the viewport; the attack burst (STRIKE, COUNT over TIME) under it
                let hw = (DISP_W * 0.5).floor();
                self.cell1(DP_SENS, x, DISP_Y, hw + 1.0, 16.0, "SENS");
                self.cell1(DP_STRIKE, x + hw, DISP_Y, DISP_W - hw, 16.0, "STRIKE");
                self.drops_viz(x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                self.help_area("drops", x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                let keep = self.dk;
                // COUNT / TIME shape the attack burst and the steady fall: only a dead page (no STRIKE, no DENSITY) leaves them idle
                let dr = self.env.dsp.textures[WATERDROP as usize].drops;
                self.dim_if(dr.strike <= 0.0 && dr.density <= 0.0, keep);
                self.wheel_int(DP_COUNT, x, fy, hw + 1.0, 16.0);
                self.cell1(DP_COUNT, x, fy, hw + 1.0, 16.0, "COUNT");
                self.cell1(DP_SPREAD, x + hw, fy, DISP_W - hw, 16.0, "TIME");
                self.set_dk(keep);
                if theme {
                    return;
                }
                self.cell(DP_DENS, c(0), R1, CW, CH, "DENSITY");
                self.cell(DP_RISE, c(1), R1, CW, CH, "RISE");
                self.cell(DP_DECAY, c(2), R1, CW, CH, "DECAY");
                self.band_graph(DP_FREQ, DP_BW, c(0), R2, CW, CH, 1120 + k as i32);
                self.cell(DP_WIDTH, c(1), R2, CW, CH, "WIDTH");
                self.cell(DP_CAVE, c(2), R2, CW, CH, "CAVE");
                self.cell2(DP_FREQ, DP_BW, c(0), R3, CW, CH, "FREQ", "BW");
                self.cell(DP_CAVE_SIZE, c(1), R3, CW, CH, "CAVE SIZE");
                self.cell2(DP_SIZE, DP_SIZE_R, c(2), R3, CW, CH, "TONE", "RAND");
            }
            BOUNCE => {
                let b = self.env.dsp.textures[BOUNCE as usize].bounce;
                self.bounce_viz(x, DISP_Y, DISP_W, DISP_H - 15.0);
                self.help_area("bounce", x, DISP_Y, DISP_W, DISP_H - 15.0);
                if let Some(i) = self.seg(x, fy, DISP_W, 16.0, &SYNC_MODES, b.sync as usize) {
                    self.click_set(BN_SYNC, i as f32);
                    self.press = false;
                }
                if theme {
                    return;
                }
                self.rate_cell(BN_DROP, BN_DIV, c(0), R1, "DROP", b.sync);
                self.cell(BN_ELASTIC, c(1), R1, CW, CH, "ELASTIC");
                self.wheel_int(BN_HITS, c(2), R1, CW, CH);
                self.cell(BN_HITS, c(2), R1, CW, CH, "HITS");
                self.band_graph(BN_FREQ, BN_BW, c(0), R2, CW, CH, 1120 + k as i32);
                self.cell(BN_STIFF, c(1), R2, CW, CH, "STIFF");
                self.cell(BN_SPREAD, c(2), R2, CW, CH, "SPREAD");
                self.cell2(BN_FREQ, BN_BW, c(0), R3, CW, CH, "FREQ", "BW");
                self.cell(BN_JITTER, c(1), R3, CW, CH, "JITTER");
                self.empty_cell(c(2), R3);
            }
            GRAIN_DELAY => {
                let g = self.env.dsp.textures[GRAIN_DELAY as usize].gdly;
                let hw = (DISP_W * 0.5).floor();
                self.cell1(GD_SIZE, x, DISP_Y, hw + 1.0, 16.0, "SIZE");
                self.cell1(GD_DENS, x + hw, DISP_Y, DISP_W - hw, 16.0, "DENSITY");
                self.gdly_viz(x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                self.help_area("gdly", x, DISP_Y + 15.0, DISP_W, DISP_H - 30.0);
                if let Some(i) = self.seg(x, fy, DISP_W, 16.0, &SYNC_MODES, g.sync as usize) {
                    self.click_set(GD_SYNC, i as f32);
                    self.press = false;
                }
                if theme {
                    return;
                }
                self.rate_cell(GD_TIME, GD_DIV, c(0), R1, "TIME", g.sync);
                self.cell(GD_FB, c(1), R1, CW, CH, "FEEDBACK");
                self.cell(GD_SPRAY, c(2), R1, CW, CH, "SPRAY");
                self.band_graph(GD_FREQ, GD_BW, c(0), R2, CW, CH, 1120 + k as i32);
                self.cell(GD_REV, c(1), R2, CW, CH, "REVERSE");
                self.cell(GD_SPREAD, c(2), R2, CW, CH, "SPREAD");
                self.cell2(GD_FREQ, GD_BW, c(0), R3, CW, CH, "FREQ", "BW");
                self.choice2(GD_STACK, GD_RATIO, c(1), R3, "STACK", "RATIO", &["OFF", "ON"], &GDL_RATIOS);
                self.empty_cell(c(2), R3);
            }
            _ => {
                self.reso_viz(x, DISP_Y, DISP_W, DISP_H - 15.0);
                self.help_area("reso", x, DISP_Y, DISP_W, DISP_H - 15.0);
                // the footer: TRACK (OFF | MIDI | AUDIO) and GLIDE (between tracked notes)
                let track = self.env.dsp.textures[RESONATOR as usize].reso.track as usize;
                let tracking = track != TRACK_OFF as usize;
                let hw = (DISP_W * 0.55).floor();
                if let Some(i) = self.seg(x, fy, hw + 1.0, 16.0, &TRACK_NAMES, track.min(2)) {
                    self.click_set(O_TRACK, i as f32);
                    self.press = false;
                }
                self.help_slot(O_TRACK, x, fy, hw + 1.0, 16.0);
                let keep = self.dk;
                self.dim_if(!tracking, keep);
                self.cell1(O_GLIDE, x + hw, fy, DISP_W - hw, 16.0, "GLIDE");
                self.set_dk(keep);
                if theme {
                    return;
                }
                self.cell(O_TUNE, c(0), R1, CW, CH, if tracking { "TRANSPOSE" } else { "TUNE" });
                self.cell(O_INH, c(1), R1, CW, CH, "INHARM");
                self.cell(O_DEC, c(2), R1, CW, CH, "DECAY");
                self.cell(O_DET, c(0), R2, CW, CH, "DETUNE");
                self.cell(O_BRI, c(1), R2, CW, CH, "BRIGHT");
                self.cell(O_DAMP, c(2), R2, CW, CH, "DAMP");
                self.cell(O_TAME, c(0), R3, CW, CH, "TAME");
                self.cell(O_WIDTH, c(1), R3, CW, CH, "WIDTH");
                self.cell2(O_PAN, O_PAN_RATE, c(2), R3, CW, CH, "PAN", "RATE");
            }
        }
    }

    // ------------------------------------------------------------------ the sat strip's extended view
    /// The extended view over the display and the first two rows: the curve as heard (DRIVE, MAKEUP) with the pencil that
    /// opens the drawn-curve editor (and picks CUSTOM); BIAS / TILE and ASYM in the third row.
    fn sat_ext(&mut self, k: usize, m: u8, x: f32) {
        let Some((base, bs)) = strip_slots(m) else { return };
        let (px, py, pw, ph) = (x, DISP_Y, MOD_W, R2 + CH - DISP_Y);
        let custom = (self.sget(base + 1) + 0.5).floor() as i32 == CUSTOM_MENU;
        if self.cedit == k as i32 {
            if custom {
                self.edit_seen = true;
            } else if self.edit_seen {
                self.cedit = -1; // another shape was picked
            }
        }
        let (bx, by) = (px + pw - 19.0, py + 3.0);
        if self.hit(bx, by, 16.0, 16.0) && self.press && self.act == 0 && self.menu.is_none() {
            if self.cedit == k as i32 {
                self.cedit = -1;
            } else {
                self.cedit = k as i32;
                self.edit_seen = false;
                self.click_set(base + 1, CUSTOM_MENU as f32);
                // the mirror tool is the default, unless the stored curve is lopsided: opening must not alter it
                self.sym_mode = self.curves()[m as usize].is_odd();
                self.even = false;
            }
            self.press = false;
        }
        if self.cedit == k as i32 {
            self.setc(false);
            self.cv.boxr(px, py, pw, ph);
            self.draw_curve_edit(k, px, py, pw, ph);
            self.tool_btn(bx, by, 3, false);
            self.help_area("curve", px, py, pw, ph);
        } else {
            self.sat_curve(k, px, py, pw, ph, true);
            self.help_area("plot", px, py, pw, ph);
            self.tool_btn(bx, by, 0, false);
            self.help_area("pencil", bx, by, 16.0, 16.0);
            let sp = self.strip_view(k);
            self.cv.set_font(1);
            self.setc(false);
            self.cv.text_n(px + 4.0, py + 5.0, &format!("DRIVE +{:.1}dB", 36.0 * sp.drive.clamp(0.0, 1.0)));
            let mk = self.strip_makeup_db(k);
            self.cv.textr_n(px, py + ph - 13.0, pw - 4.0, &format!("MAKEUP {:+.1}dB", if mk.abs() < 0.05 { 0.0 } else { mk }));
            self.cv.text(px + 4.0, py + ph - 13.0, STRIP_UP[(self.sget(base + 1) + 0.5).floor().clamp(0.0, 16.0) as usize]);
        }
        self.bias_tile(bs, bs + 2, base + 1, x, R3, CW + CS, CH);
        self.cell(bs + 1, x + 2.0 * CS, R3, CW, CH, "ASYM");
    }

    /// BIAS slider (top half) with the three tile buttons under it: FLAT (diagonal), MIRROR (triangle), REPEAT (saw); the
    /// tile buttons are dimmed and inert on the shapes that tile themselves. (SatDiff's bias_tile.)
    #[allow(clippy::too_many_arguments)]
    fn bias_tile(&mut self, bs: usize, ts: usize, shape_slot: usize, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        self.help_slot(bs, x, y, w, hh);
        self.help_slot(ts, x, y + hh, w, h - hh);
        let ha = self.hit(x, y, w, hh);
        if ha && self.press && self.act == 0 && self.menu.is_none() {
            self.begin_drag(bs);
        }
        if ha && self.wheel != 0 {
            self.wheel_adj(bs);
        }
        let act = self.act;
        self.setc(act == bs as i32);
        self.cv.boxr(x, y, w, h);
        self.setc(false);
        self.cv.fill(x, y + hh, w, 1.0);
        self.cv.set_font(1);
        self.setc(act == bs as i32);
        let vb = self.sget(bs);
        let sb = self.fmt(bs, vb);
        let tb = self.n2t(bs, vb);
        self.cv.text(x + 3.0, y + 3.0, "BIAS");
        self.cv.textr_n(x, y + 3.0, w - 3.0, &sb);
        // a centred bar: BIAS runs both ways from 0
        let (mid, half) = (x + (w * 0.5).floor(), (w * 0.5).floor() - 2.0);
        let len = ((tb - 0.5) * 2.0 * half).round();
        if len >= 0.0 {
            self.cv.fill(mid, y + hh - 3.0, len.max(1.0), 1.0);
        } else {
            self.cv.fill(mid + len, y + hh - 3.0, -len, 1.0);
        }
        self.setc(false);
        let applies = tile_applies(strip_shape((self.sget(shape_slot) + 0.5).floor() as i32));
        let keep_dk = self.dk;
        if !applies {
            self.set_dk(keep_dk * 0.35);
        }
        let sel = if applies { (self.sget(ts) + 0.5).floor() as i32 } else { -1 };
        let (sy, sh) = (y + hh + 1.0, h - hh - 1.0);
        for i in 0..3i32 {
            let sx = x + (w * i as f32 / 3.0).floor();
            let sx2 = x + (w * (i + 1) as f32 / 3.0).floor();
            let sw = sx2 - sx;
            let hv = self.hit(sx, sy, sw, sh) && applies;
            if hv && self.press && self.act == 0 && self.menu.is_none() {
                self.click_set(ts, i as f32);
                self.press = false;
            }
            let lit = sel == i || hv;
            self.setc(false);
            if lit {
                self.cv.fill(sx + if i > 0 { 1.0 } else { 0.0 }, sy, sw - if i > 0 { 1.0 } else { 0.0 } - if i < 2 { 0.0 } else { 1.0 }, sh - 1.0);
                self.cv.setbg();
            }
            if i > 0 && !lit {
                self.cv.fill(sx, sy, 1.0, sh - 1.0);
            }
            let (cx, t, b) = (sx + sw * 0.5, sy + 4.0, sy + sh - 6.0);
            match i {
                0 => self.cv.line(cx - 7.0, b, cx + 7.0, t),
                1 => {
                    self.cv.line(cx - 9.0, b, cx, t);
                    self.cv.line(cx, t, cx + 9.0, b);
                }
                _ => {
                    self.cv.line(cx - 9.0, b, cx - 2.0, t);
                    self.cv.line(cx - 2.0, t, cx - 2.0, b);
                    self.cv.line(cx - 2.0, b, cx + 5.0, t);
                    self.cv.line(cx + 5.0, t, cx + 5.0, b);
                }
            }
        }
        self.set_dk(keep_dk);
        self.setc(false);
    }

    /// 16 x 16 tool button, lit while its tool is active: 0 pencil, 1 odd (point mirror), 2 even (Y mirror), 3 close.
    fn tool_btn(&mut self, x: f32, y: f32, kind: u8, lit: bool) {
        let hv = self.hit(x, y, 16.0, 16.0);
        self.setc(false);
        if lit || hv {
            self.cv.fill(x, y, 16.0, 16.0);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, 16.0, 16.0);
        }
        let (ox, oy) = (x + 2.0, y + 2.0);
        let l = |s: &Self, a: f32, b: f32, c: f32, d: f32| s.cv.line(ox + a, oy + b, ox + c, oy + d);
        match kind {
            0 => {
                l(self, 9.0, 1.0, 11.0, 3.0);
                l(self, 9.0, 1.0, 1.0, 9.0);
                l(self, 11.0, 3.0, 3.0, 11.0);
                l(self, 1.0, 9.0, 0.0, 12.0);
                l(self, 3.0, 11.0, 0.0, 12.0);
            }
            1 => {
                for w in [(0.0, 11.0), (3.0, 11.0), (5.0, 9.0), (6.0, 6.0), (7.0, 3.0), (9.0, 1.0), (12.0, 1.0)].windows(2) {
                    l(self, w[0].0, w[0].1, w[1].0, w[1].1);
                }
                self.cv.fill(ox + 5.0, oy + 5.0, 2.0, 2.0);
            }
            2 => {
                for w in [(0.0, 2.0), (2.0, 7.0), (4.0, 10.0), (6.0, 11.0), (8.0, 10.0), (10.0, 7.0), (12.0, 2.0)].windows(2) {
                    l(self, w[0].0, w[0].1, w[1].0, w[1].1);
                }
                for k in [0.0, 4.0, 8.0] {
                    self.cv.fill(ox + 6.0, oy + k, 1.0, 2.0);
                }
            }
            _ => {
                l(self, 1.0, 1.0, 11.0, 11.0);
                l(self, 11.0, 1.0, 1.0, 11.0);
            }
        }
        self.setc(false);
    }

    /// The drawn-curve editor for strip `k` (SatDiff's draw view; unity input, independent of drive / bias). LINEAR | CURVE
    /// on the left; tools left of the close cross: free (pencil), odd and even mirrors (the right half drawn, the left
    /// derived). Click empty space = add a point (and drag it), drag = move, double-click = remove; the hollow handles bend a
    /// segment (double-click straightens it). The end points move in y only. The curve is stored with the plug-in's state
    /// and with presets, not as a parameter.
    fn draw_curve_edit(&mut self, k: usize, x: f32, y: f32, w: f32, h: f32) {
        let mem = self.cols()[k] as usize;
        if mem >= MEMBERS {
            return;
        }
        let mut all = self.curves();
        let mut c = all[mem];
        let before = c;
        let mut lin = c.linear;
        if let Some(i) = self.seg(x + 3.0, y + 3.0, 104.0, 16.0, &["LINEAR", "CURVE"], if lin { 0 } else { 1 }) {
            lin = i == 0;
            c.linear = lin;
            self.press = false;
        }
        let (pen_x, sym_x, ev_x) = (x + w - 73.0, x + w - 55.0, x + w - 37.0);
        let (hp, hs, he) = (self.hit(pen_x, y + 3.0, 16.0, 16.0), self.hit(sym_x, y + 3.0, 16.0, 16.0), self.hit(ev_x, y + 3.0, 16.0, 16.0));
        if self.press && self.act == 0 {
            let (half, half_b) = {
                let (h, b) = c.right_half();
                if h.is_empty() { (vec![(1.0, 1.0)], vec![0.0]) } else { (h, b) }
            };
            if hp && self.sym_mode {
                self.sym_mode = false;
                self.press = false;
            } else if hs && (!self.sym_mode || self.even) {
                c = if self.sym_mode { Curve::from_half(&half, &half_b, false, lin) } else { Curve::from_half(&c.odd_half_n(DRAW_PTS), &[], false, lin) };
                self.sym_mode = true;
                self.even = false;
                self.press = false;
            } else if he && (!self.sym_mode || !self.even) {
                c = if self.sym_mode { Curve::from_half(&half, &half_b, true, lin) } else { Curve::from_half(&c.even_half_n(DRAW_PTS), &[], true, lin) };
                self.sym_mode = true;
                self.even = true;
                self.press = false;
            }
        }
        let sym = self.sym_mode;
        let m: f32 = if self.even { 1.0 } else { -1.0 };
        let (ex, ey, ew, eh) = (x + 22.0, y + 22.0, w - 44.0, h - 44.0);
        let (px, py) = (|vx: f32| ex + (vx + 1.0) * 0.5 * (ew - 1.0), |vy: f32| ey + (1.0 - (vy + 1.0) * 0.5) * (eh - 1.0));
        let to_v = |mx: f32, my: f32| (((mx - ex) / (ew - 1.0)) * 2.0 - 1.0, 1.0 - ((my - ey) / (eh - 1.0)) * 2.0);
        self.grid10(ex, ey, ew - 1.0, eh - 1.0);
        let (mut hv, mut hb): (Vec<(f32, f32)>, Vec<f32>) = if sym {
            let (h, b) = c.right_half();
            if h.is_empty() { (vec![(1.0, 1.0)], vec![0.0]) } else { (h, b) }
        } else {
            (c.pts().to_vec(), c.bend[..c.n - 1].to_vec())
        };
        let cap = if sym { DRAW_PTS / 2 } else { DRAW_PTS };
        let interior = |i: usize, n: usize| if sym { i + 1 < n } else { i > 0 && i + 1 < n };
        let xlo = |hv: &Vec<(f32, f32)>, i: usize| if i == 0 { if sym { 0.0 } else { -1.0 } } else { hv[i - 1].0 };
        type Hand = (usize, (f32, f32), f32, Option<((f32, f32), f32)>);
        let mut hands: Vec<Hand> = Vec::new();
        if sym {
            let nh = hv.len();
            let first = c.n.saturating_sub(nh);
            for j in 0..nh {
                if j == 0 && !self.even {
                    continue;
                }
                let kf = if j == 0 { first.wrapping_sub(1) } else { first + j - 1 };
                if kf >= c.n - 1 {
                    continue;
                }
                let (xm, by) = c.handle_base(kf);
                let ghost = if j >= 1 && first >= j + 1 {
                    let kl = first - 1 - j;
                    let (gx, gb) = c.handle_base(kl);
                    Some(((gx, gb + c.bend[kl]), gb))
                } else {
                    None
                };
                hands.push((j, (xm, by + c.bend[kf]), by, ghost));
            }
        } else {
            for kk in 0..c.n - 1 {
                let (xm, by) = c.handle_base(kk);
                hands.push((kk, (xm, by + c.bend[kk]), by, None));
            }
        }
        let pick = |s: &Self, hv: &Vec<(f32, f32)>| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, &(vx, vy)) in hv.iter().enumerate() {
                let mut d = ((s.kit.mx - px(vx)).powi(2) + (s.kit.my - py(vy)).powi(2)).sqrt();
                if sym {
                    d = d.min(((s.kit.mx - px(-vx)).powi(2) + (s.kit.my - py(m * vy)).powi(2)).sqrt());
                }
                if d <= 6.0 && best.map_or(true, |b| d < b.1) {
                    best = Some((i, d));
                }
            }
            best.map(|b| b.0)
        };
        let pick_hand = |s: &Self, hands: &Vec<Hand>| -> Option<(usize, bool)> {
            let mut best: Option<((usize, bool), f32)> = None;
            for (i, hd) in hands.iter().enumerate() {
                let d = ((s.kit.mx - px((hd.1).0)).powi(2) + (s.kit.my - py((hd.1).1)).powi(2)).sqrt();
                if d <= 5.0 && best.map_or(true, |b| d < b.1) {
                    best = Some(((i, false), d));
                }
                if let Some(((gx, gy), _)) = hd.3 {
                    let d = ((s.kit.mx - px(gx)).powi(2) + (s.kit.my - py(gy)).powi(2)).sqrt();
                    if d <= 5.0 && best.map_or(true, |b| d < b.1) {
                        best = Some(((i, true), d));
                    }
                }
            }
            best.map(|b| b.0)
        };
        let in_box = self.hit(x, y, w, h) && !self.hit(pen_x - 2.0, y, w - (pen_x - x) + 2.0, 22.0) && !self.hit(x, y, 110.0, 22.0) && self.menu.is_none();
        if in_box && self.press && self.act == 0 {
            let n = hv.len();
            if let Some(i) = pick(self, &hv) {
                if self.dbl(200 + i as i32) && interior(i, n) {
                    hv.remove(i);
                    if sym {
                        hb[i + 1] = 0.0;
                        hb.remove(i);
                    } else {
                        hb[i - 1] = 0.0;
                        hb.remove(i);
                    }
                    self.last_clk_n = 0;
                } else {
                    self.act = 1160;
                    self.cpt = i;
                }
            } else if let Some((hi, ghost)) = pick_hand(self, &hands) {
                let idx = hands[hi].0;
                if self.dbl(300 + idx as i32) {
                    hb[idx] = 0.0;
                    self.last_clk_n = 0;
                } else {
                    self.act = 1161;
                    self.chd = hi;
                    self.chg = ghost;
                }
            } else if n < cap {
                let (mut vx, mut vy) = to_v(self.mx, self.my);
                if sym && vx < 0.0 {
                    vx = -vx;
                    vy *= m;
                }
                let at = if sym { hv.iter().position(|p| p.0 > vx) } else { (1..n).find(|&kk| hv[kk].0 > vx) }.unwrap_or(n - 1);
                let room = vx - xlo(&hv, at) >= MIN_GAP && hv[at].0 - vx >= MIN_GAP;
                if room {
                    hv.insert(at, (vx, vy.clamp(-1.0, 1.0)));
                    if sym {
                        hb[at] = 0.0;
                        hb.insert(at + 1, 0.0);
                    } else {
                        hb[at - 1] = 0.0;
                        hb.insert(at, 0.0);
                    }
                    self.act = 1160;
                    self.cpt = at;
                    self.last_clk_n = 0;
                }
            }
            self.vt1 = 0;
            self.vt2 = 0;
            self.press = false;
        }
        if self.act == 1160 && self.down && self.cpt < hv.len() {
            let (mut vx, mut vy) = to_v(self.mx, self.my);
            let i = self.cpt;
            if sym && vx < 0.0 {
                vx = -vx;
                vy *= m;
            }
            let n = hv.len();
            if interior(i, n) {
                hv[i].0 = vx.clamp(xlo(&hv, i) + MIN_GAP, hv[i + 1].0 - MIN_GAP);
            }
            hv[i].1 = vy.clamp(-1.0, 1.0);
        }
        if self.act == 1161 && self.down && self.chd < hands.len() {
            let (_, vy) = to_v(self.mx, self.my);
            let hd = &hands[self.chd];
            let b = match (self.chg, hd.3) {
                (true, Some((_, gbase))) => m * (vy.clamp(-1.0, 1.0) - gbase),
                _ => vy.clamp(-1.0, 1.0) - hd.2,
            };
            hb[hd.0] = b.clamp(-MAX_BEND, MAX_BEND);
        }
        c = if sym { Curve::from_half(&hv, &hb, self.even, lin) } else { Curve::from_points_bends(&hv, &hb, lin) };
        c.tile = before.tile;
        if c != before {
            all[mem] = c;
            self.set_curves(&all);
        }
        // identity and the +-1 frame (dotted), the curve, then the points
        let prev = self.dk;
        self.set_dk(prev * 0.5);
        self.setc(false);
        for i in 0..(ew / 3.0).floor() as i32 {
            let vx = -1.0 + 2.0 * i as f32 / (ew / 3.0).floor();
            self.cv.fill(px(vx), py(vx), 1.0, 1.0);
            self.cv.fill(px(vx), py(1.0), 1.0, 1.0);
            self.cv.fill(px(vx), py(-1.0), 1.0, 1.0);
            self.cv.fill(px(1.0), py(vx), 1.0, 1.0);
            self.cv.fill(px(-1.0), py(vx), 1.0, 1.0);
        }
        self.set_dk(prev);
        let n = 96;
        let (mut lx, mut ly) = (px(-1.0), py(c.eval(-1.0) as f32));
        for i in 1..=n {
            let vx = -1.0 + 2.0 * i as f32 / n as f32;
            let (qx, qy) = (px(vx), py(c.eval(vx as f64) as f32));
            if sym && vx <= 0.0 {
                self.setc(true);
                if i % 2 == 0 {
                    self.cv.line(lx, ly, qx, qy);
                }
            } else {
                self.setc(false);
                self.cv.line(lx, ly, qx, qy);
            }
            lx = qx;
            ly = qy;
        }
        // the stretch of the curve the module's signal covers at the current drive and bias (the strip's input peak)
        {
            let sp = self.strip_view(k);
            let (g, b, pk) = (10f64.powf(36.0 * sp.drive.clamp(0.0, 1.0) / 20.0), sp.bias, self.s.sat_disp[k].min(1.0) as f64);
            if sp.on && pk > 0.0005 {
                let (lo, hi) = ((b - pk * g).max(-1.0) as f32, (b + pk * g).min(1.0) as f32);
                if hi > lo {
                    let keep = self.dk;
                    self.set_dk(keep * 0.6);
                    self.setc(true);
                    let steps = ((hi - lo) * 48.0).ceil().max(2.0) as i32;
                    let (mut ax, mut ay) = (px(lo), py(c.eval(lo as f64) as f32));
                    for j in 1..=steps {
                        let vx = lo + (hi - lo) * j as f32 / steps as f32;
                        let (qx, qy) = (px(vx), py(c.eval(vx as f64) as f32));
                        self.cv.line(ax, ay, qx, qy);
                        ax = qx;
                        ay = qy;
                    }
                    self.set_dk(keep);
                }
            }
        }
        self.setc(false);
        let hot = if self.act == 1160 { Some(self.cpt) } else { pick(self, &hv) };
        let nh = hv.len();
        for (i, &(vx, vy)) in hv.iter().enumerate() {
            let (qx, qy) = (px(vx).round(), py(vy).round());
            self.setc(hot == Some(i));
            let end = if sym { i + 1 == nh } else { i == 0 || i + 1 == nh };
            if end {
                self.cv.boxr(qx - 2.0, qy - 2.0, 5.0, 5.0);
            } else {
                self.cv.fill(qx - 2.0, qy - 2.0, 5.0, 5.0);
            }
            if sym {
                let (gx, gy) = (px(-vx).round(), py(m * vy).round());
                let pd = self.dk;
                self.set_dk(pd * 0.6);
                self.cv.boxr(gx - 2.0, gy - 2.0, 5.0, 5.0);
                self.set_dk(pd);
            }
        }
        let hot_h = if self.act == 1161 { Some(self.chd) } else if hot.is_none() { pick_hand(self, &hands).map(|p| p.0) } else { None };
        // handles from the curve as edited this frame, so they never lag the line
        let mut now: Vec<(usize, (f32, f32))> = Vec::new();
        if sym {
            let nh = hv.len();
            let first = c.n.saturating_sub(nh);
            for j in 0..nh {
                if (j == 0 && !self.even) || (if j == 0 { first.wrapping_sub(1) } else { first + j - 1 }) >= c.n - 1 {
                    continue;
                }
                let kf = if j == 0 { first - 1 } else { first + j - 1 };
                let (xm, by) = c.handle_base(kf);
                now.push((j, (xm, by + c.bend[kf])));
            }
        } else {
            for kk in 0..c.n - 1 {
                let (xm, by) = c.handle_base(kk);
                now.push((kk, (xm, by + c.bend[kk])));
            }
        }
        for (idx, (hx, hy)) in now.iter() {
            let on = hot_h.map_or(false, |hh| hands.get(hh).map_or(false, |hd| hd.0 == *idx));
            let (qx, qy) = (px(*hx).round(), py(*hy).round());
            self.setc(on);
            self.cv.disc(qx, qy, 3.0);
            self.cv.setbg();
            self.cv.disc(qx, qy, 1.6);
            if sym && hands.iter().any(|hd| hd.0 == *idx && hd.3.is_some()) {
                let (gx, gy) = (px(-*hx).round(), py(c.eval(-(*hx) as f64) as f32).round());
                let pd = self.dk;
                self.set_dk(pd * 0.6);
                self.setc(false);
                self.cv.disc(gx, gy, 3.0);
                self.cv.setbg();
                self.cv.disc(gx, gy, 1.6);
                self.set_dk(pd);
            }
        }
        self.setc(false);
        self.tool_btn(pen_x, y + 3.0, 0, !sym);
        self.tool_btn(sym_x, y + 3.0, 1, sym && !self.even);
        self.tool_btn(ev_x, y + 3.0, 2, sym && self.even);
        self.cv.set_font(1);
        let tool = if !sym { "FREE" } else if self.even { "EVEN" } else { "ODD" };
        self.cv.text(x + 3.0, y + h - 11.0, &format!("DRAW {tool}"));
        self.cv.textr_n(x, y + h - 11.0, w - 3.0, &format!("{}/{} PTS", c.n, DRAW_PTS));
    }

    // ------------------------------------------------------------------ output column
    /// CLEAR: momentary (the parameter is up while the button is held, so the chain wipes once on the press).
    fn clear_btn(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.hbtn(x, y, w, h, "CLEAR", if self.clear_down { 2 } else { 0 }) {
            self.sset(S_CLEAR, 1.0);
            self.clear_down = true;
        }
        if self.clear_down && !self.down {
            self.click_set(S_CLEAR, 0.0);
            self.clear_down = false;
        }
    }

    /// ROUTING: the four chips (the three slots' members by short name, and GTE) in signal order. Click = the member (or the
    /// gate) on / off (filled while on); drag a chip sideways = move it in the order (it lands where it is dropped).
    fn router(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let order = order4(self.env.dsp.gate_pos);
        let cols = self.cols();
        let n = order.len();
        let cw = (w / n as f32).floor();
        // a token's ON slot (None: an empty slot)
        let on_of = |t: u8| if t == GTE { Some(S_GATE_ON) } else if cols[t as usize] == NONE { None } else { Some(on_slot(cols[t as usize])) };
        let geom = |i: usize| (x + cw * i as f32, if i == n - 1 { w - (n - 1) as f32 * cw } else { cw + 1.0 });
        for (i, &t) in order.iter().enumerate() {
            let (bx, bw) = geom(i);
            self.help_area("chip", bx, y, bw, h);
            if self.hit(bx, y, bw, h) && self.press && self.act == 0 && self.menu.is_none() {
                self.chip_drag = t as i32;
                self.chip_x0 = self.mx;
                self.chip_moved = false;
                self.act = 1130;
                self.vt1 = 0;
                self.vt2 = 0;
                self.press = false;
            }
        }
        // where the dragged chip would land
        let mut shown = order;
        if self.chip_drag >= 0 {
            if (self.mx - self.chip_x0).abs() > 4.0 {
                self.chip_moved = true;
            }
            let t = self.chip_drag as u8;
            if self.chip_moved {
                let slot = (((self.mx - x) / cw).floor() as i32).clamp(0, n as i32 - 1) as usize;
                let mut o: Vec<u8> = order.iter().copied().filter(|&v| v != t).collect();
                o.insert(slot, t);
                shown = [o[0], o[1], o[2], o[3]];
            }
            if !self.down {
                if self.chip_moved {
                    if shown != order {
                        self.set_order(shown);
                    }
                } else if self.shift && t < 3 {
                    let solo = self.env.params.solo.load(Ordering::Relaxed);
                    self.env.params.solo.store((solo ^ (1 << t)) & 7, Ordering::Relaxed);
                } else if let Some(k) = on_of(t) {
                    let on = self.sget(k) > 0.5;
                    self.click_set(k, if on { 0.0 } else { 1.0 });
                }
                self.chip_drag = -1;
                self.chip_moved = false;
            }
        }
        self.cv.set_font(1);
        let solo = self.env.params.solo.load(Ordering::Relaxed);
        for (i, &t) in shown.iter().enumerate() {
            let (bx, bw) = geom(i);
            let on = on_of(t).map(|k| self.sget(k) > 0.5).unwrap_or(false);
            let lifted = self.chip_drag == t as i32 && self.chip_moved;
            let soloed = t < 3 && solo & (1 << t) != 0;
            let fade = if t < 3 { self.env.shared.activity[t as usize].load(Ordering::Relaxed) } else { 1.0 };
            let name = if t == GTE {
                "GTE"
            } else if self.shift {
                "SOLO"
            } else if cols[t as usize] == NONE {
                "--"
            } else {
                MEMBER_SHORT[cols[t as usize] as usize]
            };
            let on = on || soloed;
            self.setc(lifted || soloed);
            if on {
                self.cv.fill(bx, y, bw, h);
                self.cv.setbg();
            } else {
                self.cv.boxr(bx, y, bw, h);
            }
            self.cv.textc(bx, y + ((h - 8.0) * 0.5).floor(), bw, name);
            // still fading in or out: a bar at the fade's level
            if fade > 0.01 && fade < 0.99 {
                self.cv.fill(bx + 2.0, y + h - 3.0, ((bw - 4.0) * fade).floor().max(1.0), 1.0);
            }
            self.setc(false);
        }
    }

    /// The ROUTING label (header), left of the chips.
    fn routing_label(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.textc(x, y + ((h - 8.0) * 0.5).floor(), w, "ROUTING");
        self.help_area("routing", x, y, w, h);
    }

    /// I>O (the output level against the input level, 0.3 s) as one line of text at the foot of the goniometer.
    fn io_readout(&mut self, x: f32, y: f32, w: f32) {
        let io = self.env.shared.io_db.load(Ordering::Relaxed);
        if io.is_finite() {
            self.io_disp += (io - self.io_disp) * 0.25;
        }
        let io = self.io_disp;
        self.setc(false);
        self.cv.set_font(1);
        let s = if io <= -79.95 { "-INF".to_string() } else { format!("{:+.1}dB", if io.abs() < 0.05 { 0.0 } else { io }) };
        self.cv.text(x + 3.0, y, "I>O");
        self.cv.textr_n(x, y, w - 3.0, &s);
        self.help_area("in_out", x, y - 2.0, w, 12.0);
    }

    /// The header's GATE button: the label opens / closes the GATE page, the square switches the gate (lit = on).
    fn gate_button(&mut self, x: f32, y: f32, w: f32, h: f32, page: bool) {
        let on = self.sget(S_GATE_ON) > 0.5;
        let sq = (x + 6.0, y + 5.0, 8.0);
        let on_sq = self.hit(sq.0 - 3.0, sq.1 - 3.0, sq.2 + 6.0, sq.2 + 6.0);
        self.sq_tog(S_GATE_ON, sq.0, sq.1, sq.2);
        if self.hbtn(x, y, w, h, "  GATE", page as u8) {
            self.env.params.hub_tab.store(if page { 0 } else { PAGE_GATE }, Ordering::Relaxed);
        }
        if on_sq {
            self.help_area("gate_sq", x, y, 18.0, h);
        } else {
            self.help_area("GATE", x, y, w, h);
        }
        let hot = page || self.hit(x, y, w, h);
        self.sqind(sq.0, sq.1, sq.2, on, hot, !on);
        // reducing: the gate is taking more than 1 dB off a wet that is there (the scope's newest bucket: the wet before the
        // gate against after it); the square holds the accent for as long as it does, so the gate's timing reads directly
        let ring = &self.env.shared.scope;
        let head = ring.head();
        let (post, pre) = if head > 0 { ring.get(head - 1) } else { (0.0, 0.0) };
        let reducing = on && pre > 1e-3 && post < pre * 0.89;
        if reducing {
            self.setc(true);
            self.cv.fill(sq.0, sq.1, sq.2, sq.2);
            self.setc(false);
        }
    }

    // ------------------------------------------------------------------ pages
    /// The GATE page (a mini SatGate on the wet; spec 23.2, pass 7 layout): GATE ON / CUE and the IN | K | G | OUT meters
    /// down the left, the switches, source and EXT SC over the scope (drag up / down = THRESHOLD), the scope's five display
    /// sliders, then two rows of seven cells on one grid: THRESHOLD, the key filter view, (the operation switch, to come),
    /// REDUCTION, HYSTERESIS | RMS SIZE, KEY HPF / LPF, ATTACK, HOLD, RELEASE | ARP's RATE, DUTY, SMOOTH where they belong
    /// (blank cells dim), and MIX / GAIN last.
    fn gate_page(&mut self, bd: f32) {
        let d = self.env.dsp;
        let src = d.gate_src;
        let on = d.gate_on;
        let (midi, arp) = (src == SRC_MIDI, src == SRC_ARP);
        let key = !midi && !arp;
        let ext = src == satverb_dsp::chain::SRC_EXT;
        let (x, w) = (COL_X[0], COL_X[2] + MOD_W - COL_X[0]);
        let cw = ((w - 6.0 * 8.0) / 7.0).floor();
        let gx = |i: usize| x + (cw + 8.0) * i as f32;
        let gw = |i: usize| if i == 6 { x + w - gx(6) } else { cw };
        let vx = gx(1);
        let vw = x + w - vx;
        // ---------- top row: GATE ON | GATE / DUCK, SOURCE, NOTE, CH, EXT SC + its level
        self.set_dk(bd);
        if self.hbtn(x, TAG_Y, cw, 20.0, "GATE ON", on as u8) {
            self.click_set(S_GATE_ON, if on { 0.0 } else { 1.0 });
        }
        self.dim_if(!on, bd);
        let duck = (d.gate_mode == GATE_DUCK) as usize;
        if let Some(i) = self.seg(vx, TAG_Y, 104.0, 20.0, &GATE_MODES, duck) {
            self.click_set(S_GATE_MODE, i as f32);
            self.press = false;
        }
        self.drop(S_GATE_SRC, vx + 108.0, TAG_Y, 120.0, 20.0, "SOURCE", &GATE_SOURCES, false);
        // ARP RETRIG: a note (past NOTE / CH) restarts the cycle; NOTE / CH then filter it as they do for MIDI
        let retrig = d.gate_arp_retrig;
        let note_on = midi || (arp && retrig);
        self.dim_if(!on || !note_on, bd);
        self.wheel_int(S_NOTE, vx + 232.0, TAG_Y, 92.0, 20.0);
        self.cell1(S_NOTE, vx + 232.0, TAG_Y, 92.0, 20.0, "NOTE");
        // CH is RESONATOR TRACK MIDI's channel too (spec 23.2a): lit while either listens
        let track_midi = valid_slots(d.slots).contains(&M_RSO) && d.textures[RESONATOR as usize].reso.track == satverb_dsp::resonator::TRACK_MIDI;
        self.dim_if(!((on && note_on) || track_midi), bd);
        self.rclick_list(S_CH, vx + 328.0, TAG_Y, 84.0, 20.0, Some(&MIDI_CHANNELS));
        self.wheel_int(S_CH, vx + 328.0, TAG_Y, 84.0, 20.0);
        self.cell1(S_CH, vx + 328.0, TAG_Y, 84.0, 20.0, "CH");
        self.dim_if(!on || !arp, bd);
        if self.hbtn(vx + 416.0, TAG_Y, 58.0, 20.0, "RETRIG", retrig as u8) && arp && on {
            self.click_set(S_ARP_RETRIG, if retrig { 0.0 } else { 1.0 });
        }
        self.help_slot(S_ARP_RETRIG, vx + 416.0, TAG_Y, 58.0, 20.0);
        // the monitor: the MIDI notes arriving (MIDI source, or ARP RETRIG), else the host's sidechain bus
        if note_on {
            self.dim_if(!on, bd);
            self.midi_monitor(vx + 478.0, TAG_Y, x + w - (vx + 478.0), 20.0);
        } else {
            self.dim_if(!on || !ext, bd);
            self.ext_sc(vx + 478.0, TAG_Y, x + w - (vx + 478.0), 20.0);
        }
        // ---------- left column: CUE over the four meters
        self.dim_if(!on || !key, bd);
        let cue = self.sget(S_GATE_CUE) > 0.5;
        if self.hbtn(x, DISP_Y, cw, 18.0, "CUE", if cue && key { 2 } else { 0 }) && key && on {
            self.click_set(S_GATE_CUE, if cue { 0.0 } else { 1.0 });
        }
        self.help_slot(S_GATE_CUE, x, DISP_Y, cw, 18.0);
        let sh = R4 - 8.0 - 17.0 - 2.0 - DISP_Y;
        self.set_dk(bd);
        self.gate_meters(x, DISP_Y + 22.0, cw, R4 - 8.0 - (DISP_Y + 22.0), on, key);
        // ---------- the scope and its five sliders; in the ENVELOPE operation the scope is a dim underlay under the drawing
        let envop = d.gate_op == satverb_dsp::chain::OP_ENV;
        self.dim_if(!on, bd);
        if envop {
            self.set_dk(bd * if on { 0.4 } else { 0.14 });
            self.scope_ro = true;
        }
        self.draw_scope(vx, DISP_Y, vw, sh);
        self.scope_ro = false;
        self.dim_if(!on, bd);
        if envop {
            self.env_edit(vx, DISP_Y, vw, sh);
            self.help_area("env_edit", vx, DISP_Y + 24.0, vw, sh - 24.0);
        } else {
            self.help_area("scope", vx, DISP_Y, vw, sh);
        }
        self.scope_row(vx, DISP_Y + sh + 2.0, vw);
        // ---------- row A
        self.dim_if(!on || !key, bd);
        self.cell(S_THRESH, gx(0), R4, cw, CH, "THRESHOLD");
        self.key_viz(gx(1), R4, cw, CH);
        self.dim_if(!on, bd);
        self.op_switch(gx(2), R4, cw, CH, envop);
        self.cell(S_RANGE, gx(3), R4, cw, CH, "REDUCTION");
        self.dim_if(!on || !key, bd);
        self.cell(S_HYST, gx(4), R4, cw, CH, "HYSTERESIS");
        // ---------- row B
        self.cell(S_RMS, gx(0), STRIP_Y, cw, STRIP_H, "RMS SIZE");
        let hh = (STRIP_H * 0.5).floor();
        self.cell1(S_SC_HP, gx(1), STRIP_Y, cw, hh + 1.0, "KEY HPF");
        self.cell1(S_SC_LP, gx(1), STRIP_Y + hh, cw, STRIP_H - hh, "KEY LPF");
        if envop {
            // SHAPE + the drawing's thumbnail; ENV MODE, RATE (the loops' clock, and ARP's), LENGTH / DELAY, SMOOTH / DUTY
            self.dim_if(!on, bd);
            self.env_shape_cell(gx(5), R4, cw, CH);
            self.env_preview(gx(6), R4, gw(6), CH);
            let looped = d.env_mode >= satverb_dsp::chain::ENV_LOOP;
            self.env_mode_cell(gx(2), STRIP_Y, cw, STRIP_H);
            self.dim_if(!on || (!looped && !arp), bd);
            self.sync_cell(S_ARP_SYNC, S_ARP_HZ, S_ARP_DIV, gx(3), STRIP_Y, cw, STRIP_H, "RATE");
            self.dim_if(!on || looped, bd);
            self.len_cell(gx(4), STRIP_Y, cw, hh + 1.0);
            self.dim_if(!on, bd);
            self.cell1(S_ENV_OFFSET, gx(4), STRIP_Y + hh, cw, STRIP_H - hh, "DELAY");
            self.cell1(S_SMOOTH, gx(5), STRIP_Y, cw, hh + 1.0, "SMOOTH");
            self.cell1(S_DUTY, gx(5), STRIP_Y + hh, cw, STRIP_H - hh, "DUTY");
        } else {
            self.dim_if(!on || arp, bd);
            self.cell(S_ATTACK, gx(2), STRIP_Y, cw, STRIP_H, "ATTACK");
            self.cell(S_HOLD, gx(3), STRIP_Y, cw, STRIP_H, "HOLD");
            self.cell(S_RELEASE, gx(4), STRIP_Y, cw, STRIP_H, "RELEASE");
            // ARP's square: RATE, DUTY, SMOOTH sit in the cells the envelope page takes; blank dim cells otherwise
            if arp {
                self.dim_if(!on, bd);
                self.sync_cell(S_ARP_SYNC, S_ARP_HZ, S_ARP_DIV, gx(5), R4, cw, CH, "RATE");
                self.cell(S_DUTY, gx(6), R4, gw(6), CH, "DUTY");
                self.cell(S_SMOOTH, gx(5), STRIP_Y, cw, STRIP_H, "SMOOTH");
            } else {
                self.blank(gx(5), R4, cw, CH, bd);
                self.blank(gx(6), R4, gw(6), CH, bd);
                self.blank(gx(5), STRIP_Y, cw, STRIP_H, bd);
            }
        }
        self.dim_if(!on, bd);
        self.mix_out(S_GATE_MIX, S_GATE_GAIN, gx(6), STRIP_Y, gw(6), "GAIN");
        self.set_dk(bd);
    }

    /// LENGTH (SatGate's LEN): in SYNC the label is a button that switches the length between the division and ms (LEN / MS);
    /// in FREE it is ms.
    fn len_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let sync = d.gate_arp_sync;
        let in_ms = d.env_len_in_ms;
        let lw = 26.0;
        if sync {
            let hv = self.hit(x, y, lw, h) && self.menu.is_none();
            if hv && self.press && self.act == 0 {
                self.click_set(S_ENV_LEN_MS, if in_ms { 0.0 } else { 1.0 });
                self.press = false;
            }
        }
        if !sync || in_ms {
            self.cell1(S_ENV_LEN, x, y, w, h, "");
        } else {
            self.choice_row(S_ENV_LEN_DIV, x, y, w, h, "", &DIV_NAMES);
        }
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        if sync {
            let hv = self.hit(x, y, lw, h) && self.menu.is_none();
            self.setc(false);
            if hv {
                self.cv.fill(x, y, lw, h);
                self.cv.setbg();
            } else {
                self.cv.boxr(x, y, lw, h);
            }
            self.cv.textc(x, ty, lw, if in_ms { "MS" } else { "LEN" });
            self.setc(false);
            self.help_slot(S_ENV_LEN_MS, x, y, lw, h);
        } else {
            self.setc(false);
            self.cv.text(x + 3.0, ty, "LEN");
        }
    }

    /// ENV MODE as the two-row choice: the top row lists, the bottom row is a drag slider.
    fn env_mode_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let names: Vec<String> = satverb_dsp::params::ENV_MODES.iter().map(|s| s.to_string()).collect();
        let cur = ((self.sget(S_ENV_MODE) + 0.5).floor().max(0.0) as usize).min(names.len() - 1);
        let shown = names[cur].clone();
        self.help_slot(S_ENV_MODE, x, y, w, h);
        let mn = self.meta[S_ENV_MODE].min;
        if let Some(i) = self.combo2(1181, MenuKind::Param(S_ENV_MODE), "env_mode_cell", x, y, w, h, "ENV MODE", &shown, names, cur) {
            self.click_set(S_ENV_MODE, i as f32 + mn);
        }
    }

    /// GATE | ENVELOPE: the gate page's operation, two stacked buttons in one cell (the lit one is the current).
    fn op_switch(&mut self, x: f32, y: f32, w: f32, h: f32, envop: bool) {
        let hh = (h * 0.5).floor();
        self.help_slot(S_GATE_OP, x, y, w, h);
        for (i, lbl) in satverb_dsp::params::GATE_OPS.iter().enumerate() {
            let (by, bh) = (y + hh * i as f32, if i == 0 { hh + 1.0 } else { h - hh });
            let lit = (envop as usize == i) as u8;
            let hv = self.hit(x, by, w, bh) && self.menu.is_none();
            if lit > 0 || hv {
                self.setc(false);
                self.cv.fill(x, by, w, bh);
                self.cv.setbg();
            } else {
                self.setc(false);
                self.cv.boxr(x, by, w, bh);
            }
            self.cv.set_font(1);
            self.cv.textc(x, by + ((bh - 8.0) * 0.5).floor(), w, lbl);
            self.setc(false);
            if hv && self.press && self.act == 0 && lit == 0 {
                self.click_set(S_GATE_OP, i as f32);
                self.press = false;
            }
        }
    }

    /// A blank cell of the grid: a dim outline, nothing to set.
    fn blank(&mut self, x: f32, y: f32, w: f32, h: f32, bd: f32) {
        self.set_dk(bd);
        self.blank_cell(x, y, w, h);
    }

    /// The MIDI monitor (SOURCE MIDI): the last note event as it arrives, "ON C3 v100 ch1" / "OFF C3", flashing for a moment on each
    /// one; dim when the NOTE / CH filters would turn it away. It doubles as a check that the host sends MIDI at all.
    fn midi_monitor(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let seq = sh.midi_seq.load(Ordering::Relaxed);
        if seq != self.midi_seen {
            self.midi_seen = seq;
            self.midi_t = self.now;
        }
        let v = sh.midi_last.load(Ordering::Relaxed);
        let heard = seq > 0;
        let (on, ch, note) = (v & (1 << 30) != 0, ((v >> 24) & 31) as u8, ((v >> 8) & 127) as i32);
        let d = self.env.dsp;
        let passes = (d.gate_channel == 0 || d.gate_channel == ch) && (d.gate_note < 0 || d.gate_note == note);
        // three fields: a static MIDI tag that flashes while a note is down (or for a moment after), the note, the channel
        let flash = heard && passes;
        let w0 = 44.0f32.min(w * 0.3);
        let w1 = ((w - w0) * 0.55).floor();
        let w2 = w - w0 - w1;
        self.setc(false);
        if flash {
            self.cv.fill(x, y, w0, h);
            self.cv.setbg();
        } else {
            self.cv.boxr(x, y, w0, h);
        }
        self.cv.set_font(1);
        let ty = y + ((h - 8.0) * 0.5).floor();
        self.cv.text(x + 4.0, ty, "MIDI");
        self.setc(false);
        self.cv.boxr(x + w0, y, w1, h);
        self.cv.boxr(x + w0 + w1, y, w2, h);
        if heard {
            let keep = self.dk;
            if !passes {
                self.set_dk(keep * 0.5);
            }
            self.cv.text(x + w0 + 4.0, ty, &note_name(note));
            self.cv.text(x + w0 + w1 + 4.0, ty, &format!("CH{}", ch));
            self.set_dk(keep);
        }
        self.setc(false);
        self.help_area("midi_mon", x, y, w, h);
    }

    /// EXT SC: the label (NO SC while the host sends no sidechain) and the bus level, left and right, in segments.
    fn ext_sc(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let sh = self.env.shared;
        let sc = sh.sc_present.load(Ordering::Relaxed);
        for c in 0..2 {
            let p = sh.scpk[c].swap(0.0, Ordering::Relaxed);
            self.scv[c] = p.max(self.scv[c] * 0.85);
        }
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 4.0, y + ((h - 8.0) * 0.5).floor(), if sc { "EXT SC" } else { "NO SC" });
        let bx = x + 52.0;
        let bw = x + w - 4.0 - bx;
        for c in 0..2 {
            let by = y + 4.0 + c as f32 * 7.0;
            let n = (bw * self.lvf(self.scv[c])).floor();
            let mut sx = 0.0;
            while sx < n {
                let seg = 2.0f32.min(n - sx);
                // over 0 dBFS: the last segment of the bar in the accent
                self.setc(self.scv[c] >= 1.0 && sx + seg >= n - 1.0);
                self.cv.fill(bx + sx, by, seg, 5.0);
                sx += 3.0;
            }
        }
        self.setc(false);
        self.help_area("sc", x, y, w, h);
    }

    /// The four gate meters side by side (each a 14-unit lamp over a bar): IN into the gate, K the key after its filters (the
    /// threshold and the close level marked), G the gain taken off (hanging from the top), OUT after the gate. Click a bar
    /// to cycle the range. K / G are dim while the gate is off or the source has no level.
    fn gate_meters(&mut self, x: f32, y: f32, w: f32, h: f32, on: bool, key: bool) {
        let bd = self.dk;
        let d = self.env.dsp;
        let mw = ((w - 9.0) / 4.0).floor();
        let lamp = 14.0;
        let (by, bh) = (y + lamp + 2.0, h - lamp - 2.0);
        // IN: the peak into the gate, as the I meter (hatched), over = the lamp
        let p = self.env.shared.gate_in.swap(0.0, Ordering::Relaxed);
        if p >= 1.0 {
            self.gclip_t = self.now;
        }
        self.gin = p.max(self.gin * 0.85);
        let env = self.mval(1).clamp(0.0, 1.0);
        let open = on && env > 0.5;
        let range = if d.gate_range_db <= -89.0 { 0.0 } else { 10f32.powf(d.gate_range_db.min(0.0) as f32 / 20.0) };
        let gg = if d.gate_mode == GATE_DUCK { 1.0 - (1.0 - range) * env } else { range + (1.0 - range) * env };
        for k in 0..4 {
            let mx = x + (mw + 3.0) * k as f32;
            let live = k == 0 || k == 3 || on;
            self.set_dk(if live { bd } else { bd * 0.35 });
            // right-click = the range (as the I | O meters); IN and K are THRESHOLD's big handle (SatGate's)
            if self.hit(mx, by, mw, bh) && self.rpress && self.act == 0 && self.menu.is_none() {
                self.vu_ri = (self.vu_ri + 1) % VU_RANGES.len();
                self.rpress = false;
            }
            if (k == 0 || k == 1) && key && on {
                self.thresh_drag(mx, by, mw, bh);
            }
            self.setc(false);
            self.cv.boxr(mx, by, mw, bh);
            let base = by + bh - 1.0;
            match k {
                0 => {
                    let fh = ((bh - 2.0) * self.lvf(self.gin)).floor();
                    let mut ry = by + bh - 2.0;
                    while ry >= base - fh {
                        self.cv.fill(mx + 1.0, ry, mw - 2.0, 1.0);
                        ry -= 2.0;
                    }
                }
                1 => {
                    let t = if key { self.lvf(self.mval(2)) } else if open { 1.0 } else { 0.0 };
                    let fh = ((bh - 2.0) * t).floor();
                    if on && fh > 0.0 {
                        self.cv.fill(mx + 1.0, base - fh, mw - 2.0, fh);
                    }
                }
                2 => {
                    let t = if on { 1.0 - self.lvf(gg.clamp(1e-7, 1.0)) } else { 0.0 };
                    let fh = ((bh - 2.0) * t).floor();
                    if fh > 0.0 {
                        self.cv.fill(mx + 1.0, by + 1.0, mw - 2.0, fh);
                    }
                }
                _ => {
                    let fh = ((bh - 2.0) * self.lvf(self.mval(3))).floor();
                    if fh > 0.0 {
                        self.cv.fill(mx + 1.0, base - fh, mw - 2.0, fh);
                    }
                }
            }
            // the threshold (accent) and the close level (dim) across IN and K
            if (k == 0 || k == 1) && key && on {
                let thr = 10f32.powf(d.gate_thresh_db as f32 / 20.0);
                let cls = 10f32.powf((d.gate_thresh_db - d.gate_hyst_db) as f32 / 20.0);
                let ty = |s: &Self, v: f32| by + bh - 2.0 - ((bh - 3.0) * s.lvf(v)).floor();
                let keep = self.dk;
                if d.gate_hyst_db > 0.05 {
                    self.set_dk(keep * 0.5);
                    self.setc(true);
                    let yy = ty(self, cls);
                    self.cv.fill(mx + 1.0, yy, mw - 2.0, 1.0);
                    self.set_dk(keep);
                }
                self.setc(true);
                let yy = ty(self, thr);
                self.cv.fill(mx - 1.0, yy, mw + 2.0, 1.0);
                self.setc(false);
            }
            let (lbl, lit, accent) = match k {
                0 => ("I", self.now - self.gclip_t < 1.0, true),
                1 => ("K", open, false),
                2 => ("G", false, false),
                _ => ("O", self.env.shared.opk[0].load(Ordering::Relaxed).max(self.env.shared.opk[1].load(Ordering::Relaxed)) > 1.0, true),
            };
            self.lamp(mx, y, mw, lamp, lbl, lit, accent);
            self.help_area(["gm_in", "gm_key", "gm_gate", "gm_out"][k], mx, y, mw, h);
        }
        self.set_dk(bd);
        self.setc(false);
    }

    /// The IN / K gate meters as THRESHOLD's big handle (SatGate's): press anywhere on the bars and the threshold jumps to the
    /// pointer, drag up / down moves it (shift = fine, from where the drag is), double-click resets it.
    fn thresh_drag(&mut self, x: f32, by: f32, w: f32, bh: f32) {
        const ACT: i32 = 1220;
        let rng = VU_RANGES[self.vu_ri].0;
        let (lo, hi) = (self.meta[S_THRESH].min, self.meta[S_THRESH].max);
        let db_at = |my: f32| (((by + bh - 2.0 - my) / (bh - 3.0)).clamp(0.0, 1.0) * rng - rng).clamp(lo, hi);
        if self.hit(x, by, w, bh) && self.press && self.act == 0 && self.menu.is_none() {
            self.press = false;
            if self.dbl(ACT) {
                let df = self.meta[S_THRESH].def;
                self.click_set(S_THRESH, df);
                return;
            }
            self.act = ACT;
            self.vt1 = S_THRESH;
            self.vt2 = 0;
            if !self.shift {
                let v = db_at(self.my);
                self.setv(S_THRESH, v);
            }
        }
        if self.act == ACT && self.down {
            let v = if self.shift {
                // fine: 0.05 dB per unit from the current value
                (self.sget(S_THRESH) + (self.s.thr_my - self.my) * 0.05).clamp(lo, hi)
            } else {
                db_at(self.my)
            };
            if (v - self.sget(S_THRESH)).abs() > 1e-4 {
                self.setv(S_THRESH, v);
            }
        }
        self.s.thr_my = self.my;
    }

    /// The key filters as a view: the response of KEY HPF + KEY LPF over a log frequency axis (20 Hz .. 20 kHz, 24 dB tall)
    /// with a dot on each cutoff. Drag a dot sideways (the nearer one to the pointer) = that cutoff; the ends are OFF.
    fn key_viz(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (hp, lp) = (self.sget(S_SC_HP), self.sget(S_SC_LP));
        let ln_span = (20000.0f32 / 20.0).ln();
        let (ix, iw) = (x + 3.0, w - 6.0);
        let fx = |f: f32| ix + iw * ((f.max(20.0) / 20.0).ln() / ln_span).clamp(0.0, 1.0);
        let (top, bot) = (y + 5.0, y + h - 5.0);
        // response at f, dB (2nd order Butterworth each: the key's filters)
        let resp = |f: f32| -> f32 {
            let mut p = 1.0f32;
            if hp > 20.5 {
                let r = (f / hp).powi(4);
                p *= r / (1.0 + r);
            }
            if lp < 19900.0 {
                let r = (f / lp).powi(4);
                p *= 1.0 / (1.0 + r);
            }
            10.0 * p.max(1e-12).log10()
        };
        let ty = |db: f32| bot - (bot - top) * ((db + 24.0) / 24.0).clamp(0.0, 1.0);
        self.help_area("key_viz", x, y, w, h);
        // press: the nearer dot takes the drag
        if self.hit(x, y, w, h) && self.press && self.act == 0 && self.menu.is_none() {
            let which = if (self.mx - fx(hp)).abs() <= (self.mx - fx(lp)).abs() { S_SC_HP } else { S_SC_LP };

            // double-click on a dot resets that cutoff (as its cell, and as SatVerb's band graphs)

            if self.dbl(which as i32) {

                let df = self.meta[which].def;

                self.click_set(which, df);

            } else {

                self.act = 1146;

                self.vt1 = which;

                self.vt2 = 0;

            }

            self.press = false;
        }
        let dragging = self.act == 1146;
        if dragging && self.down {
            let f = 20.0 * (((self.mx - ix) / iw).clamp(0.0, 1.0) * ln_span).exp();
            let f = if self.vt1 == S_SC_HP {
                if f < 24.0 { 20.0 } else { f.min(lp * 0.95).max(20.0) }
            } else if f > 18500.0 {
                20000.0
            } else {
                f.max(hp * 1.05).min(20000.0)
            };
            let n = self.vt1;
            self.setv(n, f);
        }
        let (hp, lp) = (self.sget(S_SC_HP), self.sget(S_SC_LP));
        let _ = (hp, lp);
        self.setc(dragging);
        self.cv.boxr(x, y, w, h);
        // the key's spectrum behind the curve (accent bars, dim), on the same log axis
        {
            let sh = self.env.shared;
            sh.key_vis_ms.store(sh.now_ms(), Ordering::Relaxed);
            let sr = sh.sample_rate.load(Ordering::Relaxed).max(8000.0);
            let ring = sh.key_tap.clone();
            let now = self.now;
            let sp = &mut self.s.spec_key;
            sp.speed = satcomp_ui::spectrum::SPEED_MED;
            sp.update(now, ring.w.load(Ordering::Acquire), |k| ring.get(k));
            let cols = sp.columns(iw as usize, sr);
            let keep = self.dk;
            self.set_dk(keep * 0.55);
            self.setc(true);
            for (i, &db) in cols.iter().enumerate() {
                let hh = (((db + 100.0) / 95.0).clamp(0.0, 1.0) * (h - 4.0)).floor();
                if hh > 0.0 {
                    self.cv.plot(ix + i as f32, y + h - 2.0 - hh, 1.0, hh);
                }
            }
            self.set_dk(keep);
        }
        // the curve: one column per pixel, joined to its neighbour
        self.setc(false);
        let mut prev: Option<f32> = None;
        for c in 0..iw as i32 {
            let f = 20.0 * ((c as f32 / iw) * ln_span).exp();
            let yy = ty(resp(f)).round();
            let p = prev.unwrap_or(yy);
            let (lo, hi) = (yy.min(p), yy.max(p));
            self.cv.plot(ix + c as f32, lo, 1.0, hi - lo + 1.0);
            prev = Some(yy);
        }
        // the dots on the -3 dB points (OFF = the end of the axis)
        let (hp, lp) = (self.sget(S_SC_HP), self.sget(S_SC_LP));
        for (n, f) in [(S_SC_HP, hp), (S_SC_LP, lp)] {
            let hot = dragging && self.vt1 == n;
            self.setc(hot);
            let dx = fx(f).round();
            let dy = ty(resp(f.clamp(20.0, 20000.0))).round();
            self.cv.fill(dx - 2.0, dy - 2.0, 5.0, 5.0);
        }
        self.setc(false);
    }

    /// The slot columns' members and the ROUTING as route tokens.
    fn columns(&self) -> ([u8; 3], [u8; 4]) {
        (self.cols(), order4(self.env.dsp.gate_pos))
    }

    /// `about`: the About page covers the three columns (drawn by the caller); the meters and the output column stay.
    fn main_page(&mut self, byp: bool, editing: bool, about: bool) {
        let bd = if byp { 0.5 } else { 1.0 };
        let d = self.env.dsp;
        let page = self.env.params.hub_tab.load(Ordering::Relaxed).clamp(0, PAGE_GATE) == PAGE_GATE;
        let (cols, order) = self.columns();
        let modules_shown = (!page || editing) && !about;
        if about {
        } else if modules_shown {
            for (i, &m) in cols.iter().enumerate() {
                self.module_col(i, m, COL_X[i], bd, editing && i >= 1, order);
            }
        } else {
            self.gate_page(bd);
        }
        // ---------- meters: MUTE over I | O (faders for IN / OUT GAIN), MIX | IN | OUT as three squares under them
        self.set_dk(bd);
        let muted = self.sget(S_MUTE) > 0.5;
        if self.hbtn(COL_MTR, TAG_Y, 42.0, 20.0, "MUTE", if muted { 2 } else { 0 }) {
            self.click_set(S_MUTE, if muted { 0.0 } else { 1.0 });
        }
        let my = TAG_Y + 26.0;
        let mh = R4 + CH - my;
        self.in_meter(COL_MTR, my, 20.0, mh);
        self.out_meter(COL_MTR + 22.0, my, 20.0, mh);
        let sq = STRIP_H;
        // the output MIX gets the output-stage fill too: its width is the share
        self.cell_mix(S_MIX, COL_MTR, STRIP_Y, sq, STRIP_H, "MIX");

        // ---------- OUTPUT: [#][GATE], correlation + goniometer, FREEZE + MODE, FREE | SYNC RATE, FILTER / DECAY, OUT GAIN
        self.route_num(GTE, COL_OUT, TAG_Y, order);
        self.gate_button(COL_OUT + 23.0, TAG_Y, OUT_W - 23.0, 20.0, page && !editing);
        self.corr_gonio(COL_OUT, DISP_Y, OUT_W, DISP_H);
        self.io_readout(COL_OUT, DISP_Y + DISP_H - 11.0, OUT_W);
        if self.frz_page {
            self.freeze_cell(COL_OUT, R1, OUT_W, CH);
            self.dim_if(d.frz_mode == FRZ_TAIL, bd);
            self.sync_cell(S_FRZ_SYNC, S_FRZ_MS, S_FRZ_DIV, COL_OUT, R2, OUT_W, CH, "RATE");
            self.set_dk(bd);
            self.cell2(S_FRZ_FILTER, S_FRZ_DECAY, COL_OUT, R3, OUT_W, CH, "FILTER", "DECAY");
        } else {
            self.freeze_main(COL_OUT, R1, OUT_W, CH);
            self.set_dk(bd);
            self.filter_cell(COL_OUT, R2, OUT_W, CH);
            self.cell(S_MONO_SUB, COL_OUT, R3, OUT_W, CH, "MONO SUB");
        }
        self.set_dk(bd);
        self.in_comp(COL_OUT, R4, OUT_W, CH);
        self.setc(false);
        self.cv.fill(COL_MTR, STRIP_Y - 7.0, COL_OUT + OUT_W - COL_MTR, 1.0);
        let ox = COL_MTR + sq + 8.0;
        self.cell_o(S_OUT_GAIN, ox, STRIP_Y, COL_OUT + OUT_W - ox, STRIP_H, "OUT GAIN");
        self.route_drop(order, modules_shown);
    }

    /// FILTER: the mode on top (click cycles MIX / WET / SIDE, hold-drag up / down steps), HP | LP side by side under it.
    fn filter_cell(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let hh = (h * 0.5).floor();
        let names = satverb_dsp::chain::FLT_NAMES;
        let n = S_FLT_MODE;
        let last = names.len() as i32 - 1;
        let cur = ((self.sget(n) + 0.5).floor() as i32).clamp(0, last);
        self.help_slot(n, x, y, w, hh);
        let hv = self.hit(x, y, w, hh) && self.menu.is_none();
        if hv && self.press && self.act == 0 {
            self.mpick = Some((n, self.my, cur, false));
            self.press = false;
        }
        let mut held = false;
        if let Some((s, y0, c0, moved)) = self.mpick {
            if s == n {
                if self.down {
                    held = true;
                    let steps = ((y0 - self.my) / 12.0).trunc() as i32;
                    if moved || steps != 0 {
                        let nx = (c0 + steps).clamp(0, last);
                        if nx != cur {
                            self.click_set(n, nx as f32);
                        }
                        self.mpick = Some((s, y0, c0, true));
                    }
                } else {
                    self.mpick = None;
                    if !moved {
                        self.click_set(n, ((cur + 1) % (last + 1)) as f32);
                    }
                }
            }
        }
        if hv && self.wheel != 0 {
            self.click_set(n, (cur + if self.wheel > 0 { 1 } else { -1 }).clamp(0, last) as f32);
            self.wheel = 0;
        }
        let cur = ((self.sget(n) + 0.5).floor() as i32).clamp(0, last);
        self.setc(held);
        self.cv.boxr(x, y, w, hh + 1.0);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + ((hh - 8.0) * 0.5).floor() + 1.0, "FILTER");
        self.cv.textr(x, y + ((hh - 8.0) * 0.5).floor() + 1.0, w - 3.0, names[cur as usize]);
        self.setc(false);
        let hw = (w * 0.5).floor();
        self.cell1(S_OUT_HP, x, y + hh, hw + 1.0, h - hh, "HP");
        self.cell1(S_OUT_LP, x + hw, y + hh, w - hw, h - hh, "LP");
    }

    /// IN GAIN over COMP (row 4 of the output column). COMP's gain reduction runs as an accent bar from the right over its
    /// value bar (12 dB = the full width): its speed reads as it moves.
    fn in_comp(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.cell2(S_IN_GAIN, S_COMP, x, y, w, h, "IN dB", "COMP");
        let g = self.env.shared.comp_gr.swap(0.0, Ordering::Relaxed);
        let g = if g.is_finite() { g.max(0.0) } else { 0.0 };
        self.comp_gr = g.max(self.comp_gr * 0.85);
        if self.sget(S_COMP) <= 0.0 {
            self.comp_gr = 0.0;
        }
        let gw = ((self.comp_gr / 12.0).min(1.0) * (w - 4.0)).floor();
        if gw >= 1.0 {
            self.setc(true);
            self.cv.fill(x + w - 2.0 - gw, y + h - 7.0, gw, 2.0);
            self.setc(false);
        }
    }

    /// About page signal flow: IN > the three modules in their order > GATE > OUT. A stage lights while it is on. Dots move along
    /// the arrows: input level into the first stage, output level after it (so a tail keeps them going).
    fn draw_flow_at(&mut self, x: f32, y: f32, w: f32, h: f32, byp: bool) {
        let prev = self.dk;
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.cv.set_font(1);
        self.cv.text(x + 6.0, y + 5.0, "SIGNAL FLOW");
        let d = self.env.dsp;
        let cols = valid_slots(d.slots);
        let on = |m: u8| m != NONE && d.member_on(m);
        let name = |m: u8| match m {
            NONE => "--",
            M_DLY => DLY_MODES[(d.delay.mode as usize).min(3)],
            _ => MEMBER_NAMES[m as usize],
        };
        let mut names = vec!["IN"];
        let mut lit = vec![false];
        for &t in order4(d.gate_pos).iter() {
            if t == GTE {
                names.push("GATE");
                lit.push(d.gate_on);
            } else {
                names.push(name(cols[t as usize]));
                lit.push(on(cols[t as usize]));
            }
        }
        names.push("OUT");
        lit.push(false);
        let n = names.len();
        let bw: Vec<f32> = names.iter().map(|s| self.cv.text_w(s) + 10.0).collect();
        let gap = ((w - 24.0 - bw.iter().sum::<f32>()) / (n - 1) as f32).max(4.0);
        let (cy, bh) = (y + 50.0, 22.0);
        let mut bx = vec![0.0f32; n];
        let mut cx = x + 12.0;
        for i in 0..n {
            bx[i] = cx;
            cx += bw[i] + gap;
        }
        let lvf = |v: f32| ((8.6858896 * v.max(1e-7).ln() + 48.0) / 48.0).clamp(0.0, 1.0);
        let (li, lo) = (lvf(self.ivl.max(self.ivr)), lvf(self.ovl.max(self.ovr)));
        // dots travel along the arrows (SatDiff / SatEQ): their size follows the live level of that stretch
        let phase = ((self.now * 26.0) as f32) % 6.0;
        self.setc(false);
        for i in 0..n - 1 {
            let (g0, g1) = (bx[i] + bw[i], bx[i + 1]);
            self.cv.fill(g0, cy, g1 - g0 - 3.0, 1.0);
            self.cv.tri((g1 - 4.0, cy - 3.0), (g1 - 4.0, cy + 4.0), (g1, cy + 0.5));
            let lv = if i == 0 { li } else { lo };
            if !byp && lv > 0.03 {
                let s = (1.0 + lv * 2.99).floor();
                let mut px = g0 + phase;
                while px < g1 - 4.0 {
                    self.cv.fill((px - s * 0.5).floor(), (cy - s * 0.5).floor() + 0.5, s, s);
                    px += 6.0;
                }
            }
        }
        for i in 0..n {
            let (bxl, byt) = (bx[i], cy - bh * 0.5 + 0.5);
            self.setc(false);
            if lit[i] {
                self.cv.fill(bxl, byt, bw[i], bh);
                self.cv.setbg();
            } else {
                self.cv.setbg();
                self.cv.fill(bxl + 1.0, byt + 1.0, bw[i] - 2.0, bh - 2.0);
                self.setc(false);
                self.cv.boxr(bxl, byt, bw[i], bh);
            }
            self.cv.textc(bxl, byt + 7.0, bw[i], names[i]);
            self.setc(false);
        }
        self.set_dk(prev);
        self.cv.text(x + 6.0, y + h - 15.0, "ANY THREE OF SIXTEEN EFFECTS, EACH WITH ITS OWN SATURATOR");
        
    }

    // ------------------------------------------------------------------ main frame
    pub fn frame(&mut self) {
        self.meter_tick();
        let editing = self.app.editing();
        self.begin_frame_editing();
        if editing {
            self.logo_pend = -1.0;
            self.menu = None;
        }
        self.refresh_dsp();
        self.menu_frame();

        // drag update (single active widget). act 1..999 = a slot's slider (vertical drag; SatVerb has slots past 100); act >= 1000 = viewport drags
        if self.act != 0 && self.act < 1000 {
            let a = self.act as usize;
            if self.down {
                let t_new = (self.act_t + (self.last_my - self.my) * if self.shift { 0.0008 } else { 0.006 }).clamp(0.0, 1.0);
                self.act_t = t_new;
                self.commit(a, t_new);
            } else {
                self.end_touch(a);
                self.act = 0;
            }
        }
        if self.act >= 1000 && !self.down {
            let (v1, v2) = (self.vt1, self.vt2);
            if v1 > 0 {
                self.end_touch(v1);
            }
            if v2 > 0 {
                self.end_touch(v2);
            }
            self.act = 0;
        }
        self.last_my = self.my;

        let byp = self.sget(S_BYPASS) > 0.5;

        // ---------- header: logo, title, preset bar, GATE, UI scale, oversampling, BYPASS
        self.set_dk(1.0);
        self.logo(10.0, 6.0);
        self.setc(false);
        let ver = version_short();
        let tw = self.cv.header_title_w("SATVERB", &ver, 140.0);
        let over = self.hit(31.0, 6.0, tw + 6.0, 20.0);
        if over && self.press && self.act == 0 {
            let pal = self.pal;
            self.app.toggle_about(pal);
            self.press = false;
        }
        self.cv.header_title(34.0, 16.0, 20.0, "SATVERB", &ver, 140.0, over);
        self.help_area("logo", 10.0, 6.0, 20.0, 20.0);
        self.help_area("title", 31.0, 6.0, tw + 6.0, 20.0);
        // oversampling at the end of the first column, the preset bar over the second, ROUTING over the third
        let os_x = COL_X[0] + MOD_W - 42.0;
        self.os_dropdown(os_x, HEAD_Y - 1.0, 42.0, 18.0);
        self.help_area("os", os_x, HEAD_Y - 1.0, 42.0, 18.0);
        self.preset_bar(COL_X[1], MOD_W, HEAD_Y - 1.0, 18.0);
        self.routing_label(COL_X[2], HEAD_Y - 1.0, 64.0, 18.0);
        self.router(COL_X[2] + 66.0, HEAD_Y - 1.0, MOD_W - 66.0, 18.0);
        let label = format!("{:.0}%", self.cur_scale() * 100.0);
        if self.hbtn(COL_MTR, HEAD_Y - 1.0, 42.0, 18.0, &label, 0) {
            let cur = SIZES.iter().position(|v| (v - self.cur_scale()).abs() < 0.13).unwrap_or(0);
            let items = SIZES.iter().map(|v| format!("{:.0}%", v * 100.0)).collect();
            self.open_menu(MenuKind::Size, COL_MTR, HEAD_Y + 17.0, items, cur);
        }
        self.help_area("ui_scale", COL_MTR, HEAD_Y - 1.0, 42.0, 18.0);
        self.setc(false);
        let half = (OUT_W * 0.5).floor();
        self.clear_btn(COL_OUT, HEAD_Y - 1.0, half + 1.0, 18.0);
        if self.hbtn(COL_OUT + half, HEAD_Y - 1.0, OUT_W - half, 18.0, "BYPASS", byp as u8) {
            self.click_set(S_BYPASS, if byp { 0.0 } else { 1.0 });
        }

        if self.app.about > 0 {
            // the page's tab row sits at TAG_Y (it draws 22 above its rect), under the header
            self.main_page(byp, editing, true);
            self.draw_about(Rect::new(COL_X[0], TAG_Y + 22.0, COL_X[2] + MOD_W - COL_X[0], STRIP_Y + STRIP_H - TAG_Y - 22.0), byp);
        } else {
            self.main_page(byp, editing, false);
        }
        self.set_dk(1.0);

        if !self.down {
            self.mpick = None;
        }
        self.resize_grip();
        self.help_area("ui_scale", W - 16.0, H - 16.0, 16.0, 16.0);
        // a right-click on the bare panel: the panel menu (RESET SCALE; more items in later releases)
        if self.bg_rpress() && self.menu.is_none() && !self.app.editing() {
            let (mx, my) = (self.mx, self.my);
            let items = vec![MItem { label: "RESET SCALE".into(), kind: 0, id: 0 }];
            self.menu = Some(Menu { kind: MenuKind::Panel, x: mx, y: my, items, checked: -1, scroll: 0 });
        }
        self.menu_draw();
        self.help_draw();
        self.poll_dialog();
        self.run_pending();
        if editing {
            self.unmask_in();
            let osk = self.app.osk_open();
            if osk {
                self.mask_in();
            }
            self.theme_picker(Rect::new(COL_X[1], DISP_Y, THEME_W, THEME_H));
            if osk {
                self.unmask_in();
                self.theme_osk(Rect::new(COL_X[1], DISP_Y, THEME_W, THEME_H));
            }
        }
    }
}

impl<'a> Gui<'a> {
    /// Replay the audio thread's animation buckets up to the constant-rate clock: call once per frame, before anything reads a value.
    fn meter_tick(&mut self) {
        let ring = self.env.shared.meter.clone();
        let dt = (self.now - self.meter_t).clamp(0.0, 0.25);
        self.meter_t = self.now;
        // audio-time counter for the pending writes (kit.rs `audio`: stands still while the host bypasses us)
        self.kit.audio = Some(ring.head());
        self.meter.update(ring.head(), dt, 1.0 / satcomp_dsp::ScopeRing::BUCKET_S, |i, c| ring.get(i)[c]);
        let r2 = self.env.shared.meter2.clone();
        self.meter2.update(r2.head(), dt, 1.0 / satcomp_dsp::ScopeRing::BUCKET_S, |i, c| r2.get(i)[c]);
    }

    /// Animation value `c` (see `Shared::meter`), continuous in audio time.
    fn mval(&self, c: usize) -> f32 {
        self.meter.value(c)
    }

}
