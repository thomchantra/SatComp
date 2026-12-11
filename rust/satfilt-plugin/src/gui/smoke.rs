//! Headless smoke test of the editor: drives the page with a scripted mouse against a recording fake host and checks that
//! it neither panics nor behaves non-deterministically, and that the expected parameter writes happen.
//! (nih-plug keeps its parameter setters crate-private, so values are not echoed back; the host write log is what is checked.)

use super::ui::State;
use crate::params::SatFiltParams;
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
    params: Arc<SatFiltParams>,
    shared: Arc<Shared>,
    st: State,
    t: f64,
    hash: u64,
    mods: Modifiers,
}

impl Rig {
    fn new() -> Self {
        let ctx = egui::Context::default();
        satcomp_ui::init_ctx(&ctx);
        let params = Arc::new(SatFiltParams::from_defaults(None)); // hermetic: ignore this machine's defaults file
        Self { ctx, host: Arc::new(FakeHost::default()), shared: Arc::new(Shared::new()), st: State::new(&params), params, t: 1.0, hash: 0xcbf29ce484222325, mods: Modifiers::NONE }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.03;
        let ord = std::sync::atomic::Ordering::Relaxed;
        let n = (self.t * 10.0) as f32;
        self.shared.opk[0].store(0.5 + 0.3 * n.sin(), ord);
        self.shared.opk[1].store(0.4 + 0.3 * n.cos(), ord);
        // the spectrum taps: a few partials, pure functions of the absolute index
        for _ in 0..512 {
            let i = self.shared.tap_out.w.load(ord) as f32;
            let v = 0.3 * (i * 0.05).sin() + 0.1 * (i * 0.31).sin();
            self.shared.tap_out.push(v);
            self.shared.tap_dry.push(v * 1.4);
        }
        self.shared.spec_vis_ms.store(self.shared.now_ms(), ord);
        let raw = RawInput { time: Some(self.t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(super::W * 1.5, super::H * 1.5))), events, modifiers: self.mods, ..Default::default() };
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

    fn reopen_editor(&mut self) {
        self.t = 0.0;
        self.ctx = egui::Context::default();
        satcomp_ui::init_ctx(&self.ctx);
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
    r.drag(197.0, 157.0, 260.0, 100.0); // the viewport point: cutoff and resonance
    r.drag(50.0, 257.0, 50.0, 237.0); // CUTOFF cell
    r.drag(210.0, 258.0, 210.0, 238.0); // GAIN cell
    r.drag(190.0, 423.0, 190.0, 403.0); // DRIVE cell of the saturation section
    r.click(380.0, 89.0); // oversampling dropdown
    r.click(330.0, 142.0); // 8x
    r.click(333.0, 40.0); // family: next
    r.click(300.0, 316.0); // mode shortcut HP
    r.click(190.0, 368.0); // SHAPE combo: open the list
    r.click(190.0, 386.0); // and pick the first entry
    r.click(290.0, 368.0); // STAGE combo: open
    r.click(290.0, 386.0); // first stage
    r.click(20.0, 345.0); // SATURATE tab square: off
    r.click(20.0, 345.0); // and on
    r.drag(380.0, 520.0, 380.0, 500.0); // OUT GAIN
    r.click(380.0, 245.0); // LIMIT on
    r.click(175.0, 345.0); // MODULATE tab
    r.click(50.0, 460.0); // MOD DEST: the list
    r.click(40.0, 422.0); // CUTOFF (switches slot A on)
    r.drag(216.0, 482.0, 216.0, 432.0); // MOD CYCLE: SYNC
    r.click(133.0, 482.0); // shape: random
    r.drag(133.0, 506.0, 133.0, 490.0); // RATE in SYNC: the division
    r.click(300.0, 345.0); // COLOR tab (placeholder)
    r.click(60.0, 345.0); // back to SATURATE
    r.click(320.0, 40.0); // EQ view
    r.drag(120.0, 135.0, 140.0, 110.0); // band 2's node
    r.drag(300.0, 80.0, 330.0, 80.0); // tilt
    r.click(250.0, 222.0); // POST-FILTER
    r.drag(50.0, 293.0, 50.0, 280.0); // band 1 FREQ row
    r.click(320.0, 40.0); // back to the filter
    r.click(380.0, 40.0); // BYPASS on
    r.click(380.0, 40.0); // and off
    // scenes: B, its own cutoff, the routing, the wets, A>B, INIT B
    r.click(42.0, 40.0);
    r.drag(50.0, 257.0, 50.0, 243.0);
    r.click(380.0, 128.0);
    r.drag(380.0, 161.0, 380.0, 150.0);
    r.drag(380.0, 184.0, 380.0, 174.0);
    r.click(70.0, 40.0);
    r.click(120.0, 40.0);
    r.click(20.0, 40.0);
    r.rclick(412.0, 541.0); // grip: size menu
    r.rclick(412.0, 541.0);
    r.click(268.0, 16.0); // preset name: the list
    r.click(250.0, 28.0); // Initialize preset
    r.reopen_editor();
    r.frame(vec![]);
    (r.hash, r.log())
}

#[test]
fn the_editor_runs_scripted_input_and_is_deterministic() {
    let (h1, _) = script();
    let (h2, log) = script();
    assert_eq!(h1, h2, "frames differ between two identical runs");
    for want in ["Cutoff", "Resonance", "Gain", "Sat Drive", "Oversampling", "Family", "Mode", "Shaper", "Stage", "Saturate", "Out Gain", "Limit", "Mod 1 On", "Mod 1 Cycle", "Mod 1 Shape", "Bypass", "B Cutoff", "Scene Route", "A Wet", "B Wet", "B Family"] {
        assert!(log.iter().any(|l| l.starts_with(want)), "no write to {want}: {log:?}");
    }
}

#[test]
fn initialize_preset_writes_every_stored_parameter_back_to_its_default() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(268.0, 16.0); // the preset name opens the list
    r.click(250.0, 28.0); // its first entry: Initialize preset
    assert_eq!(r.log().len(), crate::params::TABLE.len() - satfilt_dsp::preset::EXCLUDED.len(), "{:?}", r.log());
}

