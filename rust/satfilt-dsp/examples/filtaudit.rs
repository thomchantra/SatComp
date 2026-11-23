//! SatFilt CLI validation: `cargo run --release -p satfilt-dsp --example filtaudit [wav_out_dir]`.
//! Prints markdown tables: resonance calibration, passband level vs resonance, in-loop harmonics per flavour, aliasing vs
//! oversampling, the stage audit on a low-pass, CPU. Optionally writes listening WAVs (32-bit float).

use sateq_dsp::analysis::*;
use satfilt_dsp::filter::{render, FLAVORS, STAGES};
use satfilt_dsp::{Family, FilterParams, Flavor, Resp, Stage};

const SR: f64 = 48000.0;
const N: usize = 1 << 16;
const WARM: usize = 1 << 14;

fn bin(f: f64) -> f64 {
    bin_freq(f, N, SR)
}

fn header(first: &str, cols: &[&str]) {
    print!("| {first} |");
    for c in cols {
        print!(" {c} |");
    }
    println!();
    print!("|---|");
    for _ in cols {
        print!("---:|");
    }
    println!();
}

fn row(label: &str, v: &[f64]) {
    print!("| {label} |");
    for x in v {
        print!(" {x:7.1} |");
    }
    println!();
}

fn tone(f: f64, db: f64) -> Vec<f64> {
    sine(bin(f), db, N + WARM, SR)
}

/// Peak frequency (Hz) and level (dBFS) of the strongest bin of the last N samples.
fn peak_of(y: &[f64]) -> (f64, f64) {
    let sp = Spec::new(y, N, SR);
    let mut best = (0.0, -300.0);
    let mut f = 20.0;
    while f < 20000.0 {
        let l = sp.db_at(f);
        if l > best.1 {
            best = (f, l);
        }
        f += SR / N as f64;
    }
    best
}

fn calibration() {
    println!("## 1. Resonance calibration (res 100 %, impulse, LOOP; ring = tail after 0.34 s)\n");
    println!("res 100 % should just self-oscillate, bounded by the shaper. `tail` is the RMS of the last 1.36 s, `ring` the frequency of its strongest line.\n");
    header("core @ cutoff", &["tail dBFS", "ring Hz", "line dBFS"]);
    let mut imp = vec![0.0; N + WARM];
    imp[0] = 0.1;
    let cores: Vec<(String, FilterParams)> = {
        let mut v = vec![];
        for fl in FLAVORS {
            v.push((format!("ladder {}", fl.name()), FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 1.0).with_flavor(fl)));
        }
        v.push(("K35 LP".into(), FilterParams::new(Family::K35, Resp::Lp, 1000.0, 1.0)));
        v.push(("warp LP12".into(), FilterParams::new(Family::Warp, Resp::Lp, 1000.0, 1.0)));
        v
    };
    for (name, p0) in &cores {
        for fc in [200.0, 1000.0, 6000.0] {
            let mut p = p0.stage(Stage::Loop);
            p.cutoff = fc;
            let y = render(&p, SR, &imp);
            let tail = &y[y.len() - N..];
            let (pf, pl) = peak_of(tail);
            row(&format!("{name} @ {fc:.0}"), &[rms_db(tail) - 3.0, pf, pl]);
        }
    }
    println!("\nTail below about -100 dBFS = no oscillation (too little loop gain); steady tails at -20..-6 = oscillating and bounded.\n");
}

fn passband() {
    println!("## 2. Passband level vs resonance (LP, fc 2 kHz, 100 Hz sine at -40 dBFS, gain in dB)\n");
    header("core (LOOP, small signal)", &["res 0", "res 25", "res 50", "res 75", "res 100"]);
    for fl in FLAVORS {
        let v: Vec<f64> = [0.0, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|&r| {
                let p = FilterParams::new(Family::Ladder, Resp::Lp, 2000.0, r).with_flavor(fl).stage(Stage::Loop);
                Spec::new(&render(&p, SR, &tone(100.0, -40.0)), N, SR).db_at(bin(100.0)) + 40.0
            })
            .collect();
        row(&format!("ladder {}", fl.name()), &v);
    }
    let v: Vec<f64> = [0.0, 0.25, 0.5, 0.75, 1.0]
        .iter()
        .map(|&r| {
            let p = FilterParams::new(Family::Svf, Resp::Lp, 2000.0, r);
            Spec::new(&render(&p, SR, &tone(100.0, -40.0)), N, SR).db_at(bin(100.0)) + 40.0
        })
        .collect();
    row("svf LP12 (no comp)", &v);
    println!("\nThe ladder rows include the baked `rescomp`; the spread between flavours is the baked compensation to tune by ear.\n");
}

