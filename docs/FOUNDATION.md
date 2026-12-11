# SatComp foundation: workflow, map and gotchas

Read this first. `HANDOFF.md` has the JSFX-era design decisions and history, `PARAMETERS.md` is the parameter
reference (the spec for both implementations), `TEST_CHECKLIST.md` is the manual test list.

## Status of the two builds (decided 2026-11-09)

**The Rust VST3/CLAP plug-in is the production build and the only one that gets new features.**
`SatComp.jsfx` is the **archival in-house prototype**: frozen at v0.3, kept as the reference for the DSP port and for
A/B and null tests. Do not add features to it and do not edit it unless the owner asks (e.g. to fix a reference bug).
This replaces the earlier "prototype in JSFX first, then port" loop; the steps below still describe how a parameter
or UI element is added, minus the JSFX step.

1. **Spec it** in `PARAMETERS.md` (what it does, AUDIT flags for anything odd).
2. **DSP** in `rust/satcomp-dsp` (pure, f64, no allocation or locks in the audio path). Unit tests with the change.
3. **Add the parameter**: a row in `rust/tools/gen_params.py` (slider number, id, range, default) and the field in
   `satcomp_dsp::Params`; map it in the generator's `to_dsp`. Run `python3 tools/gen_params.py` from `rust/`.
   Ids are permanent once released; slider numbers are the UI's addressing scheme (`sget(n)`).
4. **UI** in `rust/satcomp-plugin/src/gui/ui.rs`: `State::new` meta table (mode/snap/step), `fmt()` for the readout,
   then the widget in `frame()`. Same logical 560x336 grid.
5. **Validate**: `cargo test`, `cargo xtask bundle satcomp --release`, pluginval (below), then the owner tests in REAPER.
   Nothing counts as verified until they have.
6. **A bug that exists in both builds?** Fix it in Rust; mention the JSFX still has it unless asked to touch it.

Known intentional divergences (Rust vs the archival JSFX): internal smoothing on Drive / Bias / Makeup / Mix / Sat Mix
(`Engine.smoothing`, set false for null tests); Gain Match is on/off (Auto is retired); presets and the window
scale exist only in the plug-in; the **Custom waveshaper** (shaper 14, pencil draw view, `Curve` in `satcomp-dsp/src/shapers.rs`) is Rust-only, not in the JSFX; the sat level-match result is written by the UI thread (audio thread cannot set params).

