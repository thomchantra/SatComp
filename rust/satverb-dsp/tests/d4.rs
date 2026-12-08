//! D4: the chain (spec 19), on pass 4's members and slots (spec 21).

use satverb_dsp::blocks::Rng;
use satverb_dsp::chain::{valid_slots, Chain, ChainParams, MEMBERS, M_CLOUD, M_DLY, M_PLATE, M_SHM, M_TANK, M_VAP, M_VAST, FRZ_TAIL, NONE};
use satverb_dsp::strip::{StripParams, LOOP, POST, PRE, SHAPES, WEAR};
use satverb_dsp::reverb::{CLOUD, PLATE, TANK, VAST};
use satverb_dsp::texture::{SHIMMER, VAPORIZE};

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

/// Every member on, all wet, the default slots (DELAY | CLOUD | VAPORIZE).
fn all_on() -> ChainParams {
    let mut p = ChainParams { mix: 1.0, ..ChainParams::default() };
    p.delay.on = true;
    p.reverbs.iter_mut().for_each(|r| r.on = true);
    p.textures.iter_mut().for_each(|t| t.on = true);
    p
}

/// Every member off, all wet.
fn all_off() -> ChainParams {
    let mut p = ChainParams { mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    p
}

#[test]
fn every_module_off_passes_the_input_untouched() {
    let mut c = Chain::new(SR);
    c.set(&all_off());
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
    for t in [M_VAP, M_SHM, M_SHM + 1] {
        let p = ChainParams { slots: [M_DLY, M_VAST, t], ..all_on() };
        c.set(&p);
        let y = run(&mut c, &mut noise(2, 0.5), 96000);
        assert!(y.iter().all(|v| v[0].is_finite() && v[1].is_finite() && v[0].abs() < 8.0), "member {t}");
    }
}

#[test]
fn the_order_matters() {
    let render = |slots: [u8; 3]| {
        let mut c = Chain::new(SR);
        c.set(&ChainParams { slots, ..all_on() });
        let mut src = noise(3, 0.3);
        run(&mut c, &mut |i| if i < 4800 { src(i) } else { [0.0; 2] }, 48000)
    };
    let a = render([M_DLY, M_CLOUD, M_VAP]);
    let b = render([M_VAP, M_CLOUD, M_DLY]);
    let d: f64 = a.iter().zip(&b).map(|(x, y)| (x[0] - y[0]).abs()).sum();
    assert!(d > 1.0, "DLY>CLD>VAP and VAP>CLD>DLY differ: {d}");
}

/// A member repeated in a later slot (automation can write one) passes that slot through; out-of-range = empty.
#[test]
fn a_repeated_member_leaves_its_later_slot_empty() {
    assert_eq!(valid_slots([M_CLOUD, M_CLOUD, M_VAP]), [M_CLOUD, NONE, M_VAP]);
    assert_eq!(valid_slots([M_DLY, 200, M_DLY]), [M_DLY, NONE, NONE]);
    // the doubled chain sounds like the chain without the repeat
    let render = |slots: [u8; 3]| {
        let mut c = Chain::new(SR);
        c.set(&ChainParams { slots, ..all_on() });
        run(&mut c, &mut noise(11, 0.3), 24000)
    };
    let a = render([M_CLOUD, M_CLOUD, M_VAP]);
    let b = render([M_CLOUD, 255, M_VAP]);
    assert_eq!(a, b);
}

/// Every member plays in every slot: finite, bounded, and it changes the sound.
#[test]
fn every_member_plays_in_every_slot() {
    for m in 0..MEMBERS as u8 {
        for slot in 0..3 {
            let mut slots = [NONE; 3];
            slots[slot] = m;
            let mut c = Chain::new(SR);
            let mut p = ChainParams { slots, ..all_on() };
            p.textures[VAPORIZE as usize].mix = 1.0;
            c.set(&p);
            let mut src = noise(12, 0.3);
            let mut x = Vec::new();
            let y = run(&mut c, &mut |i| {
                let v = if i < 24000 { src(i) } else { [0.0; 2] };
                x.push(v);
                v
            }, 48000);
            assert!(y.iter().all(|v| v[0].is_finite() && v[1].is_finite() && v[0].abs() < 8.0), "member {m} in slot {slot}");
            let d: f64 = y.iter().zip(&x).map(|(a, b)| (a[0] - b[0]).abs()).sum();
            assert!(d > 1.0, "member {m} in slot {slot} does something: {d}");
        }
    }
}

/// Three reverbs at once (each its own engine), and VAPORIZE into SHIMMER: both run and differ from either alone.
#[test]
fn members_of_one_family_stack() {
    let tail = |slots: [u8; 3], f: &dyn Fn(&mut ChainParams)| {
        let mut c = Chain::new(SR);
        let mut p = ChainParams { slots, ..all_off() };
        f(&mut p);
        c.set(&p);
        let mut src = noise(13, 0.3);
        let y = run(&mut c, &mut |i| if i < 9600 { src(i) } else { [0.0; 2] }, 72000);
        y
    };
    let three = |p: &mut ChainParams| {
        for a in [TANK, PLATE, CLOUD] {
            p.reverbs[a as usize].on = true;
            p.reverbs[a as usize].mix = 0.6;
        }
    };
    let stack = tail([M_TANK, M_PLATE, M_CLOUD], &three);
    let one = tail([M_TANK, NONE, NONE], &three);
    assert!(stack.iter().all(|v| v[0].is_finite() && v[0].abs() < 8.0));
    let d: f64 = stack.iter().zip(&one).map(|(a, b)| (a[0] - b[0]).abs()).sum();
    assert!(d > 1.0, "TANK > PLATE > CLOUD is not TANK alone: {d}");
    assert!(rms(&stack[48000..]) > 1e-4, "the stack rings: {}", rms(&stack[48000..]));
    let vs = |p: &mut ChainParams| {
        p.textures[VAPORIZE as usize].on = true;
        p.textures[VAPORIZE as usize].mix = 1.0;
        p.textures[SHIMMER as usize].on = true;
    };
    let both = tail([M_VAP, M_SHM, NONE], &vs);
    let vap = tail([M_VAP, NONE, NONE], &vs);
    let d: f64 = both.iter().zip(&vap).map(|(a, b)| (a[0] - b[0]).abs()).sum();
    assert!(d > 1.0, "VAPORIZE > SHIMMER is not VAPORIZE alone: {d}");
}

/// Changing a slot's member mid-signal is click-free: the step between samples never jumps past what the signal itself does.
#[test]
fn a_slot_change_crossfades() {
    let mut c = Chain::new(SR);
    let mut p = ChainParams { slots: [M_DLY, M_VAST, NONE], ..all_off() };
    p.reverbs[VAST as usize].on = true;
    p.reverbs[PLATE as usize].on = true;
    c.set(&p);
    // a low sine: its own sample-to-sample step is small, a cut would be a large one
    let sine = |i: usize| {
        let v = 0.5 * (std::f64::consts::TAU * 110.0 * i as f64 / SR).sin();
        [v, v]
    };
    let y0 = run(&mut c, &mut |i| sine(i), 48000);
    let max_step = |y: &[[f64; 2]]| y.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f64::max);
    let before = max_step(&y0[24000..]);
    p.slots = [M_DLY, M_PLATE, NONE];
    c.set(&p);
    let y1 = run(&mut c, &mut |i| sine(i + 48000), 9600);
    let at = max_step(&y1);
    assert!(at < 2.0 * before + 0.01, "slot change step {at} vs steady {before}");
    assert_eq!(c.slots(), [M_DLY, M_PLATE, NONE]);
}

