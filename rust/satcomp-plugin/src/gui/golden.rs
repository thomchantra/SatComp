//! Headless UI regression net. Runs the real editor frame function in an egui context against a fake host, drives it with a
//! scripted mouse (no private state is touched), and hashes the draw commands of every frame. The recorded hashes live in
//! `golden.txt`; any visual or interaction change shows up as a different hash at a named step.
//!
//! Re-record deliberately (only when the UI is *meant* to change):
//!   UI_GOLDEN_OUT=$PWD/satcomp-plugin/src/gui/golden.txt cargo test --release -p satcomp ui_matches_golden_fixture

use super::ui::State;
use crate::params::SatCompParams;
use crate::Shared;
use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Vec2};
use std::sync::Arc;

/// Fake host: records every parameter write. (nih-plug keeps its parameter setters crate-private, so values cannot be
/// echoed back; parameters stay at their defaults while the script runs, and the write log is hashed with each frame.)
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
    unsafe fn raw_begin_set_parameter(&self, param: ParamPtr) {
        self.log.lock().push(format!("begin {}", param.name()));
    }
    unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, normalized: f32) {
        self.log.lock().push(format!("set {} {:.6}", param.name(), normalized));
    }
    unsafe fn raw_end_set_parameter(&self, param: ParamPtr) {
        self.log.lock().push(format!("end {}", param.name()));
    }
    fn get_state(&self) -> nih_plug::wrapper::state::PluginState {
        nih_plug::wrapper::state::PluginState { version: String::new(), params: Default::default(), fields: Default::default() }
    }
    fn set_state(&self, _state: nih_plug::wrapper::state::PluginState) {}
}

struct Rig {
    ctx: egui::Context,
    host: Arc<FakeHost>,
    params: Arc<SatCompParams>,
    shared: Arc<Shared>,
    st: State,
    t: f64,
    /// screen points per logical unit (window 700x420 = scale 1.25 at ppp 1, scaled with `zoom`)
    k: f32,
    size: Vec2,
    pos: Option<Pos2>,
    down: bool,
    rdown: bool,
    out: Vec<(String, u64)>,
    /// every host parameter write so far (the frame hash drains the log; tests want to read it)
    writes: Vec<String>,
    /// tests that drive `sat_pk` themselves
    manual_sat: bool,
}

