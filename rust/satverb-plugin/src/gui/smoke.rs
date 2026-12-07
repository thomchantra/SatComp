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
        Self { ctx, host: Arc::new(FakeHost::default()), shared: Arc::new(Shared::new()), st: State::new(0, false, 0, &params), params, t: 1.0, hash: 0xcbf29ce484222325, trail: Vec::new(), last: 0, feed: true, tex: Default::default(), shapes: Vec::new() }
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
    r.drag(420.0, 156.0, 420.0, 140.0); // reverb FEEDBACK (the IR's footer)
    r.drag(270.0, 250.0, 300.0, 235.0); // reverb band graph (FREQ + BW)
    r.click(305.0, 344.0); // reverb SAT on
    r.click(320.0, 367.0); // reverb STAGE: next
    r.drag(420.0, 367.0, 420.0, 350.0); // reverb DRIVE
    r.click(463.0, 344.0); // reverb sat: the extended view
    r.drag(300.0, 285.0, 300.0, 270.0); // BIAS
    r.click(330.0, 308.0); // TILE: MIRROR
    r.drag(440.0, 300.0, 440.0, 310.0); // ASYM
    r.click(461.0, 75.0); // the pencil: the curve editor (CUSTOM)
    r.click(330.0, 150.0); // a point added
    r.drag(330.0, 150.0, 340.0, 120.0); // and moved
    r.click(461.0, 75.0); // the editor closed
    r.click(463.0, 344.0); // and the extended view
    r.click(530.0, 48.0); // TEXTURE tag: on
    r.drag(530.0, 156.0, 530.0, 140.0); // VAPORIZE DENSITY (the grains' footer)
    r.click(540.0, 344.0); // VAPORIZE MOD on
    r.click(702.0, 48.0); // texture algo: next (SHIMMER)
    r.drag(520.0, 186.0, 520.0, 176.0); // SHIMMER PITCH
    r.click(795.0, 16.0); // CLEAR
    r.click(818.0, 186.0); // FREEZE
    r.drag(818.0, 308.0, 818.0, 315.0); // freeze DECAY (down from 100 %)
    r.drag(740.0, 360.0, 740.0, 350.0); // MIX
    r.drag(818.0, 360.0, 818.0, 350.0); // OUT GAIN
    r.click(213.0, 16.0); // oversampling list
    r.click(220.0, 61.0); // 4x
    r.click(840.0, 16.0); // BYPASS on
    r.click(840.0, 16.0); // and off
    r.click(340.0, 16.0); // preset dropdown
    r.click(340.0, 16.0);
    r.click(840.0, 48.0); // the GATE page
    r.click(46.0, 48.0); // GATE ON
    r.drag(300.0, 150.0, 340.0, 130.0); // scope viewport
    r.drag(50.0, 360.0, 50.0, 345.0); // THRESHOLD
    r.click(840.0, 48.0); // back to the modules
    r.click(60.0, 16.0); // About page on
    for _ in 0..3 {
        r.frame(vec![]);
    }
    r.click(60.0, 16.0); // and off
    r.click(570.0, 16.0); // the first chip (DLY): off
    r.drag(570.0, 16.0, 700.0, 16.0); // and moved to the end
    r.drag(20.0, 48.0, 600.0, 200.0); // a route number onto the third column: a swap
    r.rclick(866.0, 386.0); // grip: size menu
    r.rclick(866.0, 386.0);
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
        "Delay ", "Delay Feedback", "Delay Mode", "Reverb Feedback", "Reverb Freq", "Reverb BW", "Reverb Sat ", "Reverb Sat Stage", "Reverb Sat Drive", "Reverb Sat Bias", "Reverb Sat Tile", "Reverb Sat Asym", "Reverb Sat Shape", "Texture ",
        "Grain Density", "Grain FX", "Texture Algo", "Shimmer Shift", "Clear", "Freeze ", "Freeze Decay", "Routing", "Mix", "Out Gain", "Oversampling", "Bypass", "Gate ",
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

#[test]
fn a_chip_click_toggles_its_module_and_a_drag_reorders() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(610.0, 16.0); // the second chip: RVB (on by default) -> off
    let log = r.log();
    assert!(log.iter().any(|l| l.starts_with("Reverb 0.000")), "{log:?}");
    assert!(!log.iter().any(|l| l.starts_with("Routing")), "a click is not a move: {log:?}");
    r.drag(570.0, 16.0, 650.0, 16.0); // DLY to the third slot: RVB > TXT > DLY > GTE = order 3
    let log = r.log();
    let want = format!("Routing {:.3}", 3.0 / 23.0);
    assert!(log.iter().any(|l| *l == want), "{want} in {log:?}");
}

