//! The offline render: the chain runs block by block like a host (full blocks from sample 0, the input zero-padded past its
//! end), every unit in place on the same buffer, and the chain's latency (the sum of each unit's) is trimmed off the front.

use crate::fx::{Meters, Transport, Unit};

pub struct Job<'a> {
    pub units: &'a mut [Box<dyn Unit>],
    /// per unit: an external key (two channels), if one was given
    pub keys: Vec<Option<[Vec<f32>; 2]>>,
    pub sr: u32,
    pub block: usize,
    /// extra samples rendered past the input
    pub tail: usize,
    pub tempo: f64,
    /// where the input starts in the source (a time selection): the transport counts from there
    pub pos0: usize,
}

pub struct Rendered {
    pub out: [Vec<f32>; 2],
    pub latency: u32,
    /// per unit: its meter peaks over the render (gain reduction, dB)
    pub meters: Vec<Meters>,
}

/// Render stereo `input` through the chain. Fails on non-finite output (the file is then not written).
pub fn render(job: &mut Job, input: [&[f32]; 2]) -> Result<Rendered, String> {
    let sr = job.sr as f64;
    for u in job.units.iter_mut() {
        u.start(sr);
    }
    let latency: u32 = job.units.iter().map(|u| u.latency()).sum();
    let n = input[0].len();
    let want = n + job.tail;
    let total = want + latency as usize;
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
    }
    let lat = latency as usize;
    let out = [
        out[0][lat..lat + want].to_vec(),
        out[1][lat..lat + want].to_vec(),
    ];
    if out.iter().any(|c| c.iter().any(|v| !v.is_finite())) {
        return Err(
            "the render produced non-finite samples (NaN or infinity); nothing was written".into(),
        );
    }
    Ok(Rendered { out, latency, meters })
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
                    tail,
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
                    tail: 0,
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
}
