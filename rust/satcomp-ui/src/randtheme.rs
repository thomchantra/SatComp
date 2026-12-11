//! The dice's random colour scheme: background, UI and accent for dark and light mode, picked in OKLCH (perceptual lightness,
//! chroma, hue) and re-rolled until every legibility check passes:
//! * UI on background: WCAG contrast >= `MIN_UI` (text and outlines everywhere);
//! * accent on background: >= `MIN_ACC` (red readouts, lit hover states);
//! * accent against UI (after the hues are known): a perceptual distance of at least `MIN_SEP` in OKLab, and when both carry
//!   colour, hues at least `MIN_HUE` degrees apart, so a bright green UI never meets a bright cyan accent.
//! Both modes share the three hues; light mode swaps the lightness roles (light background, dark UI, a deeper accent).
//!
//! The Preferences page's DICE RANGE (`wild`, 0..1, global in prefs.json) opens the gate: 0 is the gate above; toward 1 the
//! chroma and lightness ranges widen to the whole space, the vivid share rises and every threshold relaxes, until at 1 no
//! check is left (true random, legible or not).

/// WCAG contrast of the UI colour on the background.
pub const MIN_UI: f32 = 7.0;
/// WCAG contrast of the accent on the background.
pub const MIN_ACC: f32 = 4.5;
/// OKLab distance between UI and accent.
pub const MIN_SEP: f32 = 0.2;
/// Hue gap (degrees) between UI and accent when both are chromatic.
pub const MIN_HUE: f32 = 60.0;
/// Share of rolls drawn from the vivid chroma ranges.
const VIVID: f32 = 0.4;
/// Chroma above which a colour counts as chromatic for the hue gap.
const CHROMATIC: f32 = 0.05;

/// A tiny deterministic generator (xorshift64*), so a seed always gives the same scheme (tests) and the dice feeds it the clock.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / (1u64 << 24) as f32
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

