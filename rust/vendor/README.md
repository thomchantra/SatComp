# vendor/nih_plug_egui

Copy of `nih_plug_egui` from https://github.com/robbert-vdh/nih-plug (ISC, see LICENSE) with two changes:
`nih_plug` is a git dependency instead of a path dependency, and `EguiState::set_requested_size` is `pub`.

Also: `editor.rs` converts the requested logical size to physical pixels before `queue.resize` (macOS Retina resize bug).
Also: `egui-baseview` is pulled with `default-features = false`, so egui's own default fonts (1.4 MB per binary) are not built in; the plug-ins embed their own and map egui's two built-in families to them (`satcomp_ui::init_ctx`).
