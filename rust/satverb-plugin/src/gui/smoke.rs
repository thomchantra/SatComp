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
    /// the textures egui has sent so far (the font atlas), for `render_ppm`
    tex: std::collections::HashMap<egui::TextureId, (usize, usize, Vec<egui::Color32>)>,
    /// the last frame's shapes
    shapes: Vec<egui::epaint::ClippedShape>,
    /// shift held (the modifiers of every frame's input)
    shift: bool,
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
        Self { ctx, host: Arc::new(FakeHost::default()), shared: Arc::new(Shared::new()), st: State::new(0, false, 0, &params), params, t: 1.0, hash: 0xcbf29ce484222325, trail: Vec::new(), last: 0, feed: true, tex: Default::default(), shapes: Vec::new(), shift: false }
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
                self.shared.kscope.push(v * 1.4, v * 1.4);
                self.shared.meter.push([0.4, if open { 1.0 } else { 0.05 }, v, v, if open { (i % 60.0) / 60.0 } else { -1.0 }, open as u8 as f32]);
            }
        }
        let raw = RawInput { time: Some(self.t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(super::W * 1.5, super::H * 1.5))), events, modifiers: if self.shift { Modifiers::SHIFT } else { Modifiers::NONE }, ..Default::default() };
        let setter = ParamSetter::new(&*self.host);
        let (p, sh) = (self.params.clone(), self.shared.clone());
        let st = &mut self.st;
        let full = self.ctx.run(raw, |ctx| super::run_frame(ctx, &setter, st, &p, &sh));
        for (id, d) in &full.textures_delta.set {
            let (w, h, px): (usize, usize, Vec<egui::Color32>) = match &d.image {
                egui::ImageData::Color(c) => (c.size[0], c.size[1], c.pixels.clone()),
                egui::ImageData::Font(f) => (f.size[0], f.size[1], f.srgba_pixels(None).collect()),
            };
            match d.pos {
                None => {
                    self.tex.insert(*id, (w, h, px));
                }
                Some([x0, y0]) => {
                    if let Some((tw, _, buf)) = self.tex.get_mut(id) {
                        for yy in 0..h {
                            for xx in 0..w {
                                buf[(y0 + yy) * *tw + x0 + xx] = px[yy * w + xx];
                            }
                        }
                    }
                }
            }
        }
        self.shapes = full.shapes.clone();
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

    /// The last frame as a picture (a plain software rasteriser over egui's meshes), written as a binary PPM.
    fn render_ppm(&self, path: &std::path::Path) {
        let prims = self.ctx.tessellate(self.shapes.clone(), 1.0);
        let (w, h) = ((super::W * 1.5) as usize, (super::H * 1.5) as usize);
        let mut img = vec![[0f32; 3]; w * h];
        for p in prims {
            let egui::epaint::Primitive::Mesh(m) = p.primitive else { continue };
            let Some((tw, th, tex)) = self.tex.get(&m.texture_id) else { continue };
            let c = p.clip_rect;
            for tri in m.indices.chunks(3) {
                let v = [m.vertices[tri[0] as usize], m.vertices[tri[1] as usize], m.vertices[tri[2] as usize]];
                let (x0, x1) = (v.iter().map(|a| a.pos.x).fold(f32::MAX, f32::min).max(c.min.x).max(0.0), v.iter().map(|a| a.pos.x).fold(f32::MIN, f32::max).min(c.max.x).min(w as f32));
                let (y0, y1) = (v.iter().map(|a| a.pos.y).fold(f32::MAX, f32::min).max(c.min.y).max(0.0), v.iter().map(|a| a.pos.y).fold(f32::MIN, f32::max).min(c.max.y).min(h as f32));
                let area = (v[1].pos.x - v[0].pos.x) * (v[2].pos.y - v[0].pos.y) - (v[2].pos.x - v[0].pos.x) * (v[1].pos.y - v[0].pos.y);
                if area.abs() < 1e-9 {
                    continue;
                }
                for py in (y0.floor() as usize)..(y1.ceil() as usize).min(h) {
                    for px in (x0.floor() as usize)..(x1.ceil() as usize).min(w) {
                        let (sx, sy) = (px as f32 + 0.5, py as f32 + 0.5);
                        let e = |a: usize, b: usize| (v[b].pos.x - v[a].pos.x) * (sy - v[a].pos.y) - (v[b].pos.y - v[a].pos.y) * (sx - v[a].pos.x);
                        let (w0, w1, w2) = (e(1, 2) / area, e(2, 0) / area, e(0, 1) / area);
                        if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                            continue;
                        }
                        let ws = [w0, w1, w2];
                        let mut col = [0f32; 4];
                        let (mut u, mut vv) = (0f32, 0f32);
                        for k in 0..3 {
                            let cc = v[k].color.to_array();
                            for j in 0..4 {
                                col[j] += ws[k] * cc[j] as f32 / 255.0;
                            }
                            u += ws[k] * v[k].uv.x;
                            vv += ws[k] * v[k].uv.y;
                        }
                        let tx = ((u * *tw as f32) as usize).min(tw - 1);
                        let ty = ((vv * *th as f32) as usize).min(th - 1);
                        let t = tex[ty * tw + tx].to_array();
                        let s: [f32; 4] = std::array::from_fn(|j| col[j] * t[j] as f32 / 255.0);
                        let d = &mut img[py * w + px];
                        for j in 0..3 {
                            d[j] = s[j] + d[j] * (1.0 - s[3]);
                        }
                    }
                }
            }
        }
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        for p in img {
            out.extend(p.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
        }
        std::fs::write(path, out).unwrap();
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
    r.click(50.0, 48.0); // DELAY tag: on
    r.drag(122.0, 205.0, 122.0, 190.0); // delay FEEDBACK
    r.click(226.0, 48.0); // delay mode: next (PING)
    r.drag(360.0, 205.0, 360.0, 190.0); // reverb FEEDBACK (row 1)
    r.drag(270.0, 250.0, 300.0, 235.0); // reverb band graph (FREQ + BW)
    r.click(305.0, 394.0); // reverb SAT on
    r.click(320.0, 417.0); // reverb STAGE: next
    r.drag(420.0, 417.0, 420.0, 400.0); // reverb DRIVE
    r.click(463.0, 394.0); // reverb sat: the extended view
    r.drag(300.0, 285.0, 300.0, 270.0); // BIAS
    r.click(330.0, 308.0); // TILE: MIRROR
    r.drag(440.0, 300.0, 440.0, 310.0); // ASYM
    r.click(461.0, 75.0); // the pencil: the curve editor (CUSTOM)
    r.click(330.0, 150.0); // a point added
    r.drag(330.0, 150.0, 340.0, 120.0); // and moved
    r.click(461.0, 75.0); // the editor closed
    r.click(463.0, 394.0); // and the extended view
    r.click(530.0, 48.0); // TEXTURE tag: on
    r.drag(530.0, 156.0, 530.0, 140.0); // VAPORIZE DENSITY (the grains' footer)
    r.click(540.0, 394.0); // VAPORIZE MOD on
    r.click(702.0, 48.0); // slot 3's member: the next texture (SHIMMER)
    r.drag(520.0, 186.0, 520.0, 176.0); // SHIMMER PITCH
    r.click(795.0, 16.0); // CLEAR
    r.click(818.0, 186.0); // FREEZE
    r.click(818.0, 234.0); // FILTER: the next mode
    r.drag(795.0, 262.0, 795.0, 252.0); // HP (the OUT filters, FREEZE page closed)
    r.drag(818.0, 300.0, 818.0, 290.0); // MONO SUB
    r.click(854.0, 186.0); // the FREEZE page
    r.drag(818.0, 308.0, 818.0, 315.0); // freeze DECAY
    r.click(854.0, 186.0); // and closed (the cross)
    r.drag(740.0, 400.0, 740.0, 410.0); // MIX (down from 100 %)
    r.drag(818.0, 335.0, 818.0, 325.0); // IN GAIN (row 4, over COMP)
    r.drag(818.0, 360.0, 818.0, 350.0); // COMP
    r.drag(818.0, 410.0, 818.0, 400.0); // OUT GAIN (the wide cell)
    r.click(741.0, 48.0); // MUTE on
    r.click(741.0, 48.0); // and off
    r.drag(731.0, 200.0, 731.0, 190.0); // the I meter as a fader: IN GAIN
    r.click(213.0, 16.0); // oversampling list
    r.click(220.0, 61.0); // 4x
    r.click(840.0, 16.0); // BYPASS on
    r.click(840.0, 16.0); // and off
    r.click(340.0, 16.0); // preset dropdown
    r.click(340.0, 16.0);
    r.click(840.0, 48.0); // the GATE page
    r.click(46.0, 48.0); // GATE ON
    r.drag(300.0, 150.0, 340.0, 130.0); // scope viewport
    r.drag(50.0, 410.0, 50.0, 395.0); // THRESHOLD
    r.click(840.0, 48.0); // back to the modules
    r.click(60.0, 16.0); // About page on
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(60.0, 16.0); // and off
    r.click(570.0, 16.0); // the first chip (DLY): off
    r.drag(570.0, 16.0, 700.0, 16.0); // and moved to the end
    r.drag(20.0, 48.0, 600.0, 200.0); // a route number onto the third column: a swap
    r.rclick(866.0, 436.0); // grip: size menu
    r.rclick(866.0, 436.0);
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
        "Delay ", "Delay Feedback", "Delay Mode", "Cloud Feedback", "Cloud Freq", "Cloud BW", "Cloud Sat ", "Cloud Sat Stage", "Cloud Sat Drive", "Cloud Sat Bias", "Cloud Sat Tile", "Cloud Sat Asym", "Cloud Sat Shape", "Vaporize ",
        "Grain Density", "Grain FX", "Slot 3", "Shimmer Shift", "Clear", "Freeze ", "Out Filter Mode", "Out HP", "Mono Sub", "Freeze Decay", "Slot 1", "Mix", "In Gain", "Comp", "Out Gain", "Mute", "Oversampling", "Bypass", "Gate ",
        "Gate Threshold",
    ] {
        assert!(log.iter().any(|l| l.starts_with(want)), "no write to {want}: {log:?}");
    }
}

