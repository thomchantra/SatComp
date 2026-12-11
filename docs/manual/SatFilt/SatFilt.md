---
title: SatFilt
version: 0.1.1
tagline: Creative filter with a saturator in the loop, two scenes and four modulators each
---

# SatFilt 0.1.1

A creative filter with a saturator that can sit inside the filter's feedback. Thirteen filter families, two complete scenes, a color effect and four modulators per scene, wrapped in a pre / post EQ.

<!--hero:satfilt-->

**At a glance**

- 2 filter scenes with series and parallel routing
- 13 filter types and 5 color effects
- 4 modulators per scene from an LFO, MIDI or the sidechain
- 3-band EQ before and after the filter
- Up to x8 oversampling and an output limiter

## 1. The idea

SatFilt is a filter first: pick a family, drag the node in the viewport for cutoff and resonance. The **saturator** can sit before the filter, after it, inside its feedback loop (**LOOP**, where the resonance growls and compresses) or on only what the filter changes. A **color effect** (diffusor, phaser, flanger, ring modulator, frequency shifter) colors the sound before or after the filter, and **four modulators** move any of nine targets from an LFO, MIDI notes or a sidechain.

Everything except the EQ exists twice: scenes **A** and **B** each have their own filter, saturator, color effect and modulators, and run alone, in series or side by side.

<!--flow:satfilt-->

## 2. Layout

| Area | What it does |
|---|---|
| Header | logo (themes), title (About, preferences, changelog), save icon, preset name with previous / next, `?` help mode |
| Second row | A / B scene tabs, A>B (copy), INIT, the family selector with arrows, the EQ tab, BYPASS |
| Viewport | the filter response over the spectrum (or the EQ curve in EQ view), with the node and its brackets |
| Filter rows | CUTOFF, RES, GAIN, the fourth control (SLOPE, FB TAP or a family control), then the family's shape group and cells |
| Tab row | SATURATE, MODULATE, COLOR: the label shows the tab, the square switches that module on or off for the edited scene |
| Right column | window scale, oversampling, routing, A / B wet, I>O, LIMIT and its gain reduction, IN / OUT meters, MIX, OUT GAIN |

Turn on help mode with the `?` in the preset field: hovering any control then shows what it does.

## 3. The filter

Drag the **F** node for cutoff and resonance; the wheel sets resonance. The side brackets set the slope (closed = steep, open = broad) where the family has one, the top bracket sets **GAIN**, the level going into the filter (pushing it drives the filter and the saturator harder). Double-click the node to reset cutoff and resonance.

| Group | Families | Character |
|---|---|---|
| CLASSIC | LADDER, K35, SVF, WARP | Moog-style ladder (with FB TAP), aggressive MS-20 style, clean and versatile, bent and unstable. MODE morphs lowpass through bandpass to highpass. |
| SPREAD | DUAL, TRIPLE | two or three filters side by side (PAIR / SET pick their responses, SPREAD fans them apart) |
| PHASE / DELAY | ALLPASS, COMB, TANK | phaser-like notches (STAGES, SPREAD), metallic tuned delay (POLARITY, DAMP), a small reverb (SIZE, DIFFUSION, WIDTH, HPF, LPF) |
| MODULATION | RINGMOD, FSHIFT | inharmonic, metallic tones (RING-AM, UP-DOWN, HPF / LPF on the effect) |
| TEXTURE | CRUSH, FORMANT | sample-rate and bit reduction (HOLD-DIFF-GLIDE, BITS, JITTER), vowels (VOWEL, VOICE) |

The viewport's corner icons add the side channel as a hatched layer and shade the difference between input and output spectrum.

## 4. Saturate

The **SATURATE** tab holds the edited scene's saturator. Choose a **SHAPE** (the family's shaper list plus a drawn **Custom** curve: click the pencil on the curve view), then set **DRIVE**, **BIAS** and **ASYM** (how much of the lopsided, even color from BIAS is kept). **PHASE** rotates the signal going into the filter and saturator: peaks change shape, so the same drive clips differently.

**STAGE** decides where the shaper sits:

| Stage | What you get |
|---|---|
| **PRE** | distorts before the filter: the filter shapes the harmonics |
| **POST** | distorts the filtered sound |
| **LOOP** | inside the filter's feedback: the resonance growls and compresses. Families without feedback run it as POST. |
| **DELTA** | saturates only what the filter changes |
| **DELTA-H** | the same, harmonics only |
| **RESID** | the filter's cleaned residue, added back |

The three glyphs on the BIAS row set what happens past the shaper's edge: plain clip, mirror fold or repeat (fold and repeat run at least 4x oversampled; shapers that already fold ignore them). **HP** and **LP** filter the saturated signal before **SAT MIX** blends it with the clean one; in LOOP they filter the filter's output. The view shows the transfer curve as it is heard, with the stretch the signal reaches lit in the accent color.

## 5. Modulate

Each scene has four modulators, **A** to **D**. The bar under each letter shows its live output. Right-click a letter to INIT it or copy it to another slot.

| Control | What it does |
|---|---|
| MOD SRC | **LFO** runs on its own, **MIDI** restarts it at every note, **SC INT** / **SC EXT** listen to the scene's input / the sidechain input |
| MOD DEST | FILTER: CUTOFF, RES, GAIN, SHAPE (the family's morph). SATURATE: DRIVE, BIAS, MIX. COLOR: AMOUNT (the type's main control), MIX. **OFF** switches the slot off. |
| Shape | sine, triangle, square, saw, random, or the pencil (a cycle you draw) |
| MOD CYCLE | **FREE** (Hz), **SYNC** (a note value: locked to the playback, or restarted by MIDI / sidechain hits), **ENVELOPE** (plays once per note or hit, then rests) |
| RATE / DIVISION | speed in Hz, or the note value in SYNC |
| DEPTH + direction | how far the target moves, and which way: down only, both ways, up only. On cutoff, 100 % is four octaves each way. |
| PHASE, WIDTH, ROUND | start point, left / right offset, corner smoothing |
| THRES, RATIO, ATK, REL | the detector of a sidechain source, with its gain-reduction bar |