fn fnv(s: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

impl Rig {
    fn new(zoom: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(zoom);
        satcomp_ui::init_ctx(&ctx);
        let params = Arc::new(SatCompParams::from_defaults(None));
        let shared = Arc::new(Shared::new());
        let (pal, light) = super::ui::initial_palette(&params);
        let mut st = State::new(pal, light, 0, &params);
        st.app.themes.clear(); // never depend on the machine's themes.json
        Self {
            ctx,
            host: Arc::new(FakeHost::default()),
            params,
            shared,
            st,
            t: 1.0,
            k: 1.25,
            size: Vec2::new(700.0, 420.0),
            pos: None,
            down: false,
            rdown: false,
            out: Vec::new(),
            writes: Vec::new(),
            manual_sat: false,
        }
    }

    /// Deterministic audio-side telemetry so the meters, readouts and spectrum draw something.
    fn feed(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        let n = self.out.len() as f32;
        let w = (n * 0.07).sin().abs();
        let sh = &self.shared;
        sh.opk[0].store(0.15 + 0.8 * w, Relaxed);
        sh.opk[1].store(0.1 + 0.7 * (n * 0.05).cos().abs(), Relaxed);
        sh.gr_pk.store(8.0 * w, Relaxed);
        sh.fms.store(0.002 + 0.05 * w, Relaxed);
        sh.vz_lv.store(0.05 + 0.6 * w, Relaxed);
        sh.sat_vz.store(0.1 + 0.5 * (n * 0.03).sin().abs(), Relaxed);
        sh.lim_gr_pk.store(4.0 * (n * 0.045).sin().abs(), Relaxed);
        if !self.manual_sat {
            sh.sat_pk.store(0.1 + 0.7 * (n * 0.03).sin().abs(), Relaxed);
        }
        sh.mn_lv.store(0.05 + 0.5 * (n * 0.02).cos().abs(), Relaxed);
        sh.diff_disp.store(6.0 * (n * 0.04).sin(), Relaxed);
        sh.sat_db.store(3.0 * (n * 0.06).sin(), Relaxed);
        // the animation buckets: eight per frame (a 16 ms frame is eight 2 ms buckets), the same functions of the frame number
        for _ in 0..8 {
            sh.meter.push([0.1 + 0.5 * (n * 0.03).sin().abs(), 0.05 + 0.6 * w, 0.05 + 0.5 * (n * 0.02).cos().abs(), 6.0 * (n * 0.04).sin(), 0.0, 0.0]);
        }
        sh.sc_bus.store(self.out.len() % 97 < 60, Relaxed);
        for i in 0..crate::TapRing::LEN {
            let t = (i as f32 + n * 37.0) * 0.001;
            let v = 0.3 * (t * 211.0).sin() + 0.2 * (t * 1733.0).sin() + 0.1 * (t * 7919.0).sin();
            sh.tap.buf[i].store(v.to_bits(), Relaxed);
        }
        sh.tap.w.store(crate::TapRing::LEN * 3, Relaxed);
    }

    fn frame(&mut self, label: &str, events: Vec<Event>, dt: f64) {
        self.feed();
        self.t += dt;
        let raw = RawInput {
            time: Some(self.t),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let setter = ParamSetter::new(&*self.host);
        let (params, shared) = (self.params.clone(), self.shared.clone());
        let st = &mut self.st;
        let full = self.ctx.run(raw, |ctx| super::run_frame(ctx, &setter, st, &params, &shared));
        if satcomp_ui::bench::timing() {
            let _ = self.ctx.tessellate(full.shapes, full.pixels_per_point);
            return;
        }
        let writes: Vec<String> = self.host.log.lock().drain(..).collect();
        self.writes.extend(writes.iter().cloned());
        self.out.push((label.to_string(), fnv(&format!("{:?}|{:?}", full.shapes, writes))));
    }

    fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(x * self.k, y * self.k)
    }

    fn mv(&mut self, label: &str, x: f32, y: f32) {
        let pos = self.p(x, y);
        self.pos = Some(pos);
        self.frame(label, vec![Event::PointerMoved(pos)], 0.03);
    }

    fn button(&mut self, label: &str, b: PointerButton, pressed: bool) {
        let pos = self.pos.unwrap_or(Pos2::ZERO);
        match b {
            PointerButton::Primary => self.down = pressed,
            _ => self.rdown = pressed,
        }
        self.frame(label, vec![Event::PointerButton { pos, button: b, pressed, modifiers: Modifiers::NONE }], 0.03);
    }

    /// move + press + release at a logical position
    fn click(&mut self, label: &str, x: f32, y: f32) {
        self.mv(&format!("{label}/move"), x, y);
        self.button(&format!("{label}/down"), PointerButton::Primary, true);
        self.button(&format!("{label}/up"), PointerButton::Primary, false);
        self.frame(&format!("{label}/settle"), vec![], 0.05);
    }

    fn rclick(&mut self, label: &str, x: f32, y: f32) {
        self.mv(&format!("{label}/move"), x, y);
        self.button(&format!("{label}/down"), PointerButton::Secondary, true);
        self.button(&format!("{label}/up"), PointerButton::Secondary, false);
        self.frame(&format!("{label}/settle"), vec![], 0.05);
    }

    /// press at (x, y0), move to y1 in `n` steps, release
    fn drag(&mut self, label: &str, x: f32, y0: f32, y1: f32, n: usize) {
        self.mv(&format!("{label}/move"), x, y0);
        self.button(&format!("{label}/down"), PointerButton::Primary, true);
        for i in 1..=n {
            let y = y0 + (y1 - y0) * i as f32 / n as f32;
            self.mv(&format!("{label}/drag{i}"), x, y);
        }
        self.button(&format!("{label}/up"), PointerButton::Primary, false);
        self.frame(&format!("{label}/settle"), vec![], 0.05);
    }

    fn wheel(&mut self, label: &str, x: f32, y: f32, dy: f32) {
        self.mv(&format!("{label}/move"), x, y);
        let pos = self.pos.unwrap_or(Pos2::ZERO);
        let _ = pos;
        self.frame(
            &format!("{label}/wheel"),
            vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, dy), modifiers: Modifiers::NONE }],
            0.03,
        );
        self.frame(&format!("{label}/settle"), vec![], 0.05);
    }

    fn idle(&mut self, label: &str, n: usize, dt: f64) {
        for i in 0..n {
            self.frame(&format!("{label}{i}"), vec![], dt);
        }
    }
}