#[test]
fn the_gate_page_switches_without_writing_parameters() {
    let mut r = Rig::new();
    r.frame(vec![]);
    let page = |r: &Rig| r.params.hub_tab.load(std::sync::atomic::Ordering::Relaxed);
    r.click(840.0, 48.0);
    assert_eq!(page(&r), 1, "the GATE page");
    r.click(840.0, 48.0);
    assert_eq!(page(&r), 0, "back to the modules");
    assert!(r.log().is_empty(), "{:?}", r.log());
}

/// A logged write of slot `name` (a member index or a choice) as nih-plug normalises it.
fn wrote(r: &Rig, name: &str, v: f32, max: f32) -> bool {
    let want = format!("{name} {:.3}", v / max);
    r.log().iter().any(|l| *l == want)
}

#[test]
fn a_chip_click_toggles_its_module_and_a_drag_reorders() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(610.0, 16.0); // the second chip: CLOUD (on by default) -> off
    let log = r.log();
    assert!(log.iter().any(|l| l.starts_with("Cloud 0.000")), "{log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Slot")), "a click is not a move: {log:?}");
    r.drag(570.0, 16.0, 650.0, 16.0); // DLY to the third place: CLD > VAP > DLY > GTE
    assert!(wrote(&r, "Slot 1", 4.0, 15.0) && wrote(&r, "Slot 2", 7.0, 15.0) && wrote(&r, "Slot 3", 0.0, 15.0), "{:?}", r.log());
}

