//! Headless smoke test of the editor: a scripted mouse against a recording fake host. It must not panic, must draw the same
//! frames twice, and the header controls (scenes, viewport speeds, preset bar, About) must reach their targets.

use super::ui::State;
use crate::params::SatEqParams;
use crate::Shared;
use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use std::sync::atomic::Ordering;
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
    params: Arc<SatEqParams>,
    shared: Arc<Shared>,
    st: State,
    t: f64,
    hash: u64,
}

/// Factory window: 790 x 324 logical at 125 %.
const K: f32 = 1.25;

impl Rig {
    fn new() -> Self {
        let ctx = egui::Context::default();
        satcomp_ui::init_ctx(&ctx);
        let params = Arc::new(SatEqParams::from_defaults(None)); // hermetic: ignore this machine's defaults file
        Self { ctx, host: Arc::new(FakeHost::default()), shared: Arc::new(Shared::new()), st: State::new(&params), params, t: 1.0, hash: 0xcbf29ce484222325 }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.03;
        let n = (self.t * 10.0) as f32;
        self.shared.opk[0].store(0.5 + 0.3 * n.sin(), Ordering::Relaxed);
        self.shared.rms_db.store(-18.0, Ordering::Relaxed);
        for i in 0..14 {
            self.shared.sat_pk[i].store(0.4, Ordering::Relaxed);
        }
        for i in 0..8192usize {
            let v = 0.3 * ((i as f32 + n * 13.0) * 0.05).sin();
            self.shared.tap_out.buf[i].store(v.to_bits(), Ordering::Relaxed);
            self.shared.tap_dry.buf[i].store((v * 1.4).to_bits(), Ordering::Relaxed);
        }
        self.shared.tap_out.w.store(8192, Ordering::Relaxed);
        self.shared.tap_dry.w.store(8192, Ordering::Relaxed);
        let raw = RawInput { time: Some(self.t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(988.0, 405.0))), events, ..Default::default() };
        let setter = ParamSetter::new(&*self.host);
        let (p, sh) = (self.params.clone(), self.shared.clone());
        let st = &mut self.st;
        let full = self.ctx.run(raw, |ctx| super::run_frame(ctx, &setter, st, &p, &sh));
        if satcomp_ui::bench::timing() {
            let _ = self.ctx.tessellate(full.shapes, full.pixels_per_point);
            return;
        }
        for b in format!("{:?}", full.shapes).bytes() {
            self.hash ^= b as u64;
            self.hash = self.hash.wrapping_mul(0x100000001b3);
        }
    }

    fn at(x: f32, y: f32) -> Pos2 {
        Pos2::new(x * K, y * K)
    }

    fn click(&mut self, x: f32, y: f32) {
        let p = Self::at(x, y);
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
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

fn script() -> (u64, Vec<String>, Vec<usize>) {
    let mut r = Rig::new();
    for _ in 0..4 {
        r.frame(vec![]);
    }
    let mut marks = Vec::new();
    r.click(250.0, 40.0); // viewport OFF | SPEC: SPEC ... (group 1)
    r.click(330.0, 40.0); // a speed tab
    r.click(396.0, 40.0); // another speed tab
    r.click(504.0, 40.0); // oversampling
    r.click(135.0, 261.0); // band row number: band 1 on
    r.drag(300.0, 100.0, 330.0, 80.0); // node drag in the viewport
    r.click(57.0, 40.0); // scene B
    marks.push(r.log().len());
    r.click(78.0, 40.0); // A>B (here B>A)
    r.click(166.0, 40.0); // RESET
    r.click(30.0, 40.0); // scene A again
    r.click(100.0, 142.0); // hamburger of DYNAMIC / SATURATE area
    r.click(100.0, 248.0);
    r.click(100.0, 56.0); // title row back
    r.click(90.0, 16.0); // title: About
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(90.0, 16.0); // title again: closes About
    r.click(660.0, 16.0); // zoom menu
    r.click(380.0, 16.0); // preset name -> list
    r.click(500.0, 16.0); // next preset
    r.click(518.0, 16.0); // next preset again
    (r.hash, r.log(), marks)
}

#[test]
fn editor_runs_and_the_header_controls_reach_the_host() {
    let (h1, log, marks) = script();
    let (h2, _, _) = script();
    assert_eq!(h1, h2, "editor output must be deterministic");
    let joined = log.join("\n");
    assert!(joined.contains("Oversampling"), "oversampling click should reach the host:\n{joined}");
    assert!(marks[0] > 0);
}

#[test]
fn a_scene_switch_keeps_each_scene_and_a_copy_overwrites_the_other() {
    let mut r = Rig::new();
    for _ in 0..4 {
        r.frame(vec![]);
    }
    let on1 = crate::params::TABLE.iter().position(|e| e.0 == 14).unwrap(); // set 1, band 1 on
    r.click(135.0, 261.0); // band 1 on in scene A
    r.click(31.0, 40.0); // scene B: stores A, B starts as a copy of it
    assert_eq!(r.params.scene_active.load(Ordering::Relaxed), 1);
    {
        let sv = r.params.scene_vals.lock();
        assert_eq!(sv[0].len(), crate::params::TABLE.len(), "A was stored when leaving it");
        assert_eq!(sv[1].len(), crate::params::TABLE.len(), "B starts as a copy");
        assert_eq!(sv[0][on1], 1.0, "A kept band 1 on");
        assert_eq!(sv[1][on1], 1.0);
    }
    r.click(20.0, 40.0); // back to scene A
    assert_eq!(r.params.scene_active.load(Ordering::Relaxed), 0);
    r.click(78.0, 40.0); // A>B
    assert_eq!(r.params.scene_vals.lock()[1][on1], 1.0, "A>B copied the live scene over B");
}

/// A press on the response curve away from every node grabs the nearest band of 2-6 that is off, switches it on and drags it;
/// a press off the curve does nothing. Viewport: x0 127, 528 wide (20 Hz .. 20 kHz log), the 0 dB line at y 151.
#[test]
fn a_press_on_the_curve_grabs_the_nearest_free_band() {
    let mut r = Rig::new();
    for _ in 0..4 {
        r.frame(vec![]);
    }
    let x_2k = 127.0 + (100.0f32).ln() / 6.9077553 * 528.0;
    r.click(x_2k, 110.0); // well above the flat curve: nothing
    assert!(!r.log().iter().any(|l| l.contains(" On ")), "an off-curve press switched a band on: {:?}", r.log());
    // all bands off, the curve is flat at 0 dB: a press at 2 kHz on it picks band 4 (1.2 kHz) over band 5 (3.5 kHz)
    r.drag(x_2k, 151.0, x_2k + 10.0, 120.0);
    let log = r.log();
    assert!(log.iter().any(|l| l == "Sum B4 On 1.000"), "band 4 should switch on: {log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Sum B5 On") || l.starts_with("Sum B3 On")));
    let gain = log.iter().rev().find(|l| l.starts_with("Sum B4 Gain")).expect("the drag sets the gain");
    let g: f32 = gain.rsplit(' ').next().unwrap().parse().unwrap();
    assert!(g > 0.6, "dragged up = a boost (normalised {g})");
    assert_eq!(r.params.sel_band.load(Ordering::Relaxed), 3, "the grabbed band is selected");
}

