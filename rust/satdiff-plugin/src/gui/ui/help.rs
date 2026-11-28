//! Help overlay for SatDiff: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`; the copy is drafted in docs/internal/helpcopy/satdiff.md and common.md.
//! Scene cells report the edited scene's slot (A or B), both map to the same bubble. The colour FX cells reuse one parameter
//! under different labels per FX type, so they report `fx:<type>:<label>` instead of their slot.

use super::Gui;
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const AB: Help = h("A | B", "Selects which waveshaper scene is shown and edited. It does not change what is heard: the [MORPH] block decides how the two scenes are blended.");
const COPY: Help = h("A>B", "Copies the edited scene (its shape, drawn curve and saturator settings) over the other scene.");
const INIT: Help = h("INIT", "Resets the edited scene to its defaults, with a straight curve.");
const OS: Help = h(
    "OVERSAMPLING",
    "Sets the oversampling of the saturator. Higher settings reduce aliasing at a higher CPU cost.\n[Click] Shows the list\n[Wheel] Steps through the options",
);
const LIMIT: Help = h("LIMIT", "Enables a true-peak limiter on the output that catches stray peaks. The box below shows its gain reduction.");
const GR_BOX: Help = h("GR", "Shows the limiter gain reduction. Shows --- while [LIMIT] is off.");
const MORPH: Help = h(
    "MORPH / XFADE",
    "Sets how the two scenes are blended. [XFADE] is a fixed crossfade. In the [MORPH] modes the input level moves the sound between the scenes: [A > B DETECT] moves toward B as the level rises, [B > A DETECT] moves toward B as the level falls.\n[Click] Cycles the modes\n[Right-click] Shows the mode list",
);
const DEPTH: Help = h(
    "DEPTH / MIX",
    "In [XFADE], sets the crossfade position: 0 % is scene A, 100 % is scene B. In [MORPH], sets how far the level can move the sound toward the other scene.",
);
const SPEED: Help = h("SPEED", "Sets how quickly the morph follows the input level. Grayed out in [XFADE].");
const VIZ: Help = h("VIZ", "Shows the output as a spectrum or a scrolling scope.\n[Right-click] Switches between spectrum and scope\n[Click] Changes the scope's time window");
const HPF_LPF: Help = h("HPF / LPF", "Filters the input before the saturation stage. Raise [HPF] to keep the low end clean, lower [LPF] to keep the top end from getting harsh.");
const TILE: Help = h(
    "TILE",
    "Sets what the curve does past its edge when driven hard: flat clips, mirror folds the signal back smoothly, repeat restarts the curve (harsher, with a seam).\nHas no effect on the fold and wrap shapes, which already repeat.",
);
const FX_TYPE: Help = h(
    "COLOR FX",
    "Enables the color effect and selects its type. [DIFFUSOR] smears the phase for a softer, wider sound. [PHASER] and [FLANGER] add sweeping movement. [RINGMOD] adds metallic, bell-like tones. [FREQ SHIFT] shifts every frequency by the same amount, for detuned, inharmonic effects.\n[Click box] Turns the effect on / off\n[Click name] Shows the effect list",
);
const PHASE: Help = h("PHASE", "Rotates the phase of the signal without changing its tone. This changes the shape of the waveform, and so how it hits the saturator.");
const FX_VIZ: Help = h("FX VIEW", "Shows the current effect at a glance.");
const FX_POS: Help = h(
    "PRE-SAT / POST-SAT",
    "Places the color effect before the saturator (the effect gets distorted along with the signal) or after it (the effect colors the distorted sound).",
);
const COLOR_MIX: Help = h("COLOR MIX", "Blends the color effect with the dry signal.");
const SAT_MIX: Help = h("SAT MIX", "Blends the saturated signal with the clean one. Shared by both scenes.");
const OUT_HP: Help = h(
    "HPF",
    "Applies a 24 dB/oct high-pass on the output, to clean up low-end rumble from heavy saturation. 20 Hz is off.\n[Click M] / [Click S] Applies it to the mid, the side, or both",
);
const IN_GAIN: Help = h("IN GAIN", "Sets the level going into the plugin. Pushing it drives the saturator harder.");
const OUT_GAIN: Help = h("OUT GAIN", "Sets the output level, before the limiter.");
const METERS: Help = h("IN / OUT", "Shows the input (hatched) and output (solid) levels.\n[Click] Cycles the meter range");

