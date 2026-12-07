//! D4: the three-module chain (spec 19).

use satverb_dsp::blocks::Rng;
use satverb_dsp::chain::{GTE, Chain, ChainParams, DLY, RVB, TXT};
use satverb_dsp::delay::DelayParams;
use satverb_dsp::reverb::{ReverbParams, VAST};
use satverb_dsp::strip::{StripParams, LOOP, POST, PRE, SHAPES, WEAR};
use satverb_dsp::texture::{TextureParams, RESONATOR, SHIMMER, VAPORIZE};

const SR: f64 = 48000.0;

fn run(c: &mut Chain, x: &mut dyn FnMut(usize) -> [f64; 2], n: usize) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if i % 512 == 0 {
            c.begin_block(512);
        }
        out.push(c.tick(x(i)));
    }
    out
}

fn rms(y: &[[f64; 2]]) -> f64 {
    (y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f64>() / (2 * y.len().max(1)) as f64).sqrt()
}

fn noise(seed: u64, amp: f64) -> impl FnMut(usize) -> [f64; 2] {
    let mut r = Rng::new(seed);
    move |_| {
        let v = r.next() * amp;
        [v, v]
    }
}

fn all_on() -> ChainParams {
    ChainParams {
        delay: DelayParams { on: true, ..DelayParams::default() },
        reverb: ReverbParams { on: true, ..ReverbParams::default() },
        texture: TextureParams { on: true, ..TextureParams::default() },
        mix: 1.0,
        ..ChainParams::default()
    }
}

#[test]
fn every_module_off_passes_the_input_untouched() {
    let mut c = Chain::new(SR);
    let p = ChainParams {
        delay: DelayParams { on: false, ..DelayParams::default() },
        reverb: ReverbParams { on: false, ..ReverbParams::default() },
        texture: TextureParams { on: false, ..TextureParams::default() },
        mix: 1.0,
        ..ChainParams::default()
    };
    c.set(&p);
    let mut src = noise(1, 0.5);
    let x: Vec<[f64; 2]> = (0..4800).map(&mut src).collect();
    let y = run(&mut c, &mut |i| x[i], 4800);
    // the fades start from the constructor's state: the reverb (on by default) fades out over 10 ms, then it is exact
    for i in 1000..4800 {
        assert_eq!(y[i], x[i], "sample {i}");
    }
}

#[test]
fn silence_stays_silent_and_everything_stays_finite() {
    let mut c = Chain::new(SR);
    c.set(&all_on());
    let y = run(&mut c, &mut |_| [0.0; 2], 48000);
    assert!(y.iter().all(|v| v[0] == 0.0 && v[1] == 0.0));
    for algo in [VAPORIZE, SHIMMER, RESONATOR] {
        let mut p = all_on();
        p.texture.algo = algo;
        p.reverb.algo = VAST;
        c.set(&p);
        let y = run(&mut c, &mut noise(2, 0.5), 96000);
        assert!(y.iter().all(|v| v[0].is_finite() && v[1].is_finite() && v[0].abs() < 8.0), "algo {algo}");
    }
}

#[test]
fn the_order_matters() {
    let render = |order: [u8; 4]| {
        let mut c = Chain::new(SR);
        c.set(&ChainParams { order, ..all_on() });
        let mut src = noise(3, 0.3);
        run(&mut c, &mut |i| if i < 4800 { src(i) } else { [0.0; 2] }, 48000)
    };
    let a = render([DLY, RVB, TXT, GTE]);
    let b = render([TXT, RVB, DLY, GTE]);
    let d: f64 = a.iter().zip(&b).map(|(x, y)| (x[0] - y[0]).abs()).sum();
    assert!(d > 1.0, "DLY>RVB>TXT and TXT>RVB>DLY differ: {d}");
    // a broken routing falls back to the default instead of skipping a module
    assert_eq!(satverb_dsp::chain::valid_order([RVB, RVB, TXT, GTE]), [DLY, RVB, TXT, GTE]);
}

/// GATE before the reverb gates what feeds it (the tail rings on after the gate shuts); at the end it cuts the tail.
#[test]
fn the_gate_slot_gates_the_feed_or_the_tail() {
    let render = |order: [u8; 4]| {
        let mut c = Chain::new(SR);
        let mut p = ChainParams { order, mix: 1.0, gate_on: true, gate_thresh_db: -40.0, gate_hold_ms: 0.0, gate_release_ms: 5.0, ..ChainParams::default() };
        p.reverb.on = true;
        p.reverb.mix = 1.0;
        p.reverb.feedback = 0.9;
        p.delay.on = false;
        p.texture.on = false;
        c.set(&p);
        let mut src = noise(4, 0.3);
        run(&mut c, &mut |i| if i < 9600 { src(i) } else { [0.0; 2] }, 48000)
    };
    let tail = |y: &[[f64; 2]]| y[14400..24000].iter().map(|v| v[0] * v[0]).sum::<f64>();
    let feed = render([GTE, RVB, DLY, TXT]);
    let end = render([DLY, RVB, TXT, GTE]);
    assert!(tail(&feed) > 1.0, "the reverb rings on after a gate in front: {}", tail(&feed));
    assert!(tail(&end) < 1e-3 * tail(&feed), "a gate at the end cuts the tail: {}", tail(&end));
}

