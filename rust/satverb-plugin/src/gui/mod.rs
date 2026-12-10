//! SatVerb editor: egui on the shared satcomp-ui canvas / widget kit, layout per docs/internal/SatVerb_spec.md section 19.

mod ui;
#[cfg(test)]
mod smoke;

use crate::params::SatVerbParams;
use crate::Shared;
use nih_plug::prelude::Editor;
use nih_plug_egui::create_egui_editor;
use nih_plug_egui::egui::{self, LayerId};
use satcomp_ui::canvas::Canvas;
use satcomp_ui::init_ctx;
use std::sync::Arc;
use std::time::Duration;
use ui::{Env, Gui, State};

/// Logical grid (units); the window scales it in quarter steps.
pub const W: f32 = 874.0;
pub const H: f32 = 444.0;
/// The window at 100 % (the start size scales it).
pub const EDITOR_W: f32 = W;
pub const EDITOR_H: f32 = H;

/// One editor frame: map the egui input into logical canvas units, draw the whole UI.
pub(crate) fn run_frame(ctx: &egui::Context, setter: &nih_plug::prelude::ParamSetter, st: &mut State, params: &SatVerbParams, shared: &Shared) {
    let screen = ctx.screen_rect();
    // quarter steps; a window a pixel or two short of a step (a host rounding the size down) still gets that step
    let s = ((screen.width() / W).min(screen.height() / H) * 4.0 + 0.02).floor() / 4.0;
    let s = s.max(0.5);
    let ox = ((screen.width() - W * s) * 0.5).floor();
    let oy = ((screen.height() - H * s) * 0.5).floor();
    let ppp = ctx.pixels_per_point();
    let (pos, down, rdown, scroll, shift, now) = ctx.input(|i| {
        (i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.secondary_down(), i.raw_scroll_delta.y, i.modifiers.shift, i.time)
    });
    let (mx, my) = match pos {
        Some(p) => ((p.x - ox) / s, (p.y - oy) / s),
        None => (-1000.0, -1000.0),
    };
    st.set_input(mx, my, down, rdown, scroll, shift, now);
    st.kit.keys = satcomp_ui::kit::read_keys(ctx);
    st.ptr_pt = pos.map(|p| (p.x, p.y)).unwrap_or((0.0, 0.0));
    st.win_pt = (screen.width(), screen.height());

    let painter = ctx.layer_painter(LayerId::background());
    let cv = Canvas::new(&painter, ppp, ox, oy, s, st.colors(), st.face);
    painter.rect_filled(screen, 0.0, cv.bg_color());
    // Theme editor: the whole window is a static page (default params, constant meter values); the real params and shared
    // state are not touched.
    let (dp, ds) = (st.dummy_params.clone(), st.dummy_shared.clone());
    let editing = st.app.editing();
    if editing {
        st.fill_dummy();
    }
    let (pr, sr): (&SatVerbParams, &Shared) = if editing { (&*dp, &*ds) } else { (params, shared) };
    let env = Env { params: pr, setter, shared: sr, dsp: if editing { pr.to_dsp() } else { st.live_dsp(pr) } };
    let mut g = Gui { s: st, cv, env };
    g.frame();
    ctx.request_repaint_after(Duration::from_millis(16));
}

pub fn create(params: Arc<SatVerbParams>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    let (pal, light) = ui::initial_palette(&params);
    let face = satcomp_ui::canvas::font_sanitize(params.font.load(std::sync::atomic::Ordering::Relaxed));
    let state = State::new(pal, light, face, &params);
    let editor_state = params.editor_state.clone();
    let look_params = params.clone();
    create_egui_editor(editor_state, state, move |ctx, st| {
            init_ctx(ctx);
            st.sync_look(&look_params);
        }, move |ctx, setter, st| run_frame(ctx, setter, st, &params, &shared))
}