/// The colour FX cell `label` of FX type `ty` (0 diffusor, 1 phaser, 2 flanger, 3 ringmod, 4 freq shift).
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
        (_, "SHAPE") => h("SHAPE", "Selects the carrier waveform. [SIN] is the smoothest; the others add more harmonics."),
        (_, "AMOUNT") => h("AMOUNT", "Sets the strength of the ring modulation."),
        (_, "SHIFT") => h("SHIFT", "Shifts every frequency up or down by this amount. Small values give a slow, phasey movement; large values sound detuned."),
        (_, "HPF" | "LPF") => h("HPF / LPF", "Filters the effect signal only. Fully open = off."),
        _ => return None,
    })
}

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) => match *n {
            1 | 44 => c::SHAPE,
            2 | 51 => c::DRIVE,
            3 | 52 => c::BIAS,
            62 | 63 => c::ASYM,
            4 | 5 | 53 | 54 => HPF_LPF,
            6 | 55 => c::TONE,
            38 | 45 => TILE,
            40 => DEPTH,
            41 => SPEED,
            30 => PHASE,
            37 => COLOR_MIX,
            25 => SAT_MIX,
            57..=59 => OUT_HP,
            27 => IN_GAIN,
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
            "ab" => AB,
            "A>B" | "B>A" => COPY,
            "INIT A" | "INIT B" => INIT,
            "os" => OS,
            "LIMIT" => LIMIT,
            "gr_box" => GR_BOX,
            "plot" => c::TRANSFER,
            "draw" => c::DRAW,
            "morph" => MORPH,
            "viz" => VIZ,
            "fx_type" => FX_TYPE,
            "fx_viz" => FX_VIZ,
            "PRE-SAT" | "POST-SAT" => FX_POS,
            "meters" => METERS,
            "in_out" => c::IN_OUT,
            s => {
                // fx:<type>:<label>
                let mut it = s.strip_prefix("fx:")?.splitn(2, ':');
                let ty = it.next()?.parse().ok()?;
                return fx(ty, it.next()?);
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

    /// Report a colour FX cell by its type and label (the slot alone does not say which bubble it is).
    pub(super) fn help_fx(&mut self, ty: i32, label: &str, x: f32, y: f32, w: f32, hh: f32) {
        if self.kit.help_on && self.hit(x, y, w, hh) {
            self.kit.help_hit = Some(HelpKey::Id(format!("fx:{ty}:{label}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_param_on_screen_and_every_named_widget_has_copy() {
        for n in [1, 44, 2, 51, 3, 52, 62, 63, 4, 5, 53, 54, 6, 55, 38, 45, 40, 41, 30, 37, 25, 57, 58, 59, 27, 22] {
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n}");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "BYPASS", "ab", "A>B", "B>A", "INIT A", "INIT B", "os", "LIMIT",
            "gr_box", "plot", "draw", "morph", "viz", "fx_type", "fx_viz", "PRE-SAT", "POST-SAT", "meters", "in_out",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }

    #[test]
    fn every_fx_cell_label_has_copy_and_freq_follows_the_type() {
        let cells: [&[&str]; 5] = [
            &["FREQ", "Q", "STAGES", "SPREAD"],
            &["FREQ", "RATE", "DEPTH", "STAGES", "FDBK", "WIDTH"],
            &["DLY", "RATE", "DEPTH", "FDBK", "WIDTH"],
            &["FREQ", "SHAPE", "AMOUNT", "HPF", "LPF"],
            &["SHIFT", "DLY", "FDBK", "WIDTH", "HPF", "LPF"],
        ];
        for (ty, labels) in cells.iter().enumerate() {
            for l in labels.iter() {
                assert!(copy(&HelpKey::Id(format!("fx:{ty}:{l}"))).is_some(), "fx {ty} {l}");
            }
        }
        let f = |ty: u8| copy(&HelpKey::Id(format!("fx:{ty}:FREQ"))).unwrap().body;
        assert!(f(0) != f(1) && f(1) != f(3) && f(0) != f(3));
    }
}
