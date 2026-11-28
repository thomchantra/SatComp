//! Help overlay for SatFilt: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`; the copy is drafted in docs/internal/helpcopy/satfilt.md and common.md.
//! Scene cells report the edited scene's slot (scene B's slots map back to scene A's bubble). The shape group and the family
//! cells change their label with the family, so they report `mode:<family>` / `fam:<family>:<label>` instead of their slot.

use super::Gui;
use crate::gui::{H, W};
use crate::params::*;
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const AB: Help = h("A | B", "Selects which scene is edited. Each scene has its own filter, saturator, modulators and color effect; the EQ is shared. B is dimmed while the routing plays scene A alone.");
const COPY: Help = h("A>B", "Copies the edited scene over the other one.");
const INIT: Help = h("INIT", "Resets the edited scene to its defaults.");
const FAMILY: Help = h(
    "FAMILY",
    "Selects the filter family. The family decides which controls appear below.\n[CLASSIC]: [LADDER] (warm, Moog-style), [K35] (aggressive, MS-20 style), [SVF] (clean, versatile), [WARP] (bent, unstable).\n[SPREAD]: [DUAL] and [TRIPLE] run two or three filters side by side.\n[PHASE / DELAY]: [ALLPASS] (phaser-like), [COMB] (metallic, tuned delay), [TANK] (small reverb).\n[MODULATION]: [RINGMOD] and [FSHIFT] (inharmonic, metallic tones).\n[TEXTURE]: [CRUSH] (sample-rate and bit reduction), [FORMANT] (vowel sounds).",
);
const OS: Help = h(
    "OVERSAMPLING",
    "Sets the oversampling. Higher settings keep resonance and saturation cleaner in the top end, at a higher CPU cost.\n[Click] Shows the list\n[Wheel] Steps through the options",
);
const ROUTE: Help = h("ROUTE", "Sets how the two scenes are wired: scene A alone, A into B, B into A, or both side by side.\n[Click] Steps through the routes\n[Right-click] Shows the routing list");
const WET: Help = h("A / B", "Sets each scene's filter wet amount. In [PARALLEL] these set the level of each scene.");
const VIEW: Help = h(
    "FILTER VIEW",
    "Shows the filter response over the spectrum.\n[Drag node] Sets cutoff and resonance\n[Wheel] Sets resonance\n[Drag side brackets] Sets the slope (closed = steep, open = broad)\n[Drag top bracket] Sets the gain",
);
const ICON_SIDE: Help = h("SIDE LAYER", "Shows the side channel as a hatched layer behind the spectrum.");
const ICON_DIFF: Help = h("DIFFERENCE", "Shades the difference between the input and output spectrum, so boosts and cuts are visible.");
const CUTOFF: Help = h("CUTOFF", "Sets the filter frequency.");
const RES: Help = h("RES", "Sets the resonance: the peak at the cutoff. High values ring and, on some families, self-oscillate.");
const GAIN: Help = h("GAIN", "Sets the level going into the filter. Pushing it drives the filter and the saturator harder.");
const SLOPE: Help = h("SLOPE", "Sets how steeply the filter rolls off. Fixed on [K35].");
const FB_TAP: Help = h(
    "FB TAP",
    "Selects which stage of the ladder feeds the resonance back, which changes its character. [-P4] is the classic Moog sound, [+P2] is closer to the K35.",
);
const SATURATE: Help = h("SATURATE", "Enables the saturator.");
const STAGE: Help = h(
    "STAGE",
    "Selects where the saturator sits.\n[PRE] distorts before the filter, [POST] after it.\n[LOOP] puts it inside the filter's feedback, for a resonance that growls and compresses; families without feedback run it as [POST].\n[DELTA], [DELTA-H] and [RESID] saturate only what the filter changes, for subtler harmonics.",
);
const DRIVE: Help = h("DRIVE", "Sets how hard the signal is pushed into the saturator.");
const ASYM: Help = h(
    "ASYM",
    "Sets how much of the lopsided (even) color from [BIAS] is kept. 100% keeps all of it; lower it to clean that color out and make the saturation symmetric again. Has no effect in [LOOP].",
);
const LFO_MOD: Help = h("LFO MOD", "Enables the LFO, which sweeps the cutoff.");
const FREE_SYNC: Help = h("FREE | SYNC", "[FREE] runs at a rate in Hz. [SYNC] locks the LFO to the host tempo and follows the playback position.");
const LFO_SHAPE: Help = h("LFO SHAPE", "Selects the LFO waveform.");
const LIMIT: Help = h("LIMIT", "Enables a limiter on the output that keeps resonant peaks in check. The box below shows its gain reduction.");
const METERS: Help = h("IN / OUT", "Shows the input and output levels.\n[Click] Cycles the meter range");
const MIX: Help = h("MIX", "Blends the processed signal with the dry one.");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the final output level.");
const EQ_TAB: Help = h(
    "EQ",
    "A three-band EQ with tilt, before the filter (PRE) and after it (POST), on both scenes.\n[Click] Shows the EQ in the viewport and the rows below\n[Click square] Switches the EQ on or off",
);
const EQ_VIEW: Help = h(
    "EQ VIEW",
    "Shows the EQ stage over the spectrum.\n[Drag node] Sets frequency and gain\n[Wheel] Sets Q\n[Drag brackets] Sets Q of the band clicked last\n[Drag dashed line] Sets the tilt pivot\n[Drag empty space sideways] Sets the tilt\n[Double-click] Resets the band, pivot or tilt",
);
const EQ_STAGE: Help = h("PRE-FILTER | POST-FILTER", "Selects which EQ stage is edited: before the filter or after it.\n[Click square] Bypasses that stage");
const EQ_TYPE: Help = h("BAND TYPE", "Selects the band's filter type: cut, shelf or bell.");
const EQ_Q: Help = h("Q", "Sets the band's width: higher is narrower.");
const EQ_FREQ: Help = h("FREQ", "Sets the band's frequency.");
const EQ_GAIN: Help = h("GAIN", "Sets the band's boost or cut. Cut filters have no gain.");
const EQ_PIVOT: Help = h("PIVOT", "Sets the frequency the tilt turns around.");
const EQ_TILT: Help = h("TILT", "Tilts the whole spectrum: positive brightens, negative darkens.");
const EQ_OUT: Help = h("OUT GAIN", "Sets the level after this EQ stage.");
const TAB_SAT: Help = h("SATURATE", "Shows the saturator of the edited scene.\n[Click square] Switches the saturator on or off");
const TAB_MOD: Help = h("MODULATE", "Shows the modulation of the edited scene.\n[Click square] Switches all of the scene's modulation on or off");
const TAB_COLOR: Help = h("COLOR", "Shows the color effect of the edited scene.\n[Click square] Switches the color effect on or off");
const SAT_HP: Help = h("HP", "High-passes the saturated signal, to take out low rumble the saturator adds. In [LOOP] it filters the filter's output.");
const SAT_LP: Help = h("LP", "Low-passes the saturated signal, to tame harsh top end. In [LOOP] it filters the filter's output.");
const SAT_MIX: Help = h("SAT MIX", "Blends the saturated signal with the clean one. In [DELTA], [DELTA-H] and [RESID] it sets how much of the added harmonics you hear.");
const ROT: Help = h("PHASE", "Rotates the phase of the signal going into the filter and saturator. Peaks change shape, so the same drive clips differently.");
const MOD_SLOT: Help = h(
    "MODULATOR A-D",
    "Selects which of the scene's four modulators is edited. The bar under each letter shows its output (depth and direction included). Each moves its own target; several on one target add up. [MOD DEST] turns one on or off.\n[Right-click] INIT, or copy it to another slot",
);
const MOD_VIEW: Help = h(
    "MOD VIEW",
    "Shows one cycle of the modulator with its playhead and its start phase (dotted). Above the line raises the target, below lowers it.\n[Drag point] Moves it (the end points move up and down)\n[Drag open handle] Bends its segment\n[Double-click handle] Straightens it\n[Click] (custom) Adds a point\n[Double-click point] (custom) Removes it",
);
const MOD_CRV: Help = h("CRV", "Draws the cycle with smooth segments (lit) or straight ones.");
const MOD_SHAPE: Help = h(
    "SHAPE",
    "Selects the waveform: sine, triangle, square, saw, random, or the pencil (a cycle you draw, starting from the current one). Editing a shape in the view keeps the edit for that shape.\n[Double-click] Resets the shape to its original cycle",
);
const MOD_DIR: Help = h("DIRECTION", "[Down] only lowers the target, [both ways] swings around its setting, [up] only raises it.");
const MOD_GR: Help = h("DETECTOR", "Shows the detector's gain reduction (full width = 24 dB): how much the sidechain is pushing the modulation.");
const MOD_PP: Help = h("PINGPONG", "Runs the shape forward, then backward, so every cycle returns the way it came. Works with every cycle.");
const MOD_RAND: Help = h("RANDOM", "[STEP] jumps to a new value each cycle, [SINE] glides between them, [DRIFT] wanders slowly. In [SYNC] the pattern repeats with the song.");
const MOD_FIELDS: [Help; 17] = [
    h("ON", "Turns the modulator on or off."),
    h("MOD SRC", "Selects what drives the modulator. [LFO] runs on its own. [MIDI] restarts it at every note. [SC INT] / [SC EXT] listen to the scene's input / the sidechain input: in [FREE] the detector's level is the modulation, otherwise every hit over [THRES] restarts it."),
    h("MOD DEST", "Selects what the modulator moves: the filter's cutoff, resonance, gain or shape (the family's morph), the saturator's drive, bias or mix, or the color effect's main control or mix. [OFF] turns the modulator off.\n[Click] Shows the list\n[Wheel] Steps through it"),
    h("MOD CYCLE", "[FREE] runs at a rate in Hz. [SYNC] runs at a note value: locked to the playback position, or restarted by [MIDI] / sidechain hits. [ENVELOPE] plays the shape once per note or hit, then rests (needs [MIDI] or a sidechain source)."),
    h("SHAPE", "Selects the waveform."),
    h("RATE", "Sets the modulator speed in Hz."),
    h("DIVISION", "Sets the cycle length as a note value.\n[Drag] Steps through the values\n[Right-click] Shows the list"),
    h("DEPTH", "Sets how far the modulator moves its target. On cutoff, 100% is four octaves each way."),
    h("DIRECTION", "Sets which way the modulator moves its target."),
    h("PHASE", "Sets the starting point in the cycle. In [SYNC], shifts the movement against the beat."),
    h("WIDTH", "Offsets the modulator between left and right, so the movement spreads across the stereo field."),
    h("ROUND", "Smooths the waveform: corners round off, so a saw turns into a softer, sine-like wave."),
    h("THRES", "Sets the detector threshold: hits above it trigger, and in [FREE] the level above it is the modulation."),
    h("RATIO", "Sets how strongly the level over [THRES] turns into modulation in [FREE] (like a compressor's gain reduction). The bar under it shows it."),
    h("ATK", "Sets how fast the detector reacts to a hit. Also the shortest time between two triggers."),
    h("REL", "Sets how fast the detector lets go after a hit."),
    h("PINGPONG", "Runs the shape forward, then backward."),
];
const FX_TYPE: Help = h(
    "COLOR FX",
    "Selects the color effect. [DIFFUSOR] smears the phase for a softer, wider sound. [PHASER] and [FLANGER] add sweeping movement. [RINGMOD] adds metallic, bell-like tones. [FREQ SHIFT] shifts every frequency by the same amount, for detuned, inharmonic effects. The tab's square turns it on.",
);
const FX_VIEW: Help = h("COLOR VIEW", "Shows the current effect at a glance, over the spectrum of the effect's output (the side signal in the accent color).");
const FX_POS: Help = h(
    "PRE-FILT / POST-FILT",
    "Places the color effect before the filter (the filter shapes what the effect makes) or after it (the effect colors the filtered sound).",
);
const FX_HP: Help = h("HP", "High-passes the effect signal, before [COLOR MIX]. Fully open = off.");
const FX_LP: Help = h("LP", "Low-passes the effect signal, before [COLOR MIX]. Fully open = off.");
const COLOR_MIX: Help = h("COLOR MIX", "Blends the color effect with the dry signal.");
const WRAP: Help = h("WRAP", "Sets what happens past the shaper's edge: a plain clip, a mirror fold, or a repeat. Fold and repeat add hard, bright harmonics and run at least 4x oversampled. Shapers that already fold ignore it.");

