# satcomp CLI: spec (debut in 0.5.4)

A command-line renderer for the whole family: SatComp, SatXComp, SatLim, SatDiff, SatEQ, SatFilt, SatGate and SatVerb, alone or chained, offline, headless. It is written first for agents (and scripts) that cannot listen: every run is deterministic, non-interactive and reports what it did in a form a program can read. Its output for a given input, chain and settings matches what the plug-ins render in a host at the same block size.

Status: **experimental**. 0.5.4 shipped it as source only (decided 2026-11-28). **v0.6.0 ships a beta binary** (decided 2026-12-11): CI builds `satcomp` for macOS (universal), Windows and Linux, smoke-tests it and puts it in each suite zip under `CLI/` with a README, so it can be tried without building from source. It stays experimental: flags, setting names and the JSON summary may still change (the summary carries a `schema` number for that). Steps 1-5 are built and the parity suite passes (22 / 22 bit-identical against the CLAP builds, SatGate and SatVerb included). Still to come before it leaves experimental: the owner's review, real use without breaking changes, polish (choice names still index-only for a few parameters), MIDI input, signing.

## Scope of the debut

In:
- All eight plug-ins, alone or as a series chain (the order given, like an FX chain on a REAPER track).
- Settings from preset files, factory or user presets by name, and `id=value` overrides in real units.
- An optional external sidechain file for the plug-ins that take one (SatComp, SatXComp, SatEQ, SatFilt, SatGate, SatVerb).
- Input: WAV, FLAC, MP3, AAC (`.m4a` / `.aac`). Mono or stereo, any sample rate.
- Output: WAV or FLAC. Other formats are left to tools such as ffmpeg (pipe or a second step).
- Latency compensation, an optional tail, a JSON summary, a log file and verbose console output as opt-ins.
- Discovery commands (plug-ins, parameters, presets), a dry-run check, a null-test diff and saving the chain as preset files.

Out (for now): real-time or streaming to an audio device, more than two channels, parameter automation during a render, lossy output, and the editor-only features (SAT GAIN match, the dice, scenes switched from the UI, drawing curves). Curves and scene values that are stored in a preset are data and are honoured.

## Command line

One binary, `satcomp`. The default command renders, in the style of ffmpeg:

```
satcomp -i in.wav \
  -fx sateq -p "Air.sateq" b7_gain=+2dB \
  -fx satcomp:preset=Drums_Baked thresh=-18dB ratio=4 -sc kick.wav \
  -fx satlim:ceiling=-1dB,os=x8 \
  -o out.flac
```

- `-i FILE` input (`-` = stdin). `-o FILE` output (`-` = stdout, WAV). The format comes from the extension; `--format wav|flac` overrides it.
- `-fx NAME[:k=v,...]` starts the next plug-in in the chain. `NAME` is the plug-in (`satcomp`, `satxcomp`, `satlim`, `satdiff`, `sateq`, `satfilt`, `satgate`, `satverb`).
- Settings for the current `-fx` can follow inline after `:` (comma-separated) or as separate `k=v` arguments until the next `-fx` or option.
- `preset=NAME` loads a factory preset, or a user preset from the plug-in's preset folder, by name. `-p FILE` loads a preset file (`.satcomp`, `.satlim`, ... or `.json`, the plug-ins' own format), so paths with commas or spaces need no escaping. The preset is applied first, then the overrides, whatever their order on the line.
- `-sc FILE` gives the current `-fx` an external sidechain (opt-in). SatComp's and SatXComp's sidechain switch (`sc_on`) is turned on; SatEQ has no global switch, each band picks its key with `sN_bM_dyn_ext`. SatGate and SatVerb hear the key when their gate's source is EXT (`source=ext` / `gate_src=ext`); `-sc` does not change the source. A mono key feeds both sides, a key shorter than the input is padded with silence, and a sample-rate mismatch is an error. Without `-sc`, a plug-in's sidechain input gets silence, as a host feeds an unrouted sidechain port: a preset with the sidechain switched on then compresses against nothing, exactly as it would in a host.
- Settings left unset take the plug-in's defaults (its INIT). Parameters that presets never store (bypass, gain match, solo and the like) can still be set explicitly.

