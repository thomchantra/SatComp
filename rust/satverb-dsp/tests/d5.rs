//! D5: pass 5 (spec 22): the six new members, IN GAIN, MUTE, SOLO, RESONATOR DAMP / GLIDE.

use satverb_dsp::blocks::Rng;
use satverb_dsp::chain::{family, Chain, ChainParams, FAMILY_MEMBERS, FAM_DLY, FAM_RVB, FAM_TXT, MEMBERS, M_BOUNCE, M_CHAMBER, M_CLOUD, M_DLY, M_DROP, M_GDLY, M_RAIN, M_TILE, M_VAP};
use satverb_dsp::texture::{BOUNCE, GRAIN_DELAY, RAIN, RESONATOR, WATERDROP};

const SR: f64 = 48000.0;

fn run(c: &mut Chain, x: &mut dyn FnMut(usize) -> [f64; 2], n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            if i % 512 == 0 {
                c.begin_block(512);
            }
            c.tick(x(i))
        })
        .collect()
}

fn rms(y: &[[f64; 2]]) -> f64 {
    (y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f64>() / (2 * y.len().max(1)) as f64).sqrt()
}

fn burst(seed: u64, amp: f64, len: usize) -> impl FnMut(usize) -> [f64; 2] {
    let mut r = Rng::new(seed);
    move |i| {
        let v = if i < len { r.next() * amp } else { 0.0 };
        [v, v]
    }
}

fn all_on() -> ChainParams {
    let mut p = ChainParams { mix: 1.0, ..ChainParams::default() };
    p.delay.on = true;
    p.reverbs.iter_mut().for_each(|r| r.on = true);
    p.textures.iter_mut().for_each(|t| t.on = true);
    p
}

#[test]
fn every_member_is_in_exactly_one_family_list() {
    let mut seen = [0; MEMBERS];
    for (f, list) in FAMILY_MEMBERS.iter().enumerate() {
        for &m in list.iter() {
            seen[m as usize] += 1;
            assert_eq!(family(m) as usize, f, "member {m}");
        }
    }
    assert!(seen.iter().all(|&n| n == 1), "{seen:?}");
    assert_eq!([family(M_BOUNCE), family(M_GDLY), family(M_CHAMBER), family(M_TILE), family(M_RAIN), family(M_DROP)], [FAM_DLY, FAM_DLY, FAM_RVB, FAM_RVB, FAM_TXT, FAM_TXT]);
}

#[test]
fn the_new_members_run_in_every_slot_bounded_and_audible() {
    for m in [M_CHAMBER, M_TILE, M_BOUNCE, M_GDLY, M_RAIN, M_DROP] {
        for k in 0..3 {
            let mut slots = [M_DLY, M_CLOUD, M_VAP];
            slots[k] = m;
            let mut c = Chain::new(SR);
            c.set(&ChainParams { slots, ..all_on() });
            // clicks (WATERDROP needs attacks) over a short noise bed
            let mut src = burst(3, 0.3, 24000);
            let y = run(&mut c, &mut |i| if i % 6000 < 30 { [0.8; 2] } else { src(i) }, 72000);
            assert!(y.iter().all(|v| v[0].is_finite() && v[0].abs() < 16.0), "member {m} slot {k}");
            assert!(rms(&y[24000..]) > 1e-4, "member {m} slot {k}: a tail");
        }
    }
}

#[test]
fn each_new_member_alone_changes_the_signal() {
    for m in [M_CHAMBER, M_TILE, M_BOUNCE, M_GDLY, M_RAIN, M_DROP] {
        let mut p = all_on();
        p.delay.on = false;
        p.reverbs.iter_mut().for_each(|r| r.on = false);
        p.textures.iter_mut().for_each(|t| t.on = false);
        let dry = p;
        p.slots = [m, M_CLOUD, M_VAP];
        match m {
            M_CHAMBER | M_TILE => p.reverbs[satverb_dsp::chain::reverb_algo(m) as usize].on = true,
            _ => p.textures[satverb_dsp::chain::texture_algo(m) as usize].on = true,
        }
        let mk = |q: &ChainParams| {
            let mut c = Chain::new(SR);
            c.set(q);
            run(&mut c, &mut |i| if i % 4800 < 24 { [0.7; 2] } else { [0.0; 2] }, 48000)
        };
        let (a, b) = (mk(&ChainParams { slots: p.slots, ..dry }), mk(&p));
        let d: f64 = a.iter().zip(&b).map(|(x, y)| (x[0] - y[0]).abs()).sum();
        assert!(d > 1.0, "member {m}: {d}");
    }
}