#[test]
fn the_scene_tabs_edit_their_own_twins() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.drag(50.0, 257.0, 50.0, 237.0); // CUTOFF on scene A
    let a = r.log();
    assert!(a.iter().any(|l| l.starts_with("Cutoff ")) && !a.iter().any(|l| l.starts_with("B ")), "{a:?}");
    r.click(42.0, 40.0); // the B tab brings B into the chain (route A > B) and edits it
    r.drag(50.0, 257.0, 50.0, 237.0);
    let log = r.log();
    assert!(log.iter().any(|l| l.starts_with("Scene Route")), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("B Cutoff")), "{log:?}");
    let n_a = log.iter().filter(|l| l.starts_with("Cutoff ")).count();
    r.drag(50.0, 257.0, 50.0, 247.0);
    let after = r.log();
    assert_eq!(after.iter().filter(|l| l.starts_with("Cutoff ")).count(), n_a, "scene B edits must not write scene A: {after:?}");
    // B>A copies B over A: every per-scene A slot is written
    let before = after.len();
    r.click(70.0, 40.0);
    let copied = r.log()[before..].to_vec();
    assert_eq!(copied.len(), crate::params::SCENE_SLOTS.len(), "{copied:?}");
    assert!(copied.iter().all(|l| !l.starts_with("B ")), "{copied:?}");
}

#[test]
fn the_pencil_opens_the_draw_view_and_a_click_adds_a_point_to_the_scene_curve() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    assert_eq!(r.params.curve_snapshot(0).n, 2);
    r.click(162.0, 369.0); // pencil: opens the draw view and picks the Custom shaper
    assert!(r.log().iter().any(|l| l.starts_with("Shaper")), "{:?}", r.log());
    r.frame(vec![]);
    r.click(100.0, 430.0); // a point on the curve in the saturator's viewport (symmetry tool: the mirror image comes with it)
    let n = r.params.curve_snapshot(0).n;
    assert!(n > 2, "the click adds a point to scene A's curve: {n}");
    assert_eq!(r.params.curve_snapshot(1).n, 2, "scene B's curve is its own");
    r.click(162.0, 369.0); // the close cross (the pencil's place)
    r.click(175.0, 100.0); // the viewport is live again: a click there is the filter's, not the curve's
    assert_eq!(r.params.curve_snapshot(0).n, n);
}

