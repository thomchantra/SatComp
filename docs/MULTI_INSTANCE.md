# Multi-instance audit (0.5.4, 2026-11-27)

How the six plug-ins behave when a session holds many of them: audio CPU as instances and threads grow, memory, creation and teardown, and the cost of open editors. Measured on feature/0.5.4 (after 39b30d0) on an Apple M4 (4 performance + 6 efficiency cores, 16 GB), CLAP release builds, 44.1 kHz, 512-sample blocks unless noted, a drum loop (`wavtest/cw_amen09_175.wav`).

**Verdict: nothing blocks the release.** Instances share no mutable state, cost per instance does not grow with the count, nothing leaks. One real bug was found and fixed (SatFilt's editor recomputed its response curve on every frame, 3f61838). One startup cost is left as an option (SatEQ creation, below).

## Shared state

Every crate was searched for process-wide statics (`static`, `OnceLock`, `lazy_static`, `thread_local!`). The only one is SatFilt's read-only reference noise (`satfilt-dsp/src/core.rs`, built once, never written). Instances cannot affect each other, so the engines are safe to run on any number of threads at once.

With the editor closed, SatComp, SatXComp, SatEQ and SatFilt stop feeding their analysis taps (300 ms after the last frame). SatLim and SatDiff publish a few meter scalars per block and SatLim one scope value per 2 ms: negligible. Closed editors cost nothing on the audio thread.

## Audio CPU

CPU per instance per block, median, as instances and threads grow (`x` = relative to one instance on one thread). Defaults and a heavy setting per plug-in.

| plug-in | setting | 1 inst, 1 thread (us) | 64 inst, 1 thread | 64 inst, 4 threads | 64 inst, 8 threads | offline speed, one core |
|---|---|---|---|---|---|---|
| SatComp | defaults | 21 | x1.0 | x0.9 | x1.1 | 550x real time |
| SatComp | drive 30 %, x4 | 105 | x1.0 | x1.35 | x1.4 | 110x |
| SatXComp | defaults | 65 | x1.0 | x1.1 | x1.5 | 180x |
| SatXComp | 4 bands driven, x4 | 276 | x1.1 | x1.2 | x1.5 | 42x |
| SatLim | defaults | 110 | x1.0 | x1.0 | x1.4 | 105x |
| SatLim | drive 30 %, x8, limiting | 278 | x1.0 | x1.1 | x1.4 | 42x |
| SatDiff | defaults | 16 | x1.0 | x1.0 | x1.4 | 725x |
| SatDiff | drive 50 %, x8 | 128 | x1.0 | x1.1 | x1.5 | 91x |
| SatEQ | defaults (bands off) | 6 | x1.1 | x1.2 | x1.4 | 1900x |
| SatEQ | 14 bands saturating, 7 dynamic, x4 | 1530 | x1.0 | x1.16 | x1.5 | 7.6x |
| SatFilt | defaults | 69 | x1.0 | x1.0 | x1.4 | 170x |
| SatFilt | x8, drive 50 % | 337 | x1.0 | x1.25 | x1.7 | 34x |

- **On one thread the cost stays flat** from 1 to 64 instances (x1.0-1.1): no cache cliff, no hidden shared work.
- **On 4 threads** it rises 0-35 %, most for the heavy oversampled settings. That is the performance cores sharing L2 and memory bandwidth, not contention in our code (there is nothing shared to contend on).
- **On 8 threads** it rises 40-70 %, because threads 5-8 land on efficiency cores. A REAPER session with more worker threads than performance cores sees the same.
- **What a session holds:** at 70 % of the block on 4 threads, roughly 18 heavy SatEQs (the worst case: every band saturating at x4 in both sets), 75 heavy SatFilts, 100 heavy SatXComps or SatLims, and hundreds of anything at defaults. One saturating SatEQ band costs about as much as one SatDiff, because each band oversamples on its own (per-band oversampling was parked in the SatEQ performance pass).
- **Small blocks:** at 64 samples the fixed cost per block is about 3 us (SatComp; SatEQ with all bands off, which rebuilds its 335-parameter snapshot each block). Everything else scales with block length.
- **Tail:** p99 is 3-4x the median for SatComp, SatLim and SatDiff at defaults, at every instance count, so it comes from the signal or periodic per-instance work, not from load. In absolute terms it is under 0.6 % of the block. Not chased.

## Memory, creation, teardown

| plug-in | heap per instance, no editor | create | create + destroy x200 |
|---|---|---|---|
| SatComp | 0.6-1.0 MiB | 0.3 ms | +0.0 MiB |
| SatXComp | 1.1-1.9 MiB | 0.6 ms | +0.1 MiB |
| SatLim | 0.5-0.8 MiB | 0.5 ms | +0.0 MiB |
| SatDiff | 0.7-1.3 MiB | 0.4 ms | +0.0 MiB |
| SatEQ | 1.4-2.4 MiB | **2.9 ms** | +0.0 MiB |
| SatFilt | 0.5-1.0 MiB | 0.3 ms | +0.0 MiB |

No leaks. The RSS still held after a teardown is the allocator keeping freed pages: the next batch of instances reuses them (the later rows of each run grow by about 0) and the churn loop does not grow.

**SatEQ creation (optional fix).** `Engine::new` takes 1.2 ms and the plug-in builds it twice (in `Default` at 48 kHz, again at the host rate in `initialize`). Nearly all of it is the 14 band saturators each filling a 4097-entry shaper table with `exp` (`ShaperLut::new`), twice: once for shape 0 in `Saturator::new`, again for the band's default shape in `Band::set`. 64 SatEQs add about 0.2 s to a project load; audio is unaffected. Fix if wanted: share the factory tables process-wide (read-only, built once per shape and tile, the way SatFilt's reference noise is), which also speeds up shape changes in every plug-in, or build the band saturators directly at their shape.