#[test]
fn mute_cuts_the_input_but_the_tail_rings_on() {
    let p = ChainParams { slots: [M_DLY, M_CLOUD, M_VAP], ..all_on() };
    let mut c = Chain::new(SR);
    c.set(&p);
    let mut src = burst(5, 0.4, 48000);
    let _ = run(&mut c, &mut src, 24000);
    c.set(&ChainParams { mute: true, ..p });
    let y = run(&mut c, &mut |i| src(24000 + i), 24000);
    // the tail still rings right after the mute
    assert!(rms(&y[1000..6000]) > 1e-3, "tail {}", rms(&y[1000..6000]));
    // and a dry-only setting goes silent: nothing of the input passes
    let mut d = ChainParams { mix: 0.0, ..p };
    let mut c = Chain::new(SR);
    c.set(&d);
    d.mute = true;
    c.set(&d);
    let y = run(&mut c, &mut burst(6, 0.5, 48000), 9600);
    assert!(rms(&y[2400..]) < 1e-9, "dry muted: {}", rms(&y[2400..]));
}

#[test]
fn in_gain_scales_the_input() {
    let p = ChainParams { mix: 0.0, ..ChainParams::default() };
    let mut a = Chain::new(SR);
    a.set(&p);
    let mut b = Chain::new(SR);
    b.set(&ChainParams { in_db: -6.0, ..p });
    let x = |i: usize| [((i as f64) * 0.01).sin() * 0.5; 2];
    let (ya, yb) = (run(&mut a, &mut |i| x(i), 4800), run(&mut b, &mut |i| x(i), 4800));
    let r = rms(&yb[1000..]) / rms(&ya[1000..]);
    assert!((r - 10f64.powf(-6.0 / 20.0)).abs() < 1e-6, "{r}");
}

#[test]
fn solo_runs_only_the_soloed_slots_and_the_gate_still_acts() {
    let mut p = ChainParams { slots: [M_DLY, M_CLOUD, M_VAP], gate_pos: 3, ..all_on() };
    p.textures[0].on = false;
    let solo_reverb = ChainParams { solo: 0b010, ..p };
    // reference: the delay off by hand = the reverb alone
    let mut by_hand = p;
    by_hand.delay.on = false;
    let mk = |q: &ChainParams| {
        let mut c = Chain::new(SR);
        c.set(q);
        run(&mut c, &mut burst(7, 0.4, 4800), 48000)
    };
    let (a, b) = (mk(&solo_reverb), mk(&by_hand));
    let d: f64 = a[2000..].iter().zip(&b[2000..]).map(|(x, y)| (x[0] - y[0]).abs()).sum();
    assert!(d < 1e-6, "SOLO = the others off: {d}");
    // gate after the chain, closed by a high threshold: the soloed reverb is gated too
    let gated = ChainParams { gate_on: true, gate_thresh_db: 0.0, gate_range_db: -90.0, ..solo_reverb };
    let y = mk(&gated);
    assert!(rms(&y[24000..]) < 1e-6, "gate acts on a solo: {}", rms(&y[24000..]));
}

