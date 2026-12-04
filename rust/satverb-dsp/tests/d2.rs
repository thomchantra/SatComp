//! DSP stage D2: the loop freezes, GATE / DUCK, the EQ stages, the sat stage and its morph.

use satverb_dsp::blocks::Rng;
use satverb_dsp::engine::*;
use satverb_dsp::{Engine, VerbParams, ALGOS, HALL};

const SR: f64 = 48000.0;

fn noise(seed: u64) -> impl FnMut() -> f64 {
    let mut r = Rng::new(seed);
    move || r.next() * 0.3
}

fn rms(y: &[[f64; 2]]) -> f64 {
    (y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f64>() / (2 * y.len()).max(1) as f64).sqrt()
}

fn sec(t: f64) -> usize {
    (t * SR) as usize
}

/// Run `secs`, `x(i)` the input, `at(i, &mut p)` may change the params (returns true to apply).
fn run(mut p: VerbParams, secs: f64, mut x: impl FnMut(usize) -> f64, mut at: impl FnMut(usize, &mut VerbParams) -> bool) -> (Vec<[f64; 2]>, Engine) {
    let mut e = Engine::new(SR);
    e.set(&p);
    let mut y = Vec::new();
    for i in 0..sec(secs) {
        if i % 512 == 0 {
            e.begin_block(512);
        }
        if at(i, &mut p) {
            e.set(&p);
        }
        let v = x(i);
        y.push(e.tick([v, v]));
    }
    (y, e)
}

#[test]
fn loop_freeze_repeats_the_window_in_place_of_the_dry() {
    // dry only: what comes out while frozen is the loop
    let p = VerbParams { mix: 0.0, frz_mode: FRZ_LOOP, frz_window_ms: 250.0, frz_sync: false, ..VerbParams::default() };
    let mut n = noise(1);
    let (y, _) = run(p, 2.0, |i| if i < sec(0.5) { n() } else { 0.7 * (i as f64 * 0.05).sin() }, |i, p| {
        if i == sec(0.5) {
            p.freeze = true;
            return true;
        }
        false
    });
    let len = sec(0.25);
    // a period later it is the same (the 3 ms ramp-in done, away from the edge fades)
    for t in [sec(0.6), sec(1.0), sec(1.4)] {
        assert!((y[t][0] - y[t + len][0]).abs() < 1e-6, "repeats at {t}");
    }
    // the sine played after the freeze is not heard: the loop holds the noise from before it
    let a = y[sec(0.55)..sec(1.95)].iter().map(|v| v[0].abs()).fold(0.0, f64::max);
    assert!(a > 0.2 && a < 0.6, "{a}");
}

#[test]
fn loop_to_verb_mutes_the_dry_and_feeds_the_verb() {
    let p = VerbParams { mix: 0.0, frz_mode: FRZ_LOOP_VERB, frz_window_ms: 250.0, frz_sync: false, ..VerbParams::default() };
    let mut n = noise(2);
    let frz = |i: usize, p: &mut VerbParams| {
        if i == sec(0.5) {
            p.freeze = true;
            return true;
        }
        false
    };
    let (y, _) = run(p, 1.5, |_| n(), frz);
    assert!(rms(&y[sec(0.6)..]) < 1e-9, "dry gives way, the loop goes to the verb only");
    let mut n = noise(2);
    let (y, _) = run(VerbParams { mix: 1.0, ..p }, 1.5, |_| n(), frz);
    assert!(rms(&y[sec(1.0)..]) > 1e-2, "the verb hears the loop");
}

#[test]
fn tail_freeze_decay_fades_a_frozen_tail() {
    let base = VerbParams { mix: 1.0, frz_mode: FRZ_TAIL, ..VerbParams::default() };
    let tail = |decay: f64| {
        let mut n = noise(3);
        let (y, _) = run(VerbParams { frz_decay: decay, ..base }, 4.0, |i| if i < sec(0.3) { n() } else { 0.0 }, |i, p| {
            if i == sec(0.3) {
                p.freeze = true;
                return true;
            }
            false
        });
        rms(&y[sec(3.5)..]) / rms(&y[sec(1.0)..sec(1.5)])
    };
    let (hold, fade) = (tail(1.0), tail(0.0));
    assert!(hold > 0.5 && fade < hold * 0.5, "hold {hold} fade {fade}");
}

#[test]
fn the_gate_closes_the_tail_after_the_input_and_duck_lowers_it_under_the_input() {
    let base = VerbParams { mix: 1.0, feedback: 0.85, gate_thresh_db: -30.0, ..VerbParams::default() };
    let burst = |i: usize| if i < sec(0.5) { 0.3 * ((i as f64) * 0.07).sin() } else { 0.0 };
    let (open, _) = run(base, 1.5, burst, |_, _| false);
    let (gated, e) = run(VerbParams { gate_on: true, ..base }, 1.5, burst, |_, _| false);
    let late = sec(0.9)..sec(1.5);
    assert!(rms(&open[late.clone()]) > 1e-2 && rms(&gated[late]) < rms(&open[sec(0.9)..]) * 1e-3, "gated tail");
    assert!(e.gate_env() < 1e-3);
    let (ducked, _) = run(VerbParams { gate_on: true, gate_mode: GATE_DUCK, gate_range_db: -20.0, ..base }, 1.5, burst, |_, _| false);
    let during = sec(0.3)..sec(0.5);
    let r = rms(&ducked[during.clone()]) / rms(&open[during]);
    assert!((r - 0.1).abs() < 0.03, "ducked -20 dB under the input: {r}");
    assert!(rms(&ducked[sec(1.0)..]) > 0.5 * rms(&open[sec(1.0)..]), "and back after it");
}

