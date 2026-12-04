//! Engine-level checks for every algo.

use satverb_dsp::blocks::Rng;
use satverb_dsp::{algo_label, Engine, VerbParams, ALGOS, ECHO, PING};

const SR: f64 = 48000.0;

fn run(p: &VerbParams, secs: f64, input: impl Fn(usize) -> f64) -> Vec<[f64; 2]> {
    let mut e = Engine::new(SR);
    e.set(p);
    (0..(secs * SR) as usize).map(|i| e.tick([input(i), input(i) * 0.9])).collect()
}

fn wet(algo: usize) -> VerbParams {
    VerbParams { algo, c: ALGOS[algo].defaults, mix: 1.0, ..VerbParams::default() }
}

fn rms(y: &[[f64; 2]]) -> f64 {
    (y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f64>() / (2 * y.len()).max(1) as f64).sqrt()
}

fn burst(i: usize) -> f64 {
    if i < 4800 {
        let mut r = Rng::new(i as u64 + 1);
        r.next() * 0.5
    } else {
        0.0
    }
}

#[test]
fn every_algo_stays_finite_and_bounded_at_full_feedback() {
    for a in 0..ALGOS.len() {
        let p = VerbParams { feedback: 1.2, ..wet(a) };
        let y = run(&p, 4.0, burst);
        let peak = y.iter().flat_map(|v| v.iter()).fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(peak.is_finite() && peak < 12.0, "{}: peak {peak}", algo_label(a));
    }
}

#[test]
fn every_algo_makes_sound_and_dies_away_at_half_feedback() {
    for a in 0..ALGOS.len() {
        let p = VerbParams { feedback: 0.5, ..wet(a) };
        let y = run(&p, 6.0, burst);
        let early = rms(&y[..(0.8 * SR) as usize]);
        let late = rms(&y[(5.5 * SR) as usize..]);
        assert!(early > 1e-3, "{}: silent ({early})", algo_label(a));
        assert!(late < early * 1e-3, "{}: still ringing ({early} -> {late})", algo_label(a));
    }
}

#[test]
fn freeze_holds_the_tail() {
    for a in 0..ALGOS.len() {
        let mut e = Engine::new(SR);
        let mut p = VerbParams { feedback: 0.6, ..wet(a) };
        e.set(&p);
        let mut y = Vec::new();
        for i in 0..(4.0 * SR) as usize {
            if i == (0.3 * SR) as usize {
                p.freeze = true;
                e.set(&p);
            }
            let x = if i < (0.3 * SR) as usize { burst(i % 4800) } else { 0.0 };
            y.push(e.tick([x, x]));
        }
        let a1 = rms(&y[(1.0 * SR) as usize..(1.5 * SR) as usize]);
        let a2 = rms(&y[(3.5 * SR) as usize..]);
        assert!(a1 > 1e-3 && a2 > a1 * 0.35 && a2 < a1 * 3.0, "{}: {a1} -> {a2}", algo_label(a));
    }
}

#[test]
fn echo_repeats_at_pre_delay_plus_time_and_ping_alternates() {
    let p = VerbParams { time_ms: 250.0, pre_ms: 0.0, diffusion: 0.0, wobble: 0.0, damp: 0.0, ..wet(ECHO) };
    let y = run(&p, 0.6, |i| if i == 0 { 1.0 } else { 0.0 });
    let pk = (1..y.len()).max_by(|&i, &j| y[i][0].abs().total_cmp(&y[j][0].abs())).unwrap();
    assert!((pk as f64 - 0.25 * SR).abs() < 4.0, "first repeat at {pk}");
    let p = VerbParams { algo: PING, c: ALGOS[PING].defaults, ..p };
    let y = run(&p, 0.6, |i| if i == 0 { 1.0 } else { 0.0 });
    let at = |t: f64, c: usize| y[((t * SR) as usize).saturating_sub(40)..(t * SR) as usize + 40].iter().map(|v| v[c].abs()).fold(0.0, f64::max);
    assert!(at(0.25, 0) > 10.0 * at(0.25, 1), "first ping left: {} {}", at(0.25, 0), at(0.25, 1));
    assert!(at(0.5, 1) > 10.0 * at(0.5, 0), "second ping right: {} {}", at(0.5, 0), at(0.5, 1));
}

#[test]
fn mix_zero_is_the_dry_signal() {
    let p = VerbParams { mix: 0.0, ..VerbParams::default() };
    let mut e = Engine::new(SR);
    e.set(&p);
    for i in 0..10000 {
        let x = burst(i);
        let y = e.tick([x, -x]);
        assert!((y[0] - x).abs() < 1e-12 && (y[1] + x).abs() < 1e-12);
    }
}

#[test]
fn switching_algo_fades_and_stays_clean() {
    let mut e = Engine::new(SR);
    let mut p = wet(ALGOS.len() - 1);
    e.set(&p);
    let mut peak = 0.0f64;
    for i in 0..(6.0 * SR) as usize {
        if i % 24000 == 0 {
            p = wet((i / 24000) % ALGOS.len());
            e.set(&p);
        }
        let y = e.tick([burst(i % 12000), burst(i % 12000)]);
        peak = peak.max(y[0].abs()).max(y[1].abs());
    }
    assert!(peak.is_finite() && peak < 8.0, "{peak}");
}
