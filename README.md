# SatComp

A suite of 8 waveshaping saturator plug-ins: a compressor, a 4-band compressor, a clipper-limiter, a phase diffusor, an EQ, a filter, a gate and a reverb. 

Made with bricking intentions.

![SatComp suite](docs/screenshots/v061/github-cover-061.png)

![SatComp suite: SatVerb, SatXComp, SatEQ, SatComp, SatGate, SatLim, SatFilt and SatDiff](docs/screenshots/v060/hero-cover-1-060.png)

![SatGate and SatVerb](docs/screenshots/v060/hero-cover-2-060.png)

| Plug-in | Version | Features |
|---|---|---|
| [**SatComp**](#satcomp) | 0.5.5 | A waveshaping saturator, compressor and a 2-stage 3-band EQ |
| [**SatXComp**](#satxcomp) | 0.1.4 | A 4-band multiband compressor with a saturator per band and a 5-band EQ |
| [**SatLim**](#satlim) | 0.3.0 | A clipper and a true-peak brickwall limiter with a saturator |
| [**SatDiff**](#satdiff) | 0.1.2 | A dual waveshaping saturator with phase coloration effects |
| [**SatEQ**](#sateq) | 0.1.1 | A 7-band EQ with a saturator and dynamics in every band, SUM + SIDE |
| [**SatFilt**](#satfilt) | 0.1.1 | A creative filter with a saturator in the loop, two scenes, color effects and four modulators each |
| [**SatGate**](#satgate) | 0.1.1 | A gate and envelope shaper with a saturator the hits push, a one-knob compressor and MIDI out |
| [**SatVerb**](#satverb) | 0.1.1 | Three effect slots from sixteen delays, reverbs and textures, a saturator in each, and a gate |

VST3 and CLAP for macOS (Apple silicon and Intel), Windows and Linux (experimental: see Install). Free, GPL-3.0-or-later. Every plug-in has a help mode (click **?** in the preset bar, then point at any control) and a PDF manual (OPEN MANUAL on the About page).

## SatComp

A waveshaping saturator with a compressor and a 2-stage 3-band EQ. Give the compressor more spice to squash.

![SatComp card](docs/screenshots/v060/satcomp-card.png)

![SatComp](docs/screenshots/v060/satcomp-screen.png)

- **Saturator:** SAT in the header switches it on or off. 17 shapers including a **Custom** one you draw yourself (pencil icon) and Ratio 2:1 / 4:1, drive, bias, ASYM (how much of the lopsided, even-order colour from BIAS is kept, without dragging DC into the signal), HP/LP split, tone, sat mix, SAT GAIN with auto-match, 1x/2x/4x oversampling.
- **Sidechain:** external key from a second stereo input, with gain, HP and LP on the key and a SOLO to listen to it.
- **Compressor:** three modes, DWNWARD, UPWARD (lifts quiet parts below the threshold, up to RNGE) or UP/DWN (both); threshold, ratio, attack, release, knee and knee shape, peak/RMS detector, low cut, lookahead, feed-forward/feedback blend, GR distortion, makeup and mix.
- **EQ:** two stages (pre and post compressor), three bands each plus tilt, with a live spectrum.
- **Output limiter:** a true-peak brickwall at -0.2 dBTP, on by default (LIM), with about 2 ms of latency that is always reported to the host.
- **Metering and tools:** output meter, gain-reduction meter, post-saturator level meter, GAIN MATCH, DELTA monitor, plain BYPASS.
- **Waveform scope:** click the icon in the corner of the compressor plot for a half or full wave view of the output with the gain reduction stacked on top (transient meter). Drag it up and down to set the threshold (dashed THR line); the DISPLAY square draws the wave FILL, LINE or OFF.
- **Compressor plot:** the CEIL and FLOOR labels rescale it (up to +18 dB, so a clipped signal shows past a dashed 0 dB line), and the curve itself is draggable: the line above the threshold sets the ratio, the line below it the threshold. The level meter beside THRESH sets the threshold too.
- **Presets:** save and load your own, step through them, seven factory presets included. A name wrapped in asterisks (`*NAME*`) means the preset has been modified.

## SatXComp

A 4-band compressor with a waveshaping saturator on every band and a 5-band EQ. For surgical baking: split the signal, then drive each band to taste.

![SatXComp card](docs/screenshots/v061/satxcomp-card.png)

<img src="docs/screenshots/v061/satxcomp-screen.png" alt="SatXComp" width="876">

- **Four bands** (LO, ML, MH, HI) split by three Linkwitz-Riley crossovers, each with a 12, 24, 48 or 96 dB slope. Drag the crossover lines in the spectrum or use the XOV sliders. The bands sum flat.
- **Per band:** a saturator (same 17 shapers, custom curves with ODD and EVEN mirror tools, band-limited so it only adds harmonics inside the band), a compressor, SOLO and DELTA, and its own SAT GAIN auto-match.
- **Compressor modes per band:** DWNWARD (the plain compressor), UPWARD (lifts what is below the threshold, up to RANGE) or UP/DWN (both).
- **Sidechain:** the external key is split across the bands, so it ducks like a dynamic EQ; KEY MIX blends it with the band's own level.
- **Spectrum viewport:** the output over the dry signal. The accent colour shows where the compressor took gain away, its inverse where gain was added. Each band handle sits at the threshold with a bar for the gain reduction below it, the gain increase above it, and the in/out difference on top.
- **EQ:** a 5-band post EQ with notch, bandpass and allpass types, tilt, and a mix control for blending with the dry signal.
- **Output limiter** (true-peak, on by default), level and frequency guides on the main view, waveform scope, delta, plain bypass and five factory presets.

## SatLim

A 2-stage clipper/limiter with waveshaping saturator. Listen once, brick thrice. The only way to be sure is to nuke it from orbit.

![SatLim card](docs/screenshots/v060/satlim-card.png)

<img src="docs/screenshots/v060/satlim-screen.png" alt="SatLim" width="420">

- **Chain:** saturator (x1 to x8 oversampling) into a clipper, then a true-peak brickwall limiter, then OUT GAIN. The output gain is after the limiter on purpose.
- **CLIP and LIMIT** switch each stage (either, both or neither). The clip point sits -6 to +6 dB against the ceiling, and **CLIP TYPE** picks HARD CLIP, SOFT CLIP, 2:1 or 4:1 with a **KNEE**.
- **THRESHOLD** is the input level that lands on the ceiling: lowering it chews the signal deeper. **RELEASE** (5 to 500 ms, or AUTO) trades density against distortion.
- **L.AHEAD** on gives a lookahead true-peak limiter; off gives a zero-latency one that follows sample peaks. The **TRU.PK** readout is an 8x true peak either way.
- **Transient scope** shows the output with what the limiter removed (solid) and what the clipper removed (hatched) stacked on top; the GR meter splits the same way.
- **EL MATCH** turns the output down to the dry signal's loudness, so BYPASS compares the sound and not the level. It only turns down and is never saved.
- Auto-matched SAT GAIN, DELTA (what the clipper and limiter removed), plain BYPASS and six factory presets.

## SatDiff

A dual-scene waveshaper saturator with phase coloration effects. Morph between 2 waveshapers gives transients an extra kicker. Smear to taste with a diffusor. Dedicated to salty saturated sounds.

![SatDiff card](docs/screenshots/v060/satdiff-card.png)

<img src="docs/screenshots/v060/satdiff-screen.png" alt="SatDiff" width="340">

- **Two saturators, A and B:** a scene row (A | B, A>B copy, INIT) picks the one you edit; each scene has its own shaper, drawable curve (up to 30 points with bendable segments), tile, drive, bias, HPF / LPF, tone and ASYM. **MORPH** blends them: a static crossfade, or a compressor-style detector that moves the blend with the input level (shape A on silence, shape B on loud peaks).
- **TILE** folds or repeats the curve so BIAS walks through copies of it.
- **PHASE** rotator and a colour slot, before or after the saturators: diffusor, phaser, flanger, ring mod or frequency shifter, with COLOR MIX.
- **Output:** a 24 dB per octave HPF with mid / side switches (side only is a mono sub), IN and OUT gain, a true-peak limiter, level-match on the SAT readout, plain BYPASS and ten factory presets.

## SatEQ

A 7-band EQ where every band can saturate and compress on its own, in two sets at once: SUM (or MID) and SIDE. For mixing, mastering, or mangling to mush.

![SatEQ card](docs/screenshots/v060/sateq-card.png)

![SatEQ](docs/screenshots/v060/sateq-screen.png)

- **Seven bands per set:** HPF / LPF with 6 to 48 dB/oct slopes, shelves, bells, notch, band-pass and all-pass (with a WET blend). Drag nodes for frequency and gain, brackets for Q.
- **A saturator per band** with four stages: DELTA-H, DELTA and RESID add only the harmonics the band makes, and EXCITE keeps what lies above twice the band. Drive, bias, ASYM and a Custom shaper you draw yourself.
- **Dynamic bands:** downward, upward or both, with threshold, ratio, attack, release and range; keyed from the signal or the host sidechain. GR DELTA lets you hear what the dynamics take away.
- **TILT** around a pivot, curve-derived **GAIN MATCH** (never pumps), **B.SOLO**, **A | B** scenes, presets and six factory presets.
- **Spectrum viewport** with the other set hatched underneath, gain-difference shading and RMS / SLOW / MED / FAST speeds (RMS is a slow master view).

## SatFilt

A dual-scene creative filter with a saturator in the loop. Run each filter in series, or both in parallel. Fry it to filth with waveshapers, then modulate up to 4 parameters per scene. Squelch responsibly.

![SatFilt card](docs/screenshots/v060/satfilt-card.png)

<img src="docs/screenshots/v060/satfilt-screen.png" alt="SatFilt" width="380">

- **Thirteen filter families:** LADDER, K35, SVF and WARP; DUAL and TRIPLE spreads; ALLPASS, COMB and a TANK reverb; RINGMOD and FSHIFT; CRUSH and FORMANT. Drag the node for cutoff and resonance, the brackets for slope and gain.
- **A saturator in or around the filter:** before, after, inside the feedback (**LOOP**: a resonance that growls and compresses) or on only what the filter changes. Drawable curve, drive, bias, ASYM, phase rotator, wrap modes, HP / LP and SAT MIX.
- **Two scenes, A and B,** alone, in series either way or in parallel, each with its own color effect (diffusor, phaser, flanger, ring mod, frequency shifter) and **four modulators**: LFO, MIDI notes or a sidechain; FREE, SYNC or ENVELOPE; nine targets; cycles you can edit or draw.
- **Pre / post EQ** around both scenes, a safety limiter, MIDI and sidechain inputs, presets and ten factory presets.

## SatGate

A gate and envelope shaper with an envelope follower saturator. Trigger from the input, a sidechain, MIDI notes or its own clock, glue with a one-knob compressor, map and send the hits out as MIDI. Slice and sear with saturation.

![SatGate card](docs/screenshots/v061/satgate-card.png)

<img src="docs/screenshots/v061/satgate-screen.png" alt="SatGate" width="796">

- **SOURCE:** the input (DRY), the sidechain (EXT), held MIDI notes (NOTE / CH filters) or ARP, an internal square on a FREE or SYNC clock with DUTY, SMOOTH and RETRIG. INV GATE turns it into a ducker.
- **Gate:** THRESHOLD (drag the I / K meters or the scope), HYSTERESIS, REDUCTION, ATTACK, HOLD, RELEASE, lookahead, key HPF / LPF with CUE, RMS SIZE.
- **ENVELOPE:** a drawn envelope (stock shapes, curves, steps, grid) runs ONE-SHOT, RETRIG, LOOP or CYCLE on each trigger instead of the plain gate.
- **Saturator:** 16 shapes with DRIVE, before or after the gate (PRE-GTE / POST-GTE). DEPTH pushes it towards one of eight MODES on each hit: MORPH, DRIVE, CLIP, FOLD, PHASE, BIAS, CRUSH or RECT. VOL>GATE and VOL>SAT follow how hard each hit is (velocity with MIDI).
- **COMP** (one knob, with SPEED), MIX, OUT GAIN (also the O meter), MUTE for MIDI-only use, 1x / 2x / 4x oversampling.
- **MIDI out:** each opening sends a note, or through MIDI MAP the hit's level as velocity, a CC, aftertouch or pitch bend (REAPER and Bitwig pass MIDI out of an audio effect).
- Twelve factory presets.

## SatVerb

A spatial saturation suite: three effect slots from a roster of sixteen delays, reverbs and textures, a saturator in every slot that can sit in the feedback loop, and a gate. In space, no one can hear you saturate.

![SatVerb card](docs/screenshots/v061/satverb-card.png)

<img src="docs/screenshots/v061/satverb-screen.png" alt="SatVerb" width="1139">

- **Roster:** DELAY (ECHO, PING, DUAL, SPRING), BOUNCE and GRAIN DELAY; ROOM, CHAMBER, TILE, PLATE, HALL, CLOUD, TANK and VAST; VAPORIZE (pitch-snapped grains with chord SETs), SHIMMER, RESONATOR (bowl to cymbal, tracks MIDI or the input's pitch), RAIN and WATERDROP. Loudness is matched across members.
- **Routing:** drag the chips under ROUTING (or a slot's number onto another column) to reorder; the gate sits before any slot or last. Shift + click solos a slot.
- **Per slot:** its own SAT strip (16 shapes or a drawn curve, PRE, POST, LOOP or WEAR), a MOD row (WOBBLE, DRIFT, CHORUS, FLANGE, PHASER, SHIFT and more), a FREQ / BW band, MIX, OUT and meter.
- **Delay extras:** FREE or SYNC times, TAPE, DUCK, XTALK, and PUNCH, an OTT-style three-band compressor on the repeats.
- **GATE page:** SatGate's gate and envelope on the wet: GATE or DUCK, SOURCE DRY / EXT / MIDI / ARP, HOLD for the classic gated reverb.
- **Output:** FREEZE (TAIL, LOOP or L>VRB), CLEAR, a one-knob COMP on the wet, HP / LP on the mix, the wet or the side, MONO SUB, MUTE, a goniometer / spectrum, zero latency and 23 factory presets.

## Shared

- **30 colour schemes, each with a light mode, plus your own:** click the logo for the next scheme, double-click it for light/dark, right-click for the list. The **Preferences** tab (About page) has the mode switch, a scheme list with swatches, 11 fonts, a custom theme editor with a colour picker, and SET AS DEFAULT for new instances. User themes are saved in `~/Library/Application Support/SatComp/themes.json` (`%APPDATA%\SatComp\themes.json` on Windows).
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it. Every plug-in also has a PDF manual (OPEN MANUAL on the About page).
- **Fonts:** 11 mono faces, or a sans-serif mode (FONT MONO | SANS) with 7 faces and its own face for the numbers. Shift + click on the logo rolls a random colour scheme and font; DICE RANGE in Preferences goes from SAFE (always legible) to WILD.
- Resizable window (75% to 250%), and a STARTUP SCALE every new instance opens at. Right-click an empty part of the panel for RESET SCALE if the window comes back blurry or the wrong size after sleep or a screen change. Double-click any slider to reset it. Click the title for an About page with the signal flow, the manual, Preferences and the changelog.

## Command line (experimental)

`satcomp` renders audio files through any chain of the eight engines, offline and headless, sample for sample the same as the plug-ins: presets by name or file, values in real units, an optional sidechain file, WAV / FLAC / MP3 / AAC in, WAV or FLAC out, a JSON summary and a null-test `diff`. It is aimed at scripts and agents. From 0.6.0 the suite zips carry it as an experimental beta binary (`CLI/satcomp`; see `CLI/README.txt`), and the terminal installer puts it on your PATH with `--with-cli` (see Install), so it can be tried without building from source. Flags and the JSON summary may still change. To build it yourself: `cargo build --release -p satcomp-cli` (binary in `rust/target/release/`). MIDI input comes later. See [`docs/CLI.md`](docs/CLI.md).

```bash
satcomp -i drums.wav -fx satcomp:preset=Drums_Baked thresh=-18dB -fx satlim:ceiling=-1dB -o out.wav
```

## Install
**From the terminal (quickest).** Paste one line. It downloads the latest release from GitHub, checks it against the release's `SHA256SUMS` and installs every plug-in into the `thomchantra/SatComp` folders below:

```sh
# macOS and Linux (for you; add  -s -- --system  after bash for all users)
curl -fsSL https://raw.githubusercontent.com/thomchantra/SatComp/main/install.sh | bash
```
```powershell
# Windows, in PowerShell (all users, asks for administrator permission)
irm https://raw.githubusercontent.com/thomchantra/SatComp/main/install.ps1 | iex
```

Options go after `bash -s --` (macOS / Linux) or after the script block on Windows, for example `& ([scriptblock]::Create((irm https://raw.githubusercontent.com/thomchantra/SatComp/main/install.ps1))) -User -Only satverb,satgate`:

| macOS / Linux | Windows | |
|---|---|---|
| `--only satverb,satgate` | `-Only satverb,satgate` | only these plug-ins |
| `--system` | (default) | all users (macOS / Linux use sudo) |
| (default) | `-User` | only you, no admin |
| `--with-cli` | `-WithCli` | also install the experimental `satcomp` CLI (`~/.local/bin`, or `%LOCALAPPDATA%\Programs\SatComp` added to your PATH) |
| `--version v0.6.0` | `-Version v0.6.0` | a given release instead of the latest |
| `--uninstall` | `-Uninstall` | remove the plug-ins (presets and themes are kept) |

The scripts are [`install.sh`](install.sh) and [`install.ps1`](install.ps1): read them first if you like. On macOS a terminal download is not quarantined, so Gatekeeper does not block the plug-ins.

**By hand.** Download from the [Releases](../../releases) page: `SatComp-Suite-<version>-<platform>.zip` holds all eight plug-ins, a joint manual and the experimental CLI (macOS also has a `.pkg` installer that puts them in place for all users; the joint manual is also attached on its own). Inside are `VST3/` and `CLAP/` folders that mirror the install locations, an `INSTALL.txt` and the manual (PDF; the per-plug-in manuals are also in `docs/manual/<Plugin>/`). Copy the bundles (`satcomp`, `satxcomp`, `satlim`, `satdiff`, `sateq`, `satfilt`, `satgate`, `satverb`) to:

| | macOS | Windows |
|---|---|---|
| VST3 | `~/Library/Audio/Plug-Ins/VST3/thomchantra/SatComp/` | `C:\Program Files\Common Files\VST3\thomchantra\SatComp\` |
| CLAP | `~/Library/Audio/Plug-Ins/CLAP/thomchantra/SatComp/` | `C:\Program Files\Common Files\CLAP\thomchantra\SatComp\` |

**Upgrading from before 0.6.0:** the plug-ins now live in a `thomchantra/SatComp` subfolder. The installers (the .pkg, `install.cmd`, `install.sh`) remove the old copies from the root VST3 / CLAP folders; if you copy by hand, delete them yourself or the host lists every plug-in twice.

**Windows:** unzip and double-click `install.cmd` (it asks for administrator permission and copies both formats into `Common Files\...\thomchantra\SatComp`; `install.cmd -User` installs for you only, without admin; `uninstall.cmd` removes them). The script is not signed, so Windows may ask before running it.

**Linux (experimental):** unzip and run `bash install.sh`, which copies both formats into `thomchantra/SatComp` under the hidden `~/.vst3` and `~/.clap` folders (`--system` for all users). It needs an X11 session. Known issue: the meters and the scope can stutter on some systems. Bug reports are welcome.

Then rescan plug-ins in your DAW.

**macOS:** the builds are not notarized. If Gatekeeper blocks one, run `xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/thomchantra/SatComp/sat*.vst3` (and the same for the CLAP folder; use `/Library/...` for the .pkg install).

User presets are saved to `~/Library/Application Support/<SatComp|SatXComp|SatLim|SatDiff|SatEQ|SatFilt|SatGate|SatVerb>/Presets` (macOS) or `%APPDATA%\<name>\Presets` (Windows).

## Build
Requires [Rust](https://rustup.rs).

```bash
cd rust
cargo test
cargo xtask bundle satcomp --release            # or satxcomp, satlim, satdiff, sateq, satfilt, satgate, satverb; this machine's architecture
cargo xtask bundle-universal satcomp --release  # macOS: arm64 + x86_64
```

Bundles land in `rust/target/bundled/`. GitHub Actions builds the macOS universal, Windows and Linux bundles and the CLI on every push (see `.github/workflows/build.yml`). A `v*` tag releases all the plug-ins together; `satxcomp-v*`, `satlim-v*`, `sateq-v*` and `satfilt-v*` tags release one plug-in on its own.

## Repository
- `rust/`: the production plug-ins. Shared crates: `satcomp-dsp` (saturator, compressor, EQ and limiter blocks) and `satcomp-ui` (egui toolkit, colour schemes, fonts). One DSP crate plus one nih-plug shell per plug-in (`satcomp-*`, `satxcomp-*`, `satlim-*`, ...). Each DSP crate also holds its parameter layer (`src/spec.rs`, generated) and preset format (`src/preset.rs`), shared with the CLI; factory presets are in each `*-dsp/presets/`. `satcomp-cli`: the command line.
- `SatComp.jsfx`: the original REAPER JSFX prototype. Archival, frozen at v0.3.
- `docs/`: `FOUNDATION.md` (workflow and gotchas), `INVENTORY.md` (versions and milestones), `CLI.md`, `PARAMETERS.md` (parameter reference), `SATLIM.md`, `HANDOFF.md` (JSFX-era design decisions), `TEST_CHECKLIST.md`, the manuals in `docs/manual/<Plugin>/` (sources, PDFs; `tools/build.py` builds them), screenshots per release in `docs/screenshots/<release>/`, and the release notes in `docs/releases/`.

## Credits and license
GPL-3.0-or-later, see `LICENSE`. Built with [nih-plug](https://github.com/robbert-vdh/nih-plug) and [egui](https://github.com/emilk/egui). Typefaces (all SIL OFL 1.1, embedded): [Fira Code](https://github.com/tonsky/FiraCode), JetBrains Mono, Geist Mono, Roboto Mono, Oxygen Mono, Doto, DM Mono, Victor Mono, Anonymous Pro, Inconsolata and Courier Prime (mono mode), Hanken Grotesk, Overpass, Questrial, DM Sans, Figtree, Lexend and Fira Sans (sans mode; Fira Sans also sets the help bubbles); licences are in `Fonts/`.