#[test]
fn a_held_midi_note_opens_the_gate() {
    let mut e = Engine::new(SR);
    let p = VerbParams { mix: 1.0, gate_on: true, gate_src: SRC_MIDI, gate_hold_ms: 0.0, gate_release_ms: 5.0, ..VerbParams::default() };
    e.set(&p);
    let mut n = noise(4);
    let mut y = Vec::new();
    for i in 0..sec(1.0) {
        if i == sec(0.2) {
            e.note(true);
        }
        if i == sec(0.6) {
            e.note(false);
        }
        let v = n();
        y.push(e.tick([v, v]));
    }
    assert!(rms(&y[..sec(0.2)]) < 1e-9 && rms(&y[sec(0.3)..sec(0.6)]) > 1e-2 && rms(&y[sec(0.7)..]) < 1e-6);
}

#[test]
fn the_eq_stages_change_what_enters_and_how_the_tail_decays() {
    let mut n = noise(5);
    let x: Vec<f64> = (0..sec(3.0)).map(|i| if i < sec(0.5) { n() } else { 0.0 }).collect();
    let base = VerbParams { mix: 1.0, ..VerbParams::default() };
    let (y0, _) = run(base, 3.0, |i| x[i], |_, _| false);
    let mut pre = base.eq_pre;
    pre.out_gain = -12.0;
    let (y1, _) = run(VerbParams { eq_on: true, eq_pre: pre, ..base }, 3.0, |i| x[i], |_, _| false);
    let r = rms(&y1[sec(0.3)..sec(0.5)]) / rms(&y0[sec(0.3)..sec(0.5)]);
    assert!((r - 0.251).abs() < 0.03, "PRE -12 dB: {r}");
    let mut lp = base.eq_loop;
    lp.out_gain = -3.0;
    let (y2, _) = run(VerbParams { eq_on: true, eq_loop: lp, ..base }, 3.0, |i| x[i], |_, _| false);
    let decay = |y: &[[f64; 2]]| rms(&y[sec(2.0)..]) / rms(&y[sec(0.6)..sec(0.9)]);
    assert!(decay(&y2) < decay(&y0) * 0.1, "IN-LOOP -3 dB a pass: {} vs {}", decay(&y2), decay(&y0));
    // EQ off: the stages pass
    let (y3, _) = run(VerbParams { eq_on: false, eq_pre: pre, eq_loop: lp, ..base }, 3.0, |i| x[i], |_, _| false);
    assert!((rms(&y3) / rms(&y0) - 1.0).abs() < 1e-9);
}

#[test]
fn the_loop_stage_is_level_neutral_quietly_and_bounded_loudly() {
    for a in 0..ALGOS.len() {
        let base = VerbParams { algo: a, c: ALGOS[a].defaults, mix: 1.0, ..VerbParams::default() };
        let quiet = |sat_on: bool| {
            let mut n = noise(6);
            let p = VerbParams { sat_on, sat_stage: STAGE_LOOP, ..base };
            let (y, _) = run(p, 1.5, |i| if i < sec(0.3) { n() * 0.003 } else { 0.0 }, |_, _| false);
            rms(&y)
        };
        let r = quiet(true) / quiet(false);
        assert!((r - 1.0).abs() < 0.05, "{a}: quiet tail changed by the loop sat ({r})");
        let mut p = VerbParams { sat_on: true, sat_stage: STAGE_LOOP, feedback: 1.2, ..base };
        p.sat_a.drive = 100.0;
        let mut n = noise(7);
        let (y, _) = run(p, 3.0, |i| if i < sec(0.3) { n() } else { 0.0 }, |_, _| false);
        let pk = y.iter().flat_map(|v| v.iter()).fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(pk.is_finite() && pk < 6.0, "{a}: {pk}");
    }
}

#[test]
fn pre_and_post_sat_change_the_wet_and_the_morph_follows_its_mode() {
    let base = VerbParams { algo: HALL, mix: 1.0, sat_on: true, ..VerbParams::default() };
    let mut n = noise(8);
    let x: Vec<f64> = (0..sec(1.0)).map(|_| n() * 2.0).collect();
    let (off, _) = run(VerbParams { sat_on: false, ..base }, 1.0, |i| x[i], |_, _| false);
    for st in [STAGE_PRE, STAGE_POST] {
        let (y, _) = run(VerbParams { sat_stage: st, ..base }, 1.0, |i| x[i], |_, _| false);
        let d: f64 = y.iter().zip(&off).map(|(a, b)| (a[0] - b[0]).abs()).sum::<f64>() / y.len() as f64;
        assert!(d > 1e-3 && y.iter().all(|v| v[0].is_finite()), "stage {st}: {d}");
    }
    // MORPH 100 %, no depth: scene B
    let (_, e) = run(VerbParams { morph: 1.0, morph_speed: 1.0, ..base }, 0.2, |i| x[i], |_, _| false);
    assert!((e.morph_pos() - 1.0).abs() < 1e-3);
    // DRY with depth: pushed toward B while the input plays; DUCK: held at A
    let (_, e) = run(VerbParams { morph_depth: 1.0, morph_speed: 1.0, morph_mode: MORPH_DRY, ..base }, 0.5, |i| x[i], |_, _| false);
    assert!(e.morph_pos() > 0.5, "{}", e.morph_pos());
    let (_, e) = run(VerbParams { morph_depth: 1.0, morph_speed: 1.0, morph_mode: MORPH_DUCK, ..base }, 0.5, |i| x[i], |_, _| false);
    assert!(e.morph_pos() < 0.5, "{}", e.morph_pos());
}