/// Help mode: the ? button toggles it; hovering then reports the control under the pointer (the selected band's slot in the
/// sidebar) and every target has copy.
#[test]
fn help_mode_reports_what_is_under_the_pointer() {
    use satcomp_ui::help::HelpKey;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(538.0, 16.0); // ?
    assert!(r.st.kit.help_on);
    let hover = |r: &mut Rig, x: f32, y: f32, want: HelpKey| {
        r.frame(vec![Event::PointerMoved(Rig::at(x, y))]);
        assert_eq!(r.st.kit.help_hit.as_ref(), Some(&want), "at ({x}, {y})");
        assert!(super::ui::help_copy(&want).is_some(), "{want:?} has no copy");
    };
    hover(&mut r, 214.0, 16.0, HelpKey::Id("save".into()));
    hover(&mut r, 350.0, 16.0, HelpKey::Id("preset".into()));
    hover(&mut r, 500.0, 16.0, HelpKey::Id("prev_next".into()));
    hover(&mut r, 538.0, 16.0, HelpKey::Id("?".into()));
    hover(&mut r, 580.0, 16.0, HelpKey::Id("init".into()));
    hover(&mut r, 400.0, 150.0, HelpKey::Id("eq_graph".into()));
    hover(&mut r, 135.0, 261.0, HelpKey::Id("band_on".into()));
    hover(&mut r, 50.0, 85.0, HelpKey::Slot(14 + 2)); // FREQ of band 1, set 1
    hover(&mut r, 30.0, 40.0, HelpKey::Id("A".into()));
    hover(&mut r, 720.0, 70.0, HelpKey::Id("readouts".into()));
    r.click(538.0, 16.0);
    assert!(!r.st.kit.help_on);
    r.frame(vec![Event::PointerMoved(Rig::at(50.0, 85.0))]);
    assert_eq!(r.st.kit.help_hit, None);
}

/// Multi-instance audit: idle frame cost and memory of one more open editor (`cargo test -p <crate> editor_frame_cost --release
/// -- --ignored --nocapture`).
#[test]
#[ignore]
fn editor_frame_cost() {
    satcomp_ui::bench::frame_cost("sateq", Rig::new, |r| r.frame(vec![]));
}