fn srgb_encode(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb_decode(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// OKLCH (L 0..1, C, hue degrees) to sRGB 0..1, with the chroma reduced until the colour fits the sRGB gamut.
pub fn oklch_to_srgb(l: f32, c: f32, h_deg: f32) -> [f32; 3] {
    let h = h_deg.to_radians();
    let mut c = c;
    for _ in 0..24 {
        let (a, b) = (c * h.cos(), c * h.sin());
        let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
        let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
        let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
        let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
        let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
        let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
        if (-1e-4..=1.0001).contains(&r) && (-1e-4..=1.0001).contains(&g) && (-1e-4..=1.0001).contains(&bl) {
            return [srgb_encode(r.clamp(0.0, 1.0)), srgb_encode(g.clamp(0.0, 1.0)), srgb_encode(bl.clamp(0.0, 1.0))];
        }
        c *= 0.85;
    }
    let v = srgb_encode(l.clamp(0.0, 1.0).powi(3));
    [v, v, v]
}

/// sRGB 0..1 to OKLab (L, a, b).
pub fn srgb_to_oklab(c: [f32; 3]) -> [f32; 3] {
    let (r, g, b) = (srgb_decode(c[0]), srgb_decode(c[1]), srgb_decode(c[2]));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// WCAG relative luminance.
fn lum(c: [f32; 3]) -> f32 {
    0.2126 * srgb_decode(c[0]) + 0.7152 * srgb_decode(c[1]) + 0.0722 * srgb_decode(c[2])
}

/// WCAG contrast ratio (1..21).
pub fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Chroma and hue (degrees) of an sRGB colour.
fn chroma_hue(c: [f32; 3]) -> (f32, f32) {
    let o = srgb_to_oklab(c);
    ((o[1] * o[1] + o[2] * o[2]).sqrt(), o[2].atan2(o[1]).to_degrees().rem_euclid(360.0))
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Whether a (background, UI, accent) triple passes every legibility check.
pub fn legible(bg: [f32; 3], ui: [f32; 3], acc: [f32; 3]) -> bool {
    legible_w(bg, ui, acc, 0.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `legible` with the thresholds relaxed by `wild` (0 = the full gate, 1 = every triple passes).
fn legible_w(bg: [f32; 3], ui: [f32; 3], acc: [f32; 3], wild: f32) -> bool {
    if wild >= 1.0 {
        return true;
    }
    if contrast(ui, bg) < lerp(MIN_UI, 1.0, wild) || contrast(acc, bg) < lerp(MIN_ACC, 1.0, wild) {
        return false;
    }
    let (ou, oa) = (srgb_to_oklab(ui), srgb_to_oklab(acc));
    let sep = ((ou[0] - oa[0]).powi(2) + (ou[1] - oa[1]).powi(2) + (ou[2] - oa[2]).powi(2)).sqrt();
    if sep < MIN_SEP * (1.0 - wild) {
        return false;
    }
    let ((cu, hu), (ca, ha)) = (chroma_hue(ui), chroma_hue(acc));
    !(cu > CHROMATIC && ca > CHROMATIC && hue_gap(hu, ha) < MIN_HUE * (1.0 - wild))
}

fn flat(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 9] {
    [a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]]
}

/// A random scheme from `seed`: (dark, light), each [bg, ui, accent] as 9 floats. Every candidate goes through `legible` in
/// both modes; after 400 misses (practically never) it falls back to a fixed safe scheme.
pub fn random_scheme(seed: u64) -> ([f32; 9], [f32; 9]) {
    random_scheme_w(seed, 0.0)
}

/// `random_scheme` with the gate opened by `wild` (0..1, see the module notes). 0 gives exactly `random_scheme`'s rolls.
pub fn random_scheme_w(seed: u64, wild: f32) -> ([f32; 9], [f32; 9]) {
    let k = wild.clamp(0.0, 1.0);
    let mut r = Rng(seed | 1);
    // a range widened toward the whole span (lo..hi of the axis) as the gate opens
    let pick = |r: &mut Rng, lo: f32, hi: f32, full: (f32, f32)| r.range(lerp(lo, full.0, k), lerp(hi, full.1, k));
    const LF: (f32, f32) = (0.0, 1.0);
    const CF: (f32, f32) = (0.0, 0.37);
    // two moods, chosen once per roll (the retries stay in it, so the stricter vivid candidates are not crowded out): about
    // 40 % vivid (saturated background, UI and accent, the UI a little less light so it can hold colour; sRGB caps what it
    // can show), the rest pastel / midrange. The legibility checks are the same for both.
    let vivid = r.next() < lerp(VIVID, 1.0, k);
    for _ in 0..400 {
        let (hb, hu, ha) = (r.range(0.0, 360.0), r.range(0.0, 360.0), r.range(0.0, 360.0));
        let (cb, cu, ca) = if vivid {
            (pick(&mut r, 0.06, 0.14, CF), pick(&mut r, 0.12, 0.30, CF), pick(&mut r, 0.20, 0.37, CF))
        } else {
            (pick(&mut r, 0.0, 0.07, CF), pick(&mut r, 0.0, 0.14, CF), pick(&mut r, 0.12, 0.26, CF))
        };
        // lightness: vivid rolls sit where sRGB holds the most chroma (a less dark background, a less light UI, a deeper accent)
        let (bg_l, ui_l, acc_l) = if vivid {
            (pick(&mut r, 0.17, 0.31, LF), pick(&mut r, 0.76, 0.90, LF), pick(&mut r, 0.58, 0.76, LF))
        } else {
            (pick(&mut r, 0.13, 0.30, LF), pick(&mut r, 0.82, 0.97, LF), pick(&mut r, 0.64, 0.82, LF))
        };
        // dark: a dark background, a light UI colour, a mid-light saturated accent
        let d = (oklch_to_srgb(bg_l, cb, hb), oklch_to_srgb(ui_l, cu, hu), oklch_to_srgb(acc_l, ca, ha));
        // light: the same hues with the lightness roles swapped
        let l = (
            oklch_to_srgb(pick(&mut r, 0.90, 0.98, LF), cb * lerp(0.6, 1.0, k), hb),
            oklch_to_srgb(pick(&mut r, 0.18, 0.36, LF), cu, hu),
            oklch_to_srgb(pick(&mut r, 0.42, 0.58, LF), ca, ha),
        );
        if legible_w(d.0, d.1, d.2, k) && legible_w(l.0, l.1, l.2, k) {
            return (flat(d.0, d.1, d.2), flat(l.0, l.1, l.2));
        }
    }
    ([0.08, 0.08, 0.1, 0.92, 0.92, 0.95, 1.0, 0.45, 0.2], [0.95, 0.95, 0.93, 0.12, 0.12, 0.15, 0.75, 0.25, 0.05])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri(a: &[f32; 9]) -> ([f32; 3], [f32; 3], [f32; 3]) {
        ([a[0], a[1], a[2]], [a[3], a[4], a[5]], [a[6], a[7], a[8]])
    }

    #[test]
    fn every_roll_passes_the_checks_in_both_modes_and_is_in_range() {
        let mut misses = 0;
        for seed in 0..2000u64 {
            let (d, l) = random_scheme(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            for m in [&d, &l] {
                assert!(m.iter().all(|v| (0.0..=1.0).contains(v)), "seed {seed}: {m:?}");
                let (bg, ui, acc) = tri(m);
                assert!(legible(bg, ui, acc), "seed {seed}: {m:?}");
            }
            // the fallback is a fixed scheme: count how often it is hit
            if d[0] == 0.08 && d[6] == 1.0 {
                misses += 1;
            }
        }
        assert!(misses < 5, "{misses} rolls fell back to the fixed scheme");
    }

    #[test]
    fn a_good_share_of_rolls_is_vivid() {
        // chroma of the dark-mode UI and accent: vivid rolls reach well past the pastel ranges
        let chroma = |c: [f32; 3]| {
            let o = srgb_to_oklab(c);
            (o[1] * o[1] + o[2] * o[2]).sqrt()
        };
        let vivid = (0..500u64)
            .filter(|s| {
                let (d, _) = random_scheme(s.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x55);
                // past the pastel ranges on at least one swatch (sRGB and the contrast checks cap how far a light UI colour goes)
                chroma([d[0], d[1], d[2]]) > 0.07 || chroma([d[3], d[4], d[5]]) > 0.14 || chroma([d[6], d[7], d[8]]) > 0.2
            })
            .count();
        assert!(vivid > 125, "only {vivid} of 500 rolls are vivid");
    }

    #[test]
    fn wild_zero_is_the_safe_gate_and_the_range_widens() {
        for seed in 0..200u64 {
            let s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            assert_eq!(random_scheme(s), random_scheme_w(s, 0.0));
        }
        // fully open: no fallback, and plenty of rolls the safe gate would refuse
        let refused = (0..300u64)
            .filter(|s| {
                let (d, _) = random_scheme_w(s.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x77, 1.0);
                assert!(d.iter().all(|v| (0.0..=1.0).contains(v)));
                let (bg, ui, acc) = tri(&d);
                !legible(bg, ui, acc)
            })
            .count();
        assert!(refused > 150, "only {refused} of 300 wild rolls fail the safe gate");
        // halfway still finds a scheme without falling back
        let fell = (0..300u64).filter(|s| random_scheme_w(s.wrapping_mul(0x9E37_79B9_7F4A_7C15), 0.5).0[6] == 1.0).count();
        assert!(fell < 3, "{fell} half-open rolls fell back");
    }

    #[test]
    fn rolls_differ_and_a_seed_repeats() {
        let a = random_scheme(11);
        assert_eq!(a, random_scheme(11));
        let distinct: std::collections::HashSet<String> = (0..50u64).map(|s| format!("{:?}", random_scheme(s * 7919 + 3).0)).collect();
        assert!(distinct.len() > 45, "{}", distinct.len());
    }

    #[test]
    fn the_checks_reject_the_combinations_they_are_for() {
        let black = [0.0, 0.0, 0.0];
        // bright green UI with a bright cyan accent: enough contrast on black, too close in hue
        assert!(!legible(black, [0.3, 1.0, 0.3], [0.2, 1.0, 1.0]));
        // dark grey UI on black: no contrast
        assert!(!legible(black, [0.25, 0.25, 0.25], [1.0, 0.3, 0.1]));
        // white UI, orange accent on near black: fine
        assert!(legible([0.06, 0.06, 0.07], [0.95, 0.95, 0.95], [1.0, 0.5, 0.1]));
        // gamut mapping keeps sRGB in range for a wild chroma
        let c = oklch_to_srgb(0.7, 0.5, 145.0);
        assert!(c.iter().all(|v| (0.0..=1.0).contains(v)));
    }
}