/// GATE before the reverb gates what feeds it (the tail rings on after the gate shuts); at the end it cuts the tail.
#[test]
fn the_gate_slot_gates_the_feed_or_the_tail() {
    let render = |gate_pos: u8| {
        let mut c = Chain::new(SR);
        let mut p = ChainParams { slots: [M_CLOUD, M_DLY, M_VAP], gate_pos, gate_on: true, gate_thresh_db: -40.0, gate_hold_ms: 0.0, gate_release_ms: 5.0, ..all_off() };
        let r = &mut p.reverbs[CLOUD as usize];
        (r.on, r.mix, r.feedback) = (true, 1.0, 0.9);
        c.set(&p);
        let mut src = noise(4, 0.3);
        run(&mut c, &mut |i| if i < 9600 { src(i) } else { [0.0; 2] }, 48000)
    };
    let tail = |y: &[[f64; 2]]| y[14400..24000].iter().map(|v| v[0] * v[0]).sum::<f64>();
    let feed = render(0);
    let end = render(3);
    assert!(tail(&feed) > 1.0, "the reverb rings on after a gate in front: {}", tail(&feed));
    assert!(tail(&end) < 1e-3 * tail(&feed), "a gate at the end cuts the tail: {}", tail(&end));
}

#[test]
fn tail_freeze_holds_the_tail_and_mutes_the_dry() {
    let mut c = Chain::new(SR);
    let mut p = ChainParams { slots: [M_DLY, M_VAST, M_VAP], mix: 0.5, frz_mode: FRZ_TAIL, frz_filter: 0.0, frz_decay: 1.0, ..ChainParams::default() };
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
    let mut p = ChainParams { slots: [M_DLY, M_VAST, M_VAP], ..all_on() };
    p.reverbs[VAST as usize].feedback = 0.9;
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
        let mut p = ChainParams { mix: 1.0, ..ChainParams::default() };
        p.reverbs[CLOUD as usize].sat = sat;
        c.set(&p);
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
    p.slots = [M_DLY, M_CLOUD, M_SHM];
    p.reverbs[CLOUD as usize].sat = StripParams { stage: LOOP, ..hot };
    p.reverbs[CLOUD as usize].feedback = 1.2;
    p.textures[SHIMMER as usize].shimmer.feedback = 1.1;
    p.textures[SHIMMER as usize].sat = StripParams { stage: LOOP, ..hot };
    p.os = 1;
    let mut c = Chain::new(SR);
    c.set(&p);
    let y = run(&mut c, &mut noise(9, 0.8), 5 * 48000);
    assert!(y.iter().all(|v| v[0].is_finite() && v[0].abs() < 16.0), "max {}", y.iter().map(|v| v[0].abs()).fold(0.0, f64::max));
}

