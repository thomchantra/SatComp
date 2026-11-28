# Inventory

Internal record of what exists, at which version, and when it got there. Update it with every release (the checklist is at the bottom). Dates are commit dates; tags are on `main`.

## Plug-ins

| | SatComp | SatXComp | SatLim | SatDiff | SatEQ | SatFilt |
|---|---|---|---|---|---|---|
| Version | 0.5.4 | 0.1.2 | 0.2.0 | 0.1.1 | 0.1.0 | 0.1.0 |
| Crates | `satcomp-dsp` (shared blocks), `satcomp-plugin` | `satxcomp-dsp`, `satxcomp-plugin` | `satlim-dsp`, `satlim-plugin` | `satdiff-dsp`, `satdiff-plugin` | `sateq-dsp`, `sateq-plugin` | `satfilt-dsp`, `satfilt-plugin` |
| Chain | saturator, compressor (down / up / both), two 3-band EQ stages (pre / post compressor) + tilt, sidechain, output limiter | 4-band split > per band sat > comp > comp mix/gain, 5-band post EQ, limiter, sidechain | sat (x1-x8) > clip (CLIP switch, type, knee, level) > true-peak limiter (LIMIT switch) > out gain | in gain > phase > colour fx (pre) > scene A / B saturators (morph) > colour fx (post) > out HPF (M/S) > out gain > true-peak limiter | SUM / SIDE sets of 7 bands, each filter + saturator (4 stages) + dynamics, tilt, gain match, sidechain | pre EQ > scenes A / B (phase > colour pre > filter + saturator > colour post, 4 modulators each) routed > post EQ > mix > out gain > limiter; sidechain + MIDI in |
| VST3 class id | `TrtSatCompPlugin` | `thomchantraSatXC` | `thomchantraSatLm` | `thomchantraSatDf` | `thomchantraSatEQ` | `thomchantraSatFl` |
| CLAP id | `com.trirat.satcomp` | `com.thomchantra.satxcomp` | `com.thomchantra.satlim` | `com.thomchantra.satdiff` | `com.thomchantra.sateq` | `com.thomchantra.satfilt` |
| Bundle names | `satcomp.vst3` / `.clap` | `satxcomp.vst3` / `.clap` | `satlim.vst3` / `.clap` | `satdiff.vst3` / `.clap` | `sateq.vst3` / `.clap` | `satfilt.vst3` / `.clap` |
| Preset extension / folder | `.satcomp`, `SatComp/Presets` | `.satxcomp`, `SatXComp/Presets` | `.satlim`, `SatLim/Presets` | `.satdiff`, `SatDiff/Presets` | `.sateq`, `SatEQ/Presets` | `.satfilt`, `SatFilt/Presets` |
| Factory presets | 6 (Drums_*) | 4 | 6 | 8 | 6 | 8 |
| Window (logical, base) | 560 x 336 | 664 x 400 | 340 x 504 | 316 x 578 | 790 x 324 | 420 x 549 |
| Latency | constant ~2.2 ms at 48 kHz, reported | constant, reported | saturator + clipper oversamplers + lookahead, reported; changes with x1-x8 and L.AHEAD | reported; follows the oversampling (a tile forces x4) | reported; follows the oversampling | reported; follows the oversampling actually running (some families and the wrap modes raise it) |
| Docs | `PARAMETERS.md` (JSFX era), `FOUNDATION.md` | `FOUNDATION.md` | `SATLIM.md` | manual only | manual only | manual only; design spec in `docs/internal/` |

Shared: `satcomp-ui` (canvas, 30 palettes, 18 embedded fonts (11 mono, 7 sans, Fira Sans also for the help bubbles), FFT, widget kit, help overlay, About / Preferences / Changelog pages), `themes.json` and `defaults*.json` under `SatComp/` in the user's application-support folder. Parameter ids never change once released (presets, projects and automation depend on them).

**Platforms:** macOS (universal), Windows x64 and Linux x64 (experimental from 0.5.2: X11 only, built on ubuntu-22.04; known issue: the meters and the scope stutter on some systems, probably frame pacing under X11; `SATCOMP_FPS=1` and `SATCOMP_VSYNC=0|1` help diagnose it).