fn script() -> Vec<(String, u64)> {
    let mut r = Rig::new(1.0);
    r.idle("boot", 4, 0.016);

    // sliders: drag, wheel, double-click reset
    r.drag("drive_drag", 41.0, 215.0, 190.0, 6);
    r.wheel("thresh_wheel", 183.0, 215.0, 20.0);
    r.wheel("thresh_wheel_dn", 183.0, 215.0, -20.0);
    r.drag("ratio_drag", 251.0, 215.0, 240.0, 5);
    r.click("drive_dbl_a", 41.0, 215.0);
    r.click("drive_dbl_b", 41.0, 215.0);
    r.drag("hp_drag", 41.0, 250.0, 225.0, 4);
    r.drag("lp_drag", 41.0, 270.0, 250.0, 4);
    r.drag("makeup_drag", 507.0, 215.0, 200.0, 4);
    r.idle("idle_a", 10, 0.05);

    // saturator shape selector: step, then open its menu and pick an item
    r.click("shape_next", 132.0, 42.0);
    r.click("shape_next2", 132.0, 42.0);
    r.click("shape_menu_open", 75.0, 42.0);
    r.idle("shape_menu_idle", 2, 0.05);
    r.click("shape_menu_pick", 75.0, 92.0);
    r.click("shape_prev", 18.0, 42.0);

    // oversampling, sidechain, bypass, delta, gain match
    r.click("os_x2", 230.0, 42.0);
    r.click("os_x4", 258.0, 42.0);
    r.click("os_x1", 202.0, 42.0);
    // SAT off (the sat module dims) and on again; THRESH dragged on the level meter, then reset by double-click
    r.click("sat_off", 168.0, 42.0);
    r.click("sat_on", 168.0, 42.0);
    r.drag("thresh_meter_drag", 146.0, 250.0, 220.0, 4);
    r.click("thresh_meter_dbl_a", 146.0, 250.0);
    r.click("thresh_meter_dbl_b", 146.0, 250.0);
    r.click("sidechain_on", 314.0, 42.0);
    r.idle("sidechain_idle", 3, 0.05);
    r.drag("sc_gain_drag", 190.0, 175.0, 160.0, 3);
    r.click("sidechain_off", 314.0, 42.0);
    r.click("delta_on", 460.0, 42.0);
    r.click("delta_off", 460.0, 42.0);
    r.click("bypass_on", 520.0, 42.0);
    r.idle("bypass_idle", 3, 0.05);
    r.click("bypass_off", 520.0, 42.0);
    r.click("lim_off", 445.0, 16.0);
    r.idle("lim_off_idle", 3, 0.05);
    r.click("lim_on", 445.0, 16.0);
    r.click("gain_match", 507.0, 135.0);
    r.idle("gain_match_idle", 6, 0.1);
    r.click("gain_match_off", 507.0, 135.0);

    // sat plot: pencil (custom curve draw view), draw points, leave
    r.click("pencil_on", 130.0, 66.0);
    r.idle("pencil_idle", 3, 0.05);
    r.click("curve_pt_add", 60.0, 100.0);
    r.drag("curve_pt_drag", 80.0, 120.0, 90.0, 4);
    r.click("curve_pt_add2", 110.0, 80.0);
    r.click("pencil_off", 130.0, 66.0);

    // scope icon: on, drag the view, off
    r.click("scope_on", 410.0, 64.0);
    r.idle("scope_idle", 4, 0.05);
    r.drag("scope_drag", 280.0, 110.0, 130.0, 4);
    r.click("scope_off", 410.0, 64.0);

    // compressor plot interaction
    r.drag("ccurve_drag", 200.0, 120.0, 100.0, 4);
    // range labels in the lower right: wheel the floor, drag the ceiling up, double-click the floor back to its default
    r.wheel("ccurve_floor_wheel", 385.0, 174.0, 20.0);
    r.drag("ccurve_ceil_drag", 325.0, 174.0, 150.0, 4);
    r.click("ccurve_floor_dbl_a", 385.0, 174.0);
    r.click("ccurve_floor_dbl_b", 385.0, 174.0);

    // EQ page
    r.click("eq_on", 387.0, 42.0);
    r.idle("eq_idle", 4, 0.05);
    r.drag("eq_band_drag", 190.0, 130.0, 100.0, 5);
    r.drag("eq_band2_drag", 260.0, 130.0, 150.0, 5);
    r.wheel("eq_band_wheel", 190.0, 100.0, 20.0);
    r.click("eq_band_dbl_a", 190.0, 100.0);
    r.click("eq_band_dbl_b", 190.0, 100.0);
    r.click("eq_type_icon", 160.0, 207.0);
    r.click("eq_type_icon2", 200.0, 220.0);
    r.drag("eq_freq_cell", 183.0, 260.0, 240.0, 4);
    r.drag("eq_gain_cell", 183.0, 300.0, 280.0, 4);
    r.drag("eq_tilt_cell", 387.0, 260.0, 240.0, 4);
    r.click("eq_stage_toggle", 300.0, 177.0);
    r.idle("eq_stage_idle", 3, 0.05);
    r.click("eq_stage_toggle2", 160.0, 177.0);
    r.click("eq_module_byp", 370.0, 42.0);
    r.idle("eq_byp_idle", 2, 0.05);
    r.click("eq_module_byp_off", 370.0, 42.0);
    r.click("eq_off", 400.0, 42.0);

    // presets: next / previous (applies factory presets through the host)
    r.click("preset_next", 332.0, 16.0);
    r.idle("preset_next_idle", 3, 0.05);
    r.click("preset_next2", 332.0, 16.0);
    r.click("preset_prev", 332.0 - 25.0, 16.0);
    r.idle("preset_idle", 8, 0.1);

    // colour scheme: single click cycles (after the double-click window), right-click menu, double-click toggles light
    r.click("logo_single", 20.0, 15.0);
    r.idle("logo_single_wait", 8, 0.05);
    r.rclick("logo_menu", 20.0, 15.0);
    r.idle("logo_menu_idle", 2, 0.05);
    r.click("logo_menu_pick", 60.0, 80.0);
    r.click("logo_dbl_a", 20.0, 15.0);
    r.click("logo_dbl_b", 20.0, 15.0);
    r.idle("light_idle", 3, 0.05);
    r.click("logo_dbl2_a", 20.0, 15.0);
    r.click("logo_dbl2_b", 20.0, 15.0);

    // About / Appearance / Changelog
    r.click("about_open", 80.0, 15.0);
    r.idle("about_idle", 3, 0.05);
    r.wheel("about_scroll", 200.0, 250.0, 40.0);
    r.wheel("about_scroll2", 200.0, 250.0, 40.0);
    r.click("about_tab_appearance", 180.0, 42.0);
    r.idle("appearance_idle", 2, 0.05);
    r.wheel("appearance_scroll", 100.0, 150.0, 40.0);
    r.click("appearance_scheme_pick", 80.0, 100.0);
    r.click("appearance_font_pick", 330.0, 100.0);
    r.click("appearance_font_pick2", 330.0, 140.0);
    // the sans mode (FONT MONO | SANS): the rest of the script draws with a sans UI face and its numerals face
    r.click("appearance_sans", 133.0, 193.0);
    r.idle("appearance_sans_idle", 2, 0.05);
    r.click("about_tab_changelog", 300.0, 42.0);
    r.idle("changelog_idle", 2, 0.05);
    r.wheel("changelog_scroll", 200.0, 200.0, 40.0);
    r.drag("changelog_thumb", 414.0, 100.0, 200.0, 4);
    r.click("about_tab_about", 60.0, 42.0);
    r.click("about_close", 387.0, 42.0);
    r.idle("closed_idle", 3, 0.05);

    // window scale button + a different pixel density
    r.click("scale_menu_open", 397.0, 16.0);
    r.idle("scale_menu_idle", 2, 0.05);
    r.click("scale_menu_close", 300.0, 300.0);

    // help overlay: ? on, bubbles over a cell, the plot, a button at the right edge (flips left), a cell at the bottom (flips
    // up), then off again
    r.click("help_on", 362.0, 16.0);
    r.mv("help_drive", 41.0, 215.0);
    r.mv("help_plot", 75.0, 120.0);
    r.mv("help_bypass", 520.0, 42.0);
    r.mv("help_out_gain", 507.0, 300.0);
    r.click("help_off", 362.0, 16.0);
    r.mv("help_after_off", 41.0, 215.0);

    let mut r2 = Rig::new(2.0);
    r2.size = Vec2::new(1400.0 / 2.0 * 2.0, 840.0);
    r2.k = 2.5;
    r2.idle("hidpi_boot", 4, 0.016);
    r2.drag("hidpi_drive", 41.0, 215.0, 190.0, 4);
    r2.click("hidpi_eq_on", 387.0, 42.0);
    r2.idle("hidpi_idle", 3, 0.05);

    let mut out = r.out;
    out.extend(r2.out.into_iter().map(|(l, h)| (format!("hidpi:{l}"), h)));
    out
}

