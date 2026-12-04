//! The waveshapers (14 from the JSFX, the custom curve, 2 ratio curves) and the +-8 lookup table (4097 points).

pub const LUT_LEN: usize = 4097;
/// Names by stored index. Indices are permanent (presets / projects store them): new shapers are appended, so the ratio
/// curves (15, 16) come after Custom (14). Menus and arrows use `MENU_ORDER`, which keeps Custom last.
pub const SHAPER_NAMES: [&str; 17] = [
    "Tube", "Soft", "Rational", "Atan", "Hard", "Tri Fold", "Sine Fold", "Crossover", "Cheby", "Wrap",
    "Rectify", "Bitcrush", "Asym Fold", "Diode", "Custom", "Ratio 2:1", "Ratio 4:1",
];
/// Number of waveshapers (16 built-in + custom).
pub const SHAPER_COUNT: usize = SHAPER_NAMES.len();

/// Shaper indices in menu / arrow order: the built-in curves, then Custom last.
pub const MENU_ORDER: [i32; SHAPER_COUNT] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 14];

/// The shaper `d` steps from `sel` in menu order, wrapping around (the [<] [>] arrows).
pub fn shaper_step(sel: i32, d: i32) -> i32 {
    let n = MENU_ORDER.len() as i32;
    let pos = MENU_ORDER.iter().position(|&i| i == sel).unwrap_or(0) as i32;
    MENU_ORDER[(pos + d).rem_euclid(n) as usize]
}

/// The shaper `d` steps from `sel` in menu order, stopping at the ends (the mouse wheel).
pub fn shaper_step_clamped(sel: i32, d: i32) -> i32 {
    let n = MENU_ORDER.len() as i32;
    let pos = MENU_ORDER.iter().position(|&i| i == sel).unwrap_or(0) as i32;
    MENU_ORDER[(pos + d).clamp(0, n - 1) as usize]
}

/// Persisted per-shaper ASYM values (0..100 %) -> the DSP array (missing / non-finite entries = 100 %, clamped).
pub fn asym_from(v: &[f32]) -> [f64; SHAPER_COUNT] {
    let mut a = [100.0; SHAPER_COUNT];
    for (d, s) in a.iter_mut().zip(v) {
        if s.is_finite() {
            *d = (*s as f64).clamp(0.0, 100.0);
        }
    }
    a
}

/// Shaper index of the user-drawn curve.
pub const CUSTOM: i32 = 14;

/// The ratio curves (appended after Custom, see `SHAPER_NAMES`).
pub const RATIO_2: i32 = 15;
pub const RATIO_4: i32 = 16;
/// Highest shaper index (the range of every Shape parameter is 0..=LAST_SHAPER).
pub const LAST_SHAPER: i32 = SHAPER_COUNT as i32 - 1;

/// Name of a shaper index (clamped).
pub fn shaper_name(sel: i32) -> &'static str {
    SHAPER_NAMES[sel.clamp(0, LAST_SHAPER) as usize]
}

/// Where a ratio shaper meets full scale: +12 dB (x = 4). Both ratios compress from their knee up to there, then hold.
const RATIO_TOP: f64 = 4.0;

/// Ratio shaper (odd): the straight line (unity, like the other shapers at low level) up to the knee, then `r`:1 in dB
/// until it reaches 1 at `RATIO_TOP`, then flat. The knee follows from the ratio: k = top^(-1 / (r - 1)), so 2:1 bends at
/// -12 dB and 4:1 at -4 dB. DRIVE moves the signal into the knee, like a threshold.
fn ratio(x: f64, r: f64) -> f64 {
    let a = x.abs();
    let k = RATIO_TOP.powf(-1.0 / (r - 1.0));
    let y = if a <= k {
        a
    } else if a >= RATIO_TOP {
        1.0
    } else {
        k * (a / k).powf(1.0 / r)
    };
    y.copysign(x)
}

/// Max points of the custom curve the SatComp-family editors let you draw, including the two fixed-x end points.
pub const MAX_PTS: usize = 20;
/// Points a `Curve` can hold (SatDiff's editor uses all of them: 30 free, 15 per half in the odd / even views).
pub const PT_CAP: usize = 30;
/// Largest segment bend.
pub const MAX_BEND: f32 = 2.0;
/// Minimum x distance between neighbouring points.
pub const MIN_GAP: f32 = 0.02;

/// User-drawn transfer curve on x in [-1, 1]: sorted by x, first/last x fixed at -1/+1,
/// y in [-1, 1]. Plain `Copy` data so it can ride inside the DSP `Params` snapshot.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curve {
    pub n: usize,
    pub p: [(f32, f32); PT_CAP],
    /// Curve handles: `bend[k]` lifts the middle of segment k (from `p[k]` to `p[k + 1]`) by that much, as a parabola that is zero
    /// at both points. 0 everywhere = the plain curve.
    pub bend: [f32; PT_CAP],
    /// Segments between the points are straight lines (plus their bend) instead of the smooth monotone cubic.
    pub linear: bool,
    /// Steps (SatGate's SQR draw mode): each point's y holds until the next point, no bends; overrides `linear`. Persisted as
    /// `ext[0] = 2`. Only SatGate's envelope sets it; every constructor leaves it false.
    pub step: bool,
    /// What happens beyond x = +-1: 0 = flat (a hard clip), 1 = mirror (ping-pong, always continuous), 2 = repeat (the curve
    /// restarts, seams like Wrap). Set by the plug-in that has a TILE control; every constructor leaves it 0.
    pub tile: u8,
}