fn harmonic_levels(y: &[f64], f1: f64) -> [f64; 4] {
    let sp = Spec::new(y, N, SR);
    [sp.db_at(bin(f1)), sp.db_at(2.0 * bin(f1)) - sp.db_at(bin(f1)), sp.db_at(3.0 * bin(f1)) - sp.db_at(bin(f1)), sp.db_at(5.0 * bin(f1)) - sp.db_at(bin(f1))]
}

fn harmonics() {
    println!("## 3. Harmonics per flavour (ladder LP, fc 2 kHz, res 30 %, 200 Hz sine at -12 dBFS, drive 12 dB)\n");
    header("flavour / stage", &["f1 dBFS", "H2 dBc", "H3 dBc", "H5 dBc"]);
    for fl in FLAVORS {
        for st in [Stage::Loop, Stage::Pre] {
            let p = FilterParams::new(Family::Ladder, Resp::Lp, 2000.0, 0.3).with_flavor(fl).stage(st).drive(12.0).os(1);
            row(&format!("{} {}", fl.name(), st.name()), &harmonic_levels(&render(&p, SR, &tone(200.0, -12.0)), 200.0));
        }
    }
    println!("\nLOOP at res 0 is mostly the stage chain's own saturation; compare with PRE (the same shaper outside the loop). Transistor is the asymmetric one (H2).\n");
    header("flavour (LOOP, res 70 %, drive 12 dB)", &["f1 dBFS", "H2 dBc", "H3 dBc", "H5 dBc"]);
    for fl in FLAVORS {
        let p = FilterParams::new(Family::Ladder, Resp::Lp, 2000.0, 0.7).with_flavor(fl).stage(Stage::Loop).drive(12.0).os(1);
        row(&fl.name().to_string(), &harmonic_levels(&render(&p, SR, &tone(200.0, -12.0)), 200.0));
    }
    println!();
}

fn aliasing() {
    println!("## 4. Aliasing vs oversampling (ladder MOOG LOOP, fc 6 kHz, res 60 %, 3.1 kHz sine at -6 dBFS)\n");
    println!("Worst non-harmonic line (not within 3 bins of a harmonic of the tone) relative to the fundamental, dB. The ladder is forced to x2.\n");
    header("dropdown (effective)", &["drive 6 dB", "drive 12 dB", "drive 24 dB"]);
    for os in 0..4 {
        let v: Vec<f64> = [6.0, 12.0, 24.0]
            .iter()
            .map(|&d| {
                let p = FilterParams::new(Family::Ladder, Resp::Lp, 6000.0, 0.6).stage(Stage::Loop).drive(d).os(os);
                let f1 = bin(3100.0);
                let sp = Spec::new(&render(&p, SR, &tone(3100.0, -6.0)), N, SR);
                let fund = sp.db_at(f1);
                let mut worst = -300.0f64;
                let mut f = 100.0;
                while f < 23000.0 {
                    let h = (f / f1).round();
                    if (f - h * f1).abs() > 3.0 * SR / N as f64 * 1.5 {
                        worst = worst.max(sp.db_at(f));
                    }
                    f += SR / N as f64 * 4.0;
                }
                worst - fund
            })
            .collect();
        row(&format!("x{} (x{})", 1 << os, 1 << FilterParams::new(Family::Ladder, Resp::Lp, 1.0, 0.0).os(os).eff_os()), &v);
    }
    println!();
}

fn two_tone(f1: f64, f2: f64, db: f64) -> Vec<f64> {
    add(&tone(f1, db), &tone(f2, db))
}