#[test]
fn ui_matches_golden_fixture() {
    let got = script();
    let text: String = got.iter().map(|(l, h)| format!("{l} {h:016x}\n")).collect();
    if let Ok(path) = std::env::var("UI_GOLDEN_OUT") {
        std::fs::write(path, &text).unwrap();
        return;
    }
    let fixture = include_str!("golden.txt");
    let want: Vec<(&str, &str)> = fixture.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| l.split_once(' ')).collect();
    assert_eq!(want.len(), got.len(), "frame count changed: fixture {} vs now {}", want.len(), got.len());
    let mut bad = Vec::new();
    for ((wl, wh), (gl, gh)) in want.iter().zip(&got) {
        if wl != gl || *wh != format!("{gh:016x}") {
            bad.push(format!("{gl} (fixture {wl} {wh}, now {gh:016x})"));
        }
    }
    // The hashes are of float-computed draw commands (EQ curves, log-spaced spectrum bins ...): the libm of Linux and Windows
    // can differ from macOS (where the fixture is recorded) in the last bit, which moves a pixel in a frame or two (CI on Linux,
    // 2026-11-17: eq_band_drag/settle and one more). So the hashes are enforced on macOS; elsewhere the script must still run
    // with the same frame labels and count (checked above), and a hash difference is only reported.
    if cfg!(target_os = "macos") {
        assert!(bad.is_empty(), "{} frames differ; first: {}", bad.len(), bad.first().unwrap());
    } else if !bad.is_empty() {
        eprintln!("note: {} frames hash differently on this platform (not enforced off macOS); first: {}", bad.len(), bad.first().unwrap());
    }
}