/// The shape group's bubble for family `fam` (0 LADDER, 1 SVF, 2 WARP, 3 K35, 4 DUAL, 5 TRIPLE, 6 ALLPASS, 7 COMB, 8 RINGMOD,
/// 9 FSHIFT, 10 CRUSH, 11 FORMANT, 12 TANK).
fn mode(fam: u8) -> Option<Help> {
    Some(match fam {
        0..=3 => h("MODE LP-BP-HP", "Morphs the response from lowpass through bandpass to highpass."),
        4 => h("PAIR", "Selects the response pair of the two filters (L = lowpass, B = bandpass, H = highpass)."),
        5 => h("SET", "Selects the responses of the three filters."),
        6 => h("STAGES", "Sets the number of allpass stages: more stages, more notches."),
        7 => h("POLARITY", "Sets the comb polarity. [+] sounds hollow and tuned, [-] an octave lower and thinner."),
        8 => h("RING-AM", "Blends ring modulation (metallic) and amplitude modulation (keeps more of the original)."),
        9 => h("UP-DOWN", "Shifts the frequencies up, down, or both at once."),
        10 => h("HOLD-DIFF-GLIDE", "Selects how samples are reduced: stepped hold, or smoother glides between steps."),
        11 => h("VOWEL", "Morphs between vowel sounds."),
        12 => h("HPF", "High-passes the reverb."),
        _ => return None,
    })
}

