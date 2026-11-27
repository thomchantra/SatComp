//! Editor cost for the multi-instance audit: every open editor of every plug-in draws on the host's one UI thread, so the
//! frame time of one editor times the editors a session keeps open is the budget that matters. The plug-ins' headless test
//! rigs call `timing()` after `ctx.run`: while a measurement runs they tessellate the frame like a real one (instead of
//! hashing it for the golden checks) and skip the rest.

use std::cell::Cell;
use std::time::Instant;

thread_local! {
    static TIMING: Cell<bool> = const { Cell::new(false) };
}

/// Set while `frame_cost` measures (per thread, so tests running alongside are not affected).
pub fn timing() -> bool {
    TIMING.with(|t| t.get())
}

/// Resident memory of this process in KiB (from `ps`).
pub fn rss_kib() -> f64 {
    let o = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    o.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(0.0)
}

/// Median / p95 milliseconds of an idle frame (UI pass + tessellation) after a warm-up, and the memory one more open editor
/// costs (8 editors built and drawn, the RSS growth divided by 8). Prints one table row and returns (median, p95, MiB).
pub fn frame_cost<R>(name: &str, mut make: impl FnMut() -> R, mut frame: impl FnMut(&mut R)) -> (f64, f64, f64) {
    TIMING.with(|t| t.set(true));
    let mut r = make();
    for _ in 0..30 {
        frame(&mut r);
    }
    // SATCOMP_BENCH_FRAMES: more frames, for running the measurement under a sampling profiler
    let frames: usize = std::env::var("SATCOMP_BENCH_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let mut ms: Vec<f64> = (0..frames)
        .map(|_| {
            let t0 = Instant::now();
            frame(&mut r);
            t0.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let (med, p95) = (ms[ms.len() / 2], ms[ms.len() * 95 / 100]);
    let r0 = rss_kib();
    let mut many: Vec<R> = (0..8).map(|_| make()).collect();
    for _ in 0..20 {
        for e in many.iter_mut() {
            frame(e);
        }
    }
    let mib = (rss_kib() - r0) / 1024.0 / 8.0;
    drop(many);
    TIMING.with(|t| t.set(false));
    println!("| {name} | {med:.2} | {p95:.2} | {mib:.1} | {:.0} |", 16.7 / med);
    (med, p95, mib)
}