/// Draft 4, stage 2: the EQ tab and view, the SATURATE rows and the tab squares write their own slots.
#[test]
fn the_eq_tab_the_saturate_rows_and_the_tab_squares_write_their_slots() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let wrote = |r: &Rig, from: usize, name: &str| r.log()[from..].iter().any(|l| l.starts_with(name));
    // EQ: the label opens the view, the node drag writes freq + gain of band 2 (a bell), empty space tilts
    r.click(320.0, 40.0);
    assert!(r.st.eq_view_open());
    let n0 = r.log().len();
    r.drag(120.0, 135.0, 140.0, 110.0);
    assert!(wrote(&r, n0, "EQ Pre B2 Freq") && wrote(&r, n0, "EQ Pre B2 Gain"), "{:?}", &r.log()[n0..]);
    let n0 = r.log().len();
    r.drag(300.0, 80.0, 330.0, 80.0);
    assert!(wrote(&r, n0, "EQ Pre Tilt"), "{:?}", &r.log()[n0..]);
    let n0 = r.log().len();
    r.click(305.0, 40.0); // the EQ square: the module
    assert!(wrote(&r, n0, "EQ Module Bypass"), "{:?}", &r.log()[n0..]);
    // the POST stage: its rows write the post slots
    r.click(250.0, 222.0);
    let n0 = r.log().len();
    r.drag(50.0, 293.0, 50.0, 280.0);
    r.click(190.0, 247.0); // band 3's first type tile
    assert!(wrote(&r, n0, "EQ Post B1 Freq") && wrote(&r, n0, "EQ Post B3 Type") && !wrote(&r, n0, "EQ Pre"), "{:?}", &r.log()[n0..]);
    let n0 = r.log().len();
    r.click(14.0, 222.0); // PRE-FILTER's square: bypasses the pre stage
    assert!(wrote(&r, n0, "EQ Pre Bypass"), "{:?}", &r.log()[n0..]);
    // back to the filter: the rows are the filter's again
    r.click(320.0, 40.0);
    assert!(!r.st.eq_view_open());
    let n0 = r.log().len();
    r.drag(50.0, 257.0, 50.0, 237.0);
    assert!(wrote(&r, n0, "Cutoff"), "{:?}", &r.log()[n0..]);
    // SATURATE rows
    let n0 = r.log().len();
    r.drag(290.0, 437.0, 290.0, 425.0); // PHASE
    r.drag(240.0, 460.0, 240.0, 450.0); // BIAS
    r.click(258.0, 483.0); // wrap: mirror
    r.drag(196.0, 506.0, 196.0, 490.0); // HPF
    r.drag(196.0, 529.0, 196.0, 545.0); // LPF (down)
    r.drag(290.0, 515.0, 290.0, 530.0); // SAT MIX (down)
    for name in ["Sat Phase", "Bias", "Sat Wrap", "Sat HPF", "Sat LPF", "Sat Mix"] {
        assert!(wrote(&r, n0, name), "no write to {name}: {:?}", &r.log()[n0..]);
    }
    assert!(!wrote(&r, n0, "B "), "scene A edits only: {:?}", &r.log()[n0..]);
    // the tab squares: saturator, modulation, colour of the edited scene
    let n0 = r.log().len();
    r.click(20.0, 345.0);
    r.click(129.0, 345.0);
    r.click(238.0, 345.0);
    for name in ["Saturate", "Mod On", "Color On"] {
        assert!(wrote(&r, n0, name), "no write to {name}: {:?}", &r.log()[n0..]);
    }
    assert_eq!(r.st.tab_open(), 0, "a square does not switch the tab");
    // scene B: the squares write B's twins
    r.click(42.0, 40.0);
    let n0 = r.log().len();
    r.click(238.0, 345.0);
    assert!(wrote(&r, n0, "B Color On"), "{:?}", &r.log()[n0..]);
}

/// Stage 3: the COLOR tab writes the colour slots of the edited scene, its cells follow the type, and the view runs.
#[test]
fn the_color_tab_writes_the_colour_slots() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let wrote = |r: &Rig, from: usize, name: &str| r.log()[from..].iter().any(|l| l.starts_with(name));
    r.click(300.0, 345.0); // COLOR tab
    assert_eq!(r.st.tab_open(), 2);
    let n0 = r.log().len();
    r.click(238.0, 345.0); // its square: on
    r.click(50.0, 437.0); // POST-FILT
    r.drag(50.0, 470.0, 50.0, 455.0); // slot 0 (DIFFUSOR: FREQ)
    r.drag(130.0, 517.0, 130.0, 502.0); // slot 3 (SPREAD)
    r.drag(300.0, 450.0, 300.0, 440.0); // HP
    r.drag(300.0, 515.0, 300.0, 530.0); // COLOR MIX (down)
    for name in ["Color On", "Color Pre/Post 1.000", "Color Freq", "Color Spread", "Color HPF", "Color Mix"] {
        assert!(wrote(&r, n0, name), "no write to {name}: {:?}", &r.log()[n0..]);
    }
    // scene B edits B's colour
    r.click(42.0, 40.0);
    let n0 = r.log().len();
    r.drag(300.0, 515.0, 300.0, 530.0); // down (it starts at 100 %)
    assert!(wrote(&r, n0, "B Color Mix"), "{:?}", &r.log()[n0..]);
}

