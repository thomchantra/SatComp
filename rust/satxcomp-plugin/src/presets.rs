//! Presets: the format, factory bank and user folder live in the shared layer (`satxcomp_dsp::preset`, also read by the CLI);
//! this adds the file dialogs and keeps the editor's tests hermetic.

use std::path::PathBuf;

pub use satxcomp_dsp::preset::{EXCLUDED, EXT, OPTIONAL, Preset, factory, load_file, save_file, user_dir, value_for};

/// (display name, path) of the user presets, sorted case-insensitively.
pub fn scan_user() -> Vec<(String, PathBuf)> {
    // tests are hermetic: the machine's own user presets must not change what the editor lists (the UI golden steps through them)
    if cfg!(test) {
        return Vec::new();
    }
    satxcomp_dsp::preset::scan_user()
}

#[cfg(any(target_os = "macos", windows))]
pub fn open_dialog() -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().add_filter("SatXComp preset", &[EXT, "json"]).set_title("Load preset");
    if let Some(u) = user_dir().filter(|u| u.exists()) {
        d = d.set_directory(u);
    }
    d.pick_file()
}

#[cfg(any(target_os = "macos", windows))]
pub fn save_dialog(default_name: &str) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new()
        .add_filter("SatXComp preset", &[EXT])
        .set_title("Save preset")
        .set_file_name(format!("{default_name}.{EXT}"));
    if let Some(u) = user_dir() {
        let _ = std::fs::create_dir_all(&u);
        d = d.set_directory(u);
    }
    d.save_file().map(|p| if p.extension().is_none() { p.with_extension(EXT) } else { p })
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn open_dialog() -> Option<PathBuf> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn save_dialog(_default_name: &str) -> Option<PathBuf> {
    None
}