impl Default for Curve {
    fn default() -> Self {
        Self::linear()
    }
}

impl Curve {
    pub fn linear() -> Self {
        let mut p = [(0.0, 0.0); PT_CAP];
        p[0] = (-1.0, -1.0);
        p[1] = (1.0, 1.0);
        Self { n: 2, p, bend: [0.0; PT_CAP], linear: false, step: false, tile: 0 }
    }

    pub fn pts(&self) -> &[(f32, f32)] {
        &self.p[..self.n]
    }

    /// Sanitising constructor (persisted/preset data is untrusted): sorts, clamps, enforces end points
    /// and the gap, truncates to `PT_CAP`. Falls back to linear if fewer than 2 points.
    pub fn from_points(pts: &[(f32, f32)]) -> Self {
        let v: Vec<(f32, f32, f32)> = pts.iter().map(|&(x, y)| (x, y, 0.0)).collect();
        Self::sanitise(&v, false)
    }

    /// Points plus the bend of the segment that starts at each of them (the last one's is ignored).
    pub fn from_points_bends(pts: &[(f32, f32)], bends: &[f32], linear: bool) -> Self {
        let v: Vec<(f32, f32, f32)> = pts.iter().enumerate().map(|(i, &(x, y))| (x, y, bends.get(i).copied().unwrap_or(0.0))).collect();
        Self::sanitise(&v, linear)
    }

    /// From the persisted pair: the points and `ext` = `[mode, bend of segment 0, bend of segment 1, ...]` (empty = plain
    /// curve; mode 0 = smooth, 1 = linear, 2 = steps).
    pub fn from_parts(pts: &[(f32, f32)], ext: &[f32]) -> Self {
        match ext.split_first() {
            Some((m, bends)) => {
                let mut c = Self::from_points_bends(pts, bends, *m > 0.5);
                if *m > 1.5 {
                    c.set_step(true);
                }
                c
            }
            None => Self::from_points(pts),
        }
    }

    /// Steps on or off (on clears the bends: a held level has no middle to lift).
    pub fn set_step(&mut self, on: bool) {
        self.step = on;
        if on {
            self.bend = [0.0; PT_CAP];
        }
    }

    /// The `ext` vector for `from_parts` (empty when the curve has neither handles nor linear segments).
    pub fn ext(&self) -> Vec<f32> {
        let bends = &self.bend[..self.n - 1];
        if !self.linear && !self.step && bends.iter().all(|b| *b == 0.0) {
            return Vec::new();
        }
        let mut v = vec![if self.step { 2.0 } else if self.linear { 1.0 } else { 0.0 }];
        v.extend_from_slice(bends);
        v
    }