/// The parameter layer's defaults are the engine's: routing, every member's ON, and each reverb's own tuned cells.
#[test]
fn the_parameter_defaults_are_the_engine_defaults() {
    let v = satverb_dsp::spec::to_dsp(&satverb_dsp::spec::Values::default());
    let d = ChainParams::default();
    assert_eq!((v.slots, v.gate_pos), (d.slots, d.gate_pos));
    for m in 0..MEMBERS as u8 {
        assert_eq!(v.member_on(m), d.member_on(m), "member {m} ON");
    }
    for (a, (x, y)) in v.reverbs.iter().zip(&d.reverbs).enumerate() {
        let close = |p: f64, q: f64| (p - q).abs() < 1e-5;
        assert_eq!(x.algo, y.algo);
        assert!(close(x.pre_ms, y.pre_ms) && close(x.size, y.size) && close(x.feedback, y.feedback), "reverb {a}");
        assert!(close(x.diffusion, y.diffusion) && close(x.mod_depth, y.mod_depth) && close(x.mix, y.mix), "reverb {a}");
    }
    for (a, (x, y)) in v.textures.iter().zip(&d.textures).enumerate() {
        assert_eq!(x.algo, y.algo);
        assert!((x.mix - y.mix).abs() < 1e-5, "texture {a} mix");
    }
}

/// MIDI reaches RESONATOR's TRACK on the gate's CH (shared, spec 23.2a), whatever the gate's NOTE filter.
#[test]
fn midi_notes_reach_the_resonator_track() {
    use satverb_dsp::chain::M_RSO;
    use satverb_dsp::resonator::TRACK_MIDI;
    use satverb_dsp::texture::RESONATOR;
    let mut c = Chain::new(SR);
    let mut p = ChainParams { slots: [M_DLY, M_CLOUD, M_RSO], gate_note: 60, gate_channel: 1, ..all_on() };
    p.textures[RESONATOR as usize].reso.track = TRACK_MIDI;
    p.textures[RESONATOR as usize].reso.tune = 48.0;
    c.set(&p);
    assert_eq!(c.reso_root(), 48.0);
    c.note(true, 52, 9);
    assert_eq!(c.reso_root(), 48.0, "another channel: ignored");
    c.note(true, 52, 1);
    assert_eq!(c.reso_root(), 52.0, "the gate's channel, a note the gate's NOTE filter drops");
}

