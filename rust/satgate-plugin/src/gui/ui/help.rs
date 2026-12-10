//! Help overlay for SatGate: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`. Pass-3 copy: to be drafted properly in docs/internal/helpcopy/satgate.md with the release pass.

use super::Gui;
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const SOURCE: Help = h("SOURCE", "What opens the gate: the input ([DRY]), the sidechain bus ([EXT]), held [MIDI] notes, or [ARP]: an internal square at RATE, open for DUTY of each step.\n[Click] The list");
const CUE: Help = h("CUE", "Listen to the key: the output is what the detector hears, after HPF / LPF (DRY / EXT), so the filters can be set by ear. Switch it off again to hear the gate.");
const RETRIG: Help = h("RETRIG", "ARP: each MIDI note (past NOTE / CH) restarts the cycle, so the arp or envelope loop starts on the hit instead of following the host's clock. [SYNC] then sets the length of a cycle only.");
const NOTE: Help = h("NOTE", "MIDI (and ARP RETRIG): only this note opens the gate ([ANY] = every note).\n[Drag / wheel] Steps\n[Right-click] The list (notes by octave)");
const CH: Help = h("CH", "MIDI: the channel the gate listens on ([ANY] = every channel). While a note is down the faint bar shows its velocity.\n[Right-click] The list");
const MIDI_MON: Help = h("MIDI", "The last note the plug-in received, and its channel; the tag flashes on each one (dim = NOTE / CH turn it away). A quick check that the host sends MIDI here: most synths do not pass MIDI on, use a MIDI send from the synth's track.");
const SC: Help = h("EXT SC", "The host's sidechain bus, left and right (it reads NO SC while the host sends none). SOURCE EXT keys the gate from it.");
const MIDI_MAP: Help = h("MIDI MAP", "Shows the MIDI out page: the map graph in place of the scope, its settings in the hub. Click again for the gate page.");
const MAP: Help = h("MIDI MAP", "The detector level (across; velocity sources: the velocity) to what MIDI OUT sends (up). The accent line is the live input, the dot what it sends.\n[Drag a handle] (IN LO, OUT LO) / (IN HI, OUT HI)\n[Wheel] CURVE");
const IN_OUT: Help = h("I>O", "The output level against the input level over the last moment, in dB: how much the gate, the sat and COMP changed the loudness.");
const IN_METER: Help = h("I", "The input level, left and right, with THRESHOLD (accent) and the close level (faint) marked. The readout is the highest peak of the last moment.\n[Drag] THRESHOLD (DRY / EXT): it jumps to the pointer\n[Shift+drag] Fine\n[Double-click] THRESHOLD back to its default\n[Right-click] Cycles the meter range");
const KEY_METER: Help = h("K", "The key as the detector reads it, after HPF / LPF and RMS SIZE, against the threshold (MIDI and ARP show the gate itself). The square lights while the gate is open.\n[Drag] THRESHOLD (DRY / EXT)\n[Right-click] Cycles the meter range");
const GATE_METER: Help = h("G", "The gain the gate takes off, hanging from the top (nothing taken = empty). The square lights while it takes more than 1 dB.\n[Right-click] Cycles the meter range");
const OUT_METER: Help = h("O", "The output level, left and right. The readout is the highest peak of the last moment; it turns accent after an over and holds until clicked.\n[Drag bars] OUT GAIN (the notches mark it)\n[Double-click bars] Resets OUT GAIN\n[Click readout] Resets the clip hold\n[Right-click] Cycles the meter range");
const THRESH: Help = h("THRESHOLD", "The key level that opens the gate. It is marked on the I and K meters and on the scope; drag either meter, or the scope, up / down to set it.");
const RMS: Help = h("RMS SIZE", "How the key's level is read: [PEAK] follows every peak, longer windows read the body of the sound and ignore short spikes.");
const IN_GAIN: Help = h("IN GAIN", "The level into the plug-in, dB, before the gate and the sat (and the key, for DRY).");
const LOOKAHEAD: Help = h("L.AHEAD", "Delays the audio (not the key) so the gate is already open when a hit arrives: no clipped attacks. Adds latency.");
const KEY_FILTERS: Help = h("HPF / LPF", "Filters the key, not the audio: raise [HPF] so a bass line does not open a hi-hat gate, lower [LPF] to ignore cymbals on a kick.");
const KEY_VIZ: Help = h("KEY FILTERS", "The response of HPF and LPF over the key's spectrum; a dot marks each cutoff.\n[Drag a dot sideways] The cutoff (the ends are OFF)\n[Double-click a dot] Resets that cutoff");
const GATE_OP: Help = h("GATE | ENVELOPE", "What happens when the key fires. [GATE] opens and closes with ATTACK / HOLD / RELEASE; [ENVELOPE] plays the drawn envelope instead: the same key (or note, or ARP clock) triggers it, REDUCTION is its floor.");
const ATTACK: Help = h("ATTACK", "How fast the gate opens.");
const HOLD: Help = h("HOLD", "How long the gate stays open after the key falls under the close level, before it releases.");
const RELEASE: Help = h("RELEASE", "How fast the gate closes, down to REDUCTION.");
const REDUCTION: Help = h("REDUCTION", "How far a closed gate turns the signal down. [-INF] closes it fully; a few dB only lowers the spill between hits.");
const HYST: Help = h("HYSTERESIS", "The gate closes this far under THRESHOLD, so a signal hovering around it does not chatter.");
const VOL_GATE: Help = h("VOL>GATE", "How much the hit's loudness (MIDI: its velocity) sets how far the gate opens. 0 = every hit opens fully; 100 = a soft hit opens it only a little. The faint accent bar is that loudness live: set VOL SPEED by watching it.");
const VOL_SAT: Help = h("VOL>SAT", "How much the hit's loudness (MIDI: its velocity) scales the push of DEPTH: hard hits get dirtier. The faint accent bar is that loudness live.");
const VOL_SPEED: Help = h("VOL SPEED", "How quickly the loudness behind VOL>GATE / VOL>SAT is read: slow follows the body of a hit, fast grabs every transient.");
const INVERT: Help = h("INV GATE", "Turns the gate into a ducker: the signal drops while the key is over the threshold.");
const MIX: Help = h("MIX", "Blends the processed signal with the dry input (latency-aligned). The faint bar is the share.");
const OUT_GAIN: Help = h("OUT GAIN", "The final output level, dB.");
const OUT_MIDI: Help = h(
    "MIDI OUT",
    "Sends a note each time the gate opens, on NOTE / CH: [AUDIO] no MIDI; [MIDI] MIDI only, the audio passes through untouched; [BOTH] the processed audio and the MIDI. The note comes with the hit as heard (L.AHEAD included) and ends when the gate closes, or after NOTE LEN. The MIDI MAP page sets its velocity or a controller.\nREAPER and Bitwig take MIDI from an audio effect; Live and Logic do not.",
);
const LEN_MS: Help = h("LEN / MS", "SYNC: click to switch LEN between a note division and ms (MS). In FREE it is always ms.");
const MAP_MODE: Help = h("FIXED / MAPPED", "[FIXED] every note at VELOCITY. [MAPPED] the hit's level (MIDI / ARP RETRIG: the incoming velocity) through the graph: as the note's velocity ([TARGET] VEL), or as a controller sent while the gate is open (CC, AT, PB).");
const MAP_TARGET: Help = h("TARGET", "What MAPPED sends: [VEL] the note's velocity (the hit's peak over its first moment), [CC] a controller (CC#), [AT] channel aftertouch, [PB] pitch bend. The controllers return to OUT LO when the gate closes.");
const MAP_CC: Help = h("CC#", "The controller number TARGET CC sends (74 = cutoff on many synths).");
const MAP_VEL: Help = h("VELOCITY", "The notes' velocity in FIXED (and with MAPPED controllers).");
const MUTE: Help = h("MUTE", "Silences the audio out while the gate, the MAP and MIDI OUT keep working: drums on a track triggering a sampler on the same track. BYPASS overrides it.");
const NOTE_LEN: Help = h("NOTE LEN", "How long each note lasts. [GATE] until the gate closes.");
const MAP_IN: Help = h("LO / HI (IN)", "The detector levels (dB) that map to the bottom and the top of the output: a hit at IN LO sends OUT LO, at IN HI OUT HI. Also the graph's handles, across.");
const MAP_OUT: Help = h("OUT LO / OUT HI", "The output range, % of the target's span (velocity 1..127, CC / AT 0..127, PB the full bend). Also the graph's handles, up and down. HI under LO turns it upside down.");
const MAP_CURVE: Help = h("CURVE", "Bends the map: positive lifts the soft hits, negative saves the top for the hard ones.\n[Wheel on the graph] Sets it");
const MAP_SMOOTH: Help = h("SMOOTH", "Slews the controller (CC / AT / PB), against zipper steps.");
const ENV_MODE: Help = h("ENV MODE", "[Top row] opens the list, [bottom row] drag up / down steps. [ONE-SHOT] plays once over LEN per trigger; [RETRIG] loops while the gate is open and restarts on each trigger; [LOOP] loops on the RATE clock while open; [CYCLE] loops on the RATE clock whatever the gate does.");
const RATE: Help = h("FREE / SYNC RATE", "The clock of ARP and of the LOOP / CYCLE envelopes: in Hz ([FREE]) or a note division at the host tempo ([SYNC]; SYNC also sets LEN in divisions).");
const DUTY: Help = h("DUTY", "ARP: how much of each step the gate is open. ENVELOPE: leans the drawing earlier or later in its loop.");
const SMOOTH: Help = h("SMOOTH", "Rounds off the square's and the drawing's corners, against clicks.");
const ENV_LEN: Help = h("LEN", "How long the drawing takes, in ms, or a note division in [SYNC] (ONE-SHOT, RETRIG). LOOP and CYCLE take their time from RATE.");
const ENV_OFFSET: Help = h("DLY", "Moves the drawing's start against the hit as heard: positive waits, negative (with L.AHEAD) starts before the hit.");
const ENV_EDIT: Help = h("ENVELOPE", "The envelope over its length, from closed (bottom) to open (top), over the dim scope.\n[Click] Adds a point (on the grid per [LOCK] / [SNAP] / [FREE])\n[Drag] Moves a point or bends a segment by its hollow handle\n[Double-click] Removes a point / straightens a bend\n[Shift] Placing and moving ignore the grid\n[SQR] Click or drag paints each grid cell's level");
const ENV_SHAPE: Help = h("SHAPE", "Ready envelopes. Switching keeps the edits of the one you leave; adding or removing a point on a stock shape turns it into CUSTOM.\n[Wheel] Steps");
const ENV_GRID: Help = h("GRID", "The editor's time grid: steps across the length (SQR paints this many cells; OFF = 16).\n[LOCK] points land on a line [SNAP] they snap near one [FREE] no grid");
const ENV_PREVIEW: Help = h("ENVELOPE", "The drawing, small, with the playhead.\n[Double-click] The selected shape's factory form");
const LIN_CRV: Help = h("LIN / CRV / SQR", "Straight segments, a smooth curve through the points, or steps (one level per GRID cell).");
const SCOPE: Help = h(
    "SCOPE",
    "The output; what the gate removed is drawn on top in the accent color. The faint line is the key as the detector reads it. [THR] marks the threshold, [CLOSE] the close level.\n[Drag up/down] THRESHOLD (DRY / EXT)\n[Drag left/right] The time window ([WIN])",
);
const DISPLAY: Help = h("DISPLAY", "How the scope draws the wave: [FILL], [LINE] or [OFF] (the key line and the guides stay).");
const SAT_ON: Help = h("SAT", "Switches the saturator on or off. Off, the signal passes clean at the same latency.");
const STAGE: Help = h("PRE-GTE / POST-GTE", "Where the saturator sits. [PRE-GTE] saturates first, so the gate also cuts the distortion's tail. [POST-GTE] gates first, so the saturator shapes the gated hits.\n[Click] Flips it");
const MODE: Help = h(
    "MODE",
    "Where the hits push the saturator, DEPTH far: [MORPH] walks TUBE > DIODE > SINE FOLD > TRI FOLD, [DRIVE] more of the shape, [CLIP] towards a hard clip, [FOLD] towards a sine fold. Under the line, the odd ones: [PHASE] a phase wobble, [BIAS] an uneven tilt, [CRUSH] bits and rate, [RECT] rectified.\n[Click] The list\n[Wheel] Steps",
);
const DEPTH: Help = h("DEPTH", "How far the gate's opening (or the drawn envelope) pushes the saturator towards MODE. 0 = a static saturator. The faint bar shows the push as it moves.");
const COMP: Help = h("COMP", "A one-knob compressor after the gate and the sat. The accent bar behind it is its gain reduction (full = 12 dB).");
const COMP_SPEED: Help = h("SPEED", "COMP's timing: slow = glue (the hits breathe), fast = flatten (tight, level hits).");
const PLOT: Help = h("SATURATOR", "The shape at DRIVE (and the push); the accent stretch is the level reaching it.");
const OS: Help = h("OVERSAMPLING", "Oversampling for the saturator: OFF (1x) by default for no added latency; 2x / 4x tame the aliasing of the folding modes at a little latency and CPU.");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 => c::SHAPE,
            2 => c::DRIVE,
            7 => OS,
            8 => SOURCE,
            9 => CUE,
            10 => THRESH,
            11 => RMS,
            12 | 13 => KEY_FILTERS,
            14 => NOTE,
            15 => CH,
            16 => LOOKAHEAD,
            17 => ATTACK,
            18 => HOLD,
            19 => RELEASE,
            20 => REDUCTION,
            21 => HYST,
            22 => OUT_GAIN,
            23 => SAT_ON,
            28 => VOL_GATE,
            29 => VOL_SAT,
            30 => INVERT,
            31 => STAGE,
            34 => ENV_MODE,
            36 | 37 => ENV_LEN,
            39 => ENV_OFFSET,
            43 | 45 | 46 => OUT_MIDI,
            47 => MIX,
            48 => IN_GAIN,
            49 => RETRIG,
            50 => GATE_OP,
            53 | 54 | 55 => RATE,
            56 => DUTY,
            57 => SMOOTH,
            58 => VOL_SPEED,
            59 => MODE,
            60 => DEPTH,
            61 => COMP,
            64 => COMP_SPEED,
            65 => LEN_MS,
            66 => MAP_MODE,
            67 => MAP_TARGET,
            68 => MAP_CC,
            69 => MAP_VEL,
            70 | 71 => MAP_IN,
            72 | 73 => MAP_OUT,
            74 => MAP_CURVE,
            75 => MAP_SMOOTH,
            76 => NOTE_LEN,
            77 => MUTE,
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
            "RETRIG" => RETRIG,
            "SAT" => SAT_ON,
            "PRE-GTE" | "POST-GTE" => STAGE,
            "INV GATE" => INVERT,
            "MUTE" => MUTE,
            "FREE" | "SYNC" => RATE,
            "MIDI MAP" => MIDI_MAP,
            "map" => MAP,
            "in_out" => IN_OUT,
            "sc" => SC,
            "midi_mon" => MIDI_MON,
            "in_meter" => IN_METER,
            "key_meter" => KEY_METER,
            "gate_meter" => GATE_METER,
            "out_meter" => OUT_METER,
            "key_viz" => KEY_VIZ,
            "env_edit" => ENV_EDIT,
            "env_shape" => ENV_SHAPE,
            "env_mode_cell" => ENV_MODE,
            "env_grid" | "LOCK" | "SNAP" => ENV_GRID,
            "env_preview" => ENV_PREVIEW,
            "LIN" | "CRV" | "SQR" => LIN_CRV,
            "scope" => SCOPE,
            "DISPLAY" => DISPLAY,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "plot" => PLOT,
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
            if id == "bypass" {
                continue;
            }
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n} ({id})");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "BYPASS", "os", "CUE", "RETRIG", "SAT", "PRE-GTE", "POST-GTE", "INV GATE", "FREE", "SYNC", "MIDI MAP", "map", "in_out", "sc", "midi_mon", "in_meter",
            "key_meter", "gate_meter", "out_meter", "key_viz", "env_edit", "env_shape", "env_mode_cell", "env_grid", "LOCK", "SNAP", "env_preview", "LIN", "CRV", "SQR", "scope", "DISPLAY", "SRC", "WAVE", "WIN", "CEIL", "plot",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }
}