    fn sanitise(pts: &[(f32, f32, f32)], linear: bool) -> Self {
        // No heap allocation in the hot part: this runs on the audio thread every block (a malloc there can stall behind the UI).
        const CAP: usize = PT_CAP + 2;
        let mut v = [(0.0f32, 0.0f32, 0.0f32); CAP];
        let mut n = 0;
        for &(x, y, b) in pts {
            if n < CAP && x.is_finite() && y.is_finite() {
                v[n] = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0), if b.is_finite() { b.clamp(-MAX_BEND, MAX_BEND) } else { 0.0 });
                n += 1;
            }
        }
        if n < 2 {
            return Self::linear();
        }
        let v = &mut v[..n];
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut c = Self::linear();
        c.linear = linear;
        c.p[0] = (-1.0, v[0].1);
        c.bend[0] = v[0].2;
        // interior points only, kept inside the gap-padded range
        let mut cnt = 1;
        let mut lo = -1.0 + MIN_GAP;
        for &(x, y, b) in &v[1..n - 1] {
            if cnt + 1 >= PT_CAP {
                break;
            }
            if x >= lo && x <= 1.0 - MIN_GAP {
                c.p[cnt] = (x, y);
                c.bend[cnt] = b;
                cnt += 1;
                lo = x + MIN_GAP;
            }
        }
        c.p[cnt] = (1.0, v[n - 1].1);
        c.n = cnt + 1;
        c
    }

    /// The right half as drawn in the odd / even views: the points with x > 0 and, for each, the bend of the segment that ends
    /// at it (the first one is the segment across the centre).
    pub fn right_half(&self) -> (Vec<(f32, f32)>, Vec<f32>) {
        let pts: Vec<(f32, f32)> = self.pts().iter().cloned().filter(|p| p.0 > 0.0).collect();
        let first = self.n - pts.len();
        let bends = (0..pts.len()).map(|j| if first + j >= 1 { self.bend[first + j - 1] } else { 0.0 }).collect();
        (pts, bends)
    }

    /// True when the curve is (nearly) odd, `f(-x) = -f(x)`: the symmetry tool can edit it without changing it.
    pub fn is_odd(&self) -> bool {
        (0..=20).all(|i| {
            let x = i as f64 * 0.05;
            (self.eval(x) + self.eval(-x)).abs() < 0.02
        })
    }

    /// The right half of the curve's odd part: points at the |x| of its interior points (at most `MAX_PTS / 2 - 1`) and at
    /// x = 1, with y = (f(x) - f(-x)) / 2. Feed it to `from_odd_half`.
    pub fn odd_half(&self) -> Vec<(f32, f32)> {
        self.odd_half_n(MAX_PTS)
    }

    /// `odd_half` for an editor that allows `max_pts` points in the whole curve (so at most `max_pts / 2 - 1` interior ones per half).
    pub fn odd_half_n(&self, max_pts: usize) -> Vec<(f32, f32)> {
        let mut xs: Vec<f32> = self.pts().iter().filter(|p| p.0 > -1.0 && p.0 < 1.0).map(|p| p.0.abs()).filter(|x| *x >= MIN_GAP).collect();
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut keep: Vec<f32> = Vec::new();
        for x in xs {
            if keep.last().map_or(true, |l| x - l >= MIN_GAP) && x <= 1.0 - MIN_GAP {
                keep.push(x);
            }
        }
        keep.truncate(max_pts.min(PT_CAP) / 2 - 1);
        keep.push(1.0);
        keep.into_iter().map(|x| (x, ((self.eval(x as f64) - self.eval(-x as f64)) * 0.5) as f32)).collect()
    }

    /// The full odd curve of a right half (x > 0, ending at x = 1): the left half is the point-mirror image.
    pub fn from_odd_half(h: &[(f32, f32)]) -> Self {
        Self::from_half(h, &[], false, false)
    }

    /// The full curve of a right half: odd (`even` false: the left half is the point mirror) or even (Y mirror). `hb[j]` bends the
    /// half's segment j, the one that ends at `h[j]` (segment 0 crosses the centre: kept for an even curve, 0 for an odd one, whose
    /// middle must pass through the origin); the mirrored segments get the mirrored bend (odd: -c, even: +c).
    pub fn from_half(h: &[(f32, f32)], hb: &[f32], even: bool, linear: bool) -> Self {
        let nh = h.len();
        let (my, mb) = if even { (1.0, 1.0) } else { (-1.0, -1.0) };
        let bend = |j: usize| hb.get(j).copied().unwrap_or(0.0);
        let mut v: Vec<(f32, f32, f32)> = Vec::with_capacity(2 * nh);
        for j in (0..nh).rev() {
            // the point -h[j] starts the segment that ends at -h[j - 1] (the centre one for j = 0)
            let b = if j == 0 { if even { bend(0) } else { 0.0 } } else { mb * bend(j) };
            v.push((-h[j].0, my * h[j].1, b));
        }
        for j in 0..nh {
            v.push((h[j].0, h[j].1, if j + 1 < nh { bend(j + 1) } else { 0.0 }));
        }
        Self::sanitise(&v, linear)
    }

    /// The right half of the curve's even part: like `odd_half` with y = (f(x) + f(-x)) / 2. Feed it to `from_even_half`.
    pub fn even_half(&self) -> Vec<(f32, f32)> {
        self.even_half_n(MAX_PTS)
    }

    pub fn even_half_n(&self, max_pts: usize) -> Vec<(f32, f32)> {
        self.odd_half_n(max_pts).into_iter().map(|(x, _)| (x, ((self.eval(x as f64) + self.eval(-x as f64)) * 0.5) as f32)).collect()
    }

    /// The full even curve of a right half (x > 0, ending at x = 1): the left half is the Y-mirror image, `f(-x) = f(x)`.
    pub fn from_even_half(h: &[(f32, f32)]) -> Self {
        Self::from_half(h, &[], true, false)
    }

    /// `eval` with the tile mode applied: the input is folded (mirror) or wrapped (repeat) back into [-1, 1] first.
    pub fn eval_tiled(&self, x: f64) -> f64 {
        self.eval(tile_x(self.tile, x))
    }

    /// Value of the curve: the monotone cubic (Fritsch-Carlson) through the points, or straight segments when `linear`, plus each
    /// segment's bend; flat beyond the ends. Without bends it never overshoots between points, so the transfer curve stays
    /// single-valued and tame; the result is kept inside [-1, 1].
    pub fn eval(&self, x: f64) -> f64 {
        self.eval_with(x, true)
    }

    /// The handle of segment `k`: its x (the middle of the segment) and the y of the curve there without the bend. The handle
    /// sits at that y plus `bend[k]`, and the curve passes through it.
    pub fn handle_base(&self, k: usize) -> (f32, f32) {
        let xm = 0.5 * (self.p[k].0 + self.p[k + 1].0);
        (xm, self.eval_with(xm as f64, false) as f32)
    }

    fn eval_with(&self, x: f64, bends: bool) -> f64 {
        let pts = self.pts();
        let n = pts.len();
        let xs = |i: usize| pts[i].0 as f64;
        let ys = |i: usize| pts[i].1 as f64;
        if x <= xs(0) {
            return ys(0);
        }
        if x >= xs(n - 1) {
            return ys(n - 1);
        }
        let mut k = 0;
        while k + 2 < n && x > xs(k + 1) {
            k += 1;
        }
        let delta = |i: usize| (ys(i + 1) - ys(i)) / (xs(i + 1) - xs(i)).max(1e-9);
        let tangent = |i: usize| -> f64 {
            if i == 0 {
                return delta(0);
            }
            if i == n - 1 {
                return delta(n - 2);
            }
            let (d0, d1) = (delta(i - 1), delta(i));
            if d0 * d1 <= 0.0 {
                return 0.0;
            }
            // weighted harmonic mean (keeps monotonicity for uneven spacing)
            let (h0, h1) = (xs(i) - xs(i - 1), xs(i + 1) - xs(i));
            let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
            (w1 + w2) / (w1 / d0 + w2 / d1)
        };
        if self.step {
            // the level of the step x is on (a point starts its step: x on a point reads that point's level)
            let mut j = k;
            if x >= xs(k + 1) {
                j = k + 1;
            }
            return ys(j);
        }
        let h = xs(k + 1) - xs(k);
        let t = (x - xs(k)) / h;
        let (t2, t3) = (t * t, t * t * t);
        let base = if self.linear {
            ys(k) + (ys(k + 1) - ys(k)) * t
        } else {
            (2.0 * t3 - 3.0 * t2 + 1.0) * ys(k) + (t3 - 2.0 * t2 + t) * h * tangent(k) + (-2.0 * t3 + 3.0 * t2) * ys(k + 1) + (t3 - t2) * h * tangent(k + 1)
        };
        if bends && self.bend[k] != 0.0 {
            (base + 4.0 * self.bend[k] as f64 * t * (1.0 - t)).clamp(-1.0, 1.0)
        } else {
            base
        }
    }
}