#[test]
fn the_parameter_defaults_match_the_new_engines() {
    let v = satverb_dsp::spec::to_dsp(&satverb_dsp::spec::Values::default());
    let d = ChainParams::default();
    let c = |a: f64, b: f64, what: &str| assert!((a - b).abs() < 1e-4, "{what}: {a} vs {b}");
    let (vr, dr) = (v.textures[RAIN as usize].rain, d.textures[RAIN as usize].rain);
    assert_eq!((vr.mode, vr.color), (dr.mode, dr.color));
    for (a, b, w) in [(vr.level_db, dr.level_db, "rain level"), (vr.response, dr.response, "rain resp"), (vr.crackle, dr.crackle, "crackle"), (vr.density, dr.density, "density"), (vr.band.freq, dr.band.freq, "rain freq"), (vr.band.bw, dr.band.bw, "rain bw")] {
        c(a, b, w);
    }
    let (vd, dd) = (v.textures[WATERDROP as usize].drops, d.textures[WATERDROP as usize].drops);
    assert_eq!(vd.count, dd.count);
    for (a, b, w) in [(vd.sens_db, dd.sens_db, "sens"), (vd.size, dd.size, "size"), (vd.decay, dd.decay, "decay"), (vd.spread, dd.spread, "spread"), (vd.cave, dd.cave, "cave")] {
        c(a, b, w);
    }
    let (vb, db) = (v.textures[BOUNCE as usize].bounce, d.textures[BOUNCE as usize].bounce);
    assert_eq!((vb.sync, vb.hits, vb.div), (db.sync, db.hits, db.div));
    for (a, b, w) in [(vb.drop_ms, db.drop_ms, "drop"), (vb.elastic, db.elastic, "elastic"), (vb.stiff, db.stiff, "stiff"), (vb.band.freq, db.band.freq, "bnc freq")] {
        c(a, b, w);
    }
    let (vg, dg) = (v.textures[GRAIN_DELAY as usize].gdly, d.textures[GRAIN_DELAY as usize].gdly);
    assert_eq!((vg.sync, vg.div, vg.stack, vg.ratio), (dg.sync, dg.div, dg.stack, dg.ratio));
    for (a, b, w) in [(vg.time_ms, dg.time_ms, "time"), (vg.size, dg.size, "size"), (vg.density, dg.density, "dens"), (vg.feedback, dg.feedback, "fb"), (vg.band.bw, dg.band.bw, "gdl bw")] {
        c(a, b, w);
    }
    let (vo, dres) = (v.textures[RESONATOR as usize].reso, d.textures[RESONATOR as usize].reso);
    c(vo.damp, dres.damp, "damp");
    c(vo.glide_ms, dres.glide_ms, "glide");
    for a in 6..8 {
        let (x, y) = (v.reverbs[a], d.reverbs[a]);
        for (p, q, w) in [(x.pre_ms, y.pre_ms, "pre"), (x.size, y.size, "size"), (x.feedback, y.feedback, "fb"), (x.diffusion, y.diffusion, "diff"), (x.band.freq, y.band.freq, "freq"), (x.band.bw, y.band.bw, "bw"), (x.early, y.early, "early"), (x.flutter, y.flutter, "flutter")] {
            c(p, q, w);
        }
    }
    assert_eq!((v.in_db, v.mute), (0.0, false));
}

#[test]
fn resonator_damp_shortens_the_highs_and_glide_zero_jumps() {
    use satverb_dsp::resonator::{ResoParams, Resonator, TRACK_MIDI};
    let mut r = Resonator::new(SR);
    let p = ResoParams { tune: 72.0, inharm: 1.0, decay: 0.8, ..ResoParams::default() };
    let ring = |r: &mut Resonator, p: &ResoParams| {
        r.set(p);
        r.clear();
        let y: Vec<f64> = (0..48000).map(|i| r.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] })[0]).collect();
        y[24000..].iter().map(|v| v * v).sum::<f64>()
    };
    let (open, damped) = (ring(&mut r, &p), ring(&mut r, &ResoParams { damp: 1.0, ..p }));
    assert!(damped < open * 0.5, "{damped} vs {open}");
    r.set(&ResoParams { track: TRACK_MIDI, glide_ms: 0.0, ..p });
    r.note(true, 60);
    r.note(true, 64);
    for _ in 0..40 {
        r.tick([0.0; 2]);
    }
    assert!((r.root() - (64.0 + 24.0)).abs() < 1e-6, "{}", r.root());
}