/// Stage 4: the MODULATE tab edits the selected slot of the edited scene, the slot menu copies a slot, and a live value from
/// the engine marks its target's slider.
#[test]
fn the_modulate_tab_edits_its_slot_and_marks_the_target() {
    use std::sync::atomic::Ordering::Relaxed;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let wrote = |r: &Rig, from: usize, name: &str| r.log()[from..].iter().any(|l| l.starts_with(name));
    r.click(175.0, 345.0);
    assert_eq!(r.st.tab_open(), 1);
    // MOD DEST switches the slot: a target turns it on and aims it, OFF turns it off (the grouped list sits clamped above)
    let n0 = r.log().len();
    r.click(50.0, 460.0);
    r.click(40.0, 434.0); // RES
    assert!(wrote(&r, n0, "Mod 1 Target 0.125") && wrote(&r, n0, "Mod 1 On 1.000"), "{:?}", &r.log()[n0..]);
    let n0 = r.log().len();
    r.click(50.0, 460.0);
    r.click(40.0, 398.0); // OFF
    assert!(wrote(&r, n0, "Mod 1 On 0.000") && !wrote(&r, n0, "Mod 1 Target"), "{:?}", &r.log()[n0..]);
    r.click(70.0, 368.0); // slot B
    let n0 = r.log().len();
    r.drag(50.0, 437.0, 50.0, 400.0); // MOD SRC (4 values: a longer drag steps one)
    r.click(50.0, 460.0); // MOD DEST
    r.click(40.0, 422.0); // CUTOFF
    r.click(133.0, 460.0); // shape: tri
    r.drag(50.0, 506.0, 50.0, 490.0); // DEPTH
    r.click(76.0, 529.0); // direction: up
    r.drag(133.0, 506.0, 133.0, 490.0); // RATE
    r.drag(133.0, 529.0, 133.0, 515.0); // PHASE
    r.drag(216.0, 506.0, 216.0, 490.0); // ROUND
    r.drag(216.0, 529.0, 216.0, 515.0); // WIDTH
    r.click(310.0, 365.0); // PINGPONG (top right)
    r.drag(216.0, 482.0, 216.0, 432.0); // MOD CYCLE (last: SYNC turns RATE into the division)
    for name in ["Mod 2 Source", "Mod 2 Target", "Mod 2 On", "Mod 2 Shape", "Mod 2 Cycle", "Mod 2 Pingpong", "Mod 2 Depth", "Mod 2 Direction", "Mod 2 Rate", "Mod 2 Phase", "Mod 2 Round", "Mod 2 Width"] {
        assert!(wrote(&r, n0, name), "no write to {name}: {:?}", &r.log()[n0..]);
    }
    assert!(!wrote(&r, n0, "Mod 1 ") && !wrote(&r, n0, "B "), "slot B of scene A only: {:?}", &r.log()[n0..]);
    // right-click slot B: COPY TO C writes slot C's seventeen fields
    r.rclick(70.0, 368.0);
    let n0 = r.log().len();
    r.click(70.0, 408.0);
    let c: Vec<_> = r.log()[n0..].iter().filter(|l| l.starts_with("Mod 3 ")).cloned().collect();
    assert_eq!(c.len(), 17, "{:?}", &r.log()[n0..]);
    // a live value from the engine marks its slider (scene A, RES); none = no mark
    r.shared.mod_live[0][1].store(70.0, Relaxed);
    r.frame(vec![]);
    assert_eq!(r.st.kit.modv[crate::params::S_RES], 70.0);
    r.shared.mod_live[0][1].store(f32::NAN, Relaxed);
    r.frame(vec![]);
    assert!(r.st.kit.modv[crate::params::S_RES].is_nan());
    // scene B: its own slots
    r.click(42.0, 40.0);
    r.click(30.0, 368.0); // slot A of scene B
    let n0 = r.log().len();
    r.drag(50.0, 506.0, 50.0, 490.0);
    assert!(wrote(&r, n0, "B Mod 1 Depth"), "{:?}", &r.log()[n0..]);
}