#[test]
fn a_route_number_dropped_on_another_column_swaps_the_two() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(20.0, 48.0, 600.0, 200.0); // DLY's number onto the third column (VAP): VAP > CLD > DLY > GTE
    assert!(wrote(&r, "Slot 1", 7.0, 15.0) && wrote(&r, "Slot 3", 0.0, 15.0), "{:?}", r.log());
    assert!(!r.log().iter().any(|l| l.starts_with("Slot 2") || l.starts_with("Gate Position")), "{:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(258.0, 48.0, 820.0, 48.0); // CLOUD's number onto GATE: DLY > GTE > VAP > CLD
    assert!(wrote(&r, "Gate Position", 1.0, 3.0) && wrote(&r, "Slot 2", 7.0, 15.0) && wrote(&r, "Slot 3", 4.0, 15.0), "{:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(20.0, 48.0, 100.0, 200.0); // dropped on its own column: nothing
    assert!(r.log().is_empty(), "{:?}", r.log());
}

/// The member menu: right-click a column's tag; a free member goes into the slot, one from another slot swaps, the arrows
/// step through the family's free members, Initialize module resets the member but not its ON.
#[test]
fn the_member_menu_picks_swaps_and_initializes() {
    // menu rows (column 2, CLOUD): INITIALIZE, -, DELAY:, DELAY, ECHO, PING, DUAL, SPRING, BOUNCE, GRAIN DELAY, -, REVERB:,
    // ROOM, CHAMBER, TILE, PLATE, HALL, CLOUD, TANK, VAST, -, TEXTURE:, VAP ..
    let row = |i: usize| TAG_MENU_Y + 1.0 + 14.0 * i as f32 + 7.0;
    let mut r = Rig::new();
    r.frame(vec![]);
    r.rclick(290.0, 48.0);
    assert!(r.log().is_empty(), "opening the menu writes nothing: {:?}", r.log());
    r.click(300.0, row(18)); // TANK
    assert!(wrote(&r, "Slot 2", 5.0, 15.0), "{:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.rclick(290.0, 48.0);
    r.click(300.0, row(3)); // DELAY, which sits in slot 1: the two swap
    assert!(wrote(&r, "Slot 1", 4.0, 15.0) && wrote(&r, "Slot 2", 0.0, 15.0), "{:?}", r.log());
    // DELAY's name (column 1) opens the same member menu: pick BOUNCE (row 8)
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(150.0, 48.0);
    r.click(160.0, row(8));
    assert!(wrote(&r, "Slot 1", 12.0, 15.0), "{:?}", r.log());
    // DELAY's subfamily from column 2: SPRING (row 7) puts DELAY here (a swap with slot 1) and sets its mode
    let mut r = Rig::new();
    r.frame(vec![]);
    r.rclick(290.0, 48.0);
    r.click(300.0, row(7));
    assert!(wrote(&r, "Slot 2", 0.0, 15.0) && wrote(&r, "Delay Mode", 3.0, 3.0), "{:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(464.0, 48.0); // CLOUD's [>]: the next reverb (TANK)
    assert!(wrote(&r, "Slot 2", 5.0, 15.0), "{:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(360.0, 205.0, 360.0, 190.0); // CLOUD FEEDBACK moved
    r.click(290.0, 48.0); // and switched off
    let n = r.log().len();
    r.rclick(290.0, 48.0);
    r.click(300.0, row(0)); // INITIALIZE MODULE
    let log = r.log()[n..].to_vec();
    assert!(log.iter().any(|l| *l == format!("Cloud Feedback {:.3}", 70.0 / 120.0)), "{log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Cloud ") && l.split(' ').count() == 2), "ON stays: {log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Delay") || l.starts_with("Slot") || l.starts_with("Room")), "only CLOUD's: {log:?}");
}