## Colour schemes
`docs/colorthemesV2.svg` (+ `.png`) is the design source (dark swatches on the left, light on the right, 20 rows); `docs/colorscheme.md`
is its text export, now **edited by hand by the owner** (e.g. Sonar BG #000000) and the source of truth; `PALETTES` in `satcomp-ui/src/canvas.rs` is `(name, dark, light)` generated from it by `tools/gen_palettes.py`. Row names came from the owner's layer list; the second
"Magenta" row (purple #240132) is called **Midnight** here (its pre-0.5 name) to keep names unique. **Check with the owner.**
Persisted as `palette-v2` (index into this table, default -1) + `light-mode` (bool). The legacy `palette` index (pre-0.5 table order) is
migrated once in `ui::initial_palette` (old White = Mono light; old Bananas/Apricot/Berry/Matcha were light-BG schemes). Only append new schemes.
Light mode: double-click the header icon (single click = next scheme, applied after a 0.3 s double-click window) or `MODE:` at the top of the
scheme menu (right-click the icon). Not verified in REAPER (clicks go through the host's mouse events).

## Git convention
- **Commit as you go, in small layers** so `git diff`/`git log -p` reads cleanly: one concern per commit, typically
  DSP -> params/presets -> UI -> docs/version. Each commit should build and pass `cargo test`; if a layer can't
  (e.g. DSP crate changes before the plug-in is adapted) say so in the message.
- Attempts that did not fix the problem still get their own labelled commit ("attempt, NOT fixed") so they are easy to revert.
- Messages: `area: what and why`, area = `dsp` / `plugin` / `gui` / `docs`. Commits end with the `Co-Authored-By` line.
- **Never rewrite or otherwise edit existing git state without asking the owner first**: no amend, rebase, reset,
  force-push, history edits, tag moves, config or remote changes. Adding new commits is fine without asking.

## Repo map

| Path | What |
|---|---|
| `SatComp.jsfx` | prototype, v0.3 |
| `docs/` | this file, HANDOFF, PARAMETERS, TEST_CHECKLIST, colorscheme (`docs/internal/`, `docs/crashlogs/` and `docs/feedbacknotes/` are the owner's working files, not tracked) |
| `proto/` | numpy reference scripts |
| `rust/satcomp-dsp` | DSP blocks + the SatComp engine + tests. `Engine::begin_block(n)` = JSFX `@block`, `tick` = `@sample` (see Architecture) |
| `rust/satcomp-ui` | shared egui toolkit: `canvas` (drawing, 20 palettes, font list), `kit` (`Kit` interaction state + `Widgets` trait), `fft`, `init_ctx` + the embedded fonts in `assets/fonts/` |
| `rust/satcomp-plugin` | nih-plug shell (`lib.rs`), generated `params.rs`, `presets.rs`, `gui/{ui,mod,golden}.rs` + `gui/ui/{scope,theme}.rs` (the SatComp pages), `presets/*.json` (factory bank) |
| `rust/satxcomp-dsp` / `rust/satxcomp-plugin` | SatXComp (4-band multiband): `XEngine`, crossover, strips; shell + generated `params.rs` (`tools/gen_xparams.py`) + editor |
| `rust/satlim-dsp` / `rust/satlim-plugin` | SatLim: `LimEngine` (sat -> clip -> true-peak limiter -> out gain); shell + generated `params.rs` (`tools/gen_lparams.py`); presets `*.satlim` |
| `rust/vendor/nih_plug_egui` | patched copy (see below) |
| `rust/xtask` | `cargo xtask bundle satcomp --release` |
| `rust/tools/gen_params.py` | generates `params.rs` |
| `rust/satdiff-dsp` / `rust/satdiff-plugin` | SatDiff (released with 0.5.3): `DiffEngine` (sat -> out gain -> optional true-peak limiter; rotator and diffusor follow); shell + generated `params.rs` (`tools/gen_dparams.py`); presets `*.satdiff` |
| `rust/sateq-dsp` / `rust/sateq-plugin` | SatEQ (0.5.4): SUM / SIDE sets of 7 bands with saturator and dynamics per band; shell + generated `params.rs` |
| `rust/satfilt-dsp` / `rust/satfilt-plugin` | SatFilt (0.5.4): filter families, saturator stages, scenes, colour fx, modulators (`lfo.rs`); shell + generated `params.rs` and `satfilt-dsp/src/spec.rs` (`tools/gen_fparams.py`); presets `*.satfilt` (format version 2: DRIVE in %) |
| `rust/satcomp-cli` | the `satcomp` command line (experimental in 0.5.4, `docs/CLI.md`); `tools/cli_parity.py` checks it against the CLAP builds |
| `docs/manual/<Plugin>/`, `docs/manual/tools/` | manual sources and PDFs, layout rules in `docs/manual/CONVENTION.md`; `tools/build.py` (Fira Sans, figures from `figure_specs.py`, screenshots from `docs/screenshots/<release>/`) |
| `rust/tools/gen_xparams.py` / `gen_lparams.py` / `gen_dparams.py` | generate the SatXComp / SatLim / SatDiff `params.rs` (note: `gen_lparams.py` is behind the committed SatLim `params.rs`, which gained `from_defaults` by hand) |
| `rust/tools/wavdiff.py` | null-test two WAV renders (peak/RMS of the difference); see Regression nets |
| `rust/tools/gen_palettes.py` | rewrites `PALETTES` in `satcomp-ui/src/canvas.rs` from `docs/colorscheme.md` |

## Architecture (0.5.2): blocks, then products

The engine is built from reusable blocks in `satcomp-dsp`; `Engine` (the SatComp product) only wires them and owns the output
stage, the two level-match state machines and the meters the UI reads. Blocks are stereo, f64, allocation-free in the audio path.

| Block | File | Does |
|---|---|---|
| `Saturator` | `saturator.rs` | HP/LP split, shaper LUT + 1x/2x/4x oversampling, DC block, tone, mix, SAT OUT; reports latency and its output level |
| `Compressor` | `compressor.rs` | detector (peak/RMS, low cut, FF>FB, external key + KEY MIX), `GainComputer`, ballistics, auto release, GR distortion; the detector listens to one signal and the gain is applied to another (lookahead is the caller's) |
| `KeyInput` | `keyinput.rs` | external key gain > HP > LP > delay aligned with the saturator latency |
| `EqSection` | `eq.rs` | one 5-filter stage (`EqBank`) with a smoothed enable crossfade and output gain |
| `Delay` / `StereoDelay` | `delay.rs` | const-generic power-of-two ring; `advance()` every sample, `put()` optionally, `tap(d)` |
| helpers | `level.rs` | `one_pole`, `ms_step`, `Matcher` (3 s average), dB constants |

Parameter slices: `Params` stays the flat SatComp parameter set (the UI and plug-in use it); `Params::sat()` / `Params::comp()` give
the per-block `SatParams` / `CompParams`. A new product builds its own block params directly. `Engine` keeps its public fields
(meters, match, scope, tap) as a facade and mirrors a few block meters (`sms`, `sat_blk`) per tick.
SatXComp = a crossover + 3 x (Saturator -> Compressor) + `EqSection`s; SatEQ = EQ bands with `Saturator` in series or parallel
(dynamic EQ would use `Compressor`'s detector and `GainComputer` without its gain stage). Plan: all three live in this repo.

UI: `satcomp-ui::kit::Widgets` provides `cell`, `cell2`, `cell_o`, `btn`, `sqind`, `sq_tog` and slot addressing; the plug-in's per-frame
`Gui` implements it (slot -> `ParamPtr`, value text, host context, edit mask) and `State` derefs to `Kit`, so page code reads
`self.mx` / `self.press` as before. **Not yet shared** (still in `satcomp-plugin/src/gui/`): menus, About/Appearance pages, theme editor,
preset bar and `presets.rs`, scope, resize grip. They only need the param table, `Shared` and the persisted settings, so they move
the same way when SatXComp needs them.

## Regression nets (added 0.5.2), run before and after any refactor

- **Audio golden** (`satcomp-dsp/tests/golden.rs`, scenarios in `tests/golden/scen.rs`, fixture `golden.txt`): 101 scenarios (all shapers x
  oversampling, comp/EQ/sidechain/bypass/delta/match variants, ragged blocks, `tick` API, automation, other sample rates), audio and
  meter telemetry hashed bit-exactly (tolerance 1e-9 on rms/peak where the platform libm differs). The fixture was recorded from the
  **v0.5.1 tag**. `cargo run --release -p satcomp-dsp --example golden -- render <dir>` writes the audio (.f32) and telemetry per scenario;
  `-- diff <dirA> <dirB>` reports max |diff| and differing samples. To compare against a release: `git archive <tag> rust/satcomp-dsp | tar -x -C <tmp>`,
  copy `tests/golden/scen.rs` and `examples/golden.rs` in (they only use the public `Engine`/`Params` API), render both, diff.
  Re-record (`-- record`) only when the sound is *meant* to change, and say so in the commit.
  **Limiter note (0.5.2):** the fixture was re-recorded when the output limiter arrived, because it adds a constant delay (reported PDC)
  even when off. The change was verified first: baseline renders from HEAD~ vs the new build, `-- diff <base> <new> <shift>` with the shift =
  that rate's limiter latency (104 samples at 48 kHz, 98 at 44.1 kHz, 176 at 96 kHz, 65 at 22.05 kHz). Everything is bit-identical except
  the first ~120 ms of delta / sidechain-solo and the bypass level tracking, whose *control* timing now runs 2 ms ahead of the audio.
  `Params::default()` has `lim_on: false` (the plug-in's own default is on), so bare-engine scenarios do not limit.
- **UI golden** (`satcomp-plugin/src/gui/golden.rs`, fixture `golden.txt`): runs the real frame function headless against a fake host,
  scripts 460 frames of mouse input and hashes each frame's draw commands plus the host parameter writes. Meters and the spectrum tap
  get deterministic fake telemetry. Limits: nih-plug keeps parameter setters crate-private, so values are not echoed back (params stay at
  defaults) and the scope ring is not fed. The header version is fixed under `cfg(test)`. `UI_GOLDEN_OUT=<file> cargo test --release -p satcomp ui_`
  writes the hashes instead of comparing (use it to record, or to diff a baseline checkout against the working tree).
  An intended UI change (text, layout) legitimately changes frames: diff the label lists, check only the expected frames moved, then re-record.
- **In-host null test between releases** (what the owner does in REAPER): render a loop with the old version installed (offline render, 32-bit float,
  no dither, same project/preset), install the new bundle, render again, then `python3 rust/tools/wavdiff.py old.wav new.wav` (expect IDENTICAL,
  or at most about -140 dBFS of rounding noise). A refactor-only release should pass; anything louder means the sound changed.
- Both nets: do the baseline in a separate `CARGO_TARGET_DIR` (Dropbox syncs `rust/target`).

## Commands (from `rust/`)

```
cargo test                                         # DSP unit tests, audio golden, UI golden, preset tests
cargo run --release -p satcomp-dsp --example bench   # DSP CPU per config (0.5.1: all under 1% of one core at 48 kHz)
cargo xtask bundle satcomp --release               # target/bundled/satcomp.vst3 + .clap
cargo xtask bundle-universal satcomp --release     # macOS arm64 + x86_64 (needs both rustup targets)
/Applications/pluginval.app/Contents/MacOS/pluginval --strictness-level 5 --validate target/bundled/satcomp.vst3
cargo build -p satcomp --features standalone --bin satcomp-standalone --release
target/release/satcomp-standalone --backend dummy  # opens the editor in a plain window
```
Screenshotting the standalone: list the window id (CGWindowListCopyWindowInfo, e.g. a small Swift script), then
`screencapture -x -o -l <id> out.png`. Capture the window only, never the whole screen.
Install for REAPER: copy the bundles to `~/Library/Audio/Plug-Ins/VST3/` and `.../CLAP/`.
`clap-validator` is not installed yet.

## Release (v0.4 freeze)
- macOS: universal VST3/CLAP built and pluginval-checked locally (ad-hoc signed by xtask, not notarized).
- Windows: cannot be built here. `.github/workflows/build.yml` builds macOS universal + Windows x64 on push, and on a
  `v*` tag zips both and attaches them to a GitHub release. **The Windows build and the first CI run are untested**;
  check them (and load the DLL bundle in a Windows DAW) before announcing it.
- **Release convention (from 0.5.1):** write `docs/releases/<tag>.md` first (fixed / new / notes / compare link), update the in-plugin
  `CHANGELOG`, README, this file and `docs/screenshots/<release>/*.png`, bump the crate versions, push `main`, then push the annotated tag.
  The release job uses that file as the release body; `.github/workflows/release-notes.yml` re-applies the files to existing
  releases when they change (or via manual dispatch). Verify the release page (assets and description) afterwards.
- **Several plug-ins, one repo (decided 2026-11-11):** each plug-in has its own version in its `rust/<name>-plugin/Cargo.toml`
  (SatComp 0.5.x, SatXComp and SatEQ start at 0.1.0). Tags: `vX.Y.Z` = SatComp and the **whole-suite bundle** (builds every plug-in that
  exists; the release page lists all zips, which are named with each plug-in's own version, e.g. `SatXComp-v0.1.0-macOS-universal.zip`);
  `satxcomp-vX.Y.Z` / `sateq-vX.Y.Z` = just that plug-in on its own release page, so a sibling fix never forces a SatComp version bump.
  The first release (`v0.5.2`) is the bundle of all three. Notes for a plug-in tag live in `docs/releases/<that tag>.md`; a bundle's notes
  carry a table (plug-in, version, changed or unchanged). The `plan` job in `build.yml` maps tag -> plug-ins; matrix = plug-in x (macOS universal, Windows x64).
  A framework change (`satcomp-dsp`, `satcomp-ui`) only needs a release of the plug-ins whose audio/UI golden moved.
- Docs for users: `README.md`. `LICENSE` is GPL-3.0 (copied from the nih-plug checkout, the standard FSF text).

## Identity (never change after release)
VST3 class id `TrtSatCompPlugin`, CLAP id `com.trirat.satcomp`, vendor `thomchantra`, parameter ids in `params.rs`.
The JSFX `desc:` is also identity (still `SatComp`; ask before changing).

## Gotchas: JSFX / EEL2
- **Thread safety:** `@gfx` runs on its own thread and function params / `local()` vars are shared static storage.
  Audio code and UI code must not call the same function (UI copies are `u_*`, `gcomp_u`, `lutf_u`; audio-side EQ decode is `a_*`).
- **Identifiers are case-insensitive** (`eqR` == `eqr`); this once overwrote a pointer and caused +60 dB spikes.
  Scan for names differing only by case after every edit.
- Deep nested ternary chains break (26 deep left sliders unwritable): keep dispatch chains <= 10.
- No exponent literals (`1e-30`): write the decimals out.
- Sliders added to old projects can load as 0: only append new sliders, tell the owner to re-set defaults once.
- `%` truncates to int. `gfx_clear` colour = `r + g*256 + b*65536`.
- Do not change `desc:`. Edits that appear on disk are usually the owner tweaking `pick_font()`: re-read before editing.
- No JSFX compiler outside REAPER: nothing JSFX is verified until the owner loads it.

## Gotchas: Rust / nih-plug / egui
- **All parameter ranges must stay `Linear`.** The UI reads and writes plain values through `ParamPtr` normalized values
  (`min + (max-min)*norm`); a skewed range silently breaks every cell.
- `Engine::set_params` applies derived values immediately (latency must be valid before the first block).
  Keep `tick` allocation-free; the spectrum tap is a lock-free atomic ring (`TapRing`).
- Audio thread cannot set parameters: measurement results go through `Shared` atomics and the UI thread writes them
  (`sat_result_new`). Gain-match trim is persisted (`match_trim`), the palette and preset name too.
- Meters: audio thread `fetch_max`, UI `swap(0)`.
- **Vendored `nih_plug_egui`** has two patches: `EguiState::set_requested_size` is `pub` (aspect-locked resize), and
  `queue.resize` gets physical pixels (Retina resize bug). Re-apply if the crate is ever updated (`vendor/README.md`).
- egui draws text lower than REAPER does: `TEXT_LIFT_EM` (0.28) and `FONT_SCALE` (0.86) in `satcomp-ui/src/canvas.rs` were measured
  from side-by-side screenshots. Re-check them if the font or the JSFX sizes change.
- Layout is the JSFX grid (560x336 logical units, 25% scale steps); text and lines snap to device pixels.
  Default window 700x420 (125%), min 100%, max 250%, corner grip + scale button.
- Presets: parameter-id JSON; Bypass and Gain Match are never stored; factory bank = `presets/*.json` embedded at build;
  user files `*.satcomp` in `~/Library/Application Support/SatComp/Presets` (`%APPDATA%\SatComp\Presets` on Windows).
  File dialogs (`rfd`) block the UI and are untested inside REAPER (macOS) and on Windows.
- Dropbox syncs `rust/target/`: move it out (`CARGO_TARGET_DIR`) or mark it ignored.
- **Windows builds must come from a Windows machine** (GitHub Actions `windows-latest`); no cross-compile. Not set up yet.
- GPL is fine for this project; `nih_plug_egui` is ISC, the six UI fonts are OFL (keep the licences with any distribution; sources and licences in `Fonts/`, only the embedded TTFs under `satcomp-ui/assets/fonts/` are built in).

## Benchmark host: plugbench (2026-11-16)

`rust/tools/plugbench` (its own cargo project, not in the workspace, not built by CI; macOS / Unix) is an offline host that loads our CLAP builds and the Cockos ReaPlugs (VST2) and times every block on one thread with real audio. Build and run from `rust/tools/plugbench`: `cargo build --release --offline`, then `./target/release/plugbench run ../../../wavtest/cw_amen18_178.wav 512 20` (audio, block size, seconds; the cases are in `suite()` in `src/main.rs`) or `plugbench list <plug-in>` for parameter names; `PLUGBENCH_CASE=text` runs only the cases whose label contains the text (repeat one measurement: the suite itself wobbles by 10-13 % on single cases, always repeat before calling a regression). Bundle the plug-ins first (`cargo xtask bundle <name> --release`, the suite reads `rust/target/bundled/*.clap`), and put the Cockos dylibs in `vst/` (gitignored). Gotchas learned: (1) the ReaPlugs on macOS ask the host for every SWELL function by name through the audioMaster callback (opcode 0xdeadbeef, index 0xdeadf00d) and refuse to load otherwise; the host answers with a no-op stub; (2) their float entry points are empty stubs, the DSP is `processDoubleReplacing` (REAPER calls that one); (3) ReaComp has 4 inputs (sidechain): pass silence; (4) on a busy laptop report the MEDIAN block time, the mean and the worst block are dominated by scheduling stalls; (5) ReaLimit refuses to load outside REAPER (it queries REAPER's extension API). VST3 (added 2026-11-16, hand-written host over raw COM vtables, no extra crates; `.vst3` bundles in `vst/` or ours in `target/bundled`): (6) JUCE plug-ins have a separate controller and report **0 parameters until the component and the controller are linked through IConnectionPoint** (IID `70A4156F-6E6E-4026-9891-48BFAA60D8D1`); (7) the sidechain bus must be ACTIVE: TDR Molotok passes audio through untouched (0.2 us / block) with it off, so aux buses are activated and fed silence by default (`PLUGBENCH_NOAUX=1` turns that off); (8) VST3 parameters are set by the index from `plugbench list` with the display-text bisection (`d(index, value)` in `suite()`). `plugbench probe <path>` loads one plug-in, runs a sine through it and prints out peak and time (`PLUGBENCH_AMP=0.9` for a hot signal, `PLUGBENCH_INFO=1` for loader details); `plugbench check <folder>` probes every plug-in in a folder, each in its own process, so one crash does not hide the rest (use it to answer "does everything load"). Rebuild our bundles first (`cargo xtask bundle` takes ONE package: loop over satcomp, satxcomp, satlim, satdiff), the bundled CLAPs go stale quickly. Results: `docs/internal/benchmarks/2026-11-16-plugbench-vst3.md`. First results: `docs/internal/benchmarks/2026-11-16-plugbench.md` (SatComp ~0.3 % of a core vs ReaComp 0.06 %, SatXComp ~1.9 % vs ReaXcomp 0.16 %, SatLim ~0.85 %).

## SatXComp optimisation (2026-11-16)

Profile first (`cargo build --profile profiling --example xbench -p satxcomp-dsp`, run a long variant, `sample <pid> 10 -file out.txt`; mark the hot functions `#[inline(never)]` temporarily, everything else is inlined into `process_sc` and shows as one blob). SatXComp cost was dominated by padding: `xover::fill` pads every filter chain to `MAX_SEC` = 8 sections with the identity and the crossover and each band's `Confine` ran all of them every sample (~250 biquads / sample, ~25 real at the default 24 dB slope). Done, each its own commit: (1) both keep `act` = the length up to the last section that is not the identity in the current OR the target coefficients (`xover::active_len`; sections that drop out are zeroed); (2) a band skips `Confine` while its saturator is off (`Saturator::is_on`) and every filter state is < 1e-12 (`confine_idle`, coefficients snapped to target while idle); (3a) the compressor skips the `ln` below the knee (`lv_floor`) and the `exp` when the gain does not change (bit-exact). Result in plugbench (amen18, 512): SatXComp defaults 1.93 -> 0.60 % of a core, compressing 1.85 -> 0.80, compressing + drive 30 % x1 2.62 -> 1.69, x4 4.26 -> 3.16; SatComp and SatLim unchanged. Audio: identical to the old code to the DENORM constant (1e-28) in every `xbench` variant, except ~3e-5 peak (-70 dB re the signal) for ~2 blocks after an automated slope change (the old code ran leftover filter state through the identity padding while `Confine` glided between slopes).

**Tried and dropped (3b):** a polynomial `exp` and an atanh-series `ln` in the compressor: audio differs by 1 f32 ulp (1.2e-7) but there is no speed gain on Apple Silicon (libm is as fast), so the shared compressor keeps the std functions. Not done: meters once per block instead of ~21 `ms_step` per sample, L / R in one SIMD register for the biquads. What remains is mostly the saturator itself (~25 us per band at x1, ~45 at x4), the output limiter (left alone on purpose: screening limiter at 4x / 64 taps) and the compressor.

**xbench** (`rust/satxcomp-dsp/examples/xbench.rs`): `cargo build --release --example xbench -p satxcomp-dsp`, then `target/release/examples/xbench <16-bit wav> [secs] [variant]` times the engine alone per ablation variant (same number as plugbench). Regression net around any DSP change: `XB_DUMP=dir xbench in.wav 5` before and after (from a worktree of the old commit: pass an absolute wav path, wavtest is gitignored), then `xbench cmp dirA dirB` prints max / RMS difference per variant (variants include mixed slopes, solo + delta, automated crossover and slope changes, drive switched on / off). Results: `docs/internal/benchmarks/2026-11-16-satxcomp-optimisation.md`.

## Saturator audit (2026-11-16, the shared core: satcomp-dsp `Saturator`)

Measured with `satbench` (`rust/satcomp-dsp/examples/satbench.rs`, one stereo saturator, same dump / `cmp` regression net as xbench; run it from `rust/`: `cargo build --release --example satbench -p satcomp-dsp`). At x1 the saturator is already cheap (11 us per 512 samples, 0.1 % of a core); the cost is in oversampling and in two side paths. Done, each its own commit: (1) **halfband stages** (`halfband::Hb<K, N>`): linear double-write history buffers (no masked ring indexing), symmetric taps folded pairwise, four independent accumulators; the old implementation is kept in the tests as `RefHb` and the new one matches it to < 1e-12 for both lengths; x2 50 -> 22 us, x4 58 -> 37, x8 88 -> 68; (2) **odd shapers skip the even-part chain**: 7 of the 15 factory shapers (Soft, Rational, Atan, Hard, Tri Fold, Sine Fold, Crossover) have no even part (<= 1e-16); `ShaperLut::is_odd` (cached when a table is committed or a morph ends), `Saturator::even_skip` set per block when the table is odd AND the even-part down-filters (`ove`) have rung out (< 1e-12), so the tail of a previous asymmetric shaper plays out as before; Soft x4 38 -> 21 us, Tube (the default) unchanged; (3) **SatDiff's DC tracker** (`dc_comp`, on by default there) cost 199 us while drive / bias / shape moved (13 us still): it evaluated all 512 history samples through two tables per channel every 16 samples; now every 2nd sample (`DC_STRIDE`) every 32 samples (`DC_EVERY`): 65 us, sub-20 Hz error vs a reference tracker (full history, every sample) -41.5 dB re the signal on music (-48 before), thump test unchanged (<= 0.00002). **Lessons:** judge the tracker on music, not on a sine (stride 8 looked perfect on the 110 Hz test sine and was -30 dB on the amen loop); at stride 2 the look interval matters (every 16: -47.5 dB / 111 us, every 32: -41.5 dB / 65 us), at stride 4 or more only the stride does; a looser "has it moved" threshold bought nothing measurable and cost accuracy, so it stays 1e-9. plugbench (amen18, 512): SatComp x4 + drive 102 -> 81 us, SatXComp compressing + drive x4 367 -> 290, SatLim limiting + drive x4 270 -> 229, SatDiff drive 50 % x4 120 -> 94 (x1 with the default Tube shaper unchanged). Left: in a band the saturator costs ~25 us at x1 against 11 isolated (Confine, the per-sample `ms_step` meters, delays), asymmetric shapers still pay for the even-part chain, the SatDiff tracker is still ~5x its idle cost while a control moves.

## Gotchas: Linux (REAPER on X11, found 2026-11-15 on Linux Mint, REAPER 7.85, PulseAudio, 512-sample blocks)

Linux builds are built on a laptop (or CI, ubuntu-22.04) from `rust/`: `cargo xtask bundle <plug-in> --release`; install = copy `target/bundled/<name>.vst3` (a folder on Linux) to `~/.vst3`. Release builds are stripped (`strip = "symbols"`): for a gdb backtrace with names build with `--profile profiling` (debug symbols, not stripped). Helper scripts for zip / build / install live in `docs/internal/scripts/` (local, gitignored): `mac-zip.sh`, `linux-build.sh`, `win-build.bat`.

1. **Frozen REAPER UI (critical, fixed).** Several plug-ins in one FX chain, floating windows, cycling the selection in the FX list: REAPER's whole UI froze, audio kept playing. gdb (`sudo gdb -p $(pgrep -x reaper) -batch -ex "thread apply all bt"`; needs sudo or `kernel.yama.ptrace_scope=0`): the main thread sat in baseview's `open_parented` waiting (futex) for a new window thread, whose peers were stuck in Mesa DRI3 (`xcb_wait_for_special_event`, infinite poll), one inside `glXMakeCurrent` holding libGLX's **process-wide** lock, so the GL threads of every plug-in were blocked. Root cause: baseview's X11 `WindowHandle::close` only sets a flag (its own FIXME); REAPER destroys the parent X window while the old window thread is still drawing into it, and Mesa waits forever for a Present event of a drawable that no longer exists. Fix = vendored baseview in `rust/vendor/baseview` (`[patch]` in `rust/Cargo.toml`, details in its `SATCOMP_PATCHES.md`): close waits (max 1.5 s) for the window thread to tear down, open waits at most 4 s, the GLX context is destroyed (upstream leaked one per editor open) before the display closes, `swap_buffers` ignores X errors of a destroyed drawable. Plus the GL swap interval defaults to **off** on Linux (`SATCOMP_VSYNC=0|1` overrides; baseview paces frames at 15 ms anyway). Windows and macOS use other backends and the host's own message loop (no separate window thread): not affected, but smoke-test open / float / cycle there. Never go back to upstream baseview without re-applying these.
2. **Block delivery is bursty, so nothing may animate from a per-block `store`.** With 512-sample blocks through PulseAudio (~100 ms output latency) blocks arrive faster than frames and in bursts. Anything the audio thread `store`s once per block (the old saturator dot, comp-viewport dots, diff bar, morph line) moved "drunkenly" on Linux. Rules: (a) scrolling views of a chunked ring (scope, SatDiff scope wipe) read at the head of a `ScrollClock` (`satcomp-ui/src/scroll.rs`: constant speed, never ahead of written data), never at the newest sample; (b) animation values go into `MeterRing` (6 channels per 2 ms bucket, filled next to the scope ring in each engine) and are replayed by `MeterReader` (`satcomp-ui/src/meter.rs`; peak channels get their decay in the UI, state channels pass through; `Gui::meter_tick` once per frame, `mval(c)` to read); (c) peak meters stay `fetch_max` + `swap(0)` with UI-side decay (VU, GR: those were always fine). A smoothing filter between block stores (tried: `Glide`, removed) does NOT fix it: the arrival times themselves are irregular.
3. **A UI write reaches the parameter only after the host's round trip.** nih-plug (VST3 `perform_edit`, CLAP event queue) does not set the value locally while audio runs; the host returns it inside a later audio callback (a block or more, ~100 ms on Linux). So (a) sliders / readouts / plot markers read `Kit::sget`, which returns the editor's own last write for 0.6 s (`Kit.pend`); (b) viewports (waveshaper plot, EQ, crossover) draw from `State::live_dsp`, which takes the snapshot from `to_dsp_over` while a write is pending. Do not set the real parameter locally instead: late host echoes of older values overwrite it (rubber band) and the audio would see unconfirmed values. nih-plug has no public setter (`set_normalized_value`, `ParamMut` are crate-private); `to_dsp_over` builds a throw-away parameter set through the public constructors. **`rust/tools/gen_shadow.py` writes it into every `params.rs`: run it after any `gen_*params.py`** (and `gen_params.py` / `gen_lparams.py` have drifted from the committed params.rs: regenerating them blindly drops the defaults-file support).
4. **Fake-host tests never echo writes.** A smoke test that needs a written parameter to persist (e.g. SatDiff's draw view closes when the shaper is no longer CUSTOM) must start with it set via `Rig::with_params`.
5. **A BSOD seen on Windows (Ableton, SatLim, switching the scope SRC, not reproducible) is a kernel / GPU-driver crash, not our code** (user-mode code cannot blue-screen Windows). Ask for the bug-check code and faulting driver (Event Viewer > System > BugCheck, or `C:\Windows\Minidump` with BlueScreenView) and the GPU + driver version before changing code.
6. **Size UI arrays by the real constant** (SatXComp has `NB = 4` bands, an array sized 4 for "1 + 3" panicked in the smoke tests), and run the whole workspace with `cargo test --workspace --no-fail-fast` (without the flag a failing crate hides the ones after it).
7. **Regression nets move on purpose here.** SatComp's UI golden (`gui/golden.txt`) was regenerated three times for these fixes. The proof used each time: temporarily bypass the new path (read the old atomics / skip the pending value / use plain `to_dsp`) and check the previous fixture matches exactly, then regenerate with `UI_GOLDEN_OUT=/tmp/g.new cargo test -p satcomp ui_matches_golden_fixture`.

## Custom waveshaper (v0.4)
- Shaper 14 = a user curve: <=10 points (x=-1 and x=+1 fixed in x, y editable, up to 8 interior), monotone cubic
  (Fritsch-Carlson) so it never overshoots, flat beyond +-1 (= hard clip). Baked into the same 4097-point LUT as the
  other shapers, so drive/bias/oversampling behave identically.
- Stored as persisted `custom_curve` (not an automatable parameter) and as optional `curve` in preset files
  (absent = linear, so loading a preset always replaces the curve). Edit view: pencil icon in the sat plot; click empty =
  add + drag, drag = move, double-click = remove; view is drive-independent (unity input).
- Gotcha: parameter writes land in the host a frame or more later, so UI code must not read a parameter right after
  `click_set` and expect the new value (the draw view's auto-exit waits until it has seen shape 14).
- Not covered by tests: the mouse interaction (verified by screenshot only until tried in REAPER).

## Header, About page, preset marker (v0.4)
- Version: the header and About page read `CARGO_PKG_VERSION` (`version_short()` in `gui/ui.rs`), so bumping the crate
  version is the only edit. All three crates (`satcomp-dsp`, `satcomp-ui`, `satcomp-plugin`) are 0.5.2.
- Clicking the title toggles the About page (`State.about`: 0 closed, 1 about, 2 changelog, 3 appearance). It replaces the tab row, viz
  row and cells; the header, meter and right column stay live. Copy lives in `ABOUT_TEXT` / `CHANGELOG` (source text:
  `docs/abouttextcopy.md`). Changelog entries: newest first, one short sentence per bullet, no em dashes. About and Changelog text live in a row-based scroll box (`scroll_rows`: wheel = 3 rows, draggable thumb on the right, rows culled whole since the canvas has no clipping); scroll position resets on tab change.
- `tools/gen_palettes.py` (run from `rust/`) rewrites `PALETTES` from `docs/colorscheme.md`; edit the md, then run it.
- The signal-flow diagram is illustrative: dot size follows the live output level, and pre-compressor segments add the
  gain reduction back. There is no per-stage metering in the engine.
- Preset marker: the name is shown as `*NAME*` when any stored parameter or the custom curve differs from the loaded
  preset (`is_modified`, cached by name, 0.6 s settle after a load because host writes land late).
- VST3 vendor string is `thomchantra` (`lib.rs` `VENDOR`). REAPER caches the vendor from the first scan, so an older
  "(Trirat)" label needs Preferences > Plug-ins > VST > Clear cache / re-scan.

## 0.5.1 notes
- **Thump on FX enable / refocus:** REAPER rebuilds the engine on every enable. `Engine::new` consumed the one-shot `snap` on
  default params, so the first real `set_params` glided and the shaper table morphed from shape 0. Fixed with `first_set`
  (snap + no LUT fade), a pre-settled oversampler and a primed DC blocker (`dc_warm`). Test: `fresh_engine_with_bias_has_no_startup_thump`.
- **Appearance tab + theme editor** (`gui/ui.rs`, `gui/ui/theme.rs`): fonts are `ui-font` (index into `FONT_NAMES`, append only).
  Theme editor = the INIT page drawn as a dummy (State holds `dummy_params` / `dummy_shared`; widget input is masked, `sset` is a
  no-op while `edit` is Some) with the comp area replaced by the editor cells; HSV picker and an on-screen keyboard overlay the
  compressor plot. **REAPER turns typing in plug-in windows into its own hotkeys and an osascript prompt did nothing there, so
  all text entry is on-screen.** User themes: `themes.json` beside `Presets/` + `custom-theme` (name|hex) in the project; scheme
  index >= 20 = user theme.
- **Scope** (`gui/ui/scope.rs`, `ScopeRing` in `engine.rs`): 2 ms buckets (output peak, peak with GR added back) in a lock-free
  ring; settings packed in `scope-v3`. Sidechain row is hidden while the scope shows.
- **Perf (0.5.1 audit):** DSP 0.26-0.63% of one core (`cargo run --release -p satcomp-dsp --example bench`); the audio thread no
  longer blocks on the custom-curve mutex (`to_dsp_rt`). GUI: ~9-12% of a core at 60 fps in the standalone, of which our drawing
  is ~2% and the GL buffer swap is most of the rest. Many open editors at once are untested (see Open / next).

## Sidechain (v0.5)
- Spec in `PARAMETERS.md` (SIDECHAIN). Params 63-66 (`sc_on` is an OPTIONAL preset value: saved, applied only if the preset carries it); layouts = stereo + aux "Sidechain",
  then plain stereo (`lib.rs`). Engine: `process_sc(l, r, Option<(&[f32], &[f32])>)`; `None` = no bus = internal detector.
  `tick_sc` / `sc_solo` / `mn_lv` in `satcomp-dsp/src/engine.rs`; tests `sidechain_*`.
- Solo (`Shared.sc_solo`) and the red-button hint (`Shared.sc_bus`, optimistic true until the first block) are UI atomics.
- **Unverified in a host:** how REAPER shows/routes the aux pins, pluginval with the aux layout, Windows. Nothing ran in REAPER yet.

## Open / next
- **Multi-instance GUI load (deferred from 0.5.1):** with several editors open the GL swaps at 60 fps add up. Test in a real
  session first; likely fix = repaint ~20 fps when idle (no signal, no mouse) and 60 fps otherwise, possibly pause when the
  window is not visible. Also unmeasured: Windows.
- ~~Next session, idea 1: sidechain.~~ Done in 0.5 (see above); original brief: Add a second stereo input (nih-plug aux input) that feeds the detector, whole band,
  with HP/LP filters to taper it. Needs: audio layout change (main 2in/2out + aux 2in), an engine detector source switch,
  params (sidechain on, SC HP, SC LP) appended to `gen_params.py`, a UI home for them, and a listen/monitor option.
- **SatXComp** (3-band multiband, UI draft `docs/satxcompdraft1.png`) and **SatEQ** (5-band EQ with the waveshaper, series/parallel, later dynamic EQ) are planned as sibling plug-ins **in this repo/workspace** (decided 2026-11-10): new `satxcomp-plugin` / `sateq-plugin` crates on the shared blocks and `satcomp-ui`, own VST3/CLAP ids and preset folders, per-product tag prefixes. See Architecture for what is already shared.
- Owner heard a click while drawing/switching shapers and when the plug-in window regains focus. Fixed what is
  identifiable (table morph on shape/curve change, no allocation in `Curve::from_points` on the audio thread);
  **the focus-regain click is unconfirmed**: retest, and if it persists look at the UI/host param traffic on focus.
- Null test against JSFX renders (REAPER offline render of sweep / noise / drum loop at fixed settings, compare with
  `smoothing = false`).
- Owner supplies hand-tuned presets for `rust/satcomp-dsp/presets/`.
- **Resize grip is still broken** (drag causes a stutter/scaling loop; two fix attempts, last = `80cd756`). Use the size dropdown (right-click grip). Revisit: commit-on-release with a ghost outline is the fallback design. File dialogs still need an owner test in REAPER. `clap-validator`, GitHub repo + CI (mac + Windows), signing/notarization.
- Not done: preset rename/delete. AU (clap-wrapper) is shelved indefinitely (owner decision 2026-11-10, no demand).