/// A family cell `label` of family `fam`.
fn fam_cell(fam: u8, label: &str) -> Option<Help> {
    Some(match (fam, label) {
        (_, "SPREAD") => h("SPREAD", "Spreads the filters (or stages) apart in frequency."),
        (_, "DAMP") => h("DAMP", "Darkens the comb's repeats, for a softer, less metallic ring."),
        (12, "LPF") => h("LPF", "Low-passes the reverb."),
        (_, "HPF" | "LPF") => h("HPF / LPF", "Filters the effect signal."),
        (_, "BITS") => h("BITS", "Reduces the bit depth for grainy, lo-fi noise."),
        (_, "JITTER") => h("JITTER", "Adds randomness to the sample timing, for a rougher, unstable texture."),
        (_, "VOICE") => h("VOICE", "Moves the formants, from a deeper to a higher voice."),
        (_, "SIZE") => h("SIZE", "Sets the reverb size."),
        (_, "DIFFUSION") => h("DIFFUSION", "Sets how dense and smeared the reverb is."),
        (_, "WIDTH") => h("WIDTH", "Sets the stereo width of the reverb."),
        _ => return None,
    })
}

/// The colour FX cell `label` of FX type `ty` (0 diffusor, 1 phaser, 2 flanger, 3 ringmod, 4 freq shift): SatDiff's copy.
fn fx(ty: u8, label: &str) -> Option<Help> {
    Some(match (ty, label) {
        (0, "FREQ") => h("FREQ", "Sets the center frequency of the diffusion."),
        (0, "Q") => h("Q", "Sets how focused the diffusion is around [FREQ]."),
        (_, "STAGES") => h("STAGES", "Sets the number of allpass stages. More stages give a stronger smear (diffusor) or more notches (phaser)."),
        (0, "SPREAD") => h("SPREAD", "Sets how far the stages fan out around [FREQ]."),
        (1, "FREQ") => h("FREQ", "Sets the center of the phaser sweep."),
        (_, "RATE") => h("RATE", "Sets the speed of the sweep."),
        (_, "DEPTH") => h("DEPTH", "Sets how far the sweep travels."),
        (_, "FDBK") => h("FDBK", "Feeds the effect back into itself for a stronger, more resonant sound. Negative values give a hollower color."),
        (_, "WIDTH") => h("WIDTH", "Offsets the left and right channels for a wider stereo image."),
        (_, "DLY") => h("DLY", "Sets the delay time. Short delays flange, longer ones sound more like chorus or echo."),
        (3, "FREQ") => h("FREQ", "Sets the frequency of the carrier the signal is multiplied with."),
        (_, "SHAPE") => h("SHAPE", "Selects the carrier waveform. [SINE] is the smoothest; the others add more harmonics."),
        (_, "AMOUNT") => h("AMOUNT", "Sets the strength of the ring modulation."),
        (_, "SHIFT") => h("SHIFT", "Shifts every frequency up or down by this amount. Small values give a slow, phasey movement; large values sound detuned."),
        _ => return None,
    })
}