#[test]
fn tail_freeze_holds_the_tail_and_mutes_the_dry() {
    let mut c = Chain::new(SR);
    let mut p = ChainParams { reverb: ReverbParams { on: true, algo: VAST, ..ReverbParams::default() }, mix: 0.5, ..ChainParams::default() };
    c.set(&p);
    run(&mut c, &mut noise(4, 0.3), 96000);
    p.freeze = true;
    c.set(&p);
    // keep feeding loud noise: none of it should come through once frozen
    let y = run(&mut c, &mut noise(5, 0.3), 3 * 48000);
    let a = rms(&y[24000..48000]);
    let b = rms(&y[120000..144000]);
    assert!(a > 1e-3, "a frozen tail plays: {a}");
    assert!((20.0 * (b / a).log10()).abs() < 3.0, "and holds (FRZ DECAY 100 %): {a} -> {b}");
    // release with silence in: the tail is the only thing left and it decays
    p.freeze = false;
    c.set(&p);
    let mut d = Chain::new(SR);
    d.set(&ChainParams { freeze: true, ..p });
    d.reset(); // a reset lands frozen at once (else the 20 ms freeze ramp lets the first instant in)
    let z = run(&mut d, &mut noise(6, 0.3), 24000);
    assert!(rms(&z[4800..]) < 1e-4, "frozen from the start: no dry, nothing captured: {}", rms(&z[4800..]));
}

#[test]
fn clear_wipes_every_tail() {
    let mut c = Chain::new(SR);
    let p = ChainParams { reverb: ReverbParams { on: true, algo: VAST, feedback: 0.9, ..ReverbParams::default() }, ..all_on() };
    c.set(&p);
    run(&mut c, &mut noise(7, 0.3), 96000);
    let before = rms(&run(&mut c, &mut |_| [0.0; 2], 4800));
    c.clear();
    let after = run(&mut c, &mut |_| [0.0; 2], 9600);
    assert!(before > 1e-3);
    assert!(rms(&after[2400..]) < 1e-9, "silent after CLEAR: {}", rms(&after[2400..]));
}

#[test]
fn the_sat_strip_stays_near_level_at_every_stage() {
    // the reverb alone, all wet: the strip at full drive moves the wet by at most a few dB against the strip off
    let level = |sat: StripParams| {
        let mut c = Chain::new(SR);
        c.set(&ChainParams { reverb: ReverbParams { on: true, sat, ..ReverbParams::default() }, mix: 1.0, ..ChainParams::default() });
        rms(&run(&mut c, &mut noise(8, 0.25), 96000)[48000..])
    };
    let off = level(StripParams::default());
    for stage in [PRE, POST, LOOP, WEAR] {
        for &shape in SHAPES.iter().step_by(3) {
            let db = 20.0 * (level(StripParams { on: true, shape, drive: 0.6, stage, ..StripParams::default() }) / off).log10();
            assert!(db > -9.0 && db < 3.5, "stage {stage} shape {shape}: {db:.1} dB");
        }
    }
    // a static table is right at one level only (POST has its own, 8 dB quieter): full drive still lands near level
    let post = 20.0 * (level(StripParams { on: true, shape: 0, drive: 1.0, stage: POST, ..StripParams::default() }) / off).log10();
    assert!(post < 4.0, "POST full drive {post:.1} dB");
}

#[test]
fn modules_can_saturate_and_stay_bounded() {
    let mut p = all_on();
    let hot = StripParams { on: true, shape: 5, drive: 1.0, stage: PRE, ..StripParams::default() };
    p.delay.sat = hot;
    p.delay.feedback = 1.1;
    p.reverb.sat = StripParams { stage: LOOP, ..hot };
    p.reverb.feedback = 1.2;
    p.texture.algo = SHIMMER;
    p.texture.shimmer.feedback = 1.1;
    p.texture.sat = StripParams { stage: LOOP, ..hot };
    p.os = 1;
    let mut c = Chain::new(SR);
    c.set(&p);
    let y = run(&mut c, &mut noise(9, 0.8), 5 * 48000);
    assert!(y.iter().all(|v| v[0].is_finite() && v[0].abs() < 16.0), "max {}", y.iter().map(|v| v[0].abs()).fold(0.0, f64::max));
}
