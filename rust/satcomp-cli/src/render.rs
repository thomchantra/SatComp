//! The offline render: the chain runs block by block like a host (full blocks from sample 0, the input zero-padded past its
//! end), every unit in place on the same buffer, and the chain's latency (the sum of each unit's) is trimmed off the front.

use crate::fx::{Meters, Transport, Unit};

pub struct Job<'a> {
    pub units: &'a mut [Box<dyn Unit>],
    /// per unit: an external key (two channels), if one was given
    pub keys: Vec<Option<[Vec<f32>; 2]>>,
    pub sr: u32,
    pub block: usize,
    /// what is rendered past the input
    pub tail: Tail,
    pub tempo: f64,
    /// where the input starts in the source (a time selection): the transport counts from there
    pub pos0: usize,
}

/// The tail rendered past the input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tail {
    /// exactly this many samples
    Fixed(usize),
    /// until the output stays below `QUIET_DB` for `QUIET_HOLD_S`, at most this many samples; the quiet run is cut off
    Auto(usize),
}

/// `--tail auto` ends where the output last rose above this (dBFS): under a 16-bit file's last bit, inaudible in any.
pub const QUIET_DB: f64 = -120.0;
/// ... once it has stayed below it this long (seconds): longer than the gap between two echoes of the slowest delay (2 s).
pub const QUIET_HOLD_S: f64 = 3.0;

pub struct Rendered {
    pub out: [Vec<f32>; 2],
    pub latency: u32,
    /// samples rendered past the input
    pub tail: usize,
    /// `Tail::Auto`: the output decayed below `QUIET_DB` before the cap (false = cut at the cap)
    pub decayed: bool,
    /// per unit: its meter peaks over the render (gain reduction, dB)
    pub meters: Vec<Meters>,
}

/// Fade the last `len` samples of `out` to silence (a raised-cosine half: smooth at both ends). A fade longer than the
/// output keeps its curve: the output is its last part.
pub fn fade_out(out: &mut [Vec<f32>; 2], len: usize) {
    let n = out[0].len();
    for k in 0..len.min(n) {
        // k = 0 is the last sample (gain 0), k = len - 1 the first faded one (gain just under 1)
        let g = (0.5 - 0.5 * (std::f64::consts::PI * k as f64 / len as f64).cos()) as f32;
        for c in out.iter_mut() {
            c[n - 1 - k] *= g;
        }
    }
}

