//! Help overlay for SatXComp: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`; the copy is drafted in docs/internal/helpcopy/satxcomp.md (the compressor cells as SatComp's,
//! satcomp.md) and common.md. The band cells show the selected band, so every band's slots map to the same bubbles.

use super::{band_base, Gui};
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const SIDECHAIN: Help = h(
    "SIDECHAIN",
    "Keys every band's compressor from the plugin's sidechain input instead of the signal itself, for dynamic-EQ style ducking. Lights red when no sidechain is routed to the plugin.\nOpens the sidechain controls under the spectrum, and [KEY MIX] takes the place of [FF>FB].",
);
const EQ: Help = h(
    "EQ",
    "Opens the EQ page: a 5-band EQ with tilt after the compressors.\n[Click] Shows / hides the EQ page\n[Click square] Bypasses the EQ (lit = something is active, X = bypassed)",
);
const SPECTRUM: Help = h(
    "SPECTRUM",
    "Shows the spectrum split into the four bands. Gain reduction is drawn in the accent color, gain increase in its inverse.\nEach band handle shows the band's in/out difference (top bar), its lift (bar above) and its reduction (bar below).\n[Click] Selects a band\n[Drag handle] Moves a crossover",
);
const SC: Help = h("SC", "Sets the level of the sidechain key going into the detectors. Raise it to make a quiet key trigger more compression.");
const SC_HP_LP: Help = h("HP / LP", "Filters the sidechain key so the compressors react only to part of its spectrum, e.g. just the kick drum's low end.");
const SC_SOLO: Help = h("SOLO", "Allows listening to the filtered sidechain key on its own, to tune [SC], [HP] and [LP].");
const XOV: Help = h("XOV", "Sets the crossover frequency between two neighboring bands.");
const XOV_SLOPE: Help = h(
    "SLOPE",
    "Sets how steep the crossover is. Gentle slopes blend the bands smoothly; steep slopes keep them more separate.\n[Click] Shows the slope list",
);
const LAHEAD: Help = h("L.AHEAD", "Lets all compressors see the incoming signal early, so they can catch fast transients cleanly. Adds latency.");
const BAND_TAB: Help = h("BAND", "Selects the band the cells below edit, and shows its frequency range.\n[Click square] Turns the band's processing on / off");
const BAND_DELTA: Help = h("DELTA", "Allows listening to only what this band's processing changes.");
const BAND_SOLO: Help = h("SOLO", "Plays this band on its own.");
const GR_METER: Help = h(
    "GR METER",
    "Shows how much the band's compressor is changing the level. In [DWNWARD] the reduction grows from the top, in [UPWARD] the lift rises from the bottom in the gain color, and in [UP/DWN] both grow from the center.\n[Click] Cycles the meter range",
);
const BAND_VU: Help = h("BAND LEVEL", "Shows the band's level after its saturator.");
const THRESH: Help = h("THRESH", "Sets the level where compression starts. Lower values compress more of the signal.");
const RATIO: Help = h("RATIO", "Sets how strongly the level is reduced above the threshold. 2:1 is gentle, 10:1 and up is close to limiting, [INF] is a limiter.");
const ATTACK: Help = h("ATTACK", "Sets how quickly the compressor reacts. Short attack tames transients, longer attack lets them punch through.");
const RELEASE: Help = h(
    "RELEASE",
    "Sets how quickly the compressor lets go. Short release sounds lively and can pump, long release sounds smoother.\nAt its maximum, [AUTO] adapts the release to the material.",
);
const COMP_MODE: Help = h(
    "COMP MODE",
    "[DWNWARD] turns loud parts down, as a classic compressor does. [UPWARD] lifts quiet parts below the threshold, up to [RANGE]. [UP/DWN] does both.\n[Click] Cycles the modes",
);
const RANGE: Help = h("RANGE", "Sets the most the upward mode may lift quiet material.");
const KNEE: Help = h("KNEE", "Sets how gradually compression sets in around the threshold. 0 dB is a hard knee; wider knees sound softer and more transparent.");
const K_SHAPE: Help = h("K.SHAPE", "Shapes the curve inside the knee. Low values ease in gradually; higher values hold off longer and then bend more firmly.");
const PEAK_RMS: Help = h("PEAK>RMS", "Blends the detector from peak (reacts to every transient) to RMS (follows the average level, smoother and more musical).");
const SPEED: Help = h("SPEED", "Scales attack and release together. Lower values make the compressor react faster, higher values slower; 50 % uses the times as set.");
const FF_FB: Help = h("FF>FB", "Blends the detection from feed-forward (precise, modern) to feedback (smoother, vintage-style). Replaced by [KEY MIX] while [SIDECHAIN] is on.");
const KEY_MIX: Help = h("KEY MIX", "Blends what the detectors hear, from the signal itself (0 %) to the sidechain key (100 %). One value for all bands.");
const GR_DIST: Help = h("GR DIST", "Adds saturation that follows the gain reduction: the harder the compressor works, the more grit it adds.");
const COMP_MIX: Help = h("COMP MIX", "Blends this band's compressed signal with the dry signal, for parallel compression per band.");
const CMP_GAIN: Help = h("CMP GAIN", "Sets this band's level after its compressor, as makeup gain.");
const EQ_BAND: Help = h("EQ BAND", "Turns the EQ band on or off. Shows the band's filter type while on.\n[Double-click] Resets the band");
const EQ_TYPE: Help = h(
    "BAND TYPE",
    "Selects the filter type of the band: cuts, shelves, bell, or allpass / bandpass / notch for more creative shaping (blend these with [EQ MIX]).",
);
const EQ_Q: Help = h("Q", "Sets the band width. Low Q is broad and gentle, high Q is narrow and focused.");
const EQ_FREQ: Help = h("FREQ", "Sets the band frequency.");
const EQ_GAIN: Help = h("GAIN", "Boosts or cuts the band. Shows --- on types without gain.");
const EQ_TILT: Help = h("TILT", "Tilts the whole spectrum around the pivot: positive values brighten, negative values darken.");
const EQ_PIVOT: Help = h("PIVOT", "Sets the frequency the tilt pivots around.");
const EQ_MIX: Help = h("EQ MIX", "Blends the EQ'd signal with the signal before the EQ. Useful with notch, bandpass and allpass for subtle phase color.");
const EQ_OUT: Help = h("EQ GAIN", "Sets the level after the EQ.");
const EQ_IO: Help = h("I>O", "Shows the level difference between the EQ input and output.");
const EQ_GRAPH: Help = h("EQ GRAPH", "Shows the response of the 5-band EQ.");
const MIX: Help = h("MIX", "Blends the processed signal with the dry one for the whole plugin.");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the final output level.");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 | 2 | 9 => XOV,
            106..=108 => XOV_SLOPE,
            4 => LAHEAD,
            5 => MIX,
            6 => OUT_GAIN,
            111 => SC,
            112 | 113 => SC_HP_LP,
            114 => KEY_MIX,
            160..=163 => RANGE,
            164..=167 => c::ASYM,
            145 => EQ_TILT,
            146 => EQ_PIVOT,
            147 => EQ_MIX,
            148 => EQ_OUT,
            120..=144 => match (n - 120) % 5 {
                0 => EQ_BAND,
                1 => EQ_TYPE,
                2 => EQ_FREQ,
                3 => EQ_Q,
                _ => EQ_GAIN,
            },
            n if (band_base(0)..band_base(4)).contains(&n) => match (n - band_base(0)) % 24 {
                0 => BAND_TAB,
                1 => BAND_SOLO,
                2 => BAND_DELTA,
                3 => c::SHAPE,
                4 => c::DRIVE,
                5 => c::BIAS,
                6 => c::TONE,
                7 => c::SAT_MIX,
                8 => c::SAT_GAIN,
                9 => THRESH,
                10 => RATIO,
                11 => ATTACK,
                12 => RELEASE,
                13 => SPEED,
                14 => KNEE,
                15 => K_SHAPE,
                16 => PEAK_RMS,
                17 => FF_FB,
                18 => GR_DIST,
                19 => COMP_MIX,
                20 => CMP_GAIN,
                21 | 22 => c::SAT_HP_LP,
                _ => COMP_MODE,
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
            "SIDECHAIN" => SIDECHAIN,
            "EQ" => EQ,
            "LIM" => c::LIM,
            "out_meter" => c::OUT_METER,
            "DELTA" => c::DELTA,
            "BYPASS" => c::BYPASS,
            "readouts" => c::READOUTS,
            "x1" | "x2" | "x4" => c::OVERSAMPLING,
            "xov_slope" => XOV_SLOPE,
            "spectrum" => SPECTRUM,
            "scope_icon" => c::SCOPE_ICON,
            "scope" => c::SCOPE_VIEW,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "sc_solo" => SC_SOLO,
            "band_tab" => BAND_TAB,
            "band_delta" => BAND_DELTA,
            "band_solo" => BAND_SOLO,
            "plot" => c::TRANSFER,
            "draw" => c::DRAW,
            "band_vu" => BAND_VU,
            "gr_meter" => GR_METER,
            "DWNWARD" | "UPWARD" | "UP/DWN" => COMP_MODE,
            "gm_readout" | "GAIN MATCH" => c::GAIN_MATCH,
            "in_out" => c::IN_OUT,
            "eq_band" => EQ_BAND,
            "eq_io" => EQ_IO,
            "eq_graph" => EQ_GRAPH,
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
        let globals = [1, 2, 9, 106, 107, 108, 4, 5, 6, 111, 112, 113, 114, 145, 146, 147, 148];
        let bands = (0..4).flat_map(|b| (0..24).map(move |o| band_base(b) + o));
        for n in globals.into_iter().chain(bands).chain(120..=144).chain(160..=167) {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n}");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "SIDECHAIN", "EQ", "LIM", "out_meter", "DELTA", "BYPASS",
            "readouts", "x1", "xov_slope", "spectrum", "scope_icon", "scope", "SRC", "WAVE", "WIN", "CEIL", "sc_solo", "band_tab",
            "band_delta", "band_solo", "plot", "draw", "band_vu", "gr_meter", "DWNWARD", "gm_readout", "GAIN MATCH", "in_out", "eq_band",
            "eq_io", "eq_graph",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }

    #[test]
    fn band_slots_map_to_the_same_bubble_in_every_band() {
        for b in 0..4 {
            assert_eq!(copy(&HelpKey::Slot(band_base(b) + 9)).unwrap().title, "THRESH");
            assert_eq!(copy(&HelpKey::Slot(band_base(b) + 22)).unwrap().title, "HP / LP");
            assert_eq!(copy(&HelpKey::Slot(band_base(b) + 23)).unwrap().title, "COMP MODE");
        }
    }
}