**Released with 0.5.4:** SatEQ 0.1.0 and SatFilt 0.1.0 join; the four older plug-ins gain the help overlay, sans font mode, startup scale, Ratio shapers and one ASYM. The whole-suite release also attaches `SatComp-Suite-<tag>-<platform>.zip` (and a macOS `.pkg`), built by `docs/install/make-suite.sh` in CI.

**CLI (experimental in 0.5.4):** `satcomp-cli` (binary `satcomp`, `docs/CLI.md`) renders audio files through any chain of the six engines, bit-identical to the plug-ins. Built from source only; packaging, polish and MIDI input are deferred. AU is shelved (no demand yet).

## Release and tag convention
- `v*` tag: bundle release of everything that changed (0.5.2 is the first bundle). `satxcomp-v*`, `satlim-v*`, `sateq-v*`, `satfilt-v*`: a single plug-in on its own.
- Zip name = `<Display>-v<the plug-in's own Cargo.toml version>-<platform>.zip`, not the tag's version.
- Manuals: `docs/manual/<Plugin>/<Plugin>.md` is the source, `python3 docs/manual/tools/build.py` writes `<Plugin>/<Plugin>-Manual-v<version>.pdf` (hero screenshots from `docs/screenshots/<release>/`, set in `tools/figure_specs.py`) (committed; CI attaches it to the release and puts it in the zips). Rebuild it whenever the plug-in version changes.
- Zip layout: `VST3/<plugin>.vst3`, `CLAP/<plugin>.clap`, `INSTALL.txt` (from `docs/install/`), `LICENSE`, the manual.
- Notes file `docs/releases/<tag>.md` before tagging (the release workflow uses it as the body); verify the release through the API afterwards. See `FOUNDATION.md`.

## Version history

### SatComp
| Version | Date | Milestone |
|---|---|---|
| JSFX v0.1 | 2026-11-08 | first prototype: saturator + compressor + gain diff, custom monospace UI (`SatComp.jsfx`) |
| JSFX v0.2 | 2026-11-08/09 | grid UI, bypass, meters, delta monitor, Sat Mix, Sat Out, 14 shapers |
| JSFX v0.3 | 2026-11-09 | two 3-band EQ stages + tilt, lookahead, GAIN MATCH. Last JSFX; archival |
| v0.4 / v0.4.1 | 2026-11-09 | rebuilt in Rust as VST3 + CLAP, presets, resize, custom waveshaper, 20 schemes; CI for macOS universal + Windows; v0.4.1 fixes the PK readout |
| v0.5.0 | 2026-11-09 | sidechain input, light mode for every scheme, scrolling About |
| v0.5.1 | 2026-11-10 | fixed the enable/refocus thump; Appearance tab, custom themes, waveform scope |
| v0.5.3 | 2026-11-17 | adjustable compressor plot, 20-point draw view + EVEN, hover on switches, header lockup, CPU work, Linux fixes |
| v0.5.4 | 2026-11-28 | compressor modes (DWNWARD / UPWARD / UP/DWN), Ratio 2:1 and 4:1 shapers, one global ASYM, help overlay, sans font mode, startup scale |
| v0.5.2 | 2026-11-13 | engine rebuilt from blocks (bit-identical audio), shared UI crate, true-peak output limiter, post-sat meter, ASYM, SAT GAIN, plain bypass, 27 schemes, 11 fonts, per-plug-in defaults |

### SatXComp
| Version | Date | Milestone |
|---|---|---|
| (design) | 2026-11-10 | started as a 3-band multiband version of SatComp; `satxcomp-dsp` crossover |
| 0.1.2 | 2026-11-28 | 0.5.4: Ratio shapers, ASYM per band, main-view guides, help overlay |
| 0.1.1 | 2026-11-17 | 0.5.3: 20-point draw view, UI pass, CPU 1.9 -> 0.6 % at defaults |
| 0.1.0 | 2026-11-13 | frozen with 0.5.2: four bands, 12/24/48/96 dB crossovers, band-limited saturator, DWNWARD / UPWARD / UP/DWN compressor, per-band sidechain key, 5-band EQ, limiter, scope, gain-reduction and gain-increase view in the spectrum, 4 factory presets |