/// Stage 5: MOD DEST's value half drags like a slider (switching the slot on), a sidechain source brings the detector column.
#[test]
fn mod_dest_drags_and_a_sidechain_source_shows_the_detector() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let wrote = |r: &Rig, from: usize, name: &str| r.log()[from..].iter().any(|l| l.starts_with(name));
    r.click(175.0, 345.0);
    let n0 = r.log().len();
    r.drag(50.0, 482.0, 50.0, 466.0); // MOD DEST value half: OFF -> CUTOFF -> RES
    assert!(wrote(&r, n0, "Mod 1 On 1.000") && wrote(&r, n0, "Mod 1 Target"), "{:?}", &r.log()[n0..]);
    let n0 = r.log().len();
    r.drag(50.0, 437.0, 50.0, 352.0); // MOD SRC: up to SC INT
    assert!(wrote(&r, n0, "Mod 1 Source 0.667"), "{:?}", &r.log()[n0..]);
    let n0 = r.log().len();
    r.drag(300.0, 460.0, 300.0, 445.0); // THRES
    r.drag(300.0, 483.0, 300.0, 470.0); // RATIO
    // the fake host does not echo writes: the editor shows a written value for a moment only, so pick the source again
    r.drag(50.0, 437.0, 50.0, 352.0);
    r.drag(300.0, 506.0, 300.0, 495.0); // ATK
    r.drag(300.0, 529.0, 300.0, 518.0); // REL
    for name in ["Mod 1 Threshold", "Mod 1 Ratio", "Mod 1 Attack", "Mod 1 Release"] {
        assert!(wrote(&r, n0, name), "no write to {name}: {:?}", &r.log()[n0..]);
    }
}

/// Stage 6: the cycle editor. Dragging a point of the (unedited) sine gives the slot its own edited sine; the pencil starts
/// CUSTOM from it; on CUSTOM a click adds a point and a double-click removes it.
#[test]
fn the_cycle_editor_edits_the_slots_curve() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(175.0, 345.0); // MODULATE
    assert_eq!(r.params.mod_curves_snapshot()[0][0].base, -1, "nothing drawn yet");
    // the sine's top point (phase 0.25, value 1) sits at (155, 376): drag it down
    r.drag(155.0, 376.0, 155.0, 394.0);
    let m = r.params.mod_curves_snapshot()[0][0];
    assert_eq!(m.base, 0, "the sine now plays its edit");
    assert!(m.curve.p[1].1 < 0.8 && m.curve.n == 5, "{:?}", &m.curve.p[..m.curve.n]);
    // the pencil: CUSTOM from the edited sine
    r.click(160.0, 482.0);
    let c = r.params.mod_curves_snapshot()[0][0];
    assert_eq!(c.base, 6);
    assert_eq!(c.curve.p[1], m.curve.p[1], "CUSTOM starts from the cycle that was playing");
    // a click on the empty plot adds a point, a double-click on it removes it
    r.click(290.0, 395.0);
    let n1 = r.params.mod_curves_snapshot()[0][0].curve.n;
    assert_eq!(n1, 6, "a point added");
    r.click(290.0, 395.0);
    r.click(290.0, 395.0);
    assert_eq!(r.params.mod_curves_snapshot()[0][0].curve.n, 5, "and removed");
    // the bottom of the plot is live too (it used to sit under the buttons): a point there
    r.click(250.0, 440.0);
    assert_eq!(r.params.mod_curves_snapshot()[0][0].curve.n, 6, "a point at the bottom");
    // a handle dragged far above the plot stays inside it
    let c = r.params.mod_curves_snapshot()[0][0].curve;
    let (hx, hy) = c.handle_base(0);
    let (sx, sy) = (94.5 + (hx + 1.0) * 0.5 * 243.5, 409.0 - (hy + c.bend[0]) * 33.0);
    r.drag(sx, sy, sx, 300.0);
    let c = r.params.mod_curves_snapshot()[0][0].curve;
    assert!(c.handle_base(0).1 + c.bend[0] <= 1.0 + 1e-6, "{} + {}", c.handle_base(0).1, c.bend[0]);
    // scene copy takes the cycles along
    r.click(70.0, 40.0); // A>B
    assert_eq!(r.params.mod_curves_snapshot()[1][0], r.params.mod_curves_snapshot()[0][0]);
}