fn stage_table(title: &str, base: FilterParams, f1: f64, f2: f64) {
    println!("### {title}\n");
    let x = two_tone(f1, f2, -12.0);
    header("stage", &["f1 dBFS", "f2 dBFS", "H3(f1) dBc", "IM f2-f1 dBc", "<40 Hz dBFS"]);
    for st in STAGES {
        let y = render(&base.stage(st), SR, &x);
        let sp = Spec::new(&y, N, SR);
        let (a, b) = (sp.db_at(bin(f1)), sp.db_at(bin(f2)));
        let h3 = sp.db_at(3.0 * bin(f1)) - a;
        let im = sp.db_at(bin(f2) - bin(f1)) - a.max(b);
        let lf = {
            // energy below 40 Hz: HP-free proxy by averaging bins
            let mut m: f64 = -300.0;
            let mut f = 2.0;
            while f < 40.0 {
                m = m.max(sp.db_at(f));
                f += SR / N as f64;
            }
            m
        };
        row(st.name(), &[a, b, h3, im, lf]);
    }
    println!();
}

fn stages() {
    println!("## 5. Stage audit (two tones at -12 dBFS each, drive 18 dB, x2)\n");
    println!("f1 is in the passband, f2 in the stopband (an LP) or the passband (an HP). What to read: *the set response* (f1 / f2 vs OFF), the harmonics / intermodulation each arrangement adds, and sub-40 Hz junk from the asymmetric Tube shaper.\n");
    let mut lp = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.0).drive(18.0).os(1);
    lp.slope = 24;
    lp.shape = 1;
    stage_table("SVF LP 24 dB, fc 1 kHz, Soft: f1 150 Hz (pass), f2 3 kHz (stop)", lp, 150.0, 3000.0);
    let mut lp_t = lp;
    lp_t.shape = 0;
    stage_table("same with Tube (asymmetric)", lp_t, 150.0, 3000.0);
    let mut hp = FilterParams::new(Family::Svf, Resp::Hp, 1000.0, 0.0).drive(18.0).os(1);
    hp.slope = 24;
    stage_table("SVF HP 24 dB, fc 1 kHz, Soft: f1 150 Hz (stop), f2 3 kHz (pass)", hp, 150.0, 3000.0);
    let ld = FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 0.5).drive(18.0).os(1);
    stage_table("Ladder LP (MOOG) fc 1 kHz res 50 %, Soft", ld, 150.0, 3000.0);
}

fn cpu() {
    println!("## 6. CPU (stereo-equivalent = 2x; mono ns / sample, 48 kHz, 10 s of noise, % of one core shown for one channel)\n");
    header("core / stage", &["x1 ns", "x1 %", "x2 ns", "x2 %", "x4 ns", "x4 %"]);
    let x: Vec<f64> = noise(48000 * 10, 4).iter().map(|v| v * 0.3).collect();
    let cases: Vec<(String, FilterParams)> = vec![
        ("svf LP24".into(), {
            let mut p = FilterParams::new(Family::Svf, Resp::Lp, 1000.0, 0.3);
            p.slope = 24;
            p
        }),
        ("warp LP24".into(), {
            let mut p = FilterParams::new(Family::Warp, Resp::Lp, 1000.0, 0.3);
            p.slope = 24;
            p
        }),
        ("ladder".into(), FilterParams::new(Family::Ladder, Resp::Lp, 1000.0, 0.5)),
        ("k35".into(), FilterParams::new(Family::K35, Resp::Lp, 1000.0, 0.5)),
    ];
    for (name, p0) in cases {
        for st in [Stage::Off, Stage::Pre, Stage::Loop, Stage::DeltaH] {
            let v: Vec<f64> = (0..3)
                .flat_map(|os| {
                    let p = p0.stage(st).drive(12.0).os(os);
                    let t = std::time::Instant::now();
                    let y = render(&p, SR, &x);
                    let el = t.elapsed().as_secs_f64();
                    std::hint::black_box(&y);
                    [el / x.len() as f64 * 1e9, el / 10.0 * 100.0]
                })
                .collect();
            print!("| {name} {} |", st.name());
            for (i, x) in v.iter().enumerate() {
                print!(" {} |", if i % 2 == 0 { format!("{x:.0}") } else { format!("{x:.2}") });
            }
            println!();
        }
    }
    println!();
}

