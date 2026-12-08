//! Help overlay for SatGate: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`. Scene cells report the edited scene's slot (A or B), both map to the same bubble.
//! First-pass copy: to be drafted properly in docs/internal/helpcopy/satgate.md with the release pass.

use super::Gui;
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const SOURCE: Help = h(
    "SOURCE",
    "Selects what opens the gate: the input itself ([SIDECHAIN INT]), the sidechain bus ([SIDECHAIN EXT]; shown in the accent color while the host sends none) or held [MIDI] notes.\n[Click arrows] Steps through the sources\n[Click name] Shows the list",
);
const CUE: Help = h("CUE", "Listens to the key (after [HPF] / [LPF]) instead of the output, to tune the key filters. Not available with the MIDI source.");
const THRESH: Help = h("THRESHOLD", "Sets the key level that opens the gate. It is marked on the [IN] and [K] meters and on the scope; drag the scope up / down to set it.");
const RMS: Help = h("RMS SIZE", "Sets the detector's averaging window. [PEAK] reacts to every peak; a longer window ignores short spikes and follows the body of the sound.");
const KEY_FILTERS: Help = h("HPF / LPF", "Filters the key, not the audio: raise [HPF] so a bass line does not open a hi-hat gate, lower [LPF] to ignore cymbals on a kick.");
const NOTE: Help = h("NOTE / CH", "With the MIDI source: the note and channel that open the gate ([ANY] = every note or channel). The gate stays open while a note is held.\n[Drag] Steps\n[Right-click] The list (notes by octave)");
const AB: Help = h("A | B", "Selects which saturator scene is shown and edited. It does not change what is heard: [MORPH A>B] and [DEPTH] decide the blend.");
const COPY: Help = h("A>B", "Copies the edited scene (its shape, drawn curve and settings) over the other scene.");
const INIT: Help = h("*A / *B", "Resets the edited scene to its defaults, with a straight curve.");
const SAT_ON: Help = h("SAT", "Switches the whole saturation stage on or off (both scenes and the morph). Off, the signal passes clean at the same latency.");
const IN_OUT: Help = h("I>O", "The output level against the input level over the last moment, in dB: how much the gate (and the saturator) changed the loudness.");
const STAGE: Help = h("PRE-GTE / POST-GTE", "Where the saturator sits. [PRE-GTE] saturates first, so the gate also cuts the distortion's tail. [POST-GTE] gates first, so the saturator shapes the gated hits. [SAT MIX] at 0 takes the saturator out.");
const SAT_MIX: Help = h("SAT MIX", "Blends the saturated signal with the clean one, for both scenes. At 0 there is no saturation.");
const SAT_MODE: Help = h(
    "SAT MODE",
    "What moves the A / B blend away from [MORPH A>B]: [GATE] the gate's opening (or the drawn envelope), [LEVEL] the key level (with MIDI it follows the gate), [PHASE] reserved for phase distortion (for now the blend rests at MORPH).\n[Right-click] SAT MODE and POLARITY",
);
const MORPH: Help = h("MORPH A>B", "The resting blend between the scenes: 0 = scene A, 100 = scene B (with [B>A] the other way round). While the blend moves, the bar shows where it is.\n[Right-click] SAT MODE and POLARITY");
const FLIP: Help = h("POLARITY", "Which scene the hits push towards. [A>B]: the blend rests at MORPH and moves towards B; [B>A]: the scenes swap roles.\n[Click] Flips it\n[Right-click] SAT MODE and POLARITY");
const DRIFT: Help = h("DRIFT", "Moves the blend in time against the hit as heard: positive, the dirt comes in after the hit (up to 200 ms); negative, before it, by up to [L.AHEAD] (no effect without lookahead).");
const DEPTH: Help = h("DEPTH", "How far the envelope pushes the blend away from [MORPH A>B], towards the other scene as the gate opens. 0 = a static blend.");
const SPEED: Help = h("SPEED", "How fast the blend follows its envelope. Dimmed while [DEPTH] is 0.");
const LOOKAHEAD: Help = h("L.AHEAD", "Delays the audio (not the key) so the gate is already open when a hit arrives: no clipped attacks. Adds latency.");
const ATTACK: Help = h("ATTACK", "How fast the gate opens. Dimmed while [ENV MODE] draws the shape.");
const HOLD: Help = h("HOLD", "How long the gate stays fully open after the key falls under the close level, before it releases.");
const RELEASE: Help = h("RELEASE", "How fast the gate closes, to [REDUCTION].");
const REDUCTION: Help = h("REDUCTION", "How far a closed gate turns the signal down. [-INF] closes it fully; a few dB only lowers the spill between hits.");
const HYST: Help = h("HYSTERESIS", "The gate closes this far under [THRESHOLD], so a signal hovering around it does not chatter.");
const VEL_GATE: Help = h("VEL>GATE", "With the MIDI source: how much the note's velocity sets how far the gate opens. 0 = every note opens fully; 100 = a soft note opens it only a little.");
const VEL_SAT: Help = h("VEL>SAT", "With the MIDI source: how much the note's velocity scales the push of [DEPTH], so hard notes get more of the other scene. [SPEED] still sets how fast the blend gets there.");
const INVERT: Help = h("INV GATE", "Turns the gate into a ducker: the signal drops while the key is over the threshold.");
const MIX: Help = h("MIX", "Blends the processed signal with the dry input (latency-aligned).");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the final output level.");
const OUT_MIDI: Help = h("MIDI OUT", "Sends a note when the gate opens ([MIDI] or [BOTH]). Not built yet: coming in a later pass.\n[Right-click] Note / channel list");
const ENV_MODE: Help = h(
    "ENV MODE",
    "Draws the gate's shape: [OFF] uses ATTACK / HOLD / RELEASE, [ONE-SHOT] plays the drawing once per trigger, [CYCLE] repeats it while the gate is open. The threshold still decides when it fires.\n[Drag] Steps\n[Right-click] The list",
);
const ENV_CYCLE: Help = h("FREE / SYNC", "[FREE] sets the drawing's length in ms, [SYNC] in note divisions at the host tempo.");
const ENV_SHAPE: Help = h(
    "SHAPE",
    "Loads a ready shape into the drawing. Each shape keeps your edits to it while you try the others; adding or removing a point moves the drawing to [CUSTOM].\n[Drag] Steps\n[Right-click] The list",
);
const ENV_PREVIEW: Help = h("PREVIEW", "The drawing as it plays, small.\n[Double-click] Resets the shape to its original form");
const ENV_LEN: Help = h("LENGTH", "How long the drawing takes to play once.");
const ENV_SMOOTH: Help = h("SMOOTH", "Rounds off the drawing's sharp corners, against clicks.");
const ENV_OFFSET: Help = h("OFFSET", "Shifts the drawing's start against the hit as heard: positive starts it later, negative (with [L.AHEAD]) before the hit.");
const GRID: Help = h("GRID", "Snaps new and moved points in the drawing to this many steps across [LENGTH] (OFF = free). Hold shift to place a point between the steps. In [SQR] the steps are the cells you paint.");
const ENV: Help = h(
    "ENVELOPE",
    "The gate's shape over [LENGTH]: up = open, down = closed. The accent line plays along while it runs.\n[Click] Adds a point\n[Drag] Moves a point or bends a segment (hollow handles)\n[Double-click] Removes a point / straightens a segment",
);
const LIN_CRV: Help = h("LIN / CRV", "Straight segments, or a smooth curve through the points.");
const SQR: Help = h(
    "SQR",
    "Draws the envelope as steps: each [GRID] cell holds one level (16 cells with the grid OFF). Switching to it turns the drawing into steps.\n[Click] Sets a cell's level\n[Drag] Paints the cells it crosses",
);
const SCOPE: Help = h(
    "SCOPE",
    "Shows the gated signal; what the gate removed is drawn on top in the accent color. [THR] marks the threshold, [CLOSE] the level the gate closes at.\n[Drag up/down] THRESHOLD (not with MIDI)\n[Drag left/right] Sets the time window ([WIN])",
);
const PLOT: Help = h("SATURATOR", "The edited scene's curve, the other scene faint behind it. The dots show the level reaching the saturator; the accent line at the bottom shows the A / B blend while it moves.\n[Click pencil] Draws a custom curve");
const TAB: Help = h("GTE / ENV / MAP", "Switches the hub between the gate ([GTE]), the drawn envelope ([ENV]; a dot while it is on) and the MIDI map ([MAP], not built yet). The bottom row stays on every tab.");
const IN_METER: Help = h("IN", "The input level, left and right. The accent line is [THRESHOLD], the faint one the close level. The lamp lights after an over.\n[Click] Cycles the meter range");
const KEY_METER: Help = h("K", "The key level after its filters (the gate's view of the signal). The lamp lights while the gate is open.");
const GATE_METER: Help = h("GTE", "How far the gate turns the signal down right now. The lamp reads the deepest reduction over the last moment, in dB, and lights while the gate is open.");
const OUT_METER: Help = h("OUT", "The output level, left and right. The lamp latches after an over.\n[Click lamp] Resets it");
const MAP: Help = h("MAP", "The MIDI out mapping. Not built yet: it comes with the finishing pass.");
const OS: Help = h("OVERSAMPLING", "Sets the oversampling of the saturator. Higher settings reduce aliasing at a higher CPU cost (and a little more latency).");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 | 44 => c::SHAPE,
            2 | 51 => c::DRIVE,
            3 | 52 => c::BIAS,
            62 | 63 => c::ASYM,
            8 => SOURCE,
            10 => THRESH,
            11 => RMS,
            12 | 13 => KEY_FILTERS,
            14 | 15 => NOTE,
            25 => SAT_MIX,
            32 => SAT_MODE,
            33 => MORPH,
            40 => DEPTH,
            41 => SPEED,
            27 => DRIFT,
            16 => LOOKAHEAD,
            17 => ATTACK,
            18 => HOLD,
            19 => RELEASE,
            20 => REDUCTION,
            21 => HYST,
            28 => VEL_GATE,
            29 => VEL_SAT,
            34 => ENV_MODE,
            35 => ENV_CYCLE,
            36 | 37 => ENV_LEN,
            38 => ENV_SMOOTH,
            39 => ENV_OFFSET,
            43 | 45 | 46 => OUT_MIDI,
            47 => MIX,
            22 => OUT_GAIN,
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
            "CUE" => CUE,
            "ab" | "A" | "B" => AB,
            "A>B" | "B>A" => COPY,
            "*A" | "*B" => INIT,
            "SAT" => SAT_ON,
            "flip" => FLIP,
            "FREE" | "SYNC" => ENV_CYCLE,
            "in_out" => IN_OUT,
            "PRE-GTE" | "POST-GTE" => STAGE,
            "INV GATE" => INVERT,
            "GTE" | "ENV" | "MAP" => TAB,
            "grid" => GRID,
            "env_shape" => ENV_SHAPE,
            "env_preview" => ENV_PREVIEW,
            "env" => ENV,
            "LIN" | "CRV" => LIN_CRV,
            "SQR" => SQR,
            "scope" => SCOPE,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "plot" => PLOT,
            "draw" => c::DRAW,
            "in_meter" => IN_METER,
            "key_meter" => KEY_METER,
            "gate_meter" => GATE_METER,
            "out_meter" => OUT_METER,
            "map" => MAP,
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
            // A / B is the switch (an id), BYPASS / CUE / STAGE / INVERT are buttons, OS the header dropdown
            if ["ab", "bypass", "cue", "stage", "invert", "os", "sat_on", "morph_flip"].contains(&id) {
                continue;
            }
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n} ({id})");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "BYPASS", "os", "CUE", "ab", "A>B", "B>A", "*A", "*B", "SAT", "flip", "FREE", "SYNC", "PRE-GTE",
            "POST-GTE", "INV GATE", "GTE", "ENV", "MAP", "grid", "env_shape", "env_preview", "env", "LIN", "CRV", "SQR", "scope", "SRC", "WAVE", "WIN", "CEIL", "plot", "draw",
            "in_meter", "key_meter", "gate_meter", "in_out", "out_meter", "map",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }
}