/// Hammer the cycle editor with clicks, double clicks and drags (stock shapes and CUSTOM): it must never panic, and the curve
/// stays valid.
#[test]
fn the_cycle_editor_survives_a_storm() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(175.0, 345.0);
    let mut s = 0x2468_ace1u32;
    let mut rnd = |lo: f32, hi: f32| {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        lo + (hi - lo) * ((s >> 8) as f32 / (1u32 << 24) as f32)
    };
    for k in 0..160 {
        if k % 40 == 0 {
            r.click(160.0, 482.0); // the pencil (CUSTOM shows for a while: the fake host does not echo)
        }
        let (x0, y0) = (rnd(94.0, 340.0), rnd(373.0, 446.0));
        match k % 4 {
            0 => r.click(x0, y0),
            1 => {
                r.click(x0, y0);
                r.click(x0, y0);
            }
            2 => r.drag(x0, y0, rnd(80.0, 350.0), rnd(350.0, 460.0)),
            _ => r.click(rnd(240.0, 340.0), 365.0), // CRV / PINGPONG (top right)
        }
    }
    for sc in r.params.mod_curves_snapshot() {
        for m in sc {
            let c = m.curve;
            assert!(c.n >= 2 && c.p[0].0 == -1.0 && c.p[c.n - 1].0 == 1.0);
            assert!(c.pts().windows(2).all(|w| w[1].0 > w[0].0), "sorted");
        }
    }
}

/// Hammer the draw view with a long pseudo-random mix of clicks, double clicks and drags in every tool: it must never panic.
#[test]
fn the_draw_view_survives_a_storm_of_clicks_and_drags() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(162.0, 369.0); // pencil
    r.frame(vec![]);
    let mut s = 0x1234_5678u32;
    let mut rnd = |lo: f32, hi: f32| {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        lo + (hi - lo) * ((s >> 8) as f32 / (1u32 << 24) as f32)
    };
    for k in 0..150 {
        let (x0, y0) = (rnd(10.0, 173.0), rnd(358.0, 539.0));
        match k % 5 {
            0 => r.click(x0, y0),
            1 => {
                r.click(x0, y0);
                r.click(x0, y0);
            }
            2 => r.drag(x0, y0, rnd(10.0, 173.0), rnd(358.0, 539.0)),
            3 => r.drag(x0, y0, x0, rnd(358.0, 539.0)),
            _ => {
                // the tool icons and the segment toggle
                let t = [(80.0, 369.0), (98.0, 369.0), (116.0, 369.0), (16.0, 369.0), (42.0, 369.0)][(k / 5) % 5];
                r.click(t.0, t.1);
            }
        }
        if !r.st.curve_edit_open() {
            r.click(162.0, 369.0);
            r.frame(vec![]);
        }
    }
    let c = r.params.curve_snapshot(0);
    assert!(c.n >= 2);
}

#[test]
fn the_logo_cycles_schemes_and_flips_light_and_the_title_opens_the_pages() {
    use std::sync::atomic::Ordering::Relaxed;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let pal0 = r.params.palette_v2.load(Relaxed);
    r.click(20.0, 16.0); // one click: the next scheme once the double-click window has passed
    for _ in 0..14 {
        r.frame(vec![]);
    }
    assert_ne!(r.params.palette_v2.load(Relaxed), pal0, "a logo click picks the next scheme");
    assert!(!r.params.light.load(Relaxed));
    r.click(20.0, 16.0); // two clicks inside the window: light / dark
    r.click(20.0, 16.0);
    for _ in 0..14 {
        r.frame(vec![]);
    }
    assert!(r.params.light.load(Relaxed), "a double click flips light / dark");
    // the title opens the pages; the tabs switch, the cross closes
    r.click(60.0, 16.0);
    assert!(r.st.app.about > 0, "the title opens About");
    r.click(300.0, 64.0);
    assert_eq!(r.st.app.about, 2, "CHANGELOG");
    r.click(170.0, 64.0);
    assert_eq!(r.st.app.about, 3, "PREFERENCES");
    for _ in 0..5 {
        r.frame(vec![]);
    }
    r.click(335.0, 64.0);
    assert_eq!(r.st.app.about, 0, "the cross closes the pages");
}

