//! SatFilt level-consistency audit: `cargo run --release -p satfilt-dsp --example levelaudit`.
//! Output RMS vs input RMS (dB) of pink-ish noise at -18 dBFS for every family x slope / tap x shaper x stage, so the gain
//! compensation can be judged against one reference. All numbers at cutoff 1 kHz (noise is broadband: the low-pass removes
//! level by itself, so the table also prints the linear reference with the stage off, and the columns are deltas to it).

use sateq_dsp::analysis::{noise, rms_db};
use satfilt_dsp::filter::render;
use satfilt_dsp::{Family, FilterParams, Resp, Stage};

const SR: f64 = 48000.0;
const N: usize = 1 << 16;
const WARM: usize = 1 << 14;
const SHAPERS: [&str; 14] = ["Tube", "Soft", "Rational", "Atan", "Hard", "TriFold", "SineFold", "Crossover", "Cheby", "Wrap", "Rectify", "Bitcrush", "AsymFold", "Diode"];

fn main() {
    let x: Vec<f64> = noise(N + WARM, 9).iter().map(|v| v * 0.12).collect();
    let lvl = rms_db(&x[WARM..]);
    println!("input RMS {lvl:.1} dBFS\n");
    let fams = [("LADDER", Family::Ladder), ("K35", Family::K35), ("SVF", Family::Svf), ("WARP", Family::Warp)];
    for sat_drive in [0.0, 12.0, 24.0] {
        println!("### sat drive {sat_drive} dB, gain 0 dB, res 50 %, LP 1 kHz, rescomp 100 %. Delta to the same filter with saturation off, dB\n");
        print!("| shaper |");
        for (fname, _) in fams {
            for st in ["PRE", "POST", "LOOP"] {
                print!(" {fname} {st} |");
            }
        }
        println!("\n|---|{}", "---:|".repeat(12));
        for (si, sname) in SHAPERS.iter().enumerate() {
            print!("| {sname} |");
            for (_, fam) in fams {
                let mut base = FilterParams::new(fam, Resp::Lp, 1000.0, 0.5);
                base.rescomp = 1.0;
                base.qmax = 10.0;
                base.shape = si as i32;
                base.bias = 0.0;
                base.sat_drive_db = sat_drive;
                let off = rms_db(&render(&FilterParams { stage: Stage::Off, ..base }, SR, &x)[WARM..]);
                for st in [Stage::Pre, Stage::Post, Stage::Loop] {
                    let y = render(&FilterParams { stage: st, ..base }, SR, &x);
                    print!(" {:6.1} |", rms_db(&y[WARM..]) - off);
                }
            }
            println!();
        }
        println!();
    }
    let tone = |f: f64| -> Vec<f64> { sateq_dsp::analysis::sine(sateq_dsp::analysis::bin_freq(f, N, SR), -30.0, N + WARM, SR) };
    let (t100, t1k) = (tone(100.0), tone(1000.0));
    let gain_db = |p: &FilterParams, t: &[f64]| rms_db(&render(p, SR, t)[WARM..]) - rms_db(&t[WARM..]);
    println!("### passband gain (100 Hz tone, -30 dBFS, cutoff 1 kHz, LP, stage off, rescomp 100 %) / level at the cutoff (1 kHz tone), dB\n");
    println!("| family | slope | res 0 | res 50 | res 100 | at fc: res 0 | res 50 | res 100 |");
    println!("|---|---|---:|---:|---:|---:|---:|---:|");
    for (fname, fam) in fams {
        for slope in [12u32, 24, 48] {
            if fam == Family::Ladder && slope > 24 || fam == Family::K35 && slope != 24 {
                continue;
            }
            print!("| {fname} | {slope} |");
            let mk = |res: f64| {
                let mut p = FilterParams::new(fam, Resp::Lp, 1000.0, res);
                p.slope = slope;
                p.rescomp = 1.0;
                p.qmax = 10.0;
                p.stage = Stage::Off;
                p
            };
            for res in [0.0, 0.5, 1.0] {
                print!(" {:6.1} |", gain_db(&mk(res), &t100));
            }
            for res in [0.0, 0.5, 1.0] {
                print!(" {:6.1} |", gain_db(&mk(res), &t1k));
            }
            println!();
        }
    }
    println!("\n### ladder feedback taps, LP 24, stage off, rescomp 100 %: passband gain (100 Hz) at res 0 / 50 / 100, dB\n");
    for tap in [-4, -3, -2, 2, 3, 4] {
        print!("tap {tap:+}:");
        for res in [0.0, 0.5, 1.0] {
            let mut p = FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, res);
            p.fbtap = tap;
            p.rescomp = 1.0;
            p.stage = Stage::Off;
            print!(" {:6.1}", gain_db(&p, &t100));
        }
        println!();
    }
}
