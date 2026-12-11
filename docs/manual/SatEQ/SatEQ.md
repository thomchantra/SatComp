---
title: SatEQ
version: 0.1.1
tagline: 7-band EQ with saturation and dynamics in every band
---

# SatEQ 0.1.1

A 7-band EQ where every band can saturate and compress on its own, in two sets at once: SUM and SIDE.

<!--hero:sateq-->

**At a glance**

- 7-band EQ for SUM (or MID) and SIDE
- 6 band types: high / low-pass, shelf, bell, all-pass, band-pass and notch
- 3 dynamic modes per band: downward, upward or both
- 16 waveshapers plus Custom, with 4 stages per band

## 1. The idea

SatEQ is an equalizer first. Each band is a filter you place and shape in the viewport; on top of it a band can **saturate** (add harmonics made from the part of the signal the band is working on) and **follow the level** (a dynamic bell or shelf). Both are optional, per band, and leave the EQ curve alone unless you ask otherwise.

Two sets run side by side: **SUM** (the mono part, or **MID** if you prefer) and **SIDE**. Each has its own seven bands, its own TILT and its own gain, so you can brighten the sides and tighten the center in one instance.

## 2. Layout

| Area | What it does |
|---|---|
| Header | logo (themes), preset bar with `?` help mode, INIT, window scale, output meter. Second row: A / B scenes, viewport on / off and speed, oversampling, the SUM / SIDE tabs, B.SOLO and BYPASS. |
| Inspector (left) | the selected band: filter, DYNAMIC and SATURATE blocks. The hamburger icons open the full DYNAMIC and SATURATE pages. |
| Viewport | spectrum of the output, the response curve of the edited set and the band nodes |
| Band row | the seven bands: number = on / off, label = select, the glyph grid picks the filter kind |
| Right column | peak, RMS and crest readouts, latency, PIVOT, TILT, set gain, IN>OUT, GAIN MATCH, OUT MIX, OUT GAIN |

## 3. The filter

Drag a node for frequency and gain. Drag the brackets beside the selected node for Q (closed = high Q). Double-click a node to reset the band. Press on the curve away from any node to bring in the nearest unused band of 2 to 6: it switches on at the pointer and follows the drag. HPF and LPF nodes sit on their curve; drag them up and down to step the slope (6, 12, 24 or 48 dB/oct).

| Kind | Controls |
|---|---|
| HPF, LPF | FREQ, Q, slope |
| Low shelf, high shelf, bell | FREQ, Q, gain (±18 dB) |
| All-pass, band-pass, notch | FREQ, Q, **WET**: how much of the filter is blended in |

The selected band's node stays visible even when the band is off. A band that is off costs no CPU.

## 4. Saturate

The **SATURATE** block adds a waveshaper to the band. Choose a shape (16 built-in plus a drawn **Custom** curve), then set **DRIVE**, **BIAS** and **ASYM**. **OVRDRV** trims how much of the harmonic residue is added, and **SAT Q** sets the width of the band the shaper listens to.

A new band starts on **RESID**, the most audible stage.

| Stage | What the shaper hears and what you get |
|---|---|
| **DELTA-H** | the difference the band makes. Only the harmonics are added; the EQ stays exactly linear. |
| **DELTA** | the same, plus the shaper's change of gain inside the band |
| **RESID** | the band's own pass-band (low-pass for a low shelf or HPF, high-pass for a high shelf or LPF, band-pass otherwise), independent of the band gain |
| **EXCITE** | RESID, keeping only what lies above twice the band frequency (air and bite from a low or mid band) |

The small window shows the transfer curve as it is heard. With audio playing, two dots ride the curve at the peak level reaching the shaper. Click the pencil in the full page to draw a **Custom** curve (up to 20 points, with ODD and EVEN symmetry tools).

## 5. Dynamic

Bells and shelves can be **DYNAMIC**. The band's gain moves when the key crosses **THRES**:

| Mode | What it does |
|---|---|
| DOWNWARD | cuts the band gain above the threshold |
| UPWARD | lifts it below the threshold |
| UP+DOWN | both |