/// Render stereo `input` through the chain. Fails on non-finite output (the file is then not written).
pub fn render(job: &mut Job, input: [&[f32]; 2]) -> Result<Rendered, String> {
    let sr = job.sr as f64;
    for u in job.units.iter_mut() {
        u.start(sr);
    }
    let latency: u32 = job.units.iter().map(|u| u.latency()).sum();
    let n = input[0].len();
    let lat = latency as usize;
    // Auto: render to the cap unless the quiet run ends it first; `loud` = one past the last loud output sample (trimmed)
    let (mut want, auto) = match job.tail {
        Tail::Fixed(t) => (n + t, false),
        Tail::Auto(max) => (n + max, true),
    };
    let quiet = 10f64.powf(QUIET_DB / 20.0) as f32;
    let hold = (QUIET_HOLD_S * sr).round() as usize;
    let mut loud = n;
    let mut decayed = false;
    let mut total = want + lat;
    let b = job.block;
    let (mut l, mut r) = (vec![0.0f32; b], vec![0.0f32; b]);
    let silent = vec![0.0f32; b];
    let mut key = [vec![0.0f32; b], vec![0.0f32; b]];
    let mut out = [Vec::with_capacity(total + b), Vec::with_capacity(total + b)];
    let mut pos = 0usize;
    let mut meters = vec![Meters::default(); job.units.len()];
    while pos < total {
        for i in 0..b {
            l[i] = input[0].get(pos + i).copied().unwrap_or(0.0);
            r[i] = input[1].get(pos + i).copied().unwrap_or(0.0);
        }
        let t = Transport {
            tempo: job.tempo,
            beats: (job.pos0 + pos) as f64 / sr * job.tempo / 60.0,
        };
        for ((u, k), m) in job.units.iter_mut().zip(&job.keys).zip(meters.iter_mut()) {
            let sc = if !u.has_sidechain() {
                None
            } else if let Some(kc) = k {
                for c in 0..2 {
                    for i in 0..b {
                        key[c][i] = kc[c].get(pos + i).copied().unwrap_or(0.0);
                    }
                }
                Some((&key[0][..], &key[1][..]))
            } else {
                // a host feeds an unrouted sidechain port with silence: so does the CLI (parity)
                Some((&silent[..], &silent[..]))
            };
            u.process(&mut l, &mut r, sc, t);
            u.take_meters(m);
        }
        out[0].extend_from_slice(&l);
        out[1].extend_from_slice(&r);
        pos += b;
        if auto {
            for i in (pos - b).max(lat + n)..pos {
                if l[i + b - pos].abs() > quiet || r[i + b - pos].abs() > quiet {
                    loud = i - lat + 1;
                }
            }
            if pos >= lat + loud + hold && pos < total {
                decayed = true;
                want = loud;
                total = pos;
            }
        }
    }
    if auto && !decayed && (pos >= lat + loud + hold || loud == n) {
        // at the cap: quiet for the whole hold, or nothing past the input was ever loud (a unit with no tail)
        decayed = true;
        want = loud;
    }
    let out = [
        out[0][lat..lat + want].to_vec(),
        out[1][lat..lat + want].to_vec(),
    ];
    if out.iter().any(|c| c.iter().any(|v| !v.is_finite())) {
        return Err(
            "the render produced non-finite samples (NaN or infinity); nothing was written".into(),
        );
    }
    Ok(Rendered { out, latency, tail: want - n, decayed, meters })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx;

    fn chain(names: &[&str]) -> Vec<Box<dyn Unit>> {
        names.iter().map(|n| fx::make(n).unwrap()).collect()
    }

    fn input() -> [Vec<f32>; 2] {
        let l: Vec<f32> = (0..9000)
            .map(|i| 0.5 * ((i as f32) * 0.03).sin() * if i % 2000 < 40 { 1.6 } else { 1.0 })
            .collect();
        let r: Vec<f32> = l.iter().map(|v| v * 0.8).collect();
        [l, r]
    }

    /// the engines need the binary's work-thread stack, not a test thread's 2 MB
    fn big<F: FnOnce() + Send + 'static>(f: F) {
        std::thread::Builder::new()
            .stack_size(crate::STACK)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn a_chain_renders_the_input_length_deterministically_with_its_latency_trimmed() {
        big(|| {
            let x = input();
            let run = |names: &[&str], tail: usize| {
                let mut u = chain(names);
                let keys = vec![None; u.len()];
                let mut j = Job {
                    units: &mut u,
                    keys,
                    sr: 48000,
                    block: 512,
                    tail: Tail::Fixed(tail),
                    tempo: 120.0,
                pos0: 0,
                };
                render(&mut j, [&x[0], &x[1]]).unwrap()
            };
            let a = run(&["sateq", "satcomp", "satlim"], 0);
            let b = run(&["sateq", "satcomp", "satlim"], 0);
            assert_eq!(a.out, b.out, "deterministic");
            assert_eq!(a.out[0].len(), x[0].len());
            assert!(
                a.latency > 0,
                "SatComp's lookahead and SatLim's limiter report latency"
            );
            assert_eq!(
                run(&["satlim"], 480).out[0].len(),
                x[0].len() + 480,
                "the tail is rendered past the input"
            );
            // SatEQ at its defaults passes audio through untouched: the trimmed output lines up with the input sample for sample
            let eq = run(&["sateq"], 0);
            assert_eq!(eq.latency, 0);
            assert_eq!(eq.out[0], x[0]);
        });
    }

    #[test]
    fn a_key_reaches_the_compressor_and_no_key_is_a_silent_one() {
        big(|| {
            let x = input();
            let render_with = |key: Option<[Vec<f32>; 2]>| {
                let mut u = chain(&["satcomp"]);
                let s = *fx::find(&*u[0], "sc_on").unwrap();
                u[0].set(s.slot, 1.0);
                let t = *fx::find(&*u[0], "thresh").unwrap();
                u[0].set(t.slot, -30.0);
                let mut j = Job {
                    units: &mut u,
                    keys: vec![key],
                    sr: 48000,
                    block: 512,
                    tail: Tail::Fixed(0),
                    tempo: 120.0,
                pos0: 0,
                };
                render(&mut j, [&x[0], &x[1]]).unwrap().out
            };
            let silent_key = render_with(None);
            let loud_key =
                render_with(Some([x[0].iter().map(|v| v * 1.9).collect(), x[1].clone()]));
            let rms = |c: &[f32]| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt();
            assert!(rms(&loud_key[0]) < rms(&silent_key[0]) * 0.9, "a loud key pulls the gain down; a silent one (no -sc, as a host's unrouted port) does not");
        });
    }

    /// a short burst then silence: something for a reverb to ring out of
    fn burst() -> [Vec<f32>; 2] {
        let l: Vec<f32> = (0..24000).map(|i| if i < 4800 { 0.5 * ((i as f32) * 0.05).sin() } else { 0.0 }).collect();
        [l.clone(), l]
    }

    fn verb(tail: Tail, sets: &[(&str, f32)], key: Option<[Vec<f32>; 2]>, x: &[Vec<f32>; 2]) -> Rendered {
        let mut u = chain(&["satverb"]);
        for (id, v) in sets {
            let s = *fx::find(&*u[0], id).unwrap();
            assert!(u[0].set(s.slot, *v), "{id}");
        }
        let mut j = Job { units: &mut u, keys: vec![key], sr: 48000, block: 512, tail, tempo: 120.0, pos0: 0 };
        render(&mut j, [&x[0], &x[1]]).unwrap()
    }

    #[test]
    fn satverb_renders_deterministically_and_rings_past_the_input() {
        big(|| {
            let x = burst();
            let a = verb(Tail::Fixed(48000), &[], None, &x);
            let b = verb(Tail::Fixed(48000), &[], None, &x);
            assert_eq!(a.out, b.out, "seeded: two renders are identical");
            assert_eq!(a.latency, 0);
            let pk = a.out[0][x[0].len()..].iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(pk > 1e-3, "the tail carries the reverb past the input ({pk})");
        });
    }

    #[test]
    fn tail_auto_stops_once_quiet_and_reports_a_cap() {
        big(|| {
            let x = burst();
            let quiet = 10f32.powf(QUIET_DB as f32 / 20.0);
            // the defaults decay within a minute: auto ends before the cap, at the last loud sample
            let a = verb(Tail::Auto(60 * 48000), &[], None, &x);
            assert!(a.decayed, "decayed before the cap");
            assert!(a.tail > 0 && a.tail < 60 * 48000, "tail {}", a.tail);
            let last = a.out[0].len() - 1;
            assert!(a.out[0][last].abs() > quiet || a.out[1][last].abs() > quiet, "cut at the last loud sample");
            // a fixed render as long reads the same samples (auto only decides where to stop)
            let f = verb(Tail::Fixed(a.tail), &[], None, &x);
            assert_eq!(f.out, a.out);
            // a short cap: not decayed, the output runs to the cap
            let c = verb(Tail::Auto(4800), &[], None, &x);
            assert!(!c.decayed);
            assert_eq!(c.out[0].len(), x[0].len() + 4800);
            // a plain unit with no tail: auto ends at the input (nothing past it is loud)
            let mut u = chain(&["sateq"]);
            let mut j = Job { units: &mut u, keys: vec![None], sr: 48000, block: 512, tail: Tail::Auto(48000), tempo: 120.0, pos0: 0 };
            let e = render(&mut j, [&x[0], &x[1]]).unwrap();
            assert!(e.decayed);
            assert_eq!(e.out[0].len(), x[0].len());
        });
    }

    #[test]
    fn fade_out_ends_on_silence_and_leaves_the_rest() {
        let mut o = [vec![1.0f32; 1000], vec![-1.0f32; 1000]];
        fade_out(&mut o, 100);
        assert_eq!(o[0][..900], vec![1.0; 900][..], "before the fade: untouched");
        assert_eq!(o[0][999], 0.0);
        assert_eq!(o[1][999], 0.0);
        assert!(o[0][900] > 0.99 && o[0][950] > 0.4 && o[0][950] < 0.6, "a smooth half cosine");
        assert!(o[0][900..].windows(2).all(|w| w[1] <= w[0]), "falls monotonically");
        let mut short = [vec![1.0f32; 10], vec![1.0f32; 10]];
        fade_out(&mut short, 1000);
        assert!(short[0][0] < 0.05 && short[0][9] == 0.0, "longer than the output: fades all of it from the first sample");
    }

    #[test]
    fn satverb_solo_and_the_gate_key_change_the_render() {
        big(|| {
            let x = burst();
            let mut u = chain(&["satverb"]);
            u[0].load_preset(fx::PresetRef::Name("massive shimmerhall")).unwrap(); // all three slots on
            let mut j = Job { units: &mut u, keys: vec![None], sr: 48000, block: 512, tail: Tail::Fixed(0), tempo: 120.0, pos0: 0 };
            let all = render(&mut j, [&x[0], &x[1]]).unwrap();
            let mut u = chain(&["satverb"]);
            u[0].load_preset(fx::PresetRef::Name("massive shimmerhall")).unwrap();
            assert!(u[0].set_extra("solo", "1+3").unwrap().is_ok());
            assert_eq!(u[0].extras(), vec![("solo", "1+3".to_string())]);
            assert!(u[0].set_extra("solo", "4").unwrap().is_err());
            assert!(u[0].set_extra("solo", "2").unwrap().is_ok());
            let mut j = Job { units: &mut u, keys: vec![None], sr: 48000, block: 512, tail: Tail::Fixed(0), tempo: 120.0, pos0: 0 };
            let solo = render(&mut j, [&x[0], &x[1]]).unwrap();
            assert_ne!(solo.out, all.out, "soloing slot 2 mutes slots 1 and 3");
            // GATE SOURCE EXT: a silent key (no -sc) closes the gate, a loud one opens it
            let gate = [("gate_on", 1.0), ("gate_src", 1.0)];
            let shut = verb(Tail::Fixed(0), &gate, None, &x);
            let open = verb(Tail::Fixed(0), &gate, Some([vec![0.5; 24000], vec![0.5; 24000]]), &x);
            let e = |c: &[f32]| c.iter().map(|v| v * v).sum::<f32>();
            assert!(e(&open.out[0]) > 2.0 * e(&shut.out[0]), "the key opens the gate");
            assert!(shut.meters[0].0.iter().any(|m| m.0 == "gate_reduction_db" && m.1 > 20.0), "{:?}", shut.meters[0]);
        });
    }
}