/// Scene A's slot for a scene parameter slot of either scene.
fn scene_a(n: usize) -> usize {
    aslot(n)
}

/// A modulator field's bubble (any slot, either scene).
fn mod_slot_help(a: usize) -> Option<Help> {
    MOD_IDS.iter().find_map(|ids| ids.iter().position(|&x| x == a)).map(|f| MOD_FIELDS[f])
}

/// An EQ slot's bubble (both stages share them).
fn eq_slot(n: usize) -> Option<Help> {
    if !(S_PRE_B1_TYPE..S_PRE_B1_TYPE + 30).contains(&n) {
        return None;
    }
    let k = (n - S_PRE_B1_TYPE) % 15;
    Some(match k {
        12 => EQ_TILT,
        13 => EQ_PIVOT,
        14 => EQ_OUT,
        _ => [EQ_TYPE, EQ_FREQ, EQ_GAIN, EQ_Q][k % 4],
    })
}

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match scene_a(*n) {
            6 => FAMILY,
            9 => SLOPE,
            10 => CUTOFF,
            11 => RES,
            12 => GAIN,
            16 => FB_TAP,
            17 => SATURATE,
            18 => STAGE,
            19 => c::SHAPE,
            20 => DRIVE,
            21 => ASYM,
            22 => c::BIAS,
            23 | 26 | 27 | 28 | 29 | 30 => return mod_slot_help(scene_a(*n)),
            33 | 34 => WET,
            3 => MIX,
            2 => OUT_GAIN,
            S_SAT_HP => SAT_HP,
            S_SAT_LP => SAT_LP,
            S_SAT_MIX => SAT_MIX,
            S_ROT => ROT,
            S_TILE => WRAP,
            S_FX_TYPE => FX_TYPE,
            S_FX_HP => FX_HP,
            S_FX_LP => FX_LP,
            S_FX_MIX => COLOR_MIX,
            n => return eq_slot(n).or_else(|| mod_slot_help(n)),
        },
        HelpKey::Id(id) => match id.as_str() {
            "?" => c::HELP,
            "logo" => c::COLOR_SWITCHER,
            "title" => c::TITLE,
            "ui_scale" => c::UI_SCALE,
            "save" => c::SAVE,
            "preset" => c::PRESET,
            "prev_next" => c::PREV_NEXT,
            "BYPASS" => c::BYPASS,
            "A" | "B" => AB,
            "A>B" | "B>A" => COPY,
            "INIT A" | "INIT B" => INIT,
            "os" => OS,
            "route" => ROUTE,
            "view" => VIEW,
            "icon_side" => ICON_SIDE,
            "icon_diff" => ICON_DIFF,
            "SATURATE" => SATURATE,
            "plot" => c::TRANSFER,
            "draw" => c::DRAW,
            "LFO MOD" => LFO_MOD,
            "FREE" | "SYNC" => FREE_SYNC,
            "lfo_shape" => LFO_SHAPE,
            "LIMIT" | "gr_box" => LIMIT,
            "meters" => METERS,
            "in_out" => c::IN_OUT,
            "eq_tab" => EQ_TAB,
            "eq_view" => EQ_VIEW,
            "eq_stage" => EQ_STAGE,
            "tab_sat" => TAB_SAT,
            "tab_mod" => TAB_MOD,
            "tab_color" => TAB_COLOR,
            "wrap" => WRAP,
            "fx_pos" => FX_POS,
            "mod_slot" => MOD_SLOT,
            "mod_view" => MOD_VIEW,
            "mod_shape" => MOD_SHAPE,
            "mod_dir" => MOD_DIR,
            "mod_rand" => MOD_RAND,
            "mod_pp" => MOD_PP,
            "mod_gr" => MOD_GR,
            "mod_crv" => MOD_CRV,
            "fx_view" => FX_VIEW,
            s => {
                if let Some(rest) = s.strip_prefix("fx:") {
                    let mut it = rest.splitn(2, ':');
                    let ty = it.next()?.parse().ok()?;
                    return fx(ty, it.next()?);
                }
                if let Some(f) = s.strip_prefix("mode:") {
                    return mode(f.parse().ok()?);
                }
                let mut it = s.strip_prefix("fam:")?.splitn(2, ':');
                let fam = it.next()?.parse().ok()?;
                return fam_cell(fam, it.next()?);
            }
        },
    })
}