/// The input folded (tile 1, mirror / ping-pong) or wrapped (tile 2, repeat) back into [-1, 1]; unchanged for tile 0.
pub fn tile_x(tile: u8, x: f64) -> f64 {
    match tile {
        1 => {
            let u = (x + 1.0).rem_euclid(4.0);
            if u < 2.0 {
                u - 1.0
            } else {
                3.0 - u
            }
        }
        2 => (x + 1.0).rem_euclid(2.0) - 1.0,
        _ => x,
    }
}

/// Whether TILE means anything for this shaper: the periodic ones (Tri Fold, Sine Fold, Wrap, Asym Fold) already tile themselves.
pub fn tile_applies(sel: i32) -> bool {
    !is_periodic(sel)
}

fn th(x: f64) -> f64 {
    let x = x.clamp(-20.0, 20.0);
    let e = (2.0 * x).exp();
    (e - 1.0) / (e + 1.0)
}

/// EEL2 `sign`: -1, 0, +1.
fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

pub fn shaper(sel: i32, x: f64) -> f64 {
    match sel {
        0 => {
            if x >= 0.0 {
                th(x)
            } else {
                th(0.6 * x) / 0.6
            }
        }
        1 => th(x),
        2 => x / (1.0 + 1.5 * x.abs()),
        3 => 0.63661977 * (1.5707963 * x).atan(),
        4 => {
            let ax = x.abs();
            if ax <= 0.9 {
                x
            } else {
                sign(x) * (0.9 + 0.1 * th((ax - 0.9) * 10.0))
            }
        }
        5 => 0.63661977 * (1.5707963 * x).sin().asin(),
        6 => (1.5707963 * x).sin() * 0.63661977,
        7 => x - 0.12 * th(x / 0.15),
        8 => {
            let t = th(x);
            1.6 * t + 0.6 * t * t + 0.2 * (4.0 * t * t * t - 3.0 * t)
        }
        9 => x - 2.0 * ((x + 1.0) * 0.5).floor(),
        10 => 0.25 * th(x) + 0.75 * th(x.abs()),
        11 => ((x * 8.0 + 0.5).floor() * 0.125).clamp(-1.0, 1.0),
        12 => ((1.5707963 * (x + 0.35)).sin() - 0.52249856) * 0.63661977 / 0.85264016,
        13 => {
            if x >= 0.0 {
                1.0 - (-x).exp()
            } else {
                -0.6 * (1.0 - (x / 0.6).exp())
            }
        }
        RATIO_2 => ratio(x, 2.0),
        RATIO_4 => ratio(x, 4.0),
        _ => 0.0,
    }
}

/// Periodic shapers (Tri Fold, Sine Fold, Wrap, Asym Fold) are range-reduced rather than clamped.
pub fn is_periodic(sel: i32) -> bool {
    matches!(sel, 5 | 6 | 9 | 12)
}