/// Help mode: the `?` button toggles it, hovering then reports the control under the pointer (a cell by its slot, a button
/// by its label, an area by its id), and nothing is reported while it is off. Every reported target has copy.
#[test]
fn help_mode_reports_what_is_under_the_pointer() {
    use satcomp_ui::help::HelpKey;
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.mv("off", 41.0, 215.0);
    assert_eq!(r.st.kit.help_hit, None, "help is off by default");
    r.click("on", 362.0, 16.0);
    assert!(r.st.kit.help_on);
    for (x, y, want) in [
        (41.0, 215.0, HelpKey::Slot(2)),             // DRIVE
        (109.0, 205.0, HelpKey::Slot(3)),            // BIAS (top half of its cell)
        (109.0, 228.0, HelpKey::Slot(69)),           // ASYM (bottom half)
        (520.0, 42.0, HelpKey::Id("BYPASS".into())), // a button by its label
        (75.0, 120.0, HelpKey::Id("plot".into())),   // an area
        (132.0, 64.0, HelpKey::Id("draw".into())),   // the pencil inside the plot wins over the plot
        (362.0, 16.0, HelpKey::Id("?".into())),
        (160.0, 16.0, HelpKey::Id("save".into())),
        (240.0, 16.0, HelpKey::Id("preset".into())),
        (342.0, 16.0, HelpKey::Id("prev_next".into())),
    ] {
        r.mv("hover", x, y);
        assert_eq!(r.st.kit.help_hit.as_ref(), Some(&want), "at ({x}, {y})");
        assert!(super::ui::help_copy(&want).is_some(), "{want:?} has no copy");
    }
    r.click("off", 362.0, 16.0);
    assert!(!r.st.kit.help_on);
    r.mv("after", 41.0, 215.0);
    assert_eq!(r.st.kit.help_hit, None);
}