/// SOURCE ARP (spec 23.2a): a square at the rate, open for DUTY of each period, RANGE as the closed floor; SYNC follows
/// the host's beat; SMOOTH tapers the edges.
#[test]
fn arp_gates_the_wet_with_a_square() {
    use satverb_dsp::chain::{arp_shape, Chain, ChainParams, SRC_ARP};
    let sr = 48000.0;
    let mut c = Chain::new(sr);
    // FREE 10 Hz, 20 % open, fully wet, a steady input through slot 1 = DELAY switched off (a pass-through)
    let mut p = ChainParams { gate_on: true, gate_src: SRC_ARP, gate_arp_sync: false, gate_arp_hz: 10.0, gate_duty: 0.2, mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    c.set(&p);
    let y: Vec<f64> = (0..48000).map(|_| c.tick([0.5, 0.5])[0]).collect();
    let open = y[24000..].iter().filter(|v| v.abs() > 0.25).count() as f64 / 24000.0;
    assert!((open - 0.2).abs() < 0.02, "open share {open}");
    // 80 % open
    c.set(&ChainParams { gate_duty: 0.8, ..p });
    let y: Vec<f64> = (0..48000).map(|_| c.tick([0.5, 0.5])[0]).collect();
    let open = y[24000..].iter().filter(|v| v.abs() > 0.25).count() as f64 / 24000.0;
    assert!((open - 0.8).abs() < 0.02, "open share {open}");
    // SYNC at 120 BPM, 1/4: the phase follows the transport (beat 2.2 = 20 % into a quarter = open, 2.6 = 60 % = closed at 50 % duty)
    c.set_tempo(120.0);
    c.set(&ChainParams { gate_arp_sync: true, gate_arp_div: 9, gate_duty: 0.5, ..p });
    c.set_transport(true, Some(2.2));
    let a = c.tick([0.5, 0.5])[0];
    c.set_transport(true, Some(2.6));
    let b = c.tick([0.5, 0.5])[0];
    assert!(a.abs() > 0.4 && b.abs() < 1e-3, "{a} {b}");
    // the edges: hard square = 0.5 ms ramps; SMOOTH 1 = raised cosine across half the open window
    assert_eq!(arp_shape(0.1, 0.5, 0.01), 1.0);
    assert_eq!(arp_shape(0.6, 0.5, 0.01), 0.0);
    assert!((arp_shape(0.0625, 0.5, 0.125) - 0.5).abs() < 1e-9);
}

/// The gate's key filters shape what the detector hears (DRY): a low tone under an HP at 2 kHz never opens it.
#[test]
fn the_gate_key_filter_applies_to_the_dry_key() {
    use satverb_dsp::chain::{Chain, ChainParams};
    let sr = 48000.0;
    let mut p = ChainParams { gate_on: true, gate_thresh_db: -20.0, mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    let run = |p: &ChainParams| {
        let mut c = Chain::new(sr);
        c.set(p);
        (0..24000).map(|i| c.tick([(std::f64::consts::TAU * 80.0 * i as f64 / sr).sin() * 0.5; 2])[0].abs()).fold(0.0, f64::max)
    };
    assert!(run(&p) > 0.4, "open without the filter");
    assert!(run(&ChainParams { gate_sc_hp: 2000.0, ..p }) < 1e-3, "closed: the HP takes the tone out of the key");
}

/// GATE page pass 7: the stage's MIX blends the gated signal with what went in, GAIN trims it after, CUE swaps in the key
/// (after its filters); the defaults leave the gate as it was.
#[test]
fn the_gate_stage_has_mix_gain_and_cue() {
    use satverb_dsp::chain::{Chain, ChainParams, SRC_ARP};
    let sr = 48000.0;
    // ARP at a closed floor (RANGE -inf, 0 % duty is not allowed: 5 %) so the gate is mostly shut; compare the level
    let mut base = ChainParams { gate_on: true, gate_src: SRC_ARP, gate_arp_sync: false, gate_arp_hz: 10.0, gate_duty: 0.05, mix: 1.0, ..ChainParams::default() };
    base.delay.on = false;
    base.reverbs.iter_mut().for_each(|r| r.on = false);
    base.textures.iter_mut().for_each(|t| t.on = false);
    let level = |p: &ChainParams| {
        let mut c = Chain::new(sr);
        c.set(p);
        let y: Vec<f64> = (0..48000).map(|_| c.tick([0.5, 0.5])[0]).collect();
        y[24000..].iter().map(|v| v * v).sum::<f64>() / 24000.0
    };
    let gated = level(&base);
    assert!(gated < 0.25 * 0.2, "mostly shut: {gated}");
    // MIX 0: the signal going in, whole
    let dry = level(&ChainParams { gate_mix: 0.0, ..base });
    assert!((dry - 0.25).abs() < 1e-3, "{dry}");
    // MIX 0.5 sits between
    let half = level(&ChainParams { gate_mix: 0.5, ..base });
    assert!(half > gated && half < dry, "{gated} {half} {dry}");
    // GAIN +6.02 dB = x2 in amplitude
    let g = level(&ChainParams { gate_gain_db: 6.0206, ..base });
    assert!((g / gated - 4.0).abs() < 0.05, "{}", g / gated);
}

/// CUE (DRY key): the stage outputs the filtered key, so an HP at 2 kHz leaves a low tone nearly silent.
#[test]
fn cue_plays_the_key_after_its_filters() {
    use satverb_dsp::chain::{Chain, ChainParams};
    let sr = 48000.0;
    let mut p = ChainParams { gate_on: true, gate_thresh_db: -20.0, mix: 1.0, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    let tone = |i: usize| 0.5 * (2.0 * std::f64::consts::PI * 100.0 * i as f64 / sr).sin();
    let level = |p: &ChainParams| {
        let mut c = Chain::new(sr);
        c.set(p);
        let y: Vec<f64> = (0..48000).map(|i| c.tick([tone(i), tone(i)])[0]).collect();
        (y[24000..].iter().map(|v| v * v).sum::<f64>() / 24000.0).sqrt()
    };
    let open_cue = level(&ChainParams { gate_cue: true, gate_thresh_db: -80.0, ..p });
    assert!(open_cue > 0.3, "unfiltered key = the tone: {open_cue}");
    let filtered = level(&ChainParams { gate_cue: true, gate_sc_hp: 2000.0, gate_thresh_db: -80.0, ..p });
    assert!(filtered < 0.01, "HP 2 kHz removes it: {filtered}");
}

/// ENVELOPE operation: a MIDI note triggers the drawn curve over LENGTH (ONE-SHOT), DUTY warps its time, CYCLE runs it on the
/// RATE clock whatever the key does.
#[test]
fn the_gate_stage_plays_a_drawn_envelope() {
    use satcomp_dsp::shapers::Curve;
    use satverb_dsp::chain::{Chain, ChainParams, ENV_CYCLE, ENV_ONESHOT, OP_ENV, SRC_MIDI};
    let sr = 48000.0;
    let ramp_down = Curve::from_points_bends(&[(-1.0, 1.0), (1.0, -1.0)], &[], true);
    let mut p = ChainParams { gate_on: true, gate_op: OP_ENV, gate_src: SRC_MIDI, env_mode: ENV_ONESHOT, env_len_ms: 100.0, env_curve: ramp_down, mix: 1.0, gate_arp_sync: false, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    let run = |p: &ChainParams, n: usize| {
        let mut c = Chain::new(sr);
        c.set(p);
        c.note(true, 60, 1);
        (0..n).map(|_| c.tick([0.5, 0.5])[0]).collect::<Vec<f64>>()
    };
    let y = run(&p, 6000);
    // a down ramp over 100 ms: half way at 50 ms, empty at the end
    assert!(y[10] > 0.3, "{}", y[10]);
    assert!((y[2400] - 0.25).abs() < 0.03, "{}", y[2400]);
    assert!(y[5500].abs() < 0.01, "{}", y[5500]);
    // DUTY 80 % warps its time (pos^2.3): the ramp holds high longer, at 50 ms it still reads well above half
    let w = run(&ChainParams { gate_duty: 0.8, ..p }, 3000);
    assert!(w[2400] > y[2400] + 0.05, "{} {}", w[2400], y[2400]);
    // CYCLE at 10 Hz on the clock: the output swings between high and low with no note at all
    p.env_mode = ENV_CYCLE;
    p.gate_arp_hz = 10.0;
    let mut c = Chain::new(sr);
    c.set(&p);
    let z: Vec<f64> = (0..24000).map(|_| c.tick([0.5, 0.5])[0]).collect();
    let (hi, lo) = (z[4800..].iter().cloned().fold(0.0, f64::max), z[4800..].iter().cloned().fold(1.0, f64::min));
    assert!(hi > 0.4 && lo < 0.05, "{hi} {lo}");
}

/// ARP RETRIG: a MIDI note restarts the cycle; without it the square keeps its own phase.
#[test]
fn arp_retrig_restarts_the_cycle_on_a_note() {
    use satverb_dsp::chain::{Chain, ChainParams, SRC_ARP};
    let sr = 48000.0;
    // FREE 1 Hz, 20 % open: open for the first 200 ms of each second
    let mut p = ChainParams { gate_on: true, gate_src: SRC_ARP, gate_arp_sync: false, gate_arp_hz: 1.0, gate_duty: 0.2, mix: 1.0, gate_arp_retrig: true, ..ChainParams::default() };
    p.delay.on = false;
    p.reverbs.iter_mut().for_each(|r| r.on = false);
    p.textures.iter_mut().for_each(|t| t.on = false);
    let mut c = Chain::new(sr);
    c.set(&p);
    // 0.5 s in, the cycle is closed; a note puts the open window at once
    let _: Vec<f64> = (0..24000).map(|_| c.tick([0.5, 0.5])[0]).collect();
    let before = c.tick([0.5, 0.5])[0];
    c.note(true, 60, 1);
    let after: Vec<f64> = (0..2400).map(|_| c.tick([0.5, 0.5])[0]).collect();
    assert!(before.abs() < 0.01 && after[2000] > 0.4, "{before} {}", after[2000]);
    // RETRIG off: the note does nothing to it
    c.set(&ChainParams { gate_arp_retrig: false, ..p });
    let mut c2 = Chain::new(sr);
    c2.set(&ChainParams { gate_arp_retrig: false, ..p });
    let _: Vec<f64> = (0..24000).map(|_| c2.tick([0.5, 0.5])[0]).collect();
    c2.note(true, 60, 1);
    let y = c2.tick([0.5, 0.5])[0];
    assert!(y.abs() < 0.01, "{y}");
}
