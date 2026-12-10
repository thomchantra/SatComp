//! Headless smoke test of the editor: drives the page with a scripted mouse against a recording fake host and checks that
//! it neither panics nor behaves non-deterministically, and that the expected parameter writes happen.
//! (nih-plug keeps its parameter setters crate-private, so values are not echoed back; the host write log is what is checked.)

use super::ui::State;
use crate::params::SatGateParams;
use crate::Shared;
use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use std::sync::Arc;

#[derive(Default)]
struct FakeHost {
    log: parking_lot::Mutex<Vec<String>>,
}

impl GuiContext for FakeHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn request_resize(&self) -> bool {
        true
    }
    unsafe fn raw_begin_set_parameter(&self, _p: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, n: f32) {
        self.log.lock().push(format!("{} {:.3}", p.name(), n));
    }
    unsafe fn raw_end_set_parameter(&self, _p: ParamPtr) {}
    fn get_state(&self) -> nih_plug::wrapper::state::PluginState {
        nih_plug::wrapper::state::PluginState { version: String::new(), params: Default::default(), fields: Default::default() }
    }
    fn set_state(&self, _s: nih_plug::wrapper::state::PluginState) {}
}

struct Rig {
    ctx: egui::Context,
    host: Arc<FakeHost>,
    params: Arc<SatGateParams>,
    shared: Arc<Shared>,
    st: State,
    t: f64,
    hash: u64,
    /// hash of the last frame alone, and whether the fake audio thread keeps pushing scope buckets
    last: u64,
    feed: bool,
}

impl Rig {
    fn new() -> Self {
        Self::with_params(|_| {})
    }

