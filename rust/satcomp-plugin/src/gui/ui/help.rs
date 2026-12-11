//! Help overlay for SatComp: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`; the copy is drafted in docs/internal/helpcopy/satcomp.md and common.md.

use super::Gui;
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const SIDECHAIN: Help = h(
    "SIDECHAIN",
    "Keys the compressor from the plugin's sidechain input instead of the signal itself. Lights red when no sidechain is routed to the plugin.\nOpens the sidechain controls under the compressor graph, and [KEY MIX] takes the place of [FF>FB].",
);
const SAT_ON: Help = h(
    "SAT",
    "Turns the saturator on or off. Off, the signal passes it untouched (its settings stay, dimmed) and the latency stays the same, so switching never shifts the timing.",
);
const EQ: Help = h(
    "EQ",
    "Opens the EQ page: a 3-band EQ with tilt before the compressor ([PRE-COMP]) and another after it ([POST-COMP]).\n[Click] Shows / hides the EQ page\n[Click square] Bypasses the whole EQ module (lit = a band is active, X = bypassed)",
);
const COMP_PLOT: Help = h(
    "COMPRESSOR",
    "Shows the compressor curve with the live level moving along it. In [UPWARD] and [UP/DWN] the area being lifted is filled in the gain color, and the readout shows [UP] instead of [GR].",
);
const SCOPE_VIEW: Help = h(
    "SCOPE",
    "Shows the output waveform, with gain reduction drawn on top in the accent color and gain lift in the inverted accent color. The dashed [THR] line is the threshold.\n[Drag up/down] Sets [THRESH]\n[Drag left/right] Sets the time window ([WIN])",
);
const SCOPE_DISPLAY: Help = h("DISPLAY", "Sets how the scope draws the wave: filled, as a line, or off (the threshold line stays).\n[Click] Cycles [FILL], [LINE] and [OFF]");
const SC: Help = h("SC", "Sets the level of the sidechain key going into the detector. Raise it to make a quiet key trigger more compression.");
const SC_HP_LP: Help = h("HP / LP", "Filters the sidechain key so the compressor reacts only to part of its spectrum, e.g. just the kick drum's low end.");
const SC_SOLO: Help = h("SOLO", "Allows listening to the filtered sidechain key on its own, to tune [SC], [HP] and [LP].");
const GR_METER: Help = h(
    "GR METER",
    "Shows how much the compressor is changing the level. In [DWNWARD] the reduction grows from the top, in [UPWARD] the lift rises from the bottom in the gain color, and in [UP/DWN] both grow from the center.\n[Click] Cycles the meter range",
);
const SAT_LEVEL: Help = h(
    "SAT LEVEL",
    "Shows the level after the saturator, which is what the compressor hears. The accent line marks [THRESH]. Turns to the accent color when it clips.\n[Click / drag] Sets [THRESH] at the pointer (shift = fine)\n[Double-click] Resets [THRESH]",
);
const THRESH: Help = h("THRESH", "Sets the level where compression starts. Lower values compress more of the signal.");
const RATIO: Help = h("RATIO", "Sets how strongly the level is reduced above the threshold. 2:1 is gentle, 10:1 and up is close to limiting, [INF] is a limiter.");
const ATTACK: Help = h("ATTACK", "Sets how quickly the compressor reacts. Short attack tames transients, longer attack lets them punch through.");
const RELEASE: Help = h(
    "RELEASE",
    "Sets how quickly the compressor lets go. Short release sounds lively and can pump, long release sounds smoother.\nAt its maximum, [AUTO] adapts the release to the material.",
);
const COMP_MODE: Help = h(
    "COMP MODE",
    "[DWNWARD] turns loud parts down, as a classic compressor does. [UPWARD] lifts quiet parts below the threshold, up to [RNGE]. [UP/DWN] does both.\n[Click] Cycles the modes",
);
const RNGE: Help = h("RNGE", "Sets the most the upward mode may lift quiet material.");
const KNEE: Help = h("KNEE", "Sets how gradually compression sets in around the threshold. 0 dB is a hard knee; wider knees sound softer and more transparent.");
const SHPE: Help = h("SHPE", "Shapes the curve inside the knee. Low values ease in gradually; higher values hold off longer and then bend more firmly.");
const PEAK_RMS: Help = h("PEAK>RMS", "Blends the detector from peak (reacts to every transient) to RMS (follows the average level, smoother and more musical).");
const LOW_CUT: Help = h("LOW CUT", "Filters low end out of the detector only, so bass does not make the compressor pump. The audio itself is not filtered.");
const LAHEAD: Help = h("L.AHEAD", "Lets the compressor see the incoming signal early, so it can catch fast transients cleanly. Adds latency.");
const SPEED: Help = h("SPEED", "Scales attack and release together. Lower values make the compressor react faster, higher values slower; 50 % uses the times as set.");
const FF_FB: Help = h("FF>FB", "Blends the detection from feed-forward (precise, modern) to feedback (smoother, vintage-style). Replaced by [KEY MIX] while [SIDECHAIN] is on.");
const KEY_MIX: Help = h("KEY MIX", "Blends what the detector hears, from the signal itself (0 %) to the sidechain key (100 %).");
const GR_DIST: Help = h("GR DIST", "Adds saturation that follows the gain reduction: the harder the compressor works, the more grit it adds.");
const EQ_TABS: Help = h(
    "PRE-COMP / POST-COMP",
    "Selects which EQ the page edits: before the compressor (shapes what it reacts to and what it saturates) or after it (final tone).\n[Click square] Bypasses that EQ",
);
const EQ_GRAPH: Help = h(
    "EQ GRAPH",
    "Shows the response of the selected EQ, with the tilt amount in the corner.\n[Drag node] Sets frequency and gain\n[Drag brackets] Sets the Q of the node clicked last (closed = narrow, open = broad)\n[Wheel] Sets the Q of the nearest node\n[Drag pivot line] Sets the pivot\n[Drag elsewhere] Sets the tilt\n[Double-click] Resets a node, the pivot or the tilt",
);
const EQ_TYPE: Help = h("BAND TYPE", "Selects the filter type of the band. Shelves and bells use [GAIN]; the cut filters ignore it.");
const EQ_FREQ: Help = h("FREQ", "Sets the band frequency.");
const EQ_GAIN: Help = h("GAIN", "Boosts or cuts the band. Shows --- on cut filters, which have no gain.");
const EQ_Q: Help = h("Q", "Sets the band width. Low Q is broad and gentle, high Q is narrow and focused.");
const EQ_TILT: Help = h("TILT", "Tilts the whole spectrum around the pivot: positive values brighten (lows down, highs up), negative values darken.");
const EQ_PIVOT: Help = h("PIVOT", "Sets the frequency the tilt pivots around.");
const EQ_OUT: Help = h("OUT GAIN", "Sets the level after this EQ, to make up for boosts or cuts.");
const MAKEUP: Help = h("MAKEUP", "Brings the level back up after compression.");
const MIX: Help = h("MIX", "Blends the processed signal with the dry one, for parallel compression. Lower values keep more of the original dynamics.");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the final output level.");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 => c::SHAPE,
            2 => c::DRIVE,
            3 => c::BIAS,
            69 => c::ASYM,
            4 | 5 => c::SAT_HP_LP,
            6 => c::TONE,
            25 => c::SAT_MIX,
            27 => c::SAT_GAIN,
            8 => THRESH,
            9 => RATIO,
            10 => ATTACK,
            11 => RELEASE,
            70 => COMP_MODE,
            71 => RNGE,
            13 => KNEE,
            14 => SHPE,
            15 => PEAK_RMS,
            16 => LOW_CUT,
            59 => LAHEAD,
            12 => SPEED,
            18 => FF_FB,
            67 => KEY_MIX,
            19 => GR_DIST,
            64 => SC,
            65 | 66 => SC_HP_LP,
            20 => MAKEUP,
            21 => MIX,
            22 => OUT_GAIN,
            // EQ page, per set: 29 + set * 15; band b at + b * 4 (type, freq, gain, q), then tilt, pivot, out gain
            29..=58 => match (n - 29) % 15 {
                12 => EQ_TILT,
                13 => EQ_PIVOT,
                14 => EQ_OUT,
                k => [EQ_TYPE, EQ_FREQ, EQ_GAIN, EQ_Q][k % 4],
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
            "LIM" => c::LIM,
            "out_meter" => c::OUT_METER,
            "x1" | "x2" | "x4" => c::OVERSAMPLING,
            "SAT" => SAT_ON,
            "SIDECHAIN" => SIDECHAIN,
            "EQ" => EQ,
            "DELTA" => c::DELTA,
            "BYPASS" => c::BYPASS,
            "plot" => c::TRANSFER,
            "draw" => c::DRAW,
            "ccurve" => COMP_PLOT,
            "scope_icon" => c::SCOPE_ICON,
            "scope" => SCOPE_VIEW,
            "scope_display" => SCOPE_DISPLAY,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "SOLO" => SC_SOLO,
            "gr_meter" => GR_METER,
            "sat_vu" => SAT_LEVEL,
            "DWNWARD" | "UPWARD" | "UP/DWN" => COMP_MODE,
            "PRE-COMP" | "POST-COMP" => EQ_TABS,
            "eq_graph" => EQ_GRAPH,
            "readouts" => c::READOUTS,
            "GAIN MATCH" | "gm_readout" => c::GAIN_MATCH,
            "in_out" => c::IN_OUT,
            _ => return None,
        },
    })
}