/// The MODE cell (row 4): a click opens the list and writes nothing; a hold-drag up steps through the modes.
#[test]
fn the_mode_cell_clicks_to_its_list_and_drags_through_the_modes() {
    let mut r = Rig::new();
    r.click(280.0, 335.0); // CLOUD's MODE: the list
    assert!(r.log().is_empty(), "a click writes nothing: {:?}", r.log());
    r.click(280.0, 335.0); // closed
    r.drag(280.0, 335.0, 280.0, 305.0); // 30 px up: two modes on (CHORUS)
    assert_eq!(r.log().last().map(String::as_str), Some("Cloud Mod Mode 0.400"), "{:?}", r.log());
}

/// SOLO: shift+click a column's tag (or its ROUTING chip) toggles that slot's bit in the persisted solo mask (not a host
/// parameter: no write; a plain click still switches the member); the meters drag IN / OUT GAIN; a module meter drags that
/// member's OUT.
#[test]
fn solo_mute_and_the_meter_faders() {
    use std::sync::atomic::Ordering;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    let n = r.log().len();
    r.shift = true;
    r.click(272.0, 48.0); // column 2's tag (REVERB)
    assert_eq!(r.params.solo.load(Ordering::Relaxed), 2, "column 2 soloed");
    r.click(610.0, 16.0); // the second chip (column 2): back
    assert_eq!(r.params.solo.load(Ordering::Relaxed), 0, "and back from the chip");
    r.shift = false;
    assert_eq!(r.log().len(), n, "solo is not a host parameter: {:?}", &r.log()[n..]);
    r.drag(753.0, 200.0, 753.0, 180.0); // the O meter
    assert!(r.log()[n..].iter().any(|l| l.starts_with("Out Gain")), "{:?}", &r.log()[n..]);
    let n = r.log().len();
    r.drag(229.0, 120.0, 229.0, 100.0); // column 1's meter (DELAY): its OUT
    assert!(r.log()[n..].iter().any(|l| l.starts_with("Delay Out")), "{:?}", &r.log()[n..]);
}

