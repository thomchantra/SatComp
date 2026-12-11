//! Help overlay for SatLim: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`; the copy is drafted in docs/internal/helpcopy/satlim.md and common.md.

use super::Gui;
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const EL_MATCH: Help = h(
    "EL MATCH",
    "Equal loudness match: turns the output down to the loudness of the dry signal, so switching [BYPASS] compares the sound, not the level. It only ever turns down, never up. The button shows how much it takes off.\nA listening aid like [DELTA]: it is not saved with the project. Turn it off before rendering.",
);
const SCOPE: Help = h(
    "SCOPE",
    "Shows the output waveform. The part removed by the clipper and limiter is drawn on top in the accent color, so caught peaks are easy to spot.\n[Drag up/down] Zooms in or out ([CEIL])\n[Drag left/right] Sets the time window ([WIN])",
);
const METERS: Help = h(
    "SAT / GR / OUT",
    "Shows, left to right, the saturator output level ([SAT]), the limiter gain reduction ([GR]) and the final output level ([OUT]).\n[Click] Cycles the meter range",
);
const OVERSAMPLE: Help = h(
    "OVERSAMPLE",
    "Sets the oversampling of the saturator, clipper and limiter. Higher settings reduce aliasing and catch inter-sample peaks more accurately, at a higher CPU cost.",
);
const READOUTS: Help = h(
    "GR / CLIP / TRU.PK / RMS",
    "[GR] shows the limiter gain reduction and [CLIP] the clipper gain reduction; each dims while its stage is off.\n[TRU.PK] shows the true-peak output level and lights up above 0 dB. [RMS] shows the average output level.",
);
const LOOKAHEAD: Help = h(
    "LOOKAHEAD",
    "Lets the limiter react before a peak arrives, for cleaner limiting. Turning it off removes the latency (useful while tracking), but very fast transients may slip through.",
);
const CLIP_SW: Help = h(
    "CLIP",
    "Enables the clipper. A clipper cuts peaks off instantly: punchy and loud, crunchy when pushed. It can run alone or ahead of the limiter.",
);
const LIMIT_SW: Help = h(
    "LIMIT",
    "Enables the limiter. A limiter turns the level down smoothly whenever a peak would pass the ceiling: cleaner than clipping, but it can pump when pushed hard.",
);
const CLIP_LEVEL: Help = h(
    "CLIP",
    "Sets the clip point relative to the ceiling when both stages are on. Lower values let the clipper take more of the peaks (punchier, more edge); higher values hand them to the limiter (smoother, cleaner).",
);
const CLIP_TYPE: Help = h(
    "CLIP TYPE",
    "Selects the clipper curve. [HARD CLIP] is a straight cut, [SOFT CLIP] rounds the corner for a warmer sound, [2:1] and [4:1] squeeze the peaks gradually like a very fast compressor.\n[Click] Shows the curve list\n[Wheel] Steps through the curves",
);
const KNEE: Help = h(
    "KNEE",
    "Sets where the clip curve starts to bend, below the clip point. Lower values give a more gradual curve that also lifts quieter material for a denser sound. Has no effect on [HARD CLIP].",
);
const CEIL: Help = h("CEIL", "Sets the maximum output level. The default of -0.3 dB leaves headroom for later lossy encoding.");
const THRESH: Help = h(
    "THRESH",
    "Drives the signal into the limiter. Lower values make the track louder and squash the peaks harder; watch [GR] and listen for pumping or lost punch.",
);
const RELEASE: Help = h(
    "RELEASE",
    "Sets how quickly the limiter recovers after a peak. Short release is louder but can distort, long release is smoother but can pump.\n[AUTO] adapts the release to the material; the slider is locked while it is on.",
);
const OUT_GAIN: Help = h(
    "OUT GAIN",
    "Sets the final output level, after the limiter. Useful for level-matched comparisons; boosting it can push the output past the ceiling.",
);

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 => c::SHAPE,
            2 => c::DRIVE,
            3 => c::BIAS,
            33 => c::ASYM,
            4 | 5 => c::SAT_HP_LP,
            6 => c::TONE,
            25 => c::SAT_MIX,
            27 => c::SAT_GAIN,
            11 => CLIP_LEVEL,
            30 => CLIP_TYPE,
            31 => KNEE,
            8 => CEIL,
            9 => THRESH,
            10 => RELEASE,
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
            "DELTA" => c::DELTA,
            "BYPASS" => c::BYPASS,
            "scope" => SCOPE,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "plot" => c::TRANSFER,
            "draw" => c::DRAW,
            "meters" => METERS,
            "x1" | "x2" | "x4" | "x8" => OVERSAMPLE,
            "EL MATCH" => EL_MATCH,
            "readouts" => READOUTS,
            "LOOKAHEAD" | "LOOKAHEAD OFF" => LOOKAHEAD,
            "CLIP" => CLIP_SW,
            "LIMIT" => LIMIT_SW,
            "AUTO" => RELEASE,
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
        for n in [1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 22, 25, 27, 30, 31, 33] {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n}");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "DELTA", "BYPASS", "scope", "SRC", "WAVE", "WIN", "CEIL", "plot",
            "draw", "meters", "x1", "x8", "EL MATCH", "readouts", "LOOKAHEAD", "LOOKAHEAD OFF", "CLIP", "LIMIT", "AUTO",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }
}