/// FONT MONO | SANS on the Preferences page: SANS keeps the mono face for the numbers and picks Hanken Grotesk for the UI (one
/// packed `ui-font` value), MONO goes back to that mono face alone.
#[test]
fn the_font_mode_switch_packs_the_ui_and_numerals_faces() {
    use satcomp_ui::canvas::{font_pack, font_unpack, SANS_START};
    use std::sync::atomic::Ordering::Relaxed;
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.click("about", 80.0, 15.0);
    r.click("prefs", 180.0, 42.0);
    r.idle("prefs_idle", 2, 0.05);
    assert_eq!(r.params.font.load(Relaxed), 0, "Fira Code, mono");
    r.click("sans", 133.0, 193.0);
    assert_eq!(r.params.font.load(Relaxed) as usize, font_pack(SANS_START, 0));
    assert_eq!(font_unpack(r.params.font.load(Relaxed) as i64), (SANS_START, 0), "Hanken Grotesk + Fira Code");
    r.click("mono", 86.0, 193.0);
    assert_eq!(r.params.font.load(Relaxed), 0, "back to Fira Code alone");
}

#[test]
fn limiter_button_writes_its_parameter() {
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.click("lim", 445.0, 16.0);
    assert!(r.writes.iter().any(|w| w.starts_with("set Limiter") && w.ends_with("0.000000")), "{:?}", r.writes);
    // and the preset-stored state: the parameter is in the preset table and not excluded
    assert!(crate::params::TABLE.iter().any(|e| e.1 == "lim_on" && e.4 == 1.0));
    assert!(!crate::presets::EXCLUDED.contains(&"lim_on"));
}

/// The post-saturator meter turns accent when the saturator output passes 0 dBFS and holds it for one second.
#[test]
fn sat_meter_clip_holds_for_a_second_then_releases() {
    let run = |peak: f32, probe: usize| {
        let mut r = Rig::new(1.0);
        r.manual_sat = true;
        r.idle("boot", 3, 0.016);
        r.shared.sat_pk.store(peak, std::sync::atomic::Ordering::Relaxed);
        r.frame("hit", vec![], 0.016);
        for i in 0..probe {
            r.shared.sat_pk.store(0.0, std::sync::atomic::Ordering::Relaxed);
            r.frame(&format!("after{i}"), vec![], 0.05);
        }
        r.out.last().unwrap().1
    };
    // 0.3 s later: clipped meter differs from a just-under-0 dBFS one (accent colour held)
    assert_ne!(run(1.0, 6), run(0.99999, 6));
    // 1.5 s later: the hold is over, both draw the same
    assert_eq!(run(1.0, 30), run(0.99999, 30));
}

#[test]
fn ui_script_is_deterministic() {
    let a = script();
    let b = script();
    assert_eq!(a, b);
}

/// ASYM is the bottom half of the BIAS / ASYM group: one host parameter for every shaper (a drag writes "Asym"); the top half
/// is still BIAS.
#[test]
fn asym_slider_writes_the_asym_parameter() {
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.drag("asym", 110.0, 225.0, 245.0, 5); // drag down = lower (bottom half of the BIAS / ASYM group)
    assert!(r.writes.iter().any(|w| w.starts_with("set Asym")), "ASYM half wrote nothing: {:?}", r.writes);
    r.drag("bias", 110.0, 207.0, 187.0, 5);
    assert!(r.writes.iter().any(|w| w.starts_with("set Bias")), "BIAS half wrote nothing: {:?}", r.writes);
}