Options:

| option | default | |
|---|---|---|
| `--block N` | 512 | the processing block size (output matches a host render at the same size) |
| `--tail SECONDS` | 0 | render past the end of the input (reverb tails, releases); 0 = output length = input length |
| `--tail auto[:MAX]` | | render until the output has decayed (see Tails), at most MAX seconds (default 60) |
| `--fade-out MS` | 0 | fade the output's last MS milliseconds to silence (a tail cut at a cap, a clean reverb bounce) |
| `--bits 16\|24\|32f` | WAV / FLAC input: same depth; lossy input: 24 | output bit depth (FLAC: 16 or 24) |
| `--no-dither` | off | 16-bit output is TPDF-dithered unless this is given |
| `--start T`, `--duration T` | whole file | render a part (seconds or `mm:ss.s`) |
| `--check` | | resolve the chain and every setting, print the result, render nothing |
| `--json` | off | the run summary as JSON on stdout (see below) |
| `--log FILE` | off | the same summary plus per-plug-in detail, appended as one JSON line per run |
| `-v`, `--verbose` | off | progress and the resolved chain on stderr |
| `--save-preset DIR` | | write each plug-in's resolved settings as a preset file the plug-in loads (`DIR/01-sateq.sateq`, ...) |
| `-y` | off | overwrite the output file (otherwise an existing output is an error) |

Other commands:

```
satcomp list [--json]                  the plug-ins and their versions
satcomp params PLUGIN [--json]         every parameter: id, name, unit, range, default, step, choices
satcomp presets PLUGIN [--json]        factory and user presets
satcomp diff A B [--max DB] [--json]   null test: identical, or the residual peak / RMS in dBFS and the worst sample; --max exits 4 above it
satcomp --version
```

Without `--json` or `-v` a successful render prints nothing. Errors go to stderr as one line each, naming the plug-in, the setting and the fix where one can be guessed ("satlim: unknown parameter 'treshold' (did you mean 'threshold'?)").

Exit codes: 0 done; 1 bad arguments or settings; 2 input / output error; 3 the render produced non-finite samples (the output is not written); 4 `diff --max` found a residual above the limit.

## Values

Values are given in the parameter's own unit, the way the plug-in displays it:

- dB: `-1`, `-1dB`, `+3dB`. Hz: `2000`, `2k`, `2kHz`. Time: `80`, `80ms`, `0.08s`. Percent: `30`, `30%`. Ratios: `4`, `4:1`.
- Choices by name, case-insensitive (`os=x8`, `shape=tube`, `b1_type=lshelf`), or by index.
- Switches: `on` / `off`, `true` / `false`, `1` / `0`.
- A plain number is in the parameter's unit. Out-of-range values are an error, not clamped (so typos surface).

`satcomp params PLUGIN` lists the ids, units and choices; the ids are the plug-ins' parameter ids (stable, the same ids host automation and presets use).

## Audio

- Every plug-in runs at the file's sample rate. All of the family is stereo: a mono input is processed as identical left and right channels (what a host does with a mono item on a stereo track) and written back as mono, the mean of the two (identical for every chain, since a mono input has no side signal).
- The chain's latency (the sum of each plug-in's reported latency) is trimmed, so the output lines up with the input sample for sample.
- Decoding: WAV (PCM 8-32, float) by the CLI's own reader; FLAC, MP3 and AAC by Symphonia. Encoder delay and padding are trimmed (gapless) where the file records them: MP3 (LAME / Xing header), AAC in `.m4a` / `.mp4` (the edit list ffmpeg writes, or Apple's `iTunSMPB` tag). Raw ADTS `.aac` cannot record them, so it decodes with the encoder's priming delay at the front (about 1024-2112 samples): use `.m4a` when the timing matters. An edit list stores the length on the movie's timescale, so an `.m4a` can come out a few samples longer than its source, as in any player.
- Encoding: WAV (16, 24, 32-bit float), FLAC (16, 24). Both go through one quantiser, so a 16-bit FLAC holds exactly the samples of the 16-bit WAV. FLAC from a float source without `--bits` is 24-bit; `--bits 32f` with FLAC is an error.
- The input is decoded to 32-bit float, processed in 32-bit float (the engines compute in double internally, as in the plug-ins) and only quantised at the end.

