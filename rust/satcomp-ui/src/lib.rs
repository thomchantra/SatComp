//! Shared egui UI toolkit for the SatComp plug-in family.

pub mod appearance;
pub mod bench;
pub mod randtheme;
pub mod canvas;
pub mod fft;
pub mod help;
pub mod kit;
pub mod logo_art;
pub mod meter;
pub mod scroll;
pub mod spectrum;

use canvas::font_family;
use nih_plug_egui::egui::{self, FontData, FontDefinitions};
use std::sync::Arc;

/// Editor init: the embedded UI fonts (see `canvas::FONT_NAMES`, same order) and the egui style tweaks the canvas relies on.
pub fn init_ctx(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let faces: [&'static [u8]; 18] = [
        include_bytes!("../assets/fonts/FiraCode-Regular.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
        include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
        include_bytes!("../assets/fonts/RobotoMono-Regular.ttf"),
        include_bytes!("../assets/fonts/OxygenMono-Regular.ttf"),
        include_bytes!("../assets/fonts/Doto-Black.ttf"),
        include_bytes!("../assets/fonts/DMMono-Regular.ttf"),
        include_bytes!("../assets/fonts/VictorMono-Regular.ttf"),
        include_bytes!("../assets/fonts/AnonymousPro-Regular.ttf"),
        include_bytes!("../assets/fonts/Inconsolata-Regular.ttf"),
        include_bytes!("../assets/fonts/CourierPrime-Regular.ttf"),
        include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"),
        include_bytes!("../assets/fonts/Overpass-Regular.ttf"),
        include_bytes!("../assets/fonts/Questrial-Regular.ttf"),
        include_bytes!("../assets/fonts/DMSans-Regular.ttf"),
        include_bytes!("../assets/fonts/Figtree-Regular.ttf"),
        include_bytes!("../assets/fonts/Lexend-Regular.ttf"),
        include_bytes!("../assets/fonts/FiraSans-Regular.ttf"),
    ];
    for (i, bytes) in faces.iter().enumerate() {
        fonts.font_data.insert(format!("f{i}"), Arc::new(FontData::from_static(bytes)));
        fonts.families.insert(font_family(i), vec![format!("f{i}")]);
    }
    // help bubbles are always set in Fira Sans, whatever the UI font (owner's call: a proportional face reads easier in prose)
    // (the same data as the Fira Sans UI face, f17: embedded once)
    fonts.families.insert(help::help_family(), vec![format!("f{}", canvas::FONT_NAMES.len() - 1)]);
    // egui's own default fonts are not built in (they were 1.4 MB per binary and nothing drew with them): its two built-in
    // families point at ours, in case anything inside egui lays out text with them
    fonts.families.insert(egui::FontFamily::Proportional, vec![format!("f{}", canvas::FONT_NAMES.len() - 1)]);
    fonts.families.insert(egui::FontFamily::Monospace, vec!["f0".to_string()]);
    ctx.set_fonts(fonts);
    ctx.tessellation_options_mut(|o| o.feathering = false);
    ctx.style_mut(|s| s.animation_time = 0.0);
}