impl Gui<'_> {
    /// End of frame: the bubble for whatever the pointer is over (none during a menu, a resize or the theme editor).
    pub(super) fn help_draw(&mut self) {
        let busy = self.menu.is_some() || self.resizing || self.app.editing();
        self.help_overlay(busy, W, H, copy);
    }

    /// Report a non-parameter area as a help target (`id` as `copy` knows it).
    pub(super) fn help_area(&mut self, id: &str, x: f32, y: f32, w: f32, hh: f32) {
        self.help_id(id, x, y, w, hh);
    }

    /// Report a family-dependent area (`what` = "mode" or "fam:<label>") for family `fam`; formatted only when hit.
    pub(super) fn help_fam(&mut self, fam: i32, what: &str, x: f32, y: f32, w: f32, hh: f32) {
        if self.kit.help_on && self.hit(x, y, w, hh) {
            let id = if what == "mode" { format!("mode:{fam}") } else { format!("fam:{fam}:{}", what.trim_start_matches("fam:")) };
            self.kit.help_hit = Some(HelpKey::Id(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_param_on_screen_and_every_named_widget_has_copy() {
        for a in [6, 9, 10, 11, 12, 16, 17, 18, 19, 20, 21, 22, 23, 26, 27, 28, 29, 30, S_SAT_HP, S_SAT_LP, S_SAT_MIX, S_ROT, S_TILE] {
            assert!(copy(&HelpKey::Slot(a)).is_some(), "slot {a}");
            assert_eq!(copy(&HelpKey::Slot(bslot(a))).map(|h| h.title), copy(&HelpKey::Slot(a)).map(|h| h.title), "scene B of {a}");
        }
        for n in [2, 3, 33, 34] {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n}");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "BYPASS", "A", "B", "A>B", "B>A", "INIT A", "INIT B", "os", "route",
            "view", "icon_side", "icon_diff", "SATURATE", "plot", "draw", "LFO MOD", "FREE", "SYNC", "lfo_shape", "LIMIT", "gr_box", "meters", "in_out",
            "eq_tab", "eq_view", "eq_stage", "tab_sat", "tab_mod", "tab_color", "wrap", "fx_pos", "fx_view", "mod_slot", "mod_view",
            "mod_shape", "mod_dir", "mod_rand", "mod_pp", "mod_gr", "mod_crv",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
        let cells: [&[&str]; 5] = [
            &["FREQ", "Q", "STAGES", "SPREAD"],
            &["FREQ", "RATE", "DEPTH", "STAGES", "FDBK", "WIDTH"],
            &["DLY", "RATE", "DEPTH", "FDBK", "WIDTH"],
            &["FREQ", "SHAPE", "AMOUNT"],
            &["SHIFT", "DLY", "FDBK", "WIDTH"],
        ];
        for (ty, ls) in cells.iter().enumerate() {
            for l in ls.iter() {
                assert!(copy(&HelpKey::Id(format!("fx:{ty}:{l}"))).is_some(), "fx {ty} {l}");
            }
        }
        for ids in MOD_IDS.iter() {
            for &n in ids.iter() {
                assert!(copy(&HelpKey::Slot(n)).is_some() && copy(&HelpKey::Slot(bslot(n))).is_some(), "mod slot {n}");
            }
        }
        for n in [S_FX_TYPE, S_FX_HP, S_FX_LP, S_FX_MIX] {
            assert!(copy(&HelpKey::Slot(n)).is_some() && copy(&HelpKey::Slot(bslot(n))).is_some(), "slot {n}");
        }
        for n in S_PRE_B1_TYPE..S_PRE_B1_TYPE + 30 {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "EQ slot {n}");
        }
        for id in ["eq_tab"] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }

    #[test]
    fn every_family_has_its_mode_and_cells() {
        let cells = super::super::FAMILY_CELLS;
        for (fam, (mlabel, plabels)) in cells.iter().enumerate() {
            if !mlabel.is_empty() {
                assert!(copy(&HelpKey::Id(format!("mode:{fam}"))).is_some(), "mode of {fam}");
            }
            for l in plabels.iter().filter(|l| !l.is_empty()) {
                assert!(copy(&HelpKey::Id(format!("fam:{fam}:{l}"))).is_some(), "{fam} {l}");
            }
        }
        assert_ne!(copy(&HelpKey::Id("fam:12:LPF".into())).unwrap().body, copy(&HelpKey::Id("fam:8:LPF".into())).unwrap().body);
    }
}