/// GATE page: a vertical drag on the scope writes THRESHOLD (DRY key); under SOURCE ARP it does not.
#[test]
fn the_gate_scope_drags_the_threshold() {
    let mut r = Rig::with_params(|p| {
        p.gate_on = BoolParam::new("Gate", true);
    });
    r.params.hub_tab.store(1, std::sync::atomic::Ordering::Relaxed);
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.drag(300.0, 150.0, 300.0, 120.0);
    assert!(r.log().iter().any(|l| l.starts_with("Gate Threshold")), "{:?}", r.log());
    let mut r = Rig::with_params(|p| {
        p.gate_on = BoolParam::new("Gate", true);
        p.gate_src = IntParam::new("Gate Source", 3, IntRange::Linear { min: 0, max: 3 });
    });
    r.params.hub_tab.store(1, std::sync::atomic::Ordering::Relaxed);
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.drag(300.0, 150.0, 300.0, 120.0);
    assert!(!r.log().iter().any(|l| l.starts_with("Gate Threshold")), "{:?}", r.log());
}

/// The member menu's top edge: under a column's tag (58), lifted to fit the window (27 rows of 14 + 2: the whole roster
/// with DELAY's four modes).
const TAG_MENU_Y: f32 = if 58.0 + 27.0 * 14.0 + 2.0 > super::H { super::H - 27.0 * 14.0 - 2.0 } else { 58.0 };

#[test]
fn the_curve_editor_stores_the_curve_but_writes_no_parameter_for_it() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(463.0, 394.0); // reverb sat: the extended view
    assert!(r.log().is_empty(), "{:?}", r.log());
    r.click(461.0, 75.0); // the pencil: CUSTOM
    let want = format!("Cloud Sat Shape {:.3}", 1.0);
    assert!(r.log().iter().any(|l| *l == want), "{want} in {:?}", r.log());
    let before = r.params.strip_curves.lock().clone();
    let n = r.log().len();
    r.drag(330.0, 150.0, 345.0, 110.0); // a point added and dragged
    assert_ne!(*r.params.strip_curves.lock(), before, "the curve is stored");
    assert_eq!(r.log().len(), n, "no parameter writes: {:?}", &r.log()[n..]);
    let c = crate::params::curves_of(&r.params.strip_curves.lock());
    let cl = satverb_dsp::chain::M_CLOUD as usize;
    assert!(c[cl].n > 2, "a point was added: {:?}", c[cl].pts());
    assert_eq!(c[0], satcomp_dsp::shapers::Curve::linear(), "the other strips keep theirs");
}