## Open editors

All open editors draw on the host's single UI thread, so the frame cost below times the number of open windows is what counts. Idle frame (UI pass + tessellation, CPU only; the GPU upload and draw are not included), and the memory one more open editor adds:

| editor | frame (median) | p95 | MiB per open editor | editors in a 60 fps frame |
|---|---|---|---|---|
| SatComp | 0.14 ms | 0.21 | 1.5 | ~120 |
| SatXComp | 0.29 ms | 0.41 | 1.8 | ~57 |
| SatLim | 0.13 ms | 0.18 | 1.3 | ~130 |
| SatDiff | 0.35 ms | 0.46 | 1.9 | ~47 |
| SatEQ | 0.40 ms | 0.44 | 1.6 | ~42 |
| SatFilt | 0.30 ms (was 1.19) | 0.38 | 1.5 | ~55 (was ~14) |

**Fixed: SatFilt** recomputed its viewport response (the filter run on an impulse, then an FFT) on every frame, because the sample rate in its cache key was never stored. 3f61838 stores it per scene; a test now fails if an idle frame recomputes the response.

## For the CLI spec

- **Engines run in parallel safely.** No globals, so a batch CLI can give each file (or each channel pair) its own engine on its own thread. Expect near-linear speed-up on performance cores and less on efficiency cores.
- **Throughput is high:** 34-1900x real time per core, depending on the plug-in and setting. Heavy SatEQ is the slowest at 7.6x. File I/O will dominate for most plug-ins.
- **Engines are cheap to make and small** (under 2.5 MiB, under 3 ms), so one engine per file is fine. No pooling needed.
- **The parameter tables and the parameter-to-engine mapping live in the plug-in crates** (`params.rs`: `TABLE`, `to_dsp`; `presets.rs`), next to nih-plug and egui. A CLI that reads presets or takes `id=value` arguments either depends on the plug-in crates (pulling in the GUI stack) or needs that layer moved into the DSP crates or a small shared crate. This is the main structural decision for the CLI.
- **Latency compensation:** the CLI must trim each engine's reported latency, as `plugbench render` already does.
- **Parameter smoothing:** an offline render must start from the target values, not ramp into them. SatEQ's engine snaps on its first `set_params` (`have_p`); check the other five engines before the CLI relies on it.

## Not covered

- A real REAPER session with many editors open (GPU, baseview's per-window timers). Recipe: one track, 16 instances of one plug-in, all windows open, playing; watch REAPER's Performance Meter (UI and audio) and Activity Monitor. Worth a spot check before the tag.
- VST3 wrapper overhead (CLAP was measured; the DSP is the same).
- 96 kHz and above (cost scales with the sample rate; the oversampled settings cost the most).

## Rerunning

```
cd rust && cargo xtask bundle <plug-in> --release        # one plug-in per call
cd tools/plugbench && cargo build --release
PLUGBENCH_N=1,8,32,64 PLUGBENCH_T=1,4,8 PLUGBENCH_CHURN=200 \
  ./target/release/plugbench multi ../../target/bundled/<plug-in>.clap ../../../wavtest/cw_amen09_175.wav 5 [Name=normalised ...]
cargo test -p <crate> editor_frame_cost --release -- --ignored --nocapture     # from rust/
```