/// The compressor mode switch (top half of the group at 152, 240) cycles DWNWARD > UPWARD > UP/DWN; RANGE sits under it.
#[test]
fn the_comp_mode_switch_and_range_write_their_parameters() {
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.click("mode", 183.0, 249.0);
    assert!(r.writes.iter().any(|w| w.starts_with("set Comp Mode")), "{:?}", r.writes);
    r.drag("range", 183.0, 268.0, 183.0, 5);
    r.drag("range2", 183.0, 268.0, 258.0, 5);
    assert!(r.writes.iter().any(|w| w.starts_with("set Range")), "{:?}", r.writes);
    // KNEE and K.SHAPE share the next cell
    r.drag("knee", 251.0, 249.0, 239.0, 5);
    r.drag("kshape", 251.0, 268.0, 258.0, 5);
    assert!(r.writes.iter().any(|w| w.starts_with("set Knee ")) && r.writes.iter().any(|w| w.starts_with("set Knee Shape")), "{:?}", r.writes);
}

/// Multi-instance audit: idle frame cost and memory of one more open editor (`cargo test -p satcomp editor_frame_cost --release
/// -- --ignored --nocapture`).
#[test]
#[ignore]
fn editor_frame_cost() {
    satcomp_ui::bench::frame_cost("satcomp", || Rig::new(1.0), |r| r.frame("t", vec![], 0.03));
}

/// The EQ view's Q brackets (SatEQ's): clicking a node selects it, then dragging its right bracket sideways writes its Q, and
/// the closed bracket is the higher Q.
#[test]
fn the_eq_q_brackets_of_the_clicked_node_write_its_q() {
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.click("eq_on", 387.0, 42.0);
    r.idle("eq_idle", 3, 0.05);
    // band 1 (80 Hz, 0 dB) sits at (206, 113); at the default Q 0.5 its brackets are 34 px out (the right one lands on band
    // 2's node, which wins, so the left one is dragged)
    r.click("node", 206.0, 113.0);
    // the editor keeps its own copy of what it wrote, so the bracket follows the new Q between drags: read it back each time
    let q_now = |r: &Rig| r.st.kit.pending(32).unwrap_or(0.5);
    let mut drag = |r: &mut Rig, dx: f32| {
        let d = 8.0 + 40.0 * ((10.0f32 / q_now(r)).ln() / 100f32.ln());
        let bx = (205.78 - d).floor() + 0.5;
        r.writes.clear();
        r.mv("br/move", bx, 113.0);
        r.button("br/down", PointerButton::Primary, true);
        r.mv("br/drag", bx + dx, 113.0);
        r.button("br/up", PointerButton::Primary, false);
        assert!(r.writes.iter().any(|w| w.starts_with("set Pre B1 Q")), "no Q write: {:?}", r.writes);
        q_now(r)
    };
    let q0 = q_now(&r);
    let closed = drag(&mut r, 12.0);
    assert!(closed > q0, "closing the bracket raises Q: {q0} -> {closed}");
    let open = drag(&mut r, -20.0);
    assert!(open < closed, "opening it lowers Q: {closed} -> {open}");
}

/// A bracket lying on another band's node does not steal that node: band 2's left bracket (Q 0.5) falls on band 1's node.
#[test]
fn a_node_under_a_bracket_is_still_grabbed() {
    let mut r = Rig::new(1.0);
    r.idle("boot", 3, 0.016);
    r.click("eq_on", 387.0, 42.0);
    r.idle("eq_idle", 3, 0.05);
    r.click("node2", 241.0, 113.0);
    r.writes.clear();
    r.drag("node1", 206.0, 113.0, 100.0, 3);
    assert!(r.writes.iter().any(|w| w.starts_with("set Pre B1 Gain")), "{:?}", r.writes);
    assert!(!r.writes.iter().any(|w| w.starts_with("set Pre B2 Q")), "{:?}", r.writes);
}