With a sidechain source in **FREE**, the detector's level is the modulation (a ducker or follower). In the other cycles every hit over THRES restarts or fires the cycle (3 dB of hysteresis, never sooner than the attack time, so a held note fires once). Several slots on one target add up. Modulated sliders show their fill in the accent color with a mark at the live value.

**The cycle editor.** The view draws one cycle with its playhead and a dotted start-phase line. Drag a point (the end points move up and down), drag an open handle to bend its segment, double-click a handle to straighten it. Editing a stock shape keeps the edit for that shape; double-click its tile to go back to the original. The pencil starts a **Custom** cycle from the one playing: click the plot to add a point, double-click a point to remove it. **CRV** toggles smooth and straight segments, **PINGPONG** runs the shape forward then back. Random shapes pick **STEP**, **SINE** (glides) or **DRIFT** in the same row; in SYNC the pattern repeats with the song.

## 6. Color

The **COLOR** tab adds SatDiff's color effect to the scene, **PRE-FILT** or **POST-FILT**:

| Type | Controls |
|---|---|
| DIFFUSOR | FREQ, Q, STAGES, SPREAD: smears the phase for a softer, wider sound |
| PHASER | FREQ, RATE, DEPTH, STAGES, FDBK, WIDTH |
| FLANGER | DLY, RATE, DEPTH, FDBK, WIDTH |
| RINGMOD | FREQ, SHAPE, AMOUNT: metallic, bell-like tones |
| FREQ SHIFT | SHIFT, DLY, FDBK, WIDTH: detuned, inharmonic movement |

**HP** and **LP** filter the effect signal for every type, before **COLOR MIX**. Stacking is intended: a color RINGMOD into the RINGMOD family is a feature.

## 7. Scenes, routing and output

| Control | What it does |
|---|---|
| A / B | which scene the tabs below edit. A>B copies the edited scene over the other one, INIT resets it. |
| Routing | **SINGLE** (A alone), **SERIES** A>B or A<B, **PARALLEL** A\|\|B. Click to step, right-click for the list. |
| A / B (wet) | each scene's filter wet; in PARALLEL the level of each scene |
| EQ | three bands with tilt, before the filter (PRE-FILTER) and after it (POST-FILTER), shared by both scenes. The label shows the EQ rows and curve; the square switches the EQ. Drag nodes for frequency and gain, the wheel or the brackets for Q, the dashed line for the tilt pivot. |
| Oversampling | 1x to 8x. Some families and the wrap modes need a higher rate; the cell shows the rate actually running, with a `*` when it is raised above your setting. |
| I>O | output level against input level |
| LIMIT | a safety limiter on the output, on by default; the box below shows its gain reduction |
| IN / OUT | meters (click to cycle the range) |
| MIX, OUT GAIN | dry / processed blend, final level |
| BYPASS | plain bypass at the plug-in's latency |

## 8. Inputs

SatFilt takes a stereo **sidechain** input (used by SC EXT) and **MIDI notes** (any channel; used by the MIDI source). In REAPER, route the key track to channels 3/4 for the sidechain, and send MIDI to the track the plug-in is on.

## 9. Recipes

**Squelchy bass.** LADDER, cutoff around 400 Hz, RES 60 %, STAGE LOOP with a Tube shape and DRIVE 40 %. Modulator A: MIDI, ENVELOPE, saw, CUTOFF, depth 50 % down.

**Ducked filter.** Modulator A: SC EXT, FREE, CUTOFF, depth 60 % down, THRES -24, fast ATK. The kick on the sidechain closes the filter on every hit.

**Wide shimmer.** TANK in scene B, PARALLEL with a clean SVF in A; COLOR DIFFUSOR POST-FILT on B, LFO on COLOR MIX with WIDTH 50 %.

## 10. Good to know

- **Latency** is reported to the host and follows the oversampling actually running (and the wrap modes, which force 4x).
- **Presets:** ten factory presets ship with the plug-in; yours are saved to `SatFilt/Presets` in your application-support folder. They carry drawn waveshapes and modulator cycles. A name in asterisks means the preset has been modified.
- **Themes:** click the logo for the next theme, double-click it for dark / light, right-click for the list.
- Double-click any slider to reset it.
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it.
- **Window:** pick a scale from 75 % to 250 % in the header, or drag the corner. **STARTUP SCALE** (Preferences) is the size new instances open at. If the window comes back blurry or the wrong size (after a Mac wakes, or a move to another screen), right-click an empty part of the panel and pick **RESET SCALE**.
- **Preferences** (About page): color mode and scheme, your own themes, FONT MONO | SANS, STARTUP SCALE and DICE RANGE. Shift + click on the logo rolls a random color scheme and font; DICE RANGE goes from SAFE (always legible) to WILD.
- The keyboard popup (preset and theme names) takes typing from the computer keyboard. In REAPER, enable *Send all keyboard input to plug-in* in the FX window.

## Support and links

- Source code, issues and releases: [github.com/thomchantra/SatComp](https://github.com/thomchantra/SatComp)
- Support the project: [ko-fi.com/thomchantra](https://ko-fi.com/thomchantra)

Found a bug or have an idea? Open an issue on GitHub. Thank you for using SatFilt.

## Notes to check (delete before the PDF)

- Recipe values are suggestions, not yet tried by ear.
- Sidechain routing line (channels 3/4) assumes REAPER's default pin mapping for the aux input.