/// The theme editor over SatFilt's layout: random clicks and drags everywhere except the save icon (it writes the user's themes file).
#[test]
fn the_theme_editor_survives_clicks_and_drags() {
    use satcomp_ui::appearance::ThemeEdit;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.st.app.edit = Some(ThemeEdit::blank());
    r.frame(vec![]);
    let mut s = 0x9e37_79b9u32;
    let mut rnd = |lo: f32, hi: f32| {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        lo + (hi - lo) * ((s >> 8) as f32 / (1u32 << 24) as f32)
    };
    for k in 0..120 {
        let (x, y) = (rnd(5.0, 340.0), rnd(10.0, 480.0));
        // keep off the save icon (third cell of the name row, in the tab panel: saving writes the real themes file)
        if (172.0..262.0).contains(&x) && (466.0..514.0).contains(&y) {
            continue;
        }
        match k % 3 {
            0 => r.click(x, y),
            1 => r.drag(x, y, rnd(5.0, 340.0), rnd(10.0, 480.0)),
            _ => r.rclick(x, y),
        }
        if r.st.app.edit.is_none() {
            break; // cancelled
        }
    }
}

#[test]
fn shift_click_on_the_logo_rolls_colour_and_font() {
    use std::sync::atomic::Ordering::Relaxed;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let (pal0, face0) = (r.params.palette_v2.load(Relaxed), r.params.font.load(Relaxed));
    r.mods = Modifiers::SHIFT;
    r.click(20.0, 16.0);
    r.mods = Modifiers::NONE;
    for _ in 0..14 {
        r.frame(vec![]);
    }
    assert_ne!(r.params.palette_v2.load(Relaxed), pal0, "a new scheme");
    assert_ne!(r.params.font.load(Relaxed), face0, "a new font");
    assert!(!r.params.light.load(Relaxed), "the shift click is not the first half of a double click");
}

#[test]
fn a_fresh_instance_opens_at_125_percent_and_the_ui_fills_it() {
    // the default window is 125 % of the grid; the UI's quarter-step scale must land on 1.25, not floor to 1.0 on a size
    // rounded down (486 x 1.25 = 607.5 used to truncate to 607 and drew the UI at 100 % inside the bigger window)
    let p = SatFiltParams::from_defaults(None);
    let (w, h) = p.editor_state.size();
    let s = ((w as f32 / super::W).min(h as f32 / super::H) * 4.0 + 0.02).floor() / 4.0;
    assert_eq!(s, 1.25, "{w} x {h}");
    let s1 = (((h - 1) as f32 / super::H).min(w as f32 / super::W) * 4.0 + 0.02).floor() / 4.0;
    assert_eq!(s1, 1.25, "a host one pixel short still gets the step");
    assert!(p.limit_on.value(), "the safety limiter is on by default");
}