## Tails

`--tail auto` keeps rendering past the input until the output has stayed below -120 dBFS for 3 seconds, then cuts the file at the last sample above that level. The 3 seconds are longer than the gap between two echoes of the slowest delay (2 s), so a slow delay is not cut between repeats. The level is below a 16-bit file's last bit and inaudible in a 24-bit one. A chain with no tail ends where the input ends. Some tails never fall that far (a frozen loop, feedback held above 100 %, a very long VAST); those stop at the cap (`auto:MAX`, default 60 s) with a warning on stderr. The summary's `tail_decayed` is then false.

`--fade-out MS` fades the last MS milliseconds of the output with a raised-cosine half (smooth at both ends), whatever the tail: with `--tail auto:20 --fade-out 3000` a tail that is still ringing at 20 s fades over its last 3 s and ends on zero. A fade longer than the output keeps its curve, so the output is the end of it.

## SatVerb

- Everything the plug-in saves in a preset is honoured: the parameters, each member's drawn sat curve and the GATE page's drawn envelope. `--save-preset` writes them back (`.satverb`).
- **SOLO** is saved with a project, not a parameter, so it is an extra setting: `solo=2`, `solo=1+3` (inline settings are comma-separated, so slots are joined with `+`), `solo=off`.
- **No MIDI input**, as with SatGate: GATE SOURCE MIDI gets no notes (the gate stays closed), and RESONATOR TRACK MIDI does not follow anything. ARP runs at `--tempo`, and SYNC locks to the beat from the start of the file (or of `--start`).
- FREEZE and BYPASS can be set (`freeze=on` renders the whole file frozen); presets never store them. CLEAR is a momentary button and does nothing offline.
- A reverb rings past the input: give it `--tail` (or `--tail auto`), or the file ends with the input.

## Parity with the plug-ins

The CLI and the plug-ins share one parameter layer and the same engines, so for the same settings and block size the CLI's output equals the plug-in's render. A test renders each plug-in, and a chain, both through the CLAP build (`plugbench render`) and through the CLI, and requires them to match (null below -120 dBFS; the target is bit-identical). A mismatch means one side reads a setting differently, which is a bug in the shared layer.

Block size matters: some engines update their settings once per block or after a few blocks of settling, so a render at a different block size can differ slightly. The default 512 is a common host size; `--block` matches another.

## JSON summary

```json
{
  "satcomp": "0.5.4",
  "schema": 1,
  "input": {"path": "in.wav", "sr": 44100, "channels": 2, "seconds": 12.5, "peak_dbfs": -3.1, "true_peak_dbtp": -2.9, "lufs_i": -18.2},
  "output": {"path": "out.flac", "format": "flac", "bits": 24, "seconds": 12.5, "peak_dbfs": -1.2, "true_peak_dbtp": -1.0, "lufs_i": -9.8, "clipped_samples": 0},
  "chain": [
    {"plugin": "sateq", "version": "0.1.0", "preset": "Air.sateq", "set": {"b7_gain": "+2.0 dB"}, "latency": 0},
    {"plugin": "satcomp", "version": "0.5.4", "preset": "Drums_Baked", "set": {"thresh": "-18.0 dB", "ratio": "4.0:1"}, "sidechain": "kick.wav", "latency": 64, "gr_max_db": 7.5},
    {"plugin": "satlim", "version": "0.2.0", "set": {"ceiling": "-1.0 dB", "os": "x8"}, "latency": 160, "gr_max_db": 4.2}
  ],
  "latency_trimmed": 224,
  "block": 512,
  "tail_seconds": 0.0,
  "tail_mode": "fixed",
  "tail_decayed": null,
  "fade_out_ms": 0.0,
  "render_seconds": 0.21
}
```

