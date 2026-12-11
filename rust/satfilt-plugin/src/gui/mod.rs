//! SatFilt editor: egui on the shared satcomp-ui canvas / widget kit, same logical-grid approach as the other plug-ins.

mod ui;
#[cfg(test)]
mod smoke;

use crate::params::SatFiltParams;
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
pub const W: f32 = 420.0;
pub const H: f32 = 549.0;

/// One editor frame: map the egui input into logical canvas units, draw the whole UI.
pub(crate) fn run_frame(ctx: &egui::Context, setter: &nih_plug::prelude::ParamSetter, st: &mut State, params: &SatFiltParams, shared: &Shared) {
    let screen = ctx.screen_rect();
    // quarter steps; a window a pixel or two short of a step (a host rounding the size down) still gets that step
    let s = ((screen.width() / W).min(screen.height() / H) * 4.0 + 0.02).floor() / 4.0;
    let s = s.max(0.5);
    let ox = ((screen.width() - W * s) * 0.5).floor();
    let oy = ((screen.height() - H * s) * 0.5).floor();
    let ppp = ctx.pixels_per_point();
    let (pos, down, rdown, scroll, shift, now) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.secondary_down(), i.raw_scroll_delta.y, i.modifiers.shift, i.time));
    let (mx, my) = match pos {
        Some(p) => ((p.x - ox) / s, (p.y - oy) / s),
        None => (-1000.0, -1000.0),
    };
    st.set_input(mx, my, down, rdown, scroll, shift, now);
    st.kit.keys = satcomp_ui::kit::read_keys(ctx);
    // audio-time counter for the pending writes, 2 ms units (satcomp-ui kit.rs `audio`: stands still while the host bypasses us)
    {
        use std::sync::atomic::Ordering;
        let sr = (shared.sample_rate.load(Ordering::Relaxed) as f64).max(1000.0);
        st.kit.audio = Some((shared.audio_samples.load(Ordering::Relaxed) as f64 / (sr * 0.002)) as usize);
    }
    st.ptr_pt = pos.map(|p| (p.x, p.y)).unwrap_or((0.0, 0.0));
    st.win_pt = (screen.width(), screen.height());
    let painter = ctx.layer_painter(LayerId::background());
    let cv = Canvas::new(&painter, ppp, ox, oy, s, st.colors(), st.face);
    painter.rect_filled(screen, 0.0, cv.bg_color());
    // theme editor: the viewport and meters read the preview data (the real shared state is not touched)
    let ds = st.dummy_shared.clone();
    let shared: &Shared = if st.app.editing() {
        st.fill_dummy();
        &ds
    } else {
        shared
    };
    let env = Env { params, setter, shared };
    let mut g = Gui { s: st, cv, env };
    g.frame();
    ctx.request_repaint_after(Duration::from_millis(16));
}

pub fn create(params: Arc<SatFiltParams>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    let state = State::new(&params);
    let editor_state = params.editor_state.clone();
    let look_params = params.clone();
    create_egui_editor(editor_state, state, move |ctx, st| {
        init_ctx(ctx);
        st.sync_look(&look_params);
    }, move |ctx, setter, st| run_frame(ctx, setter, st, &params, &shared))
}