/// Help mode: the ? button toggles it; hovering then reports the control under the pointer (the edited scene's slot, the
/// shape group by family) and every target has copy.
#[test]
fn help_mode_reports_what_is_under_the_pointer() {
    use satcomp_ui::help::HelpKey;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(402.0, 16.0); // ?
    assert!(r.st.kit.help_on);
    let hover = |r: &mut Rig, x: f32, y: f32, want: HelpKey| {
        r.frame(vec![Event::PointerMoved(Rig::at(x, y))]);
        assert_eq!(r.st.kit.help_hit.as_ref(), Some(&want), "at ({x}, {y})");
        assert!(super::ui::help_copy(&want).is_some(), "{want:?} has no copy");
    };
    hover(&mut r, 160.0, 16.0, HelpKey::Id("save".into()));
    hover(&mut r, 260.0, 16.0, HelpKey::Id("preset".into()));
    hover(&mut r, 366.0, 16.0, HelpKey::Id("prev_next".into()));
    hover(&mut r, 402.0, 16.0, HelpKey::Id("?".into()));
    hover(&mut r, 40.0, 253.0, HelpKey::Slot(10)); // CUTOFF, scene A
    hover(&mut r, 150.0, 120.0, HelpKey::Id("view".into()));
    hover(&mut r, 20.0, 40.0, HelpKey::Id("A".into()));
    hover(&mut r, 30.0, 293.0, HelpKey::Id("mode:0".into())); // LADDER's shape group
    hover(&mut r, 60.0, 373.0, HelpKey::Id("plot".into()));
    hover(&mut r, 379.0, 245.0, HelpKey::Id("LIMIT".into()));
    hover(&mut r, 379.0, 218.0, HelpKey::Id("in_out".into()));
    hover(&mut r, 379.0, 79.0, HelpKey::Id("os".into()));
    hover(&mut r, 322.0, 40.0, HelpKey::Id("eq_tab".into()));
    hover(&mut r, 60.0, 345.0, HelpKey::Id("tab_sat".into()));
    hover(&mut r, 196.0, 506.0, HelpKey::Slot(crate::params::S_SAT_HP));
    hover(&mut r, 258.0, 483.0, HelpKey::Id("wrap".into()));
    // the drop-down cells (label + value): STAGE, then COLOR FX, MOD SRC and MOD CYCLE on their tabs
    let titled = |r: &mut Rig, x: f32, y: f32, want: &str| {
        r.frame(vec![Event::PointerMoved(Rig::at(x, y))]);
        let key = r.st.kit.help_hit.clone();
        assert_eq!(key.as_ref().and_then(|k| super::ui::help_copy(k)).map(|h| h.title), Some(want), "at ({x}, {y}): {key:?}");
    };
    titled(&mut r, 290.0, 365.0, "STAGE");
    titled(&mut r, 290.0, 390.0, "STAGE");
    r.click(300.0, 345.0); // COLOR tab
    titled(&mut r, 40.0, 365.0, "COLOR FX");
    titled(&mut r, 40.0, 390.0, "COLOR FX");
    r.click(175.0, 345.0); // MODULATE tab
    titled(&mut r, 40.0, 412.0, "MOD SRC");
    titled(&mut r, 200.0, 458.0, "MOD CYCLE");
    titled(&mut r, 200.0, 484.0, "MOD CYCLE");
    r.click(60.0, 345.0); // back to SATURATE
    r.click(41.0, 40.0); // edit scene B: the scene cells report B's slots
    hover(&mut r, 40.0, 253.0, HelpKey::Slot(38));
    r.click(402.0, 16.0);
    assert!(!r.st.kit.help_on);
    r.frame(vec![Event::PointerMoved(Rig::at(40.0, 253.0))]);
    assert_eq!(r.st.kit.help_hit, None);
}

/// The viewport's response curve is cached: idle frames with unchanged parameters do not recompute it (it runs the filter on an
/// impulse and takes an FFT, ~1 ms a frame when it was recomputed every time).
#[test]
fn the_response_curve_is_cached_while_nothing_changes() {
    let mut r = Rig::new();
    for _ in 0..4 {
        r.frame(vec![]);
    }
    let p = r.st.resp_ptr(0);
    assert!(!p.is_null());
    for _ in 0..10 {
        r.frame(vec![]);
    }
    assert_eq!(r.st.resp_ptr(0), p, "the response was recomputed on an idle frame");
}

/// Multi-instance audit: idle frame cost and memory of one more open editor (`cargo test -p <crate> editor_frame_cost --release
/// -- --ignored --nocapture`).
#[test]
#[ignore]
fn editor_frame_cost() {
    satcomp_ui::bench::frame_cost("satfilt", Rig::new, |r| r.frame(vec![]));
}

/// The theme editor keeps the viewport and feeds it preview data (UI sweep 06): with no audio at all the spectrum shows, the
/// output below the dry in the highs (the shaded gain difference) and the cells sit in the tab panel.
#[test]
fn the_theme_editor_previews_a_spectrum_without_audio() {
    use satcomp_ui::appearance::ThemeEdit;
    let mut r = Rig::new();
    r.st.app.edit = Some(ThemeEdit::blank());
    for _ in 0..40 {
        r.frame(vec![]);
    }
    let (out, dry) = r.st.spec_columns(320);
    let lo = out[20];
    assert!(lo > -90.0, "the preview spectrum shows: {lo} dB at the low end");
    assert!(dry[300] - out[300] > 20.0, "the low-pass takes the highs away: dry {} vs out {}", dry[300], out[300]);
    // THEME NAME is in the tab panel now (row 3 of the cells, columns 0-1)
    r.click(60.0, 490.0);
    assert!(r.st.app.osk_open(), "THEME NAME in the tab panel opens the keyboard");
}