#[test]
fn help_mode_reports_what_is_under_the_pointer() {
    use satcomp_ui::help::HelpKey;
    let mut r = Rig::new();
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(463.0, 16.0); // ?
    assert!(r.st.kit.help_on);
    let hover = |r: &mut Rig, x: f32, y: f32, want: HelpKey| {
        r.frame(vec![Event::PointerMoved(Rig::at(x, y))]);
        assert_eq!(r.st.kit.help_hit.as_ref(), Some(&want), "at ({x}, {y})");
        assert!(super::ui::help_copy(&want).is_some(), "{want:?} has no copy");
    };
    hover(&mut r, 122.0, 205.0, HelpKey::Slot(48)); // delay FEEDBACK
    hover(&mut r, 300.0, 110.0, HelpKey::Id("ir".into()));
    hover(&mut r, 520.0, 100.0, HelpKey::Id("grains".into()));
    hover(&mut r, 530.0, 156.0, HelpKey::Slot(91)); // DENSITY
    hover(&mut r, 270.0, 245.0, HelpKey::Id("band".into()));
    hover(&mut r, 818.0, 310.0, HelpKey::Slot(19)); // MONO SUB
    hover(&mut r, 854.0, 186.0, HelpKey::Id("frz_page".into())); // the FREEZE page button
    hover(&mut r, 840.0, 16.0, HelpKey::Id("BYPASS".into()));
    hover(&mut r, 570.0, 16.0, HelpKey::Id("chip".into()));
    hover(&mut r, 818.0, 110.0, HelpKey::Id("gonio".into()));
    hover(&mut r, 20.0, 48.0, HelpKey::Id("route".into()));
    hover(&mut r, 228.0, 110.0, HelpKey::Id("mvu".into()));
    hover(&mut r, 463.0, 394.0, HelpKey::Id("ext".into()));
    hover(&mut r, 263.0, 406.0, HelpKey::Slot(302));
    hover(&mut r, 280.0, 335.0, HelpKey::Slot(313)); // CLOUD's MODE (row 4)
    hover(&mut r, 280.0, 360.0, HelpKey::Slot(314)); // and DEPTH // CLOUD's strip thumbnail: its SHAPE (cloud_sat_shape)
    hover(&mut r, 400.0, 48.0, HelpKey::Id("member:CLOUD".into()));
}