impl Gui<'_> {
    /// End of frame: the bubble for whatever the pointer is over (none during a menu, a resize or the theme editor).
    pub(super) fn help_draw(&mut self) {
        let busy = self.menu.is_some() || self.resizing || self.app.editing();
        self.help_overlay(busy, 560.0, 336.0, copy);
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
        let slots = [1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 21, 22, 25, 27, 59, 64, 65, 66, 67, 69, 70, 71];
        for n in slots.into_iter().chain(29..=58) {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n}");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "LIM", "out_meter", "SAT", "x1", "x2", "x4", "SIDECHAIN", "EQ", "DELTA",
            "BYPASS", "plot", "draw", "ccurve", "scope_icon", "scope", "scope_display", "SRC", "WAVE", "WIN", "CEIL", "SOLO", "gr_meter", "sat_vu", "DWNWARD",
            "UPWARD", "UP/DWN", "PRE-COMP", "POST-COMP", "eq_graph", "readouts", "GAIN MATCH", "gm_readout", "in_out",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
        assert!(copy(&HelpKey::Slot(7)).is_none(), "oversampling is keyed by its buttons");
    }

    #[test]
    fn eq_slots_map_to_their_cell() {
        // set 1 (post), band 2: type 29 + 15 + 8 = 52, q = 55; tilt 56, pivot 57, out 58
        assert_eq!(copy(&HelpKey::Slot(52)).unwrap().title, "BAND TYPE");
        assert_eq!(copy(&HelpKey::Slot(55)).unwrap().title, "Q");
        assert_eq!(copy(&HelpKey::Slot(56)).unwrap().title, "TILT");
        assert_eq!(copy(&HelpKey::Slot(57)).unwrap().title, "PIVOT");
        assert_eq!(copy(&HelpKey::Slot(58)).unwrap().title, "OUT GAIN");
        assert_eq!(copy(&HelpKey::Slot(30)).unwrap().title, "FREQ");
    }
}
