//! Headless smoke test of the editor: drives the page with a scripted mouse against a recording fake host and checks that
//! it neither panics nor behaves non-deterministically, and that the expected parameter writes happen.
//! (nih-plug keeps its parameter setters crate-private, so values are not echoed back; the host write log is what is checked.)

use super::ui::State;
use crate::params::SatVerbParams;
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
    params: Arc<SatVerbParams>,
    shared: Arc<Shared>,
    st: State,
    t: f64,
    hash: u64,
    /// every frame's own hash (to find where two runs part)
    pub trail: Vec<u64>,
    /// hash of the last frame alone, and whether the fake audio thread keeps pushing scope buckets
    last: u64,
    feed: bool,
}

impl Rig {
    fn new() -> Self {
        Self::with_params(|_| {})
    }

    /// A rig whose parameters start from `tweak` (nih-plug's setters are sealed, so state is set before the params are shared).
    fn with_params(tweak: impl FnOnce(&mut SatVerbParams)) -> Self {
        let ctx = egui::Context::default();
        satcomp_ui::init_ctx(&ctx);
        let mut p = SatVerbParams::from_defaults(None); // hermetic: ignore this machine's defaults file
        tweak(&mut p);
        let params = Arc::new(p);
        Self { ctx, host: Arc::new(FakeHost::default()), shared: Arc::new(Shared::new()), st: State::new(0, false, 0, &params), params, t: 1.0, hash: 0xcbf29ce484222325, trail: Vec::new(), last: 0, feed: true }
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
        if self.feed {
            // buckets arrive in host-block sized chunks of 5-9, each a pure function of its absolute index
            let chunk = 5 + (n as usize % 5);
            for _ in 0..chunk {
                let i = self.shared.scope.head() as f32;
                let v = 0.3 + 0.2 * (i * 0.1).sin() + 0.1 * (i * 0.37).sin();
                let open = (i as usize / 60) % 2 == 0;
                self.shared.scope.push(if open { v } else { v * 0.05 }, v);
                self.shared.meter.push([0.4, if open { 1.0 } else { 0.05 }, v, v, if open { (i % 60.0) / 60.0 } else { -1.0 }, open as u8 as f32]);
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
        self.trail.push(fh);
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
    r.drag(77.0, 225.0, 77.0, 205.0); // DRIVE
    r.click(71.0, 40.0); // scene B
    r.click(25.0, 40.0); // SAT on
    r.drag(40.0, 322.0, 40.0, 250.0); // STAGE (the stepped slider)
    r.click(268.0, 40.0); // ALGO: next
    r.drag(186.0, 265.0, 186.0, 245.0); // FEEDBACK
    r.drag(221.0, 322.0, 221.0, 305.0); // MORPH A>B
    r.drag(326.0, 311.0, 326.0, 296.0); // DEPTH
    r.rclick(221.0, 300.0); // SAT MODE: right-click = the modes
    r.click(221.0, 330.0); // (inside the menu, pushed up to the canvas bottom: any row)
    r.click(331.0, 40.0); // MOD tab
    r.drag(186.0, 219.0, 186.0, 200.0); // WOBBLE
    r.click(366.0, 40.0); // GTE tab
    r.click(396.0, 254.0); // GATE ON
    r.drag(300.0, 100.0, 340.0, 80.0); // scope viewport
    r.click(410.0, 40.0); // the EQ page
    r.drag(186.0, 265.0, 186.0, 250.0); // band 1 FREQ
    r.click(398.0, 44.0); // the EQ square: on
    r.click(400.0, 186.0); // LOOP stage
    r.click(410.0, 40.0); // back from the EQ page
    r.click(544.0, 62.0); // FREEZE
    r.drag(544.0, 210.0, 544.0, 232.0); // FRZ DECAY
    r.drag(544.0, 265.0, 544.0, 255.0); // MIX
    r.drag(544.0, 312.0, 544.0, 300.0); // OUT GAIN
    r.click(198.0, 16.0); // oversampling list
    r.click(205.0, 75.0); // 8x
    r.click(544.0, 16.0); // BYPASS on
    r.click(544.0, 16.0); // and off
    r.click(290.0, 16.0); // preset dropdown
    r.click(290.0, 16.0);
    r.click(60.0, 16.0); // About page on
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(60.0, 16.0); // and off
    r.rclick(592.0, 332.0); // grip: size menu
    r.rclick(592.0, 332.0);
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
        "Drive", "Scene A/B", "Saturate", "Stage", "Algo", "Feedback", "Morph A>B", "Morph Depth", "Saturate Mode", "Wobble", "Gate", "Pre B1 Freq", "EQ", "Freeze",
        "Freeze Decay", "Mix", "Out Gain", "Oversampling", "Bypass",
    ] {
        assert!(log.iter().any(|l| l.starts_with(want)), "no write to {want}: {log:?}");
    }
}

#[test]
fn the_tabs_and_the_eq_page_switch_the_hub_without_writing_parameters() {
    let mut r = Rig::new();
    r.frame(vec![]);
    let tab = |r: &Rig| r.params.hub_tab.load(std::sync::atomic::Ordering::Relaxed);
    r.click(331.0, 40.0);
    assert_eq!(tab(&r), 1);
    r.click(366.0, 40.0);
    assert_eq!(tab(&r), 2);
    r.click(410.0, 40.0);
    assert_eq!(tab(&r), 3, "the EQ page");
    r.click(410.0, 40.0);
    assert_eq!(tab(&r), 2, "back to the tab it came from");
    assert!(r.log().is_empty(), "{:?}", r.log());
}

#[test]
fn a_new_algo_sets_its_character_cells_to_its_defaults() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(268.0, 40.0); // HALL -> CLOUD (SPREAD, BLOOM)
    let log = r.log();
    assert!(log.iter().any(|l| l.starts_with("Algo")), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("Character 1")) && log.iter().any(|l| l.starts_with("Character 2")), "{log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Character 3")), "CLOUD has no third cell: {log:?}");
}