/// Renders the editor to target/satverb-ui/*.ppm (the module page with each TEXTURE algo, the GATE page) to look at the layout
/// without a window: `cargo test -p satverb render_pictures -- --ignored`.
#[test]
#[ignore]
fn render_pictures() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/satverb-ui");
    std::fs::create_dir_all(&dir).unwrap();
    use satverb_dsp::chain::{M_BOUNCE, M_CHAMBER, M_CLOUD, M_DLY, M_DROP, M_GDLY, M_PLATE, M_RAIN, M_RSO, M_SHM, M_TANK, M_TILE, M_VAP, M_VAST};
    for (name, slots, page, dly, txt) in [
        ("vaporize", [M_DLY, M_CLOUD, M_VAP], 0, true, true),
        ("shimmer", [M_DLY, M_CLOUD, M_SHM], 0, true, true),
        ("resonator", [M_DLY, M_CLOUD, M_RSO], 0, false, true),
        ("dual", [M_DLY, M_CLOUD, M_VAP], 0, true, false),
        ("gate", [M_DLY, M_CLOUD, M_VAP], 1, false, false),
        ("gate_env", [M_DLY, M_CLOUD, M_VAP], 1, false, false),
        ("ext", [M_DLY, M_CLOUD, M_SHM], 0, true, true),
        ("curve", [M_DLY, M_CLOUD, M_SHM], 0, true, true),
        ("stack", [M_TANK, M_PLATE, M_CLOUD], 0, true, true),
        ("vap_shm_vast", [M_VAP, M_SHM, M_VAST], 0, true, true),
        ("menu", [M_DLY, M_CLOUD, M_VAP], 0, true, true),
        ("pass5_a", [M_BOUNCE, M_CHAMBER, M_RAIN], 0, true, true),
        ("pass5_b", [M_GDLY, M_TILE, M_DROP], 0, true, true),
        ("spring_solo", [M_DLY, M_CLOUD, M_RSO], 0, true, true),
        ("about", [M_DLY, M_CLOUD, M_VAP], 0, true, true),
    ] {
        // nih-plug's setters are sealed: the parameters are rebuilt at the values wanted
        let mut r = Rig::with_params(|p| {
            let slot = |n: &str, v: u8| IntParam::new(n, v as i32, IntRange::Linear { min: 0, max: 15 });
            p.slot_1 = slot("Slot 1", slots[0]);
            p.slot_2 = slot("Slot 2", slots[1]);
            p.slot_3 = slot("Slot 3", slots[2]);
            p.vap_on = BoolParam::new("Vaporize", txt);
            p.shm_on = BoolParam::new("Shimmer", txt);
            p.rso_on = BoolParam::new("Resonator", txt);
            p.dly_on = BoolParam::new("Delay", dly);
            if name == "dual" {
                p.dly_mode = IntParam::new("Delay Mode", 2, IntRange::Linear { min: 0, max: 3 });
            }
            if name == "spring_solo" {
                p.dly_mode = IntParam::new("Delay Mode", 3, IntRange::Linear { min: 0, max: 3 });
                p.mute = BoolParam::new("Mute", true);
                p.solo.store(2, std::sync::atomic::Ordering::Relaxed);
            }
            if name == "gate_env" {
                p.gate_on = BoolParam::new("Gate", true);
                p.gate_op = IntParam::new("Gate Operation", 1, IntRange::Linear { min: 0, max: 1 });
            }
            if name == "gate" {
                p.gate_on = BoolParam::new("Gate", true);
            }
            if name == "pass5_b" {
                p.gdl_stack = IntParam::new("Grain Delay Stack", 1, IntRange::Linear { min: 0, max: 1 });
            }
            p.cloud_sat_on = BoolParam::new("Cloud Sat", true);
            if name == "ext" {
                p.cloud_sat_shape = IntParam::new("Cloud Sat Shape", 5, IntRange::Linear { min: 0, max: 16 });
                p.cloud_sat_bias = FloatParam::new("Cloud Sat Bias", 25.0, FloatRange::Linear { min: -100.0, max: 100.0 });
                p.cloud_sat_tile = IntParam::new("Cloud Sat Tile", 1, IntRange::Linear { min: 0, max: 2 });
            }
            if name == "curve" {
                p.cloud_sat_shape = IntParam::new("Cloud Sat Shape", 16, IntRange::Linear { min: 0, max: 16 });
                let lin = satcomp_dsp::shapers::Curve::linear();
                let drawn = satcomp_dsp::shapers::Curve::from_points(&[(-1.0, -0.8), (-0.3, -0.6), (0.0, 0.0), (0.3, 0.6), (1.0, 0.8)]);
                let mut c = vec![lin; satverb_dsp::chain::MEMBERS];
                c[M_CLOUD as usize] = drawn;
                *p.strip_curves.lock() = c.iter().map(|c| (c.pts().to_vec(), c.ext())).collect();
            }
        });
        if name == "menu" {
            r.frame(vec![]);
            r.rclick(290.0, 48.0);
        }
        match name {
            "ext" => r.st.open_ext(1, false),
            "curve" => r.st.open_ext(1, true),
            "about" => r.st.open_about(),
            _ => {}
        }
        r.params.hub_tab.store(page, std::sync::atomic::Ordering::Relaxed);
        for _ in 0..30 {
            r.frame(vec![]);
        }
        r.render_ppm(&dir.join(format!("{name}.ppm")));
    }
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