    /// A rig whose parameters start from `tweak` (nih-plug's setters are sealed, so state is set before the params are shared).
    fn with_params(tweak: impl FnOnce(&mut SatGateParams)) -> Self {
        let ctx = egui::Context::default();
        satcomp_ui::init_ctx(&ctx);
        let mut p = SatGateParams::from_defaults(None); // hermetic: ignore this machine's defaults file
        tweak(&mut p);
        let params = Arc::new(p);
        Self { ctx, host: Arc::new(FakeHost::default()), shared: Arc::new(Shared::new()), st: State::new(0, false, 0, &params), params, t: 1.0, hash: 0xcbf29ce484222325, last: 0, feed: true }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.03;
        // some audio-side telemetry so meters and the scope draw
        let n = if self.feed { (self.t * 10.0) as f32 } else { 3.0 }; // frozen telemetry once the fake audio stops
        let ord = std::sync::atomic::Ordering::Relaxed;
        self.shared.opk[0].store(0.5 + 0.3 * n.sin(), ord);
        self.shared.opk[1].store(0.4 + 0.3 * n.cos(), ord);
        self.shared.ipk[0].store(0.6 + 0.3 * n.sin(), ord);
        self.shared.ipk[1].store(0.5 + 0.3 * n.cos(), ord);
        self.shared.g_min.store(0.2 + 0.2 * n.cos().abs(), ord);
        if self.feed {
            // buckets arrive in host-block sized chunks of 5-9, each a pure function of its absolute index
            let chunk = 5 + (n as usize % 5);
            for _ in 0..chunk {
                let i = self.shared.scope.head() as f32;
                let v = 0.3 + 0.2 * (i * 0.1).sin() + 0.1 * (i * 0.37).sin();
                let open = (i as usize / 60) % 2 == 0;
                self.shared.scope.push(if open { v } else { v * 0.05 }, v);
                self.shared.meter.push([if open { 1.0 } else { 0.05 }, 0.4, v, open as u8 as f32, 0.01, if open { (i % 60.0) / 60.0 } else { -1.0 }]);
            }
        }
        let raw = RawInput { time: Some(self.t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(super::W * 1.5, super::H * 1.5))), events, ..Default::default() };
        let setter = ParamSetter::new(&*self.host);
        let (p, sh) = (self.params.clone(), self.shared.clone());
        let st = &mut self.st;
        let full = self.ctx.run(raw, |ctx| super::run_frame(ctx, &setter, st, &p, &sh));
        if satcomp_ui::bench::timing() {
            let _ = self.ctx.tessellate(full.shapes, full.pixels_per_point);
            return;
        }
        let mut fh: u64 = 0xcbf29ce484222325;
        for b in format!("{:?}", full.shapes).bytes() {
            self.hash ^= b as u64;
            self.hash = self.hash.wrapping_mul(0x100000001b3);
            fh ^= b as u64;
            fh = fh.wrapping_mul(0x100000001b3);
        }
        self.last = fh;
    }

    /// logical (1.5 px per unit) position
    fn at(x: f32, y: f32) -> Pos2 {
        Pos2::new(x * 1.5, y * 1.5)
    }

    fn click(&mut self, x: f32, y: f32) {
        let p = Self::at(x, y);
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        self.frame(vec![]);
    }

    /// the host closed and reopened the editor: egui's clock restarts from zero while the UI state lives on
    fn reopen_editor(&mut self) {
        self.t = 0.0;
        // a reopened editor is a new egui context (its history panics if the clock runs backwards)
        self.ctx = egui::Context::default();
        satcomp_ui::init_ctx(&self.ctx);
    }

    fn rclick(&mut self, x: f32, y: f32) {
        let p = Self::at(x, y);
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
        self.frame(vec![]);
    }

    fn drag(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let p0 = Self::at(x0, y0);
        self.frame(vec![Event::PointerMoved(p0)]);
        self.frame(vec![Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        for i in 1..=5 {
            let f = i as f32 / 5.0;
            self.frame(vec![Event::PointerMoved(Self::at(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f))]);
        }
        let p1 = Self::at(x1, y1);
        self.frame(vec![Event::PointerButton { pos: p1, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        self.frame(vec![]);
    }

    fn log(&self) -> Vec<String> {
        self.host.log.lock().clone()
    }
}

fn script() -> (u64, Vec<String>) {
    let mut r = Rig::new();
    for _ in 0..4 {
        r.frame(vec![]);
    }
    r.drag(42.0, 270.0, 42.0, 260.0); // THRESHOLD
    r.drag(300.0, 372.0, 300.0, 362.0); // DRIVE
    r.click(228.0, 372.0); // POST-GTE
    r.click(228.0, 352.0); // SAT off
    r.click(228.0, 352.0); // and on
    r.click(394.0, 352.0); // MODE: the list (pushed up to y 260)
    r.click(394.0, 261.0 + 14.0 * 2.0 + 7.0); // CLIP
    r.drag(394.0, 372.0, 394.0, 362.0); // DEPTH
    r.drag(480.0, 355.0, 480.0, 345.0); // COMP
    r.drag(480.0, 374.0, 480.0, 366.0); // SPEED
    r.drag(480.0, 270.0, 480.0, 262.0); // VOL SPEED
    r.drag(336.0, 316.0, 336.0, 308.0); // VOL>GATE
    r.click(556.0, 304.0); // INV GATE
    r.drag(556.0, 318.0, 556.0, 326.0); // MIX (down: it starts at 100)
    r.drag(556.0, 365.0, 556.0, 355.0); // OUT GAIN
    r.click(130.0, 40.0); // SOURCE list
    r.click(130.0, 49.0 + 14.0 * 3.0 + 7.0); // ARP
    r.click(200.0, 16.0); // oversampling list
    r.click(205.0, 26.0 + 14.0 + 7.0); // 2x
    r.click(192.0, 280.0); // ENVELOPE
    r.click(260.0, 260.0); // ENV MODE: the list
    r.click(260.0, 272.0 + 14.0 + 7.0); // RETRIG
    r.click(400.0, 120.0); // a point in the envelope
    r.click(478.0, 40.0); // MIDI MAP
    r.click(478.0, 40.0); // and back
    r.click(192.0, 262.0); // GATE
    r.drag(400.0, 120.0, 440.0, 100.0); // scope viewport
    r.click(556.0, 16.0); // BYPASS on
    r.click(556.0, 16.0); // and off
    r.click(320.0, 16.0); // preset dropdown
    r.click(320.0, 16.0);
    r.click(60.0, 16.0); // About page on
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(60.0, 16.0); // and off
    r.click(556.0, 62.0); // the OUT readout: clears the clip hold
    r.rclick(592.0, 380.0); // grip: size menu
    r.rclick(592.0, 380.0);
    r.reopen_editor();
    r.frame(vec![]);
    (r.hash, r.log())
}

#[test]
fn the_editor_runs_scripted_input_and_is_deterministic() {
    let (h1, _) = script();
    let (h2, log) = script();
    assert_eq!(h1, h2, "frames differ between two identical runs");
    for want in [
        "Threshold", "Drive", "Stage", "Saturate", "Sat Mode", "Depth", "Comp ", "Comp Speed", "Vol Speed", "Vol > Gate", "Invert Gate", "Mix", "Out Gain", "Source", "Oversampling", "Gate Operation", "Envelope Mode", "Bypass",
    ] {
        assert!(log.iter().any(|l| l.starts_with(want)), "no write to {want}: {log:?}");
    }
}

#[test]
fn midi_map_switches_the_viewport_without_writing_parameters() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let tab = |r: &Rig| r.params.hub_tab.load(std::sync::atomic::Ordering::Relaxed);
    r.click(478.0, 40.0);
    assert_eq!(tab(&r), 1);
    r.click(478.0, 40.0);
    assert_eq!(tab(&r), 0);
    assert!(r.log().is_empty(), "{:?}", r.log());
}

/// A rig in the ENVELOPE operation (the fake host does not echo writes back: the editor's pending write holds while no
/// audio runs).
fn env_rig() -> Rig {
    let mut r = Rig::new();
    r.feed = false;
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(192.0, 280.0);
    r.host.log.lock().clear();
    r
}

/// A click in empty envelope space adds a point on the GRID (8 steps by default).
#[test]
fn the_envelope_editor_adds_points_on_the_grid() {
    let mut r = env_rig();
    let n0 = r.params.env().n;
    r.click(400.0, 120.0);
    let c = r.params.env();
    assert_eq!(c.n, n0 + 1, "one point more");
    let added: Vec<_> = c.pts().iter().filter(|p| p.0 > -0.9 && p.0 < 0.99).collect();
    assert!(added.iter().any(|p| ((p.0 + 1.0) * 4.0 - ((p.0 + 1.0) * 4.0).round()).abs() < 1e-4), "on the 8-step grid: {added:?}");
    assert!(r.log().is_empty(), "the envelope is not a host parameter: {:?}", r.log());
}

/// ENV SHAPE: the list loads a shape; a point added to it hands the drawing to CUSTOM while the shape keeps its form; a
/// double-click on the preview resets the selected shape. None of it is a host parameter.
#[test]
fn the_env_shapes_load_hand_over_to_custom_and_reset() {
    use satgate_dsp::env_shapes::{template, ENV_CUSTOM};
    use satgate_dsp::params::default_env_curve;
    let ord = std::sync::atomic::Ordering::Relaxed;
    let mut r = env_rig();
    let shape = |r: &Rig| r.params.env_shape.load(ord);
    assert_eq!(shape(&r), ENV_CUSTOM);
    // SHAPE's top row opens the list (11 rows of 14, pushed up to start at y 232): SAW DOWN is the second
    r.click(400.0, 260.0);
    r.click(400.0, 233.0 + 14.0 + 7.0);
    assert_eq!(shape(&r), 1);
    assert_eq!(r.params.env(), template(1));
    r.click(400.0, 120.0);
    assert_eq!((shape(&r), r.params.env().n), (ENV_CUSTOM, 3));
    r.click(400.0, 260.0);
    r.click(400.0, 233.0 + 14.0 + 7.0);
    assert_eq!((shape(&r), r.params.env()), (1, template(1)));
    // CUSTOM (the last row), then a double-click on the preview: CUSTOM's factory form, the default envelope
    r.click(400.0, 260.0);
    r.click(400.0, 233.0 + 14.0 * 10.0 + 7.0);
    assert_eq!(shape(&r), ENV_CUSTOM);
    assert_eq!(r.params.env().n, 3);
    r.click(480.0, 270.0);
    r.click(480.0, 270.0);
    assert_eq!(r.params.env(), default_env_curve());
    assert!(r.log().is_empty(), "the shapes are saved state, not host parameters: {:?}", r.log());
}

/// SQR: the drawing becomes steps on the GRID cells; a drag paints every cell it crosses, a click sets one; LIN leaves the
/// steps as points.
#[test]
fn sqr_paints_the_grid_cells() {
    let mut r = env_rig();
    // LIN | CRV | SQR at the viewport's top left (105 wide from x 88)
    r.click(175.0, 66.0);
    let c = r.params.env();
    assert!(c.step && c.n <= 9, "the drawing sampled onto 8 cells: {c:?}");
    // the plot runs x 92..504, y 80 (open) ..203 (closed); one drag low across all of it
    r.drag(100.0, 190.0, 495.0, 190.0);
    let c = r.params.env();
    assert_eq!(c.n, 2, "one level: {c:?}");
    assert!((c.eval(-0.9) + 0.8).abs() < 0.03 && (c.eval(0.9) + 0.8).abs() < 0.03, "{c:?}");
    // a click high in the second cell: low, high, low again
    r.click(170.0, 84.0);
    let c = r.params.env();
    assert_eq!(c.n, 4);
    assert!(c.eval(-0.6) > 0.85 && c.eval(-0.9) < -0.7 && c.eval(0.0) < -0.7);
    r.click(100.0, 66.0);
    let c = r.params.env();
    assert!(!c.step && c.linear && c.n == 4);
    assert!(r.log().is_empty(), "the drawing is saved state: {:?}", r.log());
}

/// Help mode: the ? button toggles it; hovering then reports the control under the pointer, and every target has copy.
#[test]
fn help_mode_reports_what_is_under_the_pointer() {
    use satcomp_ui::help::HelpKey;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(439.0, 16.0); // ?
    assert!(r.st.kit.help_on);
    let hover = |r: &mut Rig, x: f32, y: f32, want: HelpKey| {
        r.frame(vec![Event::PointerMoved(Rig::at(x, y))]);
        assert_eq!(r.st.kit.help_hit.as_ref(), Some(&want), "at ({x}, {y})");
        assert!(super::ui::help_copy(&want).is_some(), "{want:?} has no copy");
    };
    hover(&mut r, 42.0, 270.0, HelpKey::Slot(10)); // THRESHOLD
    hover(&mut r, 300.0, 372.0, HelpKey::Slot(2)); // DRIVE
    hover(&mut r, 300.0, 352.0, HelpKey::Slot(1)); // SHAPE
    hover(&mut r, 116.0, 270.0, HelpKey::Slot(16)); // L.AHEAD
    hover(&mut r, 394.0, 352.0, HelpKey::Slot(59)); // MODE
    hover(&mut r, 394.0, 372.0, HelpKey::Slot(60)); // DEPTH
    hover(&mut r, 480.0, 352.0, HelpKey::Slot(61)); // COMP
    hover(&mut r, 228.0, 372.0, HelpKey::Slot(31)); // PRE-GTE
    hover(&mut r, 228.0, 352.0, HelpKey::Slot(23)); // SAT
    hover(&mut r, 178.0, 360.0, HelpKey::Id("plot".into()));
    hover(&mut r, 300.0, 120.0, HelpKey::Id("scope".into()));
    hover(&mut r, 30.0, 120.0, HelpKey::Id("in_meter".into()));
    hover(&mut r, 61.0, 120.0, HelpKey::Id("key_meter".into()));
    hover(&mut r, 530.0, 120.0, HelpKey::Id("gate_meter".into()));
    hover(&mut r, 560.0, 120.0, HelpKey::Id("out_meter".into()));
    hover(&mut r, 116.0, 316.0, HelpKey::Id("key_viz".into()));
    hover(&mut r, 556.0, 16.0, HelpKey::Id("BYPASS".into()));
    hover(&mut r, 130.0, 40.0, HelpKey::Slot(8)); // SOURCE
    hover(&mut r, 220.0, 40.0, HelpKey::Slot(14)); // NOTE
    hover(&mut r, 290.0, 40.0, HelpKey::Slot(15)); // CH
    hover(&mut r, 380.0, 40.0, HelpKey::Id("sc".into()));
    hover(&mut r, 478.0, 40.0, HelpKey::Id("MIDI MAP".into()));
    hover(&mut r, 556.0, 40.0, HelpKey::Id("in_out".into()));
    hover(&mut r, 192.0, 262.0, HelpKey::Slot(50)); // GATE | ENVELOPE
    hover(&mut r, 480.0, 270.0, HelpKey::Slot(58)); // VOL SPEED
    hover(&mut r, 556.0, 365.0, HelpKey::Slot(22)); // OUT GAIN
    r.click(439.0, 16.0);
    assert!(!r.st.kit.help_on);
}

/// Multi-instance audit: idle frame cost and memory of one more open editor (`cargo test -p satgate editor_frame_cost --release
/// -- --ignored --nocapture`).
#[test]
#[ignore]
fn editor_frame_cost() {
    satcomp_ui::bench::frame_cost("satgate", Rig::new, |r| r.frame(vec![]));
}

/// Right-click on NOTE opens the octave list; an octave opens its notes; a note sets the parameter.
#[test]
fn the_note_list_goes_through_the_octaves() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.rclick(220.0, 40.0); // NOTE
    // 13 rows of 14 (ANY, separator, 11 octaves) under the cell from y 48; row 6 = C3 .. B3
    r.click(220.0, 49.0 + 14.0 * 6.0 + 7.0);
    // the octave's 12 notes open at the same anchor; row 0 = C3 = 48
    r.click(220.0, 49.0 + 7.0);
    let log = r.log();
    // the rig logs host writes (normalised): C3 = 48 on -1..127 = 49 / 128
    assert!(log.iter().any(|l| l == "MIDI Note 0.383"), "{log:?}");
}

/// MODE's list: the everyday four, a divider, the odd four; the divider is not a pick.
#[test]
fn the_mode_list_has_a_divider_before_the_odd_modes() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    // 9 rows (8 modes + the divider) = 128 high, pushed up to y 260
    r.click(394.0, 352.0);
    r.click(394.0, 261.0 + 14.0 * 4.0 + 7.0); // the divider: nothing, the list stays open
    assert!(r.st.menu_open());
    r.click(394.0, 261.0 + 14.0 * 5.0 + 7.0); // PHASE (index 4)
    let log = r.log();
    assert_eq!(log, vec!["Sat Mode 0.571".to_string()], "{log:?}");
}

/// The MIDI MAP page: MAPPED, then the graph's LO handle dragged writes IN LO and OUT LO together.
#[test]
fn the_map_page_sets_mapped_and_drags_a_handle() {
    let mut r = Rig::new();
    r.feed = false;
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(478.0, 40.0); // MIDI MAP
    r.click(556.0, 260.0); // OUT: the list
    r.click(556.0, 271.0 + 14.0 * 2.0 + 7.0); // BOTH
    r.click(192.0, 280.0); // MAPPED
    r.host.log.lock().clear();
    // the graph: x 114..502 for -60..0 dB, y 74..224 for 0..100 %; LO starts at (-40 dB, 0 %)
    let (gx, gy) = (114.0 + 388.0 * 20.0 / 60.0, 74.0 + 149.0);
    r.drag(gx, gy, gx + 40.0, gy - 30.0);
    let log = r.log();
    assert!(log.iter().any(|l| l.starts_with("Map In Low")), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("Map Out Low")), "{log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Map In High")), "{log:?}");
}