**RATIO**, **ATK** and **REL** shape the detector. **RANGE** caps how far the gain may move from the static gain. The key is the band itself (the signal through the band's key filter). **SIDECHAIN SRC** switches a band's detector between the signal (**INT**) and the host's sidechain input (**EXT**; shown as `EXT -` when no bus is connected). The vertical meter and the GR / GL readouts show the live gain move; **GR DELTA** lets you hear what the dynamics change.

## 6. Output and tools

| Control | What it does |
|---|---|
| SUM / SIDE GAIN | gain of the whole set, ±24 dB |
| PIVOT, TILT | tilts the set's response around the pivot frequency, ±12 dB |
| GAIN MATCH | holds the output at the input level. It is derived from the EQ curve (a loudness-weighted average), not from the audio, so it never pumps. |
| IN>OUT | output level against input level, slow |
| OUT MIX | blend of the processed and the dry signal |
| OUT GAIN | final level, -24 to +12 dB |
| B.SOLO | plays the selected band alone with its gain, dynamics and saturation |
| x1 / x2 / x4 | oversampling of the saturators (more, less aliasing, more latency) |
| BYPASS | plain bypass at the plug-in's latency |

## 7. Viewport

The viewport shows the spectrum of the edited set. Accent = what the EQ took away, inverted accent = where the output is louder. The other set is hatched underneath. The three icons in the corner toggle that underlay, the gain-difference shading and the node tooltip.

**OFF | SPEC** switches the analyzer. **RMS | SLOW | MED | FAST** sets its speed: MED is the default, SLOW refreshes and falls more slowly, FAST follows transients, and RMS is a master view: a very slow power average smoothed over a third of an octave, for judging the tonal balance of a whole mix.

## 8. Scenes and presets

**A | B** hold two complete settings (every band, set gain, tilt, output). Click A or B to switch; **A>B** copies the one you are editing over the other, **RESET** puts the edited scene back to the loaded preset. Oversampling, bypass, solo and the viewport settings are not part of a scene.

The preset bar has a save icon, the name (click for the list, load, save and INIT), and previous / next. A name in asterisks means the preset has been modified. **INIT** loads the factory defaults.

## 9. Recipes

**Tight low end, wide top.** SUM: HPF at 30 Hz, a low-shelf cut at 250 Hz. SIDE: HPF at 120 Hz, a high shelf lifted at 8 kHz with SATURATE on EXCITE.

**De-harsh on demand.** A bell at 3.5 kHz, DYNAMIC DOWNWARD, THRES around -24 dB, RATIO 3:1, fast ATK. The band only cuts when the harshness is there; GR DELTA shows what it takes.

**Air without hiss.** A high shelf at 10 kHz, +3 dB, SATURATE at DELTA-H with a Tube shape: the shaper adds harmonics from the shelf's contribution only.

## 10. Good to know

- **Latency** is reported to the host and follows the oversampling setting.
- **Presets:** six factory presets ship with the plug-in; yours are saved to `SatEQ/Presets` in your application-support folder.
- **Themes:** click the logo for the next theme, double-click it for dark / light, right-click for the list. The title opens About, Preferences and the changelog.
- Right-click the first set tab to flip SUM and MID.
- Double-click any slider to reset it.
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it.
- **Window:** pick a scale from 75 % to 250 % in the header, or drag the corner. **STARTUP SCALE** (Preferences) is the size new instances open at. If the window comes back blurry or the wrong size (after a Mac wakes, or a move to another screen), right-click an empty part of the panel and pick **RESET SCALE**.
- **Preferences** (About page): color mode and scheme, your own themes, FONT MONO | SANS, STARTUP SCALE and DICE RANGE. Shift + click on the logo rolls a random color scheme and font; DICE RANGE goes from SAFE (always legible) to WILD.
- The keyboard popup (preset and theme names) takes typing from the computer keyboard. In REAPER, enable *Send all keyboard input to plug-in* in the FX window.

## Support and links

- Source code, issues and releases: [github.com/thomchantra/SatComp](https://github.com/thomchantra/SatComp)
- Support the project: [ko-fi.com/thomchantra](https://ko-fi.com/thomchantra)

Found a bug or have an idea? Open an issue on GitHub. Thank you for using SatEQ.

## Notes to check (delete before the PDF)

- Plug-in version (0.1.1). Six factory presets ship (5k Tamer, Bass Hump, Beat Pump, Hammed Radio, Kick Sidechain, Mud Kontrol).
- Recipe values are suggestions, not yet tried by ear.
- The hero screenshot is built (v054); there is no signal-flow figure.