pub struct ShaperLut {
    pub table: Vec<f64>,
    pub periodic: bool,
    pub sel: i32,
    /// Tile mode the table was baked with (factory shapers; a custom curve carries its own in `curve.tile`).
    pub tile: u8,
    /// Curve the table was last baked from (only meaningful while `sel == CUSTOM`).
    pub curve: Curve,
    /// Audio use: morph to a newly built table over `FADE_STEPS` x `FADE_EVERY` samples instead of
    /// swapping it (an instant swap is a step in the output = click). The UI plot leaves this off.
    pub fade: bool,
    /// Updates one morph takes (each `FADE_EVERY` samples); the default is `FADE_STEPS`.
    pub fade_steps: u32,
    tgt: Vec<f64>,
    steps: u32,
    /// `table` is odd (f(-x) = -f(x) to `ODD_TOL`); only maintained while no morph is running
    odd: bool,
}

/// Table morph: `FADE_STEPS` updates, one every `FADE_EVERY` samples (~10 ms at 48 kHz).
pub const FADE_STEPS: u32 = 16;
pub const FADE_EVERY: u32 = 32;

/// Largest even part (f(x) + f(-x)) / 2 a table may have and still count as odd.
pub const ODD_TOL: f64 = 1e-12;

fn table_is_odd(t: &[f64]) -> bool {
    let n = t.len();
    (0..n / 2).all(|i| (0.5 * (t[i] + t[n - 1 - i])).abs() < ODD_TOL)
}

impl ShaperLut {
    pub fn new(sel: i32) -> Self {
        let mut l = Self { table: vec![0.0; LUT_LEN], periodic: false, sel: -1, tile: 0, curve: Curve::linear(), fade: false, fade_steps: FADE_STEPS, tgt: vec![0.0; LUT_LEN], steps: 0, odd: false };
        l.build(sel);
        l
    }

    pub fn build(&mut self, sel: i32) {
        self.build_tiled(sel, 0);
    }

    /// A factory shaper with its [-1, 1] stretch tiled (see `tile_x`); tile 0 is the plain shaper.
    pub fn build_tiled(&mut self, sel: i32, tile: u8) {
        let tile = if tile_applies(sel) { tile } else { 0 };
        for (i, v) in self.tgt.iter_mut().enumerate() {
            *v = shaper(sel, tile_x(tile, i as f64 / 256.0 - 8.0));
        }
        // a tiled table is periodic (4 is a multiple of both tile periods), so inputs past the table are range-reduced
        self.periodic = is_periodic(sel) || tile != 0;
        self.tile = tile;
        self.commit(sel);
    }

    /// New target is in `tgt`: snap to it, or start the morph when fading and a table already exists.
    fn commit(&mut self, sel: i32) {
        if self.fade && self.sel != -1 {
            self.steps = self.fade_steps.max(1);
        } else {
            self.table.copy_from_slice(&self.tgt);
            self.steps = 0;
            self.odd = table_is_odd(&self.table);
        }
        self.sel = sel;
    }

    /// The table is odd (no even part, so a shaper's even-part path has nothing to do). False while a morph is running.
    pub fn is_odd(&self) -> bool {
        self.steps == 0 && self.odd
    }

    /// Advance the morph by one step (call every `FADE_EVERY` samples; cheap no-op when idle).
    pub fn step(&mut self) {
        if self.steps == 0 {
            return;
        }
        let k = 1.0 / self.steps as f64;
        for (v, t) in self.table.iter_mut().zip(&self.tgt) {
            *v += (t - *v) * k;
        }
        self.steps -= 1;
        if self.steps == 0 {
            self.odd = table_is_odd(&self.table);
        }
    }

    /// Bake the custom curve into the table (flat outside +-1, like a hard clip).
    pub fn build_custom(&mut self, curve: &Curve) {
        for (i, v) in self.tgt.iter_mut().enumerate() {
            *v = curve.eval_tiled(i as f64 / 256.0 - 8.0);
        }
        // a tiled curve is periodic (4 is a multiple of both tile periods), so inputs past the table are range-reduced
        self.periodic = curve.tile != 0;
        self.curve = *curve;
        self.tile = curve.tile;
        self.commit(CUSTOM);
    }

    /// Make the table match `sel` (and `curve` when custom); no-op when already current. True when a new table was baked.
    pub fn sync(&mut self, sel: i32, curve: &Curve) -> bool {
        if sel == CUSTOM {
            if self.sel != CUSTOM || self.curve != *curve {
                self.build_custom(curve);
                return true;
            }
        } else {
            let tile = if tile_applies(sel) { curve.tile } else { 0 };
            if self.sel != sel || self.tile != tile {
                self.build_tiled(sel, tile);
                return true;
            }
        }
        false
    }

    /// Updates left in the running table crossfade (0 = settled).
    pub fn morph_left(&self) -> u32 {
        self.steps
    }