#[test]
fn a_route_number_dropped_on_another_column_swaps_the_two() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(20.0, 48.0, 600.0, 200.0); // DLY's number onto the third column (TXT): TXT > RVB > DLY > GTE = order 5
    let want = format!("Routing {:.3}", 5.0 / 23.0);
    assert!(r.log().iter().any(|l| *l == want), "{want} in {:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(258.0, 48.0, 820.0, 48.0); // RVB's number onto GATE: DLY > GTE > TXT > RVB = order 9
    let want = format!("Routing {:.3}", 9.0 / 23.0);
    assert!(r.log().iter().any(|l| *l == want), "{want} in {:?}", r.log());
    let mut r = Rig::new();
    r.frame(vec![]);
    r.drag(20.0, 48.0, 100.0, 200.0); // dropped on its own column: nothing
    assert!(r.log().is_empty(), "{:?}", r.log());
}

#[test]
fn the_curve_editor_stores_the_curve_but_writes_no_parameter_for_it() {
    let mut r = Rig::new();
    r.frame(vec![]);
    r.click(463.0, 344.0); // reverb sat: the extended view
    assert!(r.log().is_empty(), "{:?}", r.log());
    r.click(461.0, 75.0); // the pencil: CUSTOM
    let want = format!("Reverb Sat Shape {:.3}", 1.0);
    assert!(r.log().iter().any(|l| *l == want), "{want} in {:?}", r.log());
    let before = r.params.strip_curves.lock().clone();
    let n = r.log().len();
    r.drag(330.0, 150.0, 345.0, 110.0); // a point added and dragged
    assert_ne!(*r.params.strip_curves.lock(), before, "the curve is stored");
    assert_eq!(r.log().len(), n, "no parameter writes: {:?}", &r.log()[n..]);
    let c = crate::params::curves_of(&r.params.strip_curves.lock());
    assert!(c[1].n > 2, "a point was added: {:?}", c[1].pts());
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
    hover(&mut r, 818.0, 310.0, HelpKey::Slot(16)); // freeze DECAY
    hover(&mut r, 840.0, 16.0, HelpKey::Id("BYPASS".into()));
    hover(&mut r, 570.0, 16.0, HelpKey::Id("chip".into()));
    hover(&mut r, 818.0, 110.0, HelpKey::Id("gonio".into()));
    hover(&mut r, 20.0, 48.0, HelpKey::Id("route".into()));
    hover(&mut r, 228.0, 110.0, HelpKey::Id("mvu".into()));
    hover(&mut r, 463.0, 344.0, HelpKey::Id("ext".into()));
    hover(&mut r, 263.0, 356.0, HelpKey::Slot(73)); // the reverb strip's thumbnail: its SHAPE
}

/// Renders the editor to target/satverb-ui/*.ppm (the module page with each TEXTURE algo, the GATE page) to look at the layout
/// without a window: `cargo test -p satverb render_pictures -- --ignored`.
#[test]
#[ignore]
fn render_pictures() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/satverb-ui");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, algo, page, dly, txt) in [
        ("vaporize", 0, 0, true, true),
        ("shimmer", 1, 0, true, true),
        ("resonator", 2, 0, false, true),
        ("dual", 0, 0, true, false),
        ("gate", 0, 1, false, false),
        ("ext", 1, 0, true, true),
        ("curve", 1, 0, true, true),
    ] {
        // nih-plug's setters are sealed: the parameters are rebuilt at the values wanted
        let mut r = Rig::with_params(|p| {
            p.txt_algo = IntParam::new("Texture Algo", algo, IntRange::Linear { min: 0, max: 2 });
            p.txt_on = BoolParam::new("Texture", txt);
            p.dly_on = BoolParam::new("Delay", dly);
            if name == "dual" {
                p.dly_mode = IntParam::new("Delay Mode", 2, IntRange::Linear { min: 0, max: 3 });
            }
            p.rvb_sat_on = BoolParam::new("Reverb Sat", true);
            if name == "ext" {
                p.rvb_sat_shape = IntParam::new("Reverb Sat Shape", 5, IntRange::Linear { min: 0, max: 16 });
                p.rvb_sat_bias = FloatParam::new("Reverb Sat Bias", 25.0, FloatRange::Linear { min: -100.0, max: 100.0 });
                p.rvb_sat_tile = IntParam::new("Reverb Sat Tile", 1, IntRange::Linear { min: 0, max: 2 });
            }
            if name == "curve" {
                p.rvb_sat_shape = IntParam::new("Reverb Sat Shape", 16, IntRange::Linear { min: 0, max: 16 });
                let lin = satcomp_dsp::shapers::Curve::linear();
                let drawn = satcomp_dsp::shapers::Curve::from_points(&[(-1.0, -0.8), (-0.3, -0.6), (0.0, 0.0), (0.3, 0.6), (1.0, 0.8)]);
                *p.strip_curves.lock() = [lin, drawn, lin].iter().map(|c| (c.pts().to_vec(), c.ext())).collect();
            }
        });
        match name {
            "ext" => r.st.open_ext(1, false),
            "curve" => r.st.open_ext(1, true),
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
