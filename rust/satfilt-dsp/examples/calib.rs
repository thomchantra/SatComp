//! Loop-gain calibration of the ladder: the multiple of the *fitted* critical feedback gain (`coupling_scale`) at which the
//! linear loop starts to grow, per tap, coupling and cutoff. 1.000 = the fit is exact; above 1 the loop is stable up to res 100 % less margin. `cargo run --release -p satfilt-dsp --example calib`.
use satfilt_dsp::core::{Ladder, LadderCfg, Resp, Shaper};

fn grows(c: f64, fc: f64, tap: i32, scale: f64) -> bool {
    let sh = Shaper::new();
    let mut l = Ladder::new();
    // res = scale / 1.02 so that k = scale * kcrit (in-loop factor)
    l.kscale = scale / 1.05;
    l.set(fc, 1.0, 48000.0, LadderCfg { resp: Resp::Lp, n: 4, tap, coupling: c, rescomp: 0.0 }, true, 5.0);
    let mut e = [0.0f64; 2];
    for i in 0..60000 {
        let y = l.tick(if i == 0 { 1e-3 } else { 0.0 }, &sh);
        if i >= 40000 {
            e[(i >= 50000) as usize] += y * y;
        }
    }
    !(e[1].is_finite() && e[0].is_finite()) || e[1] > e[0] * 1.0001
}

fn main() {
    for tap in [-4, -3, 2, 3, 4] {
        println!("tap {tap}: critical scale vs coupling (rows) and cutoff Hz (cols 200 1000 6000)");
        for c in [0.0, 0.1, 0.2, 0.4, 0.7, 1.0] {
            print!("c {c:.1}:");
            for fc in [200.0, 1000.0, 6000.0] {
                let (mut lo, mut hi) = (0.3, 6.0);
                for _ in 0..24 {
                    let m = 0.5 * (lo + hi);
                    if grows(c, fc, tap, m) { hi = m } else { lo = m }
                }
                print!(" {:.3}", 0.5 * (lo + hi));
            }
            println!();
        }
    }
}