fn write_wav(path: &str, l: &[f64]) {
    let n = l.len() * 8;
    let mut o = Vec::with_capacity(44 + n);
    o.extend(b"RIFF");
    o.extend(((36 + n) as u32).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(3u16.to_le_bytes());
    o.extend(2u16.to_le_bytes());
    o.extend((SR as u32).to_le_bytes());
    o.extend((SR as u32 * 8).to_le_bytes());
    o.extend(8u16.to_le_bytes());
    o.extend(32u16.to_le_bytes());
    o.extend(b"data");
    o.extend((n as u32).to_le_bytes());
    for v in l {
        o.extend((*v as f32).to_le_bytes());
        o.extend((*v as f32).to_le_bytes());
    }
    std::fs::write(path, o).unwrap();
}

/// 8 s loop: saw bass (A1 pattern), kick-ish sine thumps, noise hats, a saw lead; peak-normalised to -3 dBFS before filtering.
fn loop_signal() -> Vec<f64> {
    let len = (SR * 8.0) as usize;
    let mut x = vec![0.0; len];
    let mut seed = 7u64;
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let beat = (SR * 0.5) as usize;
    for i in 0..len {
        let t = i as f64 / SR;
        let note = [55.0, 55.0, 82.4, 65.4][((t / 2.0) as usize) % 4];
        let ph = (t * note) % 1.0;
        x[i] += 0.35 * (2.0 * ph - 1.0);
        let lead = 220.0 * 2f64.powf([0.0, 3.0, 7.0, 10.0][((t * 2.0) as usize) % 4] / 12.0);
        x[i] += 0.12 * (2.0 * ((t * lead) % 1.0) - 1.0);
        let b = i % beat;
        let tb = b as f64 / SR;
        x[i] += 0.5 * (2.0 * std::f64::consts::PI * (50.0 + 90.0 * (-tb * 30.0).exp()) * tb).sin() * (-tb * 8.0).exp();
        if (i / (beat / 2)) % 2 == 1 {
            let tb = (i % (beat / 2)) as f64 / SR;
            x[i] += 0.15 * rnd() * (-tb * 60.0).exp();
        }
    }
    let pk = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    x.iter().map(|v| v / pk * 0.7).collect()
}

fn wavs(dir: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let x = loop_signal();
    write_wav(&format!("{dir}/dry.wav"), &x);
    for fl in FLAVORS {
        for (res, tag) in [(0.2, "r20"), (0.7, "r70")] {
            let p = FilterParams::new(Family::Ladder, Resp::Lp, 900.0, res).with_flavor(fl).stage(Stage::Loop).drive(12.0).os(1);
            write_wav(&format!("{dir}/ladder_{}_{tag}.wav", fl.name().to_lowercase()), &render(&p, SR, &x).iter().map(|v| v * 0.5).collect::<Vec<_>>());
        }
    }
    for st in STAGES {
        let mut p = FilterParams::new(Family::Svf, Resp::Lp, 900.0, 0.3).stage(st).drive(18.0).os(1);
        p.slope = 24;
        write_wav(&format!("{dir}/svf24_{}.wav", st.name().to_lowercase()), &render(&p, SR, &x).iter().map(|v| v * 0.5).collect::<Vec<_>>());
    }
    let k = FilterParams::new(Family::K35, Resp::Lp, 900.0, 0.8).stage(Stage::Loop).drive(12.0);
    write_wav(&format!("{dir}/k35_lp_r80.wav"), &render(&k, SR, &x).iter().map(|v| v * 0.5).collect::<Vec<_>>());
    let kh = FilterParams::new(Family::K35, Resp::Hp, 900.0, 0.8).stage(Stage::Loop).drive(12.0);
    write_wav(&format!("{dir}/k35_hp_r80.wav"), &render(&kh, SR, &x).iter().map(|v| v * 0.5).collect::<Vec<_>>());
    let w = {
        let mut p = FilterParams::new(Family::Warp, Resp::Lp, 900.0, 0.5).stage(Stage::Loop).drive(18.0).os(1);
        p.slope = 24;
        p
    };
    write_wav(&format!("{dir}/warp24_lp_r50.wav"), &render(&w, SR, &x).iter().map(|v| v * 0.5).collect::<Vec<_>>());
    println!("WAVs written to {dir} (output halved to leave headroom; dry.wav is the source)");
    let _ = Flavor::Custom;
}

fn main() {
    println!("# SatFilt CLI validation\n");
    println!("48 kHz mono, f64. Cores: TPT / ZDF, ratio-form shaper in the loop. SatComp shapers, halfband oversampler, 8 Hz DC blocker on PRE / POST.\n");
    calibration();
    passband();
    harmonics();
    aliasing();
    stages();
    cpu();
    if let Some(dir) = std::env::args().nth(1) {
        wavs(&dir);
    }
}