#[test]
fn the_out_stage_filters_the_wet_and_mono_sub_centres_the_lows() {
    // nothing on in the slots: the wet is the chain's pass-through, so the OUT stage acts on the input itself
    let tone = |side: bool| move |i: usize| {
        let s = 0.5 * (std::f64::consts::TAU * 50.0 * i as f64 / SR).sin();
        [s, if side { -s } else { s }]
    };
    let level = |p: ChainParams, side: bool| {
        let mut c = Chain::new(SR);
        c.set(&p);
        let y = run(&mut c, &mut tone(side), 48000);
        rms(&y[24000..])
    };
    let base = ChainParams { mix: 1.0, ..all_off() };
    let open = level(base, true);
    assert!(open > 0.3, "pass-through: {open}");
    let sub = level(ChainParams { mono_sub: 300.0, ..base }, true);
    assert!(sub < 0.05 * open, "MONO SUB cuts a low side tone: {open} -> {sub}");
    let mid = level(ChainParams { mono_sub: 300.0, ..base }, false);
    assert!((mid / open - 1.0).abs() < 0.05, "and leaves the mid alone: {open} -> {mid}");
    let hp = level(ChainParams { out_hp: 400.0, ..base }, false);
    assert!(hp < 0.1 * open, "HPF cuts it: {hp}");
    let lp = level(ChainParams { out_lp: 1000.0, ..base }, false);
    assert!((lp / open - 1.0).abs() < 0.05, "LPF at 1 kHz leaves 50 Hz: {lp}");
}

/// Pass 8's MOD department: every mode of every member stays finite and bounded, and every mode other than the default
/// changes the sound (MOD up, DEPTH at 80 %).
#[test]
fn every_mod_mode_plays_and_differs_from_the_default() {
    use satverb_dsp::chain::{reverb_algo, texture_algo};
    use satverb_dsp::modfx::{family_modes, FAM_LOOP, FAM_RSO};
    use satverb_dsp::texture::{RAIN, RESONATOR};
    let render = |m: u8, mode: Option<u8>| -> Vec<[f64; 2]> {
        let mut p = ChainParams { slots: [m, NONE, NONE], ..all_on() };
        let fam = satverb_dsp::chain::engine(m);
        if fam == satverb_dsp::chain::ENG_DLY {
            p.delay.mod_depth = 0.6;
            if let Some(md) = mode {
                p.delay.mod_mode = md;
                p.delay.mod_macro = 0.8;
            }
        } else if fam == satverb_dsp::chain::ENG_RVB {
            let r = &mut p.reverbs[reverb_algo(m) as usize];
            r.mod_depth = 0.6;
            if let Some(md) = mode {
                r.mod_mode = md;
                r.mod_macro = 0.8;
            }
        } else {
            let t = &mut p.textures[texture_algo(m) as usize];
            t.mix = 1.0;
            t.mod_depth = 0.6;
            t.shimmer.mod_depth = 0.6;
            t.reso.mod_depth = 0.6;
            t.rain.mod_depth = 0.6;
            if let Some(md) = mode {
                t.mod_mode = md;
                t.mod_macro = 0.8;
            }
        }
        let mut c = Chain::new(SR);
        c.set(&p);
        let mut src = noise(31, 0.3);
        run(&mut c, &mut |i| if i < 24000 || (i / 6000) % 4 == 0 { src(i) } else { [0.0; 2] }, 72000)
    };
    for m in 0..MEMBERS as u8 {
        let fam = satverb_dsp::chain::engine(m);
        let menu = if fam == satverb_dsp::chain::ENG_TXT {
            match texture_algo(m) {
                RESONATOR => FAM_RSO,
                satverb_dsp::texture::SHIMMER => FAM_LOOP,
                _ => satverb_dsp::modfx::FAM_TXT,
            }
        } else {
            FAM_LOOP
        };
        let base = render(m, None);
        for &md in family_modes(menu) {
            let y = render(m, Some(md));
            assert!(y.iter().all(|v| v[0].is_finite() && v[1].is_finite() && v[0].abs() < 8.0), "member {m} mode {md}");
            let d: f64 = y.iter().zip(&base).map(|(a, b)| (a[0] - b[0]).abs()).sum();
            // the default mode at DEPTH 80 may sit near the default; RAIN's VIBRATO is its own gust (DEPTH-free)
            let default = family_modes(menu)[0] == md;
            if !default && !(texture_algo(m) == RAIN && fam == satverb_dsp::chain::ENG_TXT && md == satverb_dsp::modfx::VIBRATO) {
                assert!(d > 1.0, "member {m} mode {md} changes the sound: {d}");
            }
        }
    }
}