    /// The table the crossfade is heading for (equal to `table` when settled).
    pub fn target(&self) -> &[f64] {
        &self.tgt
    }

    /// `eval` on any table of this layout.
    #[inline]
    pub fn eval_table(table: &[f64], periodic: bool, mut x: f64) -> f64 {
        if periodic && x.abs() > 6.0 {
            x -= 4.0 * (x * 0.25 + 0.5).floor();
        }
        let p = (x.clamp(-7.999, 7.999) + 8.0) * 256.0;
        let i = p.floor();
        let f = p - i;
        let i = i as usize;
        table[i] + (table[i + 1] - table[i]) * f
    }

    #[inline]
    pub fn eval(&self, x: f64) -> f64 {
        Self::eval_table(&self.table, self.periodic, x)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_step_curve_holds_each_level_and_roundtrips_its_mode() {
        use super::Curve;
        let mut c = Curve::from_points_bends(&[(-1.0, -1.0), (0.0, 0.5), (1.0, 0.5)], &[0.3, 0.0], true);
        c.set_step(true);
        assert_eq!(c.bend[0], 0.0, "steps drop the bends");
        assert_eq!((c.eval(-0.99), c.eval(-0.01), c.eval(0.0), c.eval(0.99), c.eval(1.0)), (-1.0, -1.0, 0.5, 0.5, 0.5));
        assert_eq!(c.ext()[0], 2.0);
        assert_eq!(Curve::from_parts(c.pts(), &c.ext()), c);
        // the other modes persist as before
        let l = Curve::from_points_bends(&[(-1.0, -1.0), (1.0, 1.0)], &[], true);
        assert_eq!((l.ext()[0], Curve::from_parts(l.pts(), &l.ext()).step), (1.0, false));
    }

    #[test]
    fn the_ratio_shapers_bend_at_their_knee_and_meet_full_scale_at_plus_12_db() {
        let d = |y: f64| 20.0 * y.abs().log10();
        for (sel, r) in [(RATIO_2, 2.0), (RATIO_4, 4.0)] {
            let k = 4f64.powf(-1.0 / (r - 1.0)); // -12.04 dB for 2:1, -4.01 dB for 4:1
            let knee_db = d(k);
            assert!((shaper(sel, k * 0.5) - k * 0.5).abs() < 1e-12, "straight below the knee");
            // 6 dB over the knee comes out 6 / r dB over it
            let y = shaper(sel, k * 2.0);
            assert!((d(y) - (knee_db + 6.0206 / r)).abs() < 1e-3, "{sel}: {}", d(y));
            assert!((shaper(sel, 4.0) - 1.0).abs() < 1e-9 && shaper(sel, 7.9) == 1.0);
            let mut prev = 0.0;
            for i in 1..8000 {
                let x = i as f64 * 0.001;
                let y = shaper(sel, x);
                assert!(y >= prev - 1e-12 && y <= 1.0 && (y - prev).abs() <= 0.001 + 1e-9, "{sel} at {x}");
                assert_eq!(shaper(sel, -x), -y);
                prev = y;
            }
        }
        assert_eq!(shaper_name(RATIO_2), "Ratio 2:1");
        // menu order: every shaper once, Custom last; the arrows wrap, the wheel stops
        let mut seen = MENU_ORDER.to_vec();
        seen.sort();
        assert_eq!(seen, (0..SHAPER_COUNT as i32).collect::<Vec<_>>());
        assert_eq!(*MENU_ORDER.last().unwrap(), CUSTOM);
        assert_eq!((shaper_step(13, 1), shaper_step(RATIO_4, 1), shaper_step(CUSTOM, 1), shaper_step(0, -1)), (RATIO_2, CUSTOM, 0, CUSTOM));
        assert_eq!((shaper_step_clamped(CUSTOM, 1), shaper_step_clamped(0, -1)), (CUSTOM, 0));
        assert_eq!(shaper_name(CUSTOM), "Custom");
        assert!(!is_periodic(RATIO_2) && !is_periodic(RATIO_4));
    }

    use super::*;

    #[test]
    fn unity_small_signal_slope() {
        // all shapers except Crossover (unity large-signal), Rectify, Bitcrush, Wrap-ish steps
        for sel in [0, 1, 2, 3, 4, 5, 6, 8, 12, 13] {
            let e = 1e-4;
            let slope = (shaper(sel, e) - shaper(sel, -e)) / (2.0 * e);
            // Tube/Diode are asymmetric so the average slope is still ~1 around the origin
            assert!((slope - 1.0).abs() < 0.02, "shaper {sel} slope {slope}");
        }
    }

    #[test]
    fn bounded_and_odd_where_expected() {
        for x in [0.3, 1.0, 3.0, 7.0] {
            assert!((shaper(1, x) + shaper(1, -x)).abs() < 1e-12); // Soft is odd
            assert!(shaper(1, x).abs() <= 1.0);
            assert!((shaper(2, x) + shaper(2, -x)).abs() < 1e-12); // Rational odd
        }
        assert!(shaper(0, 2.0) < -shaper(0, -2.0)); // Tube asymmetric: negative side saturates later (th(0.6x)/0.6)
        assert_eq!(shaper(9, 0.0), 0.0);
        assert!((shaper(9, 1.5) - (-0.5)).abs() < 1e-12); // wrap
        assert!((shaper(11, 0.51) - 0.5).abs() < 1e-12); // bitcrush step
    }

    #[test]
    fn custom_linear_is_identity_and_curve_is_monotone_without_overshoot() {
        let lin = Curve::linear();
        for x in [-1.0, -0.37, 0.0, 0.5, 1.0] {
            assert!((lin.eval(x) - x).abs() < 1e-9);
        }
        assert_eq!(lin.eval(3.0), 1.0); // flat beyond the ends
        // steep knee: values must stay between neighbouring point values
        let c = Curve::from_points(&[(-1.0, -1.0), (-0.2, -0.1), (0.1, 0.9), (1.0, 1.0)]);
        assert_eq!(c.n, 4);
        let mut prev = -2.0;
        for i in 0..=400 {
            let y = c.eval(-1.0 + i as f64 / 200.0);
            assert!(y >= prev - 1e-9 && (-1.0..=1.0).contains(&y), "y={y}");
            prev = y;
        }
        // passes through every point
        for &(x, y) in c.pts() {
            assert!((c.eval(x as f64) - y as f64).abs() < 1e-6);
        }
    }

    #[test]
    fn from_points_sanitises() {
        assert_eq!(Curve::from_points(&[]), Curve::linear());
        assert_eq!(Curve::from_points(&[(0.0, 0.0)]), Curve::linear());
        let many: Vec<(f32, f32)> = (0..30).map(|i| (-1.0 + i as f32 / 14.5, 0.5)).collect();
        assert_eq!(Curve::from_points(&many).n, PT_CAP);
        let c = Curve::from_points(&[(0.5, 2.0), (f32::NAN, 0.0), (-3.0, -2.0), (0.5, 0.1)]);
        assert_eq!((c.p[0].0, c.p[0].1), (-1.0, -1.0)); // clamped end y
        assert!(c.pts().windows(2).all(|w| w[1].0 - w[0].0 >= MIN_GAP - 1e-6));
    }

    #[test]
    fn fade_morphs_without_a_step_and_lands_on_target() {
        let mut l = ShaperLut::new(1);
        l.fade = true;
        let before = l.eval(0.5);
        let c = Curve::from_points(&[(-1.0, -1.0), (1.0, 0.2)]);
        let target = c.eval(0.5);
        l.sync(CUSTOM, &c);
        assert_eq!(l.eval(0.5), before); // nothing jumps at the swap
        let mut last = before;
        for _ in 0..FADE_STEPS {
            l.step();
            let v = l.eval(0.5);
            assert!((v - last).abs() < (before - target).abs() * 0.5, "step too big: {last} -> {v}");
            last = v;
        }
        assert!((l.eval(0.5) - target).abs() < 1e-3);
        l.step(); // idle step is harmless
    }

    #[test]
    fn sync_rebuilds_only_on_change() {
        let mut l = ShaperLut::new(1);
        let mut c = Curve::linear();
        l.sync(CUSTOM, &c);
        assert!((l.eval(0.3) - 0.3).abs() < 1e-3);
        c.p[1].1 = 0.5;
        l.sync(CUSTOM, &c);
        assert!((l.eval(1.0) - 0.5).abs() < 1e-3);
        l.sync(2, &c);
        assert_eq!(l.sel, 2);
    }

    #[test]
    fn lut_matches_direct_and_folds_beyond_range() {
        let lut = ShaperLut::new(6); // Sine Fold, periodic
        for x in [-3.3, -0.7, 0.0, 0.123, 2.5] {
            assert!((lut.eval(x) - shaper(6, x)).abs() < 1e-4, "x={x}");
        }
        // range reduction: period 4, so x and x+8 (outside +-6 after reduction) agree
        assert!((lut.eval(9.3) - shaper(6, 9.3)).abs() < 1e-3);
        let soft = ShaperLut::new(1);
        assert!((soft.eval(50.0) - shaper(1, 7.999)).abs() < 1e-3); // clamped, not folded
    }

    #[test]
    fn odd_half_round_trips_and_folds_a_lopsided_curve() {
        let lop = Curve::from_points(&[(-1.0, -0.6), (-0.4, -0.1), (0.5, 0.8), (1.0, 1.0)]);
        assert!(!lop.is_odd());
        let odd = Curve::from_odd_half(&lop.odd_half());
        assert!(odd.is_odd(), "{:?}", odd.pts());
        // the odd part is what the fold keeps: f(1) = (1.0 + 0.6) / 2
        assert!((odd.eval(1.0) - 0.8).abs() < 1e-6 && (odd.eval(-1.0) + 0.8).abs() < 1e-6);
        assert!(Curve::linear().is_odd());
        assert_eq!(Curve::from_odd_half(&Curve::linear().odd_half()).pts(), Curve::linear().pts());
    }

    #[test]
    fn tile_mirrors_or_repeats_a_drawn_curve_beyond_plus_minus_one() {
        // identity curve: mirror folds like a triangle wave, repeat wraps like a sawtooth, none clips flat
        let mut c = Curve::from_points(&[(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)]);
        let at = |c: &Curve, x: f64| {
            let mut l = ShaperLut::new(0);
            l.build_custom(c);
            l.eval(x)
        };
        assert!((at(&c, 1.5) - 1.0).abs() < 1e-3);
        c.tile = 1;
        for (x, want) in [(0.5, 0.5), (1.5, 0.5), (2.0, 0.0), (2.5, -0.5), (3.0, -1.0), (-1.5, -0.5), (-2.5, 0.5), (5.5, 0.5), (9.0, 1.0)] {
            assert!((at(&c, x) - want).abs() < 2e-3, "mirror at {x}: {}", at(&c, x));
        }
        c.tile = 2;
        for (x, want) in [(0.5, 0.5), (1.5, -0.5), (2.5, 0.5), (-1.5, 0.5), (-2.5, -0.5), (7.5, -0.5), (9.5, -0.5)] {
            assert!((at(&c, x) - want).abs() < 2e-3, "repeat at {x}: {}", at(&c, x));
        }
        // a mirrored curve is continuous across the seam, a repeated one jumps
        c.tile = 1;
        assert!((at(&c, 1.01) - at(&c, 0.99)).abs() < 0.05);
        c.tile = 2;
        assert!((at(&c, 1.01) - at(&c, 0.99)).abs() > 1.5);
    }

    #[test]
    fn handles_bend_a_segment_and_pass_through_themselves() {
        let mut c = Curve::from_points(&[(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)]);
        assert_eq!(c.ext(), Vec::<f32>::new());
        let (xm, base) = c.handle_base(1);
        assert!((xm - 0.5).abs() < 1e-6 && (base - 0.5).abs() < 1e-3);
        c.bend[1] = 0.3;
        assert!((c.eval(0.5) - (base as f64 + 0.3)).abs() < 1e-3, "the curve passes through the handle");
        // zero at both points: the neighbours and the knots are untouched
        assert!((c.eval(0.0)).abs() < 1e-9 && (c.eval(1.0) - 1.0).abs() < 1e-9 && (c.eval(-0.5) - Curve::linear().eval(-0.5)).abs() < 0.05);
        // never outside [-1, 1]
        c.bend[1] = MAX_BEND;
        assert!((0..=200).all(|i| c.eval(i as f64 / 200.0).abs() <= 1.0));
        // linear mode: straight segments
        let mut l = Curve::from_points(&[(-1.0, -1.0), (-0.2, -0.9), (0.4, 0.3), (1.0, 0.6)]);
        l.linear = true;
        assert!((l.eval(0.1) - (-0.9 + (0.3 + 0.9) * (0.3 / 0.6))).abs() < 1e-6);
        // persisted pair round-trips, a plain curve stores nothing extra
        l.bend[1] = -0.25;
        let r = Curve::from_parts(&l.pts().to_vec(), &l.ext());
        assert_eq!(r, l);
        assert!(Curve::from_points(&[(-1.0, -1.0), (1.0, 1.0)]).ext().is_empty());
    }

    #[test]
    fn mirrored_halves_carry_their_bends() {
        let h = [(0.3, 0.4), (0.7, 0.8), (1.0, 0.9)];
        let hb = [0.0, 0.2, -0.1];
        let odd = Curve::from_half(&h, &hb, false, false);
        let even = Curve::from_half(&h, &hb, true, false);
        for i in 0..=40 {
            let x = i as f64 / 40.0;
            assert!((odd.eval(-x) + odd.eval(x)).abs() < 1e-5, "odd at {x}");
            assert!((even.eval(-x) - even.eval(x)).abs() < 1e-5, "even at {x}");
        }
        // the bend really is in there, and the half reads back
        let plain = Curve::from_half(&h, &[], false, false);
        assert!((odd.eval(0.5) - plain.eval(0.5)).abs() > 0.01);
        let (rp, rb) = odd.right_half();
        assert_eq!(rp, h.to_vec());
        assert_eq!(rb, vec![0.0, 0.2, -0.1]);
        // an even curve keeps a bent middle segment
        let eb = Curve::from_half(&h, &[0.15, 0.0, 0.0], true, false);
        assert!(eb.eval(0.0) > Curve::from_half(&h, &[], true, false).eval(0.0) + 0.1);
    }

    #[test]
    fn thirty_points_fit() {
        let many: Vec<(f32, f32)> = (0..30).map(|i| (-1.0 + 2.0 * i as f32 / 29.0, ((i as f32) * 0.7).sin() * 0.5)).collect();
        let c = Curve::from_points(&many);
        assert_eq!(c.n, 30);
        let even = Curve::from_even_half(&(1..=15).map(|i| (i as f32 / 15.0, 0.2)).collect::<Vec<_>>());
        assert_eq!(even.n, 30);
    }
}