### SatDiff
| Version | Date | Milestone |
|---|---|---|
| 0.1.1 | 2026-11-28 | 0.5.4: scene row (A \| B, copy, init, oversampling), Ratio shapers, ASYM per scene, scope fix, help overlay |
| 0.1.0 | 2026-11-17 | debut with 0.5.3: A/B saturator scenes and MORPH, 30-point curves, TILE, phase rotator, five colour fx, out HPF (M/S), limiter, 8 factory presets, manual |

### SatLim
| Version | Date | Milestone |
|---|---|---|
| 0.2.0 | 2026-11-28 | 0.5.4: clipper / limiter section (CLIP and LIMIT switches, clip types with KNEE, clip level), release 5-500 ms + AUTO, Ratio shapers, ASYM; the old CLIP % is gone (presets fold it into THRESHOLD) |
| 0.1.1 | 2026-11-17 | 0.5.3: 20-point draw view, UI pass |
| 0.1.0 | 2026-11-13 | frozen with 0.5.2: the SatComp saturator into an oversampled clipper and true-peak limiter with transient scope, 8x TRU.PK readout, 6 factory presets |

### SatEQ
| Version | Date | Milestone |
|---|---|---|
| 0.1.0 | 2026-11-28 | debut with 0.5.4: SUM + SIDE sets of 7 bands, saturator per band (DELTA-H / DELTA / RESID / EXCITE), dynamic bands with sidechain, tilt, curve-derived GAIN MATCH, B.SOLO, A \| B, 6 factory presets, manual |

### SatFilt
| Version | Date | Milestone |
|---|---|---|
| 0.1.0 | 2026-11-28 | debut with 0.5.4: 13 filter families, saturator in or around the loop (6 stages), A / B scenes with routing, colour fx and 4 modulators per scene (LFO / MIDI / sidechain, drawable cycles), pre / post EQ, 8 factory presets, manual |

## Key milestones (project timeline)
| Date | Event |
|---|---|
| 2026-11-08 | repository starts with the SatComp JSFX prototype |
| 2026-11-09 | Rust rebuild (v0.4), first GitHub releases v0.4.1 and v0.5.0 |
| 2026-11-10 | v0.5.1 released; the two regression nets recorded (101-scenario audio golden, 460-frame UI golden); engine split into blocks |
| 2026-11-11 | output limiter; one-bundle release scheme and per-plug-in tags |
| 2026-11-12 | ASYM saturator; SatLim built (8x detector, scope, presets) |
| 2026-11-13 | feature freeze for 0.5.2: SatXComp upward compression and lift bars, plain bypass, theme gain colours, About and changelog copy, README and screenshots |
| 2026-11-17 | v0.5.3 released with SatDiff 0.1.0 |
| 2026-11-27 | parameter layer moved into the DSP crates; `satcomp` CLI renders bit-identical to the CLAP builds |
| 2026-11-28 | SatEQ and SatFilt complete; help overlay family-wide; manuals per plug-in with annotated v0.5.4 screenshots |

## Regression nets
- **DSP golden** (`satcomp-dsp`): 101 scenarios rendered bit-exact against the v0.5.1 recording, audio and meter values. Re-recorded for the limiter latency and for the plain bypass in 0.5.2; the bypass scenario is the only audio change.
- **UI golden** (`satcomp-plugin/src/gui/golden.txt`): scripted frames hashed. Re-record only when a screen deliberately changes, and check that only those frames moved.
- Other tests live beside the code; `cargo test --workspace` runs all of them (pluginval strictness 5 passes for the bundles).

## Release checklist
1. Version bump in the `Cargo.toml` of each plug-in that changed (the header, About and the zip name follow it); changelog entry in the plug-in's `CHANGELOG`.
2. `cargo test --workspace`; re-record goldens only for intended changes.
3. About copy (`docs/abouttextcopy.md`) and README updated; screenshots re-shot into `docs/screenshots/<release>/` if the UI changed, `figure_specs.SHOTS` pointed at them and the manuals rebuilt.
4. `docs/releases/<tag>.md` written; this file updated (versions, history, milestones).
5. Tag on `main`, let CI build, verify the release assets and body through the API.
