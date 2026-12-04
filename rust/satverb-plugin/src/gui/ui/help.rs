//! Help overlay for SatVerb: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`. Scene cells report the edited scene's slot (A or B), both map to the same bubble.
//! First-pass copy: to be drafted properly in docs/internal/helpcopy/satverb.md with the release pass.

use super::Gui;
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const ALGO: Help = h(
    "ALGO",
    "Picks the algo, as CATEGORY:NAME: delays ([DLY]), reverbs ([VRB]) and effects ([FX]). A new algo sets its own character cells (on the MOD tab) to their defaults.\n[Click arrows] Steps through the algos\n[Click name] Shows the list",
);
const TAB: Help = h("VRB / MOD / GTE", "Switches the hub between the space ([VRB]), the wobble and the algo's character ([MOD]) and the gate on the wet ([GTE]; a dot while it is on). The bottom row stays on every tab.");
const EQ: Help = h("EQ", "Opens the EQ page: three bands and a tilt before the algo ([PRE]) and inside its loop ([LOOP]).\n[Click] Shows / hides the EQ page\n[Click square] Switches the EQ on or off (lit = a band is active, X = off)");
const EQ_GRAPH: Help = h(
    "EQ",
    "The stage on view, the other one faint behind it.\n[Drag] a node for frequency and gain, the brackets of the node clicked last for Q\n[Drag] empty space sideways for TILT, the dotted line for PIVOT\n[Double-click] Resets a node",
);
const EQ_TABS: Help = h("PRE / LOOP", "[PRE] shapes what enters the algo. [LOOP] sits inside the feedback: a cut there takes a little more on every pass, so that part of the tail dies first.");
const EQ_TYPE: Help = h("TYPE / Q", "The band's filter type (cut, shelf or bell) over its Q.");
const EQ_FREQ: Help = h("FREQ", "The band's frequency.");
const EQ_GAIN: Help = h("GAIN", "The band's boost or cut (cut filters have none).");
const EQ_PIVOT: Help = h("PIVOT", "The frequency the tilt turns around.");
const EQ_TILT: Help = h("TILT", "Tilts the whole stage: positive brightens, negative darkens, around [PIVOT].");
const EQ_OUT: Help = h("OUT GAIN", "The stage's output level. In [LOOP] it acts on every pass: below 0 dB it shortens the tail.");
const AB: Help = h("A | B", "Selects which saturator scene is shown and edited. It does not change what is heard: [MORPH A>B] and [DEPTH] decide the blend.");
const COPY: Help = h("A>B", "Copies the edited scene (its shape, drawn curve and settings) over the other scene.");
const INIT: Help = h("*A / *B", "Resets the edited scene to its defaults, with a straight curve.");
const SAT_ON: Help = h("SAT", "Switches the whole saturation stage on or off (both scenes and the morph).");
const IN_OUT: Help = h("I>O", "The output level against the input level over the last moment, in dB.");
const STAGE: Help = h(
    "STAGE",
    "Where the saturator sits: [PRE] before the algo, [LOOP] inside its feedback (level-neutral at low levels, so it colours every pass and holds the tail when FEEDBACK goes past 100 %), [POST] on the wet after it.\n[Drag] Steps\n[Click label] The list",
);
const SAT_MIX: Help = h("SAT MIX", "Blends the saturated signal with the clean one, for both scenes. At 0 there is no saturation.");
const SAT_MODE: Help = h("SAT MODE", "What pushes the A / B blend away from [MORPH A>B]: [TAIL] the wet level, [DRY] the input level, [DUCK] towards A while the input plays (the tail gets dirtier as the input stops).\n[Right-click] The list");
const MORPH: Help = h("MORPH A>B", "The resting blend between the scenes: 0 = scene A, 100 = scene B. While the blend moves, the bar shows where it is.");
const DEPTH: Help = h("DEPTH", "How far [SAT MODE]'s follower pushes the blend away from [MORPH A>B]. 0 = a static blend.");
const SPEED: Help = h("SPEED", "How fast the blend follows. Dimmed while [DEPTH] is 0.");
const TIME: Help = h("TIME", "The delay time: in ms ([FREE]) or as a note division at the host tempo ([SYNC]). The delays and GRAIN use it; dimmed for the other algos.");
const SYNC: Help = h("FREE / SYNC", "[FREE] sets the time in ms, [SYNC] as a note division at the host tempo.");
const PRE: Help = h("PRE-DLY", "Delays the wet before the algo: space between the dry hit and its reverb.");
const SIZE: Help = h("SIZE", "The size of the space: the lengths of the algo's delay lines.");
const DIFF: Help = h("DIFFUSION", "How much the input is smeared before the algo: low = distinct echoes, high = a dense wash.");
const FB: Help = h("FEEDBACK", "The decay: for the reverbs a time (about 0.2 s to 30 s), for the delays how loud each repeat is. Past 100 % the tail grows until the loop saturator holds it.");
const DAMP: Help = h("DAMP", "Darkens the tail: a low-pass in the loop, so the highs fade faster than the lows.");
const WIDTH: Help = h("WIDTH", "The stereo width of the wet: 0 = mono.");
const FILTERS: Help = h("HPF / LPF", "Filters the wet on its way out ([OFF] at the ends of their ranges).");
const WOB: Help = h("WOBBLE", "Moves the delay lines a little, like tape or a chorus: a livelier, less metallic tail.");
const WOB_RATE: Help = h("RATE", "How fast [WOBBLE] moves.");
const WOB_TARGET: Help = h("TARGET", "What [WOBBLE] moves: the delay [LINES] (a pitch drift), the [DIFF]users (a smear, no pitch), or [BOTH].");
const WOB_SHAPE: Help = h("SHAPE", "[RND] a smooth random drift, [SINE] a regular swing.");
const CHAR: Help = h("CHARACTER", "The algo's own controls, named for the algo on view (an empty box: the algo has fewer).");
const LEGEND: Help = h("ALGO", "The algo the character cells belong to.");
const GATE_SRC: Help = h("SOURCE", "What opens the gate: the dry input ([DRY]), the sidechain bus ([EXT]) or held [MIDI] notes.");
const THRESH: Help = h("THRESHOLD", "The level that opens the gate (with DUCK: that ducks the wet). It is marked on the scope.");
const HYST: Help = h("HYSTERESIS", "The gate closes this far under [THRESHOLD], so a signal hovering around it does not chatter.");
const RANGE: Help = h("RANGE", "How far the wet goes down: the closed gate's level, or how deep DUCK ducks. [-INF] = silent.");
const ATTACK: Help = h("ATTACK", "How fast the gate opens (DUCK: how fast the wet ducks).");
const HOLD: Help = h("HOLD", "How long the gate stays open after the source falls under the close level: the length of a gated reverb.");
const RELEASE: Help = h("RELEASE", "How fast the gate closes (DUCK: how fast the wet comes back).");
const GATE_ON: Help = h("GATE ON", "Switches the gate on the wet on or off.");
const GATE_MODE: Help = h("GATE / DUCK", "[GATE] cuts the tail when the source stops (the 80s gated reverb). [DUCK] lowers the wet while the source plays, so it blooms in the gaps.");
const SCOPE: Help = h(
    "SCOPE",
    "The wet after the gate; what the gate removed is drawn on top in the accent color. [THR] marks the threshold, [CLOSE] the level the gate closes at.\n[Drag up/down] Zooms in or out ([CEIL])\n[Drag left/right] Sets the time window ([WIN])",
);
const IR: Help = h(
    "IR PREVIEW",
    "The tail of the current settings: an impulse rendered in the background, its level against time (the top is its peak, the floor 72 dB under it), with RT60 read from it. The accent bar on the right is the live wet level.",
);
const FREEZE: Help = h(
    "FREEZE",
    "Holds the sound. [MODE] [TAIL]: the algo's tail rings on, the input muted from it. [LOOP]: the last [FRZ RATE] of the input loops in place of the dry. [L>VRB]: that loop feeds the algo only (the dry gives way).\n[Click] Freezes / releases",
);
const FRZ_MODE: Help = h("MODE", "TAIL, LOOP or L>VRB (see FREEZE).");
const FRZ_RATE: Help = h("FRZ RATE", "The LOOP freeze's length, in ms ([FREE]) or a note division ([SYNC]). Dimmed for TAIL.");
const FRZ_FILTER: Help = h("FRZ FILTER", "Thins the frozen sound pass after pass: a high-pass in the loop.");
const FRZ_DECAY: Help = h("FRZ DECAY", "How long the frozen sound lasts: 100 % = forever, lower fades it on every pass.");
const MIX: Help = h("MIX", "Blends the wet with the dry (equal power).");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the final output level.");
const PLOT: Help = h("SATURATOR", "The edited scene's curve, the other scene faint behind it. The dots show the level reaching the saturator; the accent line at the bottom shows the A / B blend while it moves.\n[Click pencil] Draws a custom curve");
const IN_METER: Help = h("IN", "The input level, left and right. The lamp lights after an over.\n[Click] Cycles the meter range");
const OUT_METER: Help = h("OUT", "The output level, left and right. The lamp latches after an over.\n[Click lamp] Resets it");
const OS: Help = h("OVERSAMPLING", "Sets the oversampling of the PRE and POST saturator. Higher settings reduce aliasing at a higher CPU cost. The LOOP stage runs without it.");
const LIN_CRV: Help = h("LIN / CRV", "Straight segments, or a smooth curve through the points.");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 | 44 => c::SHAPE,
            2 | 51 => c::DRIVE,
            3 | 52 => c::BIAS,
            62 | 63 => c::ASYM,
            4 => ALGO,
            5 | 30 => SYNC,
            6 | 8 => TIME,
            9 => PRE,
            10 => SIZE,
            11 => DIFF,
            12 => FB,
            13 => DAMP,
            14 => WIDTH,
            15 | 16 => FILTERS,
            17..=19 => CHAR,
            20 => WOB,
            21 => WOB_RATE,
            24 => WOB_SHAPE,
            27 => WOB_TARGET,
            29 => FRZ_MODE,
            34 | 35 => FRZ_RATE,
            36 => FRZ_FILTER,
            37 => FRZ_DECAY,
            43 => GATE_SRC,
            45 => THRESH,
            46 => HYST,
            48 => ATTACK,
            49 => HOLD,
            50 => RELEASE,
            53 => RANGE,
            31 => STAGE,
            25 => SAT_MIX,
            32 => SAT_MODE,
            33 => MORPH,
            40 => DEPTH,
            41 => SPEED,
            47 => MIX,
            22 => OUT_GAIN,
            70..=99 => match (n - 70) % 15 {
                12 => EQ_TILT,
                13 => EQ_PIVOT,
                14 => EQ_OUT,
                k if k % 4 == 0 || k % 4 == 3 => EQ_TYPE,
                k if k % 4 == 1 => EQ_FREQ,
                _ => EQ_GAIN,
            },
            _ => return None,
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
            "os" => OS,
            "ab" | "A" | "B" => AB,
            "A>B" | "B>A" => COPY,
            "*A" | "*B" => INIT,
            "SAT" => SAT_ON,
            "FREE" | "SYNC" => SYNC,
            "in_out" => IN_OUT,
            "VRB" | "MOD" | "GTE" => TAB,
            "EQ" | "eq_sq" | "  EQ" => EQ,
            "eq_graph" => EQ_GRAPH,
            "eq_tabs" | "PRE" | "LOOP" => EQ_TABS,
            "GATE ON" => GATE_ON,
            "GATE" | "DUCK" => GATE_MODE,
            "FREEZE" => FREEZE,
            "LIN" | "CRV" => LIN_CRV,
            "scope" => SCOPE,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "ir" => IR,
            "algo_legend" => LEGEND,
            "plot" => PLOT,
            "draw" => c::DRAW,
            "in_meter" => IN_METER,
            "out_meter" => OUT_METER,
            _ => return None,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_param_on_screen_and_every_named_widget_has_copy() {
        for &(n, id, ..) in crate::params::TABLE {
            // A / B is the switch (an id), BYPASS / FREEZE / GATE ON / EQ / SAT buttons, OS the header dropdown
            if ["ab", "bypass", "os", "sat_on", "freeze", "gate_on", "gate_mode", "eq_on"].contains(&id) {
                continue;
            }
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n} ({id})");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "BYPASS", "os", "ab", "A>B", "B>A", "*A", "*B", "SAT", "FREE", "SYNC", "VRB", "MOD", "GTE", "EQ", "eq_sq",
            "eq_graph", "eq_tabs", "GATE ON", "GATE", "DUCK", "FREEZE", "LIN", "CRV", "scope", "SRC", "WAVE", "WIN", "CEIL", "ir", "algo_legend", "plot", "draw", "in_meter",
            "out_meter", "in_out",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }
}
