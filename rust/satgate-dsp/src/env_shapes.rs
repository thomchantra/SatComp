//! ENV shape presets (spec draft 3, 13.6): SAW UP .. PULSE + CUSTOM, SatFilt ModCurve rules. The envelope that plays is
//! always the persisted drawn curve; the bank keeps the other shapes' edits so switching back finds them as left.
//! - picking a shape stores the current curve as that shape's edit and loads the new shape's (its factory form if unedited);
//! - moving points or handles edits the selected shape in place;
//! - adding or removing a point on a stock shape copies the result into CUSTOM and selects it (the stock shape keeps the
//!   form it had before the add);
//! - reset = the selected shape's factory form (CUSTOM's is the default envelope).
//!
//! Saved state, not a host parameter: the plug-in persists `shape` + `parts()`, presets carry them beside the curve.

use crate::params::default_env_curve;
use satcomp_dsp::shapers::Curve;

/// The shapes by persisted index: CUSTOM stays 6 (saved state from before SHELF .. PULSE came in); menus use `ENV_MENU`.
pub const ENV_SHAPES: [&str; ENV_COUNT] =
    ["SAW UP", "SAW DOWN", "SIN UP", "SIN DOWN", "SIN U-D-U", "SIN D-U-D", "CUSTOM", "SHELF", "DECAY", "PLUCK", "PULSE"];
pub const ENV_COUNT: usize = 11;
pub const ENV_CUSTOM: i32 = 6;
/// Menu order: the stock shapes, CUSTOM last.
pub const ENV_MENU: [i32; ENV_COUNT] = [0, 1, 2, 3, 4, 5, 7, 8, 9, 10, ENV_CUSTOM];

/// A persisted edit: (shape, points, `Curve::ext`).
pub type EnvEdit = (i32, Vec<(f32, f32)>, Vec<f32>);

/// The S-curve bend of a sine half (from closed to open over x -1..1 through (0, 0)): cos ease at the segment middles.
const S_BEND: f32 = 0.207;

/// A smooth curve through `pts` whose segment handles sit at `hy` (the owner's drawings: the handle's y, not the bend).
fn drawn(pts: &[(f32, f32)], hy: &[f32]) -> Curve {
    let mut c = Curve::from_points_bends(pts, &[], false);
    for (k, &y) in hy.iter().enumerate() {
        c.bend[k] = y - c.handle_base(k).1;
    }
    c
}

/// Shape `k`'s factory form (x -1..1 = 0..LENGTH, y -1..1 = closed..open). The saws are straight; the sine halves are an
/// S through the middle (eased ends). SIN U-D-U starts open, closes at the middle and opens again; SIN D-U-D its mirror (the
/// owner's drawings, pass-2 notes: plain smooth curves through three points). SHELF .. PULSE are the owner's drawn profiles:
/// a drop onto a shelf then a release, a fast fall into a long tail, a fast attack into a decay, a square pulse of half LENGTH.
pub fn template(k: i32) -> Curve {
    let udu = [(-1.0, 1.0), (0.0, -1.0), (1.0, 1.0)];
    match k {
        0 => Curve::from_points_bends(&[(-1.0, -1.0), (1.0, 1.0)], &[], true),
        1 => Curve::from_points_bends(&[(-1.0, 1.0), (1.0, -1.0)], &[], true),
        2 => Curve::from_points_bends(&[(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)], &[-S_BEND, S_BEND], false),
        3 => Curve::from_points_bends(&[(-1.0, 1.0), (0.0, 0.0), (1.0, -1.0)], &[S_BEND, -S_BEND], false),
        4 => Curve::from_points_bends(&udu, &[], false),
        5 => Curve::from_points_bends(&udu.map(|(x, y)| (x, -y)), &[], false),
        7 => drawn(&[(-1.0, 1.0), (-0.75, 0.23), (0.0, 0.2), (1.0, -1.0)], &[0.55, 0.215, -0.63]),
        8 => drawn(&[(-1.0, 1.0), (-0.75, 0.0), (1.0, -1.0)], &[0.47, -0.63]),
        9 => drawn(&[(-1.0, -1.0), (-0.75, 1.0), (1.0, -1.0)], &[0.3, -0.09]),
        10 => Curve::from_points_bends(&[(-1.0, -1.0), (-0.98, 1.0), (0.0, 1.0), (0.02, -1.0), (1.0, -1.0)], &[], true),
        _ => default_env_curve(),
    }
}

/// The selected shape and the edits of the shapes not on view (the one on view lives in the drawn curve itself).
#[derive(Clone, Debug, PartialEq)]
pub struct EnvBank {
    pub shape: i32,
    pub edits: [Option<Curve>; ENV_COUNT],
}

impl Default for EnvBank {
    /// CUSTOM holding the default envelope: what every instance and preset had before the shapes came in.
    fn default() -> Self {
        Self { shape: ENV_CUSTOM, edits: [None; ENV_COUNT] }
    }
}

impl EnvBank {
    /// From persisted data (untrusted: a shape out of range is CUSTOM, unknown edit slots are skipped).
    pub fn from_parts(shape: i32, parts: &[EnvEdit]) -> Self {
        let ok = |k: i32| (0..ENV_COUNT as i32).contains(&k);
        let mut b = Self { shape: if ok(shape) { shape } else { ENV_CUSTOM }, edits: [None; ENV_COUNT] };
        for (k, pts, ext) in parts {
            if ok(*k) && !pts.is_empty() {
                b.edits[*k as usize] = Some(Curve::from_parts(pts, ext));
            }
        }
        b
    }

