//! Help overlay for SatEQ: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`; the copy is drafted in docs/internal/helpcopy/sateq.md and common.md. The sidebar edits the
//! selected band of the selected set, so every band's slots map to the same bubbles.

use super::{bbase, Gui};
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const INIT: Help = h("INIT", "Resets every setting to the INIT preset.");
const AB: Help = h("A | B", "Switches between two complete EQ settings, for quick comparisons.");
const COPY: Help = h("A>B", "Copies the current scene over the other one.");
const RESET: Help = h("RESET", "Resets the current scene.");
const SPEC: Help = h("OFF | SPEC", "Turns the spectrum analyzer off or on.");
const SPEED: Help = h("ANALYZER SPEED", "Sets how quickly the analyzer responds. [RMS] shows a smooth average; [FAST] follows every transient.");
const OS: Help = h("OVERSAMPLING", "Sets the oversampling. Mainly matters for saturating bands, where higher settings reduce aliasing at a higher CPU cost.");
const SETS: Help = h(
    "SUM (MID) | SIDE",
    "Selects which set of bands is edited. [SUM] processes the stereo signal as a whole; switch it to [MID] to treat the center and the sides ([SIDE]) separately.\n[Right-click first tab] Switches between [SUM] and [MID]",
);
const SOLO: Help = h("B.SOLO", "Plays the selected band on its own, to hear exactly what it affects. Follows the band selection.");
const EQ_GRAPH: Help = h("EQ GRAPH", "Shows the EQ response of both sets over the spectrum.\n[Drag the curve] Brings in the nearest unused band of 2-6 at the pointer");
const BAND_ON: Help = h("BAND", "Turns the band on or off.");
const BAND_TAB: Help = h("BAND", "Selects the band to edit in the sidebar. A mark in its corner means the band is saturating.\n[Double-click] Resets the band");
const TYPE_GRID: Help = h("BAND TYPE", "Selects the band's filter type. All eight types are also in the sidebar's type list.");
const TYPE_ROW: Help = h(
    "BAND",
    "Selects the band's filter type: cuts, shelves, bell, allpass, bandpass or notch.\n[Click] Turns the band on / off\n[Click glyph] Shows the type list",
);
const FREQ: Help = h("FREQ", "Sets the band frequency.");
const Q: Help = h("Q", "Sets the band width. Low Q is broad and gentle, high Q is narrow and focused.");
const GAIN: Help = h("dB", "Boosts or cuts the band.");
const SLOPE: Help = h("SLP", "Sets how steeply the cut filter rolls off.");
const WET: Help = h("WET", "Sets the intensity of the filter by blending its effect with the unfiltered signal.");
const DYNAMIC: Help = h(
    "DYNAMIC",
    "Makes the band dynamic: its gain moves with the level of its own frequency range. Available on bells and shelves.\n[Click hamburger] Opens the dynamic page",
);
const THRES: Help = h("THRES", "Sets the level where the band starts to move.");
const RATIO: Help = h("RATIO", "Sets how strongly the band moves past the threshold.");
const ATK: Help = h("ATK", "Sets how quickly the band reacts.");
const REL: Help = h("REL", "Sets how quickly the band returns to its set gain.");
const DYN_METER: Help = h("DYNAMIC METER", "Shows how far the band is moving right now.");
const SATURATE: Help = h(
    "SATURATE",
    "Adds saturation to this band only, so harmonics are added just where the band works.\n[Click hamburger] Opens the saturate page",
);
const DRIVE: Help = h("DRIVE", "Sets how hard the band is pushed into the saturator.");
const OD: Help = h("OD / OVRDRV", "Sets how loud the added harmonics are.");
const SAT_TITLE: Help = h("SATURATE", "Turns the band's saturator on or off.\n[Click X] Returns to the main page");
const SAT_Q: Help = h(
    "SAT Q",
    "Sets how wide a range the saturator works on, relative to the band's own Q. 0 follows the band; lower values widen it, higher values narrow it.",
);
const STAGE: Help = h(
    "STAGE",
    "Selects how the saturation is applied.\n[DELTA-H] adds harmonics while keeping the band's set boost or cut.\n[DELTA] saturates the band's boost or cut itself, so it softens as it gets louder.\n[RESID] adds the harmonics of the band's range, whatever its gain.\n[EXCITE] adds only the upper harmonics, for air and bite.",
);
const DYN_TITLE: Help = h("DYNAMIC", "Turns the band's dynamics on or off.\n[Click X] Returns to the main page");
const GR_GL: Help = h("GR / GL", "Shows how much the band is cutting ([GR]) or lifting ([GL]) right now.");
const GR_DELTA: Help = h("GR DELTA", "Allows listening to only what the dynamics change in the selected band. Follows the band selection.");
const DYN_MODE: Help = h(
    "DYNAMIC MODE",
    "[DOWNWARD] lowers the band gain when the level goes above the threshold. [UPWARD] raises it when the level falls below. [UP+DOWN] does both.",
);
const RANGE: Help = h("RANGE", "Sets the most the band may move.");
const DYN_EXT: Help = h(
    "SIDECHAIN SRC",
    "Selects what the band reacts to: its own signal ([INT]) or the plugin's sidechain input ([EXT]). [EXT] shows a dash when no sidechain is routed.",
);
const READOUTS: Help = h(
    "PK / RMS / CREST / LATENCY",
    "[PK] shows the output peak, [RMS] the average level, [CREST] the difference between them (how punchy the signal is) and [LATENCY] the plugin delay.",
);
const TILT: Help = h("TILT", "Tilts the set's whole spectrum around the pivot: positive values brighten, negative values darken.");
const PIVOT: Help = h("PIVOT", "Sets the frequency the tilt pivots around.");
const SET_GAIN: Help = h("SET GAIN", "Sets the level of the selected set. In mid/side, [SIDE GAIN] widens or narrows the stereo image.");
const GAIN_MATCH: Help = h("GAIN MATCH", "Evens out the output level to match the input level: while it is on, a slow gain follows the difference.");
const OUT_MIX: Help = h("OUT MIX", "Blends the processed signal with the dry one.");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the final output level.");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            2 => OUT_GAIN,
            3 => OUT_MIX,
            5 | 6 => SET_GAIN,
            8 | 9 => TILT,
            10 | 11 => PIVOT,
            n if (bbase(0, 0)..bbase(2, 0)).contains(&n) => match (n - bbase(0, 0)) % 24 {
                0 => BAND_ON,
                1 => TYPE_GRID,
                2 => FREQ,
                3 => Q,
                4 => GAIN,
                5 => SATURATE,
                6 => c::SHAPE,
                7 => DRIVE,
                8 => c::BIAS,
                9 => STAGE,
                10 => OD,
                11 => SAT_Q,
                12 => WET,
                13 => SLOPE,
                14 => DYNAMIC,
                15 => DYN_MODE,
                16 => THRES,
                17 => RATIO,
                18 => ATK,
                19 => REL,
                20 => RANGE,
                21 => c::ASYM,
                22 => DYN_EXT,
                _ => return None,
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
            "init" => INIT,
            "out_meter" => c::OUT_METER,
            "A" | "B" => AB,
            "A>B" | "B>A" => COPY,
            "RESET A" | "RESET B" => RESET,
            "OFF" | "SPEC" => SPEC,
            "RMS" | "SLOW" | "MED" | "FAST" => SPEED,
            "x1" | "x2" | "x4" => OS,
            "SUM" | "MID" | "SIDE" => SETS,
            "B.SOLO" => SOLO,
            "BYPASS" => c::BYPASS,
            "eq_graph" => EQ_GRAPH,
            "band_on" => BAND_ON,
            "band_tab" => BAND_TAB,
            "type_row" => TYPE_ROW,
            "DYNAMIC" => DYNAMIC,
            "dyn_meter" => DYN_METER,
            "SATURATE" => SATURATE,
            "shape_preview" => c::SHAPE,
            "sat_title" => SAT_TITLE,
            "plot" => c::TRANSFER,
            "draw" => c::DRAW,
            "dyn_title" => DYN_TITLE,
            "gr_gl" => GR_GL,
            "GR DELTA" => GR_DELTA,
            "INT" | "EXT" | "EXT -" => DYN_EXT,
            "readouts" => READOUTS,
            "in_out" => c::IN_OUT,
            "GAIN MATCH" => GAIN_MATCH,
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
    use super::super::{FIELDS, NB};

    #[test]
    fn every_param_on_screen_and_every_named_widget_has_copy() {
        let bands = (0..2).flat_map(|s| (0..NB).flat_map(move |b| (0..FIELDS).map(move |f| bbase(s, b) + f)));
        for n in [2, 3, 5, 6, 8, 9, 10, 11].into_iter().chain(bands) {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n}");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "init", "out_meter", "A", "B", "A>B", "B>A", "RESET A", "RESET B",
            "OFF", "SPEC", "RMS", "FAST", "x1", "SUM", "MID", "SIDE", "B.SOLO", "BYPASS", "eq_graph", "band_on", "band_tab", "type_row",
            "DYNAMIC", "dyn_meter", "SATURATE", "shape_preview", "sat_title", "plot", "draw", "dyn_title", "gr_gl", "GR DELTA", "INT", "EXT",
            "EXT -", "readouts", "in_out", "GAIN MATCH",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }

    #[test]
    fn band_slots_map_to_the_same_bubble_in_every_band_and_set() {
        for s in 0..2 {
            for b in 0..NB {
                assert_eq!(copy(&HelpKey::Slot(bbase(s, b) + 2)).unwrap().title, "FREQ");
                assert_eq!(copy(&HelpKey::Slot(bbase(s, b) + 22)).unwrap().title, "SIDECHAIN SRC");
            }
        }
    }
}