#[test]
fn help_mode_reports_what_is_under_the_pointer() {
    use satcomp_ui::help::HelpKey;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(389.0, 16.0); // ?
    assert!(r.st.kit.help_on);
    let hover = |r: &mut Rig, x: f32, y: f32, want: HelpKey| {
        r.frame(vec![Event::PointerMoved(Rig::at(x, y))]);
        assert_eq!(r.st.kit.help_hit.as_ref(), Some(&want), "at ({x}, {y})");
        assert!(super::ui::help_copy(&want).is_some(), "{want:?} has no copy");
    };
    hover(&mut r, 200.0, 40.0, HelpKey::Slot(4)); // ALGO
    hover(&mut r, 77.0, 225.0, HelpKey::Slot(2)); // DRIVE, scene A
    hover(&mut r, 186.0, 265.0, HelpKey::Slot(12)); // FEEDBACK
    hover(&mut r, 300.0, 120.0, HelpKey::Id("ir".into()));
    hover(&mut r, 77.0, 120.0, HelpKey::Id("plot".into()));
    hover(&mut r, 544.0, 160.0, HelpKey::Slot(36)); // FRZ FILTER
    hover(&mut r, 544.0, 16.0, HelpKey::Id("BYPASS".into()));
    r.click(71.0, 40.0); // edit scene B: the scene cells report B's slots
    hover(&mut r, 77.0, 225.0, HelpKey::Slot(51));
}

#[test]
#[ignore]
fn editor_frame_cost() {
    let mut r = Rig::new();
    let t0 = std::time::Instant::now();
    for _ in 0..200 {
        r.frame(vec![]);
    }
    eprintln!("{:.2} ms / frame", t0.elapsed().as_secs_f64() * 1000.0 / 200.0);
}