/// LEN's label cycles the length between the division and ms under SYNC.
#[test]
fn len_cycles_to_ms() {
    let mut r = env_rig();
    r.click(460.0, 305.0);
    assert_eq!(r.log(), vec!["Env Length in ms 1.000".to_string()]);
}

/// The I / K meters are THRESHOLD's big handle: a drag writes Threshold; a right-click cycles the range and writes nothing.
#[test]
fn dragging_the_input_meters_sets_the_threshold_and_right_click_cycles_the_range() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let ri = r.st.vu_range();
    r.rclick(30.0, 150.0); // the I bars
    assert_eq!(r.st.vu_range(), (ri + 1) % 4);
    assert!(r.log().is_empty(), "{:?}", r.log());
    r.drag(30.0, 200.0, 30.0, 120.0); // the I bars
    let log = r.log();
    assert!(!log.is_empty() && log.iter().all(|l| l.starts_with("Threshold")), "{log:?}");
    r.host.log.lock().clear();
    r.drag(61.0, 150.0, 61.0, 100.0); // the K bar
    assert!(r.log().iter().any(|l| l.starts_with("Threshold")), "{:?}", r.log());
}

/// MUTE sits under the O meter, above the MIDI OUT list.
#[test]
fn mute_sits_under_the_output_meter() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(556.0, 236.0);
    assert_eq!(r.log(), vec!["Mute 1.000".to_string()]);
}