    /// The edits to persist (only shapes that differ from their factory form).
    pub fn parts(&self) -> Vec<EnvEdit> {
        (0..ENV_COUNT)
            .filter_map(|k| self.edits[k].filter(|c| *c != template(k as i32)).map(|c| (k as i32, c.pts().to_vec(), c.ext())))
            .collect()
    }

    /// Shape `k`'s curve as last left (the factory form if never edited).
    pub fn stored(&self, k: i32) -> Curve {
        self.edits.get(k as usize).copied().flatten().unwrap_or_else(|| template(k))
    }

    fn keep(&mut self, k: i32, c: Curve) {
        self.edits[k as usize] = if c == template(k) { None } else { Some(c) };
    }

    /// Pick shape `k` while `live` plays: `live` becomes the current shape's edit; returns the curve to play now.
    pub fn select(&mut self, k: i32, live: Curve) -> Curve {
        let k = k.clamp(0, ENV_COUNT as i32 - 1);
        self.keep(self.shape, live);
        self.shape = k;
        let c = self.stored(k);
        self.edits[k as usize] = None;
        c
    }

    /// An edit of the drawn curve from `before` to `after`: a stock shape whose point count changed hands the result to
    /// CUSTOM (and keeps `before`). Returns true when the selection moved to CUSTOM.
    pub fn edited(&mut self, before: &Curve, after: &Curve) -> bool {
        if self.shape != ENV_CUSTOM && before.n != after.n {
            self.keep(self.shape, *before);
            self.shape = ENV_CUSTOM;
            self.edits[ENV_CUSTOM as usize] = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_templates_run_where_their_names_say() {
        let at = |k: i32, x: f64| template(k).eval(x);
        assert!(at(0, -1.0) < -0.99 && at(0, 1.0) > 0.99 && (at(0, 0.0)).abs() < 1e-6, "SAW UP");
        assert!(at(1, -1.0) > 0.99 && at(1, 1.0) < -0.99, "SAW DOWN");
        // the sine halves ease out of their ends: flatter than the saw near the start, through the middle at 0
        assert!(at(2, -0.9) < at(0, -0.9) && at(2, 0.0).abs() < 1e-6 && at(2, 0.9) > at(0, 0.9), "SIN UP eases");
        assert!((at(3, -0.5) + at(2, -0.5)).abs() < 1e-6, "SIN DOWN mirrors SIN UP");
        assert!(at(4, -1.0) > 0.99 && at(4, 0.0) < -0.99 && at(4, 1.0) > 0.99, "SIN U-D-U: open, closed, open");
        assert!((at(5, -0.5) + at(4, -0.5)).abs() < 1e-6 && at(5, 0.0) > 0.99, "SIN D-U-D");
        assert!(at(7, -0.4) > 0.1 && at(7, -0.4) < 0.3 && at(7, 0.5) < at(7, 0.0), "SHELF: drop, shelf, release");
        assert!(at(8, -0.75).abs() < 1e-6 && at(8, 0.0) < -0.4, "DECAY: half way down in a quarter, then the tail");
        assert!(at(9, -0.75) > 0.99 && at(9, 0.0) > -0.6 && at(9, 1.0) < -0.99, "PLUCK: attack, decay");
        assert!(at(10, -0.5) > 0.99 && at(10, 0.5) < -0.99 && template(10).linear, "PULSE");
        assert_eq!(template(ENV_CUSTOM), default_env_curve());
        let mut menu = ENV_MENU;
        menu.sort();
        assert_eq!(menu, core::array::from_fn(|i| i as i32), "the menu lists every shape once");
        for k in 0..ENV_COUNT as i32 {
            for i in 0..=40 {
                let y = at(k, -1.0 + i as f64 * 0.05);
                assert!((-1.0..=1.0).contains(&y), "{} leaves the range", ENV_SHAPES[k as usize]);
            }
        }
    }

    #[test]
    fn each_shape_keeps_its_edits_across_a_switch_and_reset_is_factory() {
        let mut b = EnvBank::default();
        // CUSTOM (the default envelope) -> SAW UP: the saw plays
        let saw = b.select(0, default_env_curve());
        assert_eq!(saw, template(0));
        // drag SAW UP's end down (same point count: stays SAW UP)
        let moved = Curve::from_points_bends(&[(-1.0, -1.0), (1.0, 0.5)], &[], true);
        assert!(!b.edited(&saw, &moved));
        // over to SIN UP and back: the dragged saw returns
        let sin = b.select(2, moved);
        assert_eq!(sin, template(2));
        assert_eq!(b.select(0, sin), moved);
        // the bank persists only what differs from the factory forms
        let p = b.parts();
        assert!(p.is_empty(), "the shape on view lives in the curve, SIN UP was not edited: {p:?}");
        assert_eq!(EnvBank::from_parts(b.shape, &p).shape, 0);
    }

    #[test]
    fn adding_a_point_to_a_stock_shape_moves_it_to_custom() {
        let mut b = EnvBank::default();
        let saw = b.select(1, default_env_curve());
        let three = Curve::from_points_bends(&[(-1.0, 1.0), (0.0, 0.8), (1.0, -1.0)], &[], true);
        assert!(b.edited(&saw, &three));
        assert_eq!(b.shape, ENV_CUSTOM);
        // SAW DOWN kept its form from before the add; the old CUSTOM (default envelope) is replaced by the new curve
        assert_eq!(b.select(1, three), template(1));
        assert_eq!(b.select(ENV_CUSTOM, template(1)), three);
        // persisted round trip
        let r = EnvBank::from_parts(b.shape, &b.parts());
        assert_eq!(r, b);
    }
}