`schema` is the summary's format version: it goes up whenever a field is renamed, removed or changes meaning (new fields do not raise it). `set` lists only what differs from the plug-in's defaults after the preset and the overrides, with values as the plug-in displays them. Meter peaks over the render, in dB (positive): `comp_gr_db`, `upward_lift_db`, `limiter_gr_db` (SatComp); `lo_gr_db` .. `hi_gr_db`, `lo_lift_db` .. `hi_lift_db`, `limiter_gr_db` (SatXComp); `clipper_gr_db`, `limiter_gr_db` (SatLim); `limiter_gr_db` (SatDiff); `dynamics_cut_db`, `dynamics_lift_db` (SatEQ, its dynamic bands); `gate_reduction_db`, `comp_gr_db` (SatGate, SatVerb: the gate's deepest cut and the COMP / OUT COMP gain reduction). `tail_seconds` is the tail actually rendered (with `--tail auto`, where it stopped); `tail_decayed` is true when an auto tail decayed before its cap, false when it hit the cap, null for a fixed tail. SatVerb's `set` includes `solo` when a slot is soloed. Object keys print in alphabetical order. `--check --json` prints the `chain` part without reading any audio. True peak reads within about 0.1 dB of ffmpeg's `ebur128`, on the high side; loudness within 0.05 LU.

## Architecture

- **Parameter layer moves into the DSP crates** (first step, all six; done before any CLI code). Each `*-dsp` crate gains a generated `spec` module: the parameter table (slot, id, name, unit, range, default, step, choices), a plain `Values` struct and `to_dsp(&Values, curves) -> Params`. The preset format (read, write, factory bank, user folder, legacy migrations) moves too, with the factory preset files. The plug-in crates keep the nih-plug parameters, the persisted UI state and the file dialogs, and build their engine settings through the same `to_dsp`. Parameter ids, slots, the preset format and saved project state do not change.
- **`satcomp-cli` crate** in the workspace: depends on the six DSP crates and the decoding / encoding crates only (no nih-plug, no egui). The binary is `satcomp`.
- **Crates:** symphonia (decoding, MPL-2.0), hound (WAV writing), a FLAC encoder (pure Rust), serde_json. All are GPL-3 compatible and need no system libraries.

## Release

- Versioned with the family (0.5.4). `satcomp --version` also prints each plug-in's version.
- **0.5.4: experimental, built from source** (`cargo build --release -p satcomp-cli`); announced in `docs/releases/v0.5.4.md` and the README.
- **v0.6.0: experimental beta binary.** The `cli` job in `.github/workflows/build.yml` builds it (macOS: aarch64 + x86_64 joined with `lipo`; Linux on ubuntu-22.04 like the plug-ins), smoke-tests it (`--version`, `list`, a generated WAV through SatEQ > SatComp preset > SatVerb > SatLim with `--tail auto` and `--fade-out`, `diff`) and zips `CLI/satcomp` (`satcomp.exe`) with `CLI/README.txt` (`docs/install/CLI-README.txt`). `make-suite.sh` unzips it into the suite zip; the macOS `.pkg` installs only the plug-ins. A failed CLI build holds a suite release. Not notarized: the README gives the `xattr` line.
- Later: out of experimental, a manual page, signing.

## Build order

1. Parameter layer into the DSP crates, one plug-in at a time, each checked by the full test suite, the UI goldens and a bit-identical CLAP render before and after.
2. CLI core: WAV in / out, one plug-in, presets and overrides, latency trim, `params` / `presets` / `list`, `--check`, exit codes.
3. Chains, sidechain, tail, partial render.
4. FLAC / MP3 / AAC input, FLAC output, dither.
5. JSON summary, log, verbose, `diff`, `--save-preset`.
6. Parity tests (CLAP vs CLI for every plug-in and a chain), CI builds, packaging, manual and release notes.

## Open

- **Done (step 2, 2026-11-27):** the `satcomp-cli` crate: WAV in / out, chains, sidechain, presets and overrides, discovery commands, `--check`, `--tail`, `--tempo`, exit codes (f69fcb6). `tools/cli_parity.py` renders it against the CLAP builds: 13 / 13 cases bit-identical. Getting there fixed `plugbench`'s CLAP host (fcfb3e0): it never trimmed a CLAP plug-in's latency, and it sent settings after activation instead of before, so older `plugbench render` CLAP outputs are shifted by the plug-in's latency.
- **Done (step 3 and 4, 2026-11-27):** `--start` / `--duration` (a time selection: input and keys cut, SatFilt's transport counts from the selection) and the formats (FLAC / MP3 / AAC in, FLAC out, `--format`). Checked: our FLAC decodes in ffmpeg to the WAV's exact samples and length; ffmpeg's FLAC reads back exactly; MP3 and both AAC flavours (ffmpeg's edit list, Apple's tag) line up with the source at lag 0.
- **Done (step 5, 2026-11-27):** `--json`, `--log`, `--check --json`, `diff` with `--max`, `--save-preset` (a0472c8). The save / load round trip found SatEQ's Q default off its step grid (87fb15a, fixed; the table check now rejects that).
- **Done (SatVerb, 2026-12-11):** SatVerb as a chain unit (presets with curves and envelope, SOLO as `solo=`, the key on GATE SOURCE EXT), `--tail auto[:MAX]` and `--fade-out MS` (5ed010b). The parity suite gains SatGate at defaults and four SatVerb cases (defaults; synced DELAY > VAST > SHIMMER with OS, sat, OUT COMP and the OUT filters; GRAIN DELAY > RESONATOR > RAIN with a FREE ARP gate; BOUNCE > TILE > WATERDROP with DUCK on an unkeyed key): 22 / 22 bit-identical.
- **SatVerb's SYNC ARP** is not in the parity suite, for the same reason as SatFilt's LFO SYNC below: with no transport from `plugbench` the plug-in free-runs, and 286 samples in 5.5 s differ at about -168 dBFS. FREE ARP is bit-identical. SatGate's synced ARP depends on the transport in the same way and is not compared either.
- **SatFilt with LFO SYNC** is not in the parity suite yet: the CLI gives it a playing transport at `--tempo` from beat 0, `plugbench` gives it none. `plugbench` needs a transport before that case can be compared.
- **Presets in the parity suite:** the CLI and the editors apply presets through the same `Preset::writes` / `drawn`, but no case renders a preset against a host yet (`plugbench` cannot load preset files).

- **Done (step 1, 2026-11-27):** the parameter layer lives in each `*-dsp` crate (`spec.rs`, `preset.rs`; 070d904..120be7b). Every plug-in renders byte-identically before and after; `Values::set` matches what the plug-in holds bit for bit (tests in each plug-in's `shared_layer_tests`).
- **SatEQ's SUM | MID** is a persisted preference, not a parameter (presets never stored it): `sateq_dsp::spec::to_dsp` takes it as an argument, and the CLI offers it as `mid_side=on|off`.
- **Choice names** exist for the oversampling, shapes, slopes, stages, families, clip types and the like. Still index-only: SatXComp's EQ types (each band has its own list of kinds), SatComp's EQ band types, SatFilt's mode class, FB tap and scene route, SatDiff's FX type / shape and morph mode. They get names before the CLI's `params` command ships.
- **SatFilt's LFO division** runs 0..20 but there are 20 division names and the engine clamps to 19, so its top value (20) plays the same as 19, the last named division. To decide: shrink the range to 0..19 (changes a frozen id's range) or add the missing division.

- macOS signing and notarisation of the binary (a downloaded unsigned CLI is quarantined by Gatekeeper; the plug-ins have the same question).
- The other five engines' first `set_params`: they must start from the target values with no ramp from the constructor's defaults, or the first block of a render differs from a host render that ran before playback. Checked in step 1.