/// NEW THEME used to open an editor with no controls (UI sweep 06): the theme cells sit in the hub rows, THEME NAME opens the
/// on-screen keyboard, and the physical keyboard types into it (Enter = OK).
#[test]
fn the_theme_editor_has_its_cells_and_the_keyboard_types() {
    use satcomp_ui::appearance::ThemeEdit;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.st.app.edit = Some(ThemeEdit::blank());
    r.frame(vec![]);
    // THEME NAME: the name cell spans hub columns 0-1 of row 3 (x 160..296, y 344..382)
    r.click(228.0, 363.0);
    assert!(r.st.app.osk_open(), "THEME NAME opens the keyboard");
    r.frame(vec![Event::Text("tape".into())]);
    r.frame(vec![Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    r.frame(vec![]);
    assert!(!r.st.app.osk_open(), "Enter closes the keyboard");
    assert_eq!(r.st.app.edit.as_ref().map(|e| e.name().to_string()), Some("TAPE".to_string()));
}

/// The O meter's bars are OUT GAIN's fader (SatVerb's meters): a drag writes Out Gain, a double-click resets it.
#[test]
fn the_output_meter_is_the_out_gain_fader() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.drag(565.0, 200.0, 565.0, 150.0);
    let log = r.log();
    assert!(!log.is_empty() && log.iter().all(|l| l.starts_with("Out Gain")), "{log:?}");
}
