---
title: SatLim
version: 0.3.0
tagline: 2-stage clipper / limiter with waveshaping saturator
screenshot: ../../screenshots/v054/satlim.png
---

# SatLim 0.3.0

A 2-stage clipper and limiter with a waveshaping saturator. When you need to nuke it from orbit.

<!--hero:satlim-->

**At a glance**

- 4 clipper curves: HARD CLIP, SOFT CLIP, 2:1 and 4:1
- A limiter with lookahead for true-peak limiting
- 16 waveshapers plus a Custom draw mode
- DELTA and EL MATCH (equal loudness) monitoring
- Up to x8 oversampling

## 1. The idea

SatLim chews the signal in three steps: a saturator, a clipper that bricks the peaks, and a true-peak limiter that catches what the clipper leaves behind. Each of the last two can run alone.

<!--flow:satlim-->

- **THRESH** is the input level that lands on the ceiling. The signal is lifted by `CEIL - THRESH` dB, so lowering the threshold pushes harder into the clipper and limiter.
- **CLIP** and **LIMIT** switch the two stages: the clipper alone, the limiter alone, or the clipper ahead of the limiter.
- **The clipper** cuts the peaks instantly (oversampled). The more it takes, the less the limiter has to do, and the more the transients get bricked.
- **The limiter** turns the level down smoothly when a peak would pass the ceiling. With **LOOKAHEAD** on it is a true-peak brickwall.
- **OUT GAIN** is after the limiter on purpose. The ceiling is what the limiter holds; the output gain is free, so you can pull the level back for converters that see inter-sample peaks.

## 2. Layout

| Area | What it does |
|---|---|
| Header | logo (themes), window scale, DELTA, BYPASS; the preset bar with `?` help mode under it |
| Transient scope | the output with what the limiter and the clipper removed, stacked |
| Scope controls | SRC, WAVE, WIN and CEIL settings under the scope |
| Saturator (left) | shaper, DRIVE, BIAS, ASYM, HP, LP, TONE, SAT MIX, SAT GAIN and the transfer plot |
| Meters (middle) | EL MATCH over the post-saturator level, gain reduction and output level meters |
| Right column | oversampling, readouts, LOOKAHEAD, CLIP / LIMIT, the clip point, CLIP TYPE and KNEE, CEIL, THRESH, RELEASE, OUT GAIN |

## 3. Clipper and limiter

| Control | What it does |
|---|---|
| CLIP / LIMIT | switch the clipper and the limiter (either, both or neither) |
| CLIP | with both stages on: the clip point against the ceiling, -6 to +6 dB. Below 0 the clipper bricks more of the transients (punchier, more edge); above 0 it hands them to the limiter (smoother, cleaner). |
| CLIP TYPE | the clipper curve: **HARD CLIP** a straight cut, **SOFT CLIP** a rounded corner, **2:1** and **4:1** squeeze the peaks gradually, like a very fast compressor |
| KNEE | where the clip curve starts to bend below the clip point. Lower is more gradual and also lifts quieter material for a denser sound. No effect on HARD CLIP. |
| CEIL | the level the limiter holds (default -0.3 dB, headroom for lossy encoding) |
| THRESH | input level that lands on the ceiling; lower is louder and harder |
| RELEASE | 5 to 500 ms. A shorter release gives a denser, punchier result and more distortion; a longer one is smoother. **AUTO** in its corner adapts the release to the material (the slider locks while it is on). |
| LOOKAHEAD | on: 1.5 ms lookahead with true-peak detection, a brickwall. Off: zero limiter latency (handy while tracking), but the gain follows sample peaks, so very fast transients can slip through. |
| OUT GAIN | final level, after the limiter |
| x1 / x2 / x4 / x8 | oversampling of the saturator, the clipper and the limiter (less aliasing, more accurate peaks, more CPU and latency) |

**Balance THRESH and CLIP.** Use THRESH to set how hard the signal hits the ceiling and the clip point to choose how much of that is bricked by the clipper instead of squeezed by the limiter. More clip sounds harder and more distorted; more limiting sounds denser and flatter.

### EL MATCH

**EL MATCH** (equal loudness match) turns the output down to the loudness of the dry signal, so switching BYPASS compares the sound, not the level. It only ever turns down, never up, and the button shows how much it takes off. It is a listening aid like DELTA: it is never saved with the project. Turn it off before you render.

## 4. Saturator

| Control | What it does |
|---|---|
| Shaper | 16 waveshapers plus **Custom**, from Tube for warm saturation through Tri Fold for destruction to your own drawn curve |
| DRIVE, BIAS, ASYM, HP, LP, TONE, SAT MIX | the same as in SatComp: push, offset, even-order amount, band split, tone, wet/dry |
| SAT GAIN | level after the saturator. Click the **SAT** readout to auto-match it. |

**Custom curve.** Click the pencil icon to draw your own transfer curve (up to 20 points), with ODD and EVEN tools that draw one half and mirror it. The plot highlights the stretch of the curve the signal reaches.

## 5. Scope and meters

The **transient scope** shows the output waveform (UI color) with two things stacked on top: what the limiter removed (solid accent) and what the clipper removed (hatched accent), up to the peak before clipping. Drag the scope to change its window; **CEIL** sets the ceiling of the view (+10 to -14 dB) so heavy clipping above 0 dBFS stays visible.

| Readout | Meaning |
|---|---|
| GR | limiter gain reduction |
| CLIP | clipper reduction |
| TRU.PK | true peak of the output (8x), whether lookahead is on or off. It turns accent only when it clips. |
| RMS | output level |

The **gain reduction meter** splits the same way: the limiter's part solid, the clipper's part hatched under it. **Click** it to cycle its range. The output meter's top block holds the clip lamp; **click** it to reset it and the peak readout.

## 6. Output and tools

| Control | What it does |
|---|---|
| DELTA | listen to what the clipper and limiter removed |
| BYPASS | plain bypass: your input at the plug-in's latency, at its own level |

## 7. Recipes

**Master-bus loudness.** Pick Tube with low drive, a ceiling at -1 dB, THRESH around -4 to -6 dB, both stages on with SOFT CLIP and the clip point a little under 0. Use a release around 40 ms or AUTO, and check with EL MATCH on. Pull OUT GAIN down 0.5 dB if you need headroom for the converter.

**Crunchy drums.** Diode with 30 % drive, x4, LOOKAHEAD off, a short release, HARD CLIP and the clip point at -3 dB or lower. Watch the scope: the hatched part is the clipper doing the work.

**Brickwall safety.** Switch CLIP off and LOOKAHEAD on, put the ceiling where you want it and use a low threshold only if you want loudness as well as protection.

## 8. Good to know

- **Latency** is the saturator oversampler plus the clipper oversampler plus the limiter lookahead. It is reported to the host and changes with the x1-x8 setting and LOOKAHEAD.
- **Presets:** six factory presets ship with the plug-in (a name in asterisks has been modified); yours are saved to `SatLim/Presets` in your application-support folder.
- **Themes:** click the logo for the next scheme, double-click it for dark/light, right-click for the list. **Preferences** has **SCOPE FILL**: solid bars or an outline.
- **About page:** click the title for the signal flow, **OPEN MANUAL (PDF)**, Preferences and the changelog.
- Double-click any slider to reset it.
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it.
- **Window:** pick a scale from 75 % to 250 % in the header, or drag the corner. **STARTUP SCALE** (Preferences) is the size new instances open at. If the window comes back blurry or the wrong size (after a Mac wakes, or a move to another screen), right-click an empty part of the panel and pick **RESET SCALE**.
- **Preferences** (About page): color mode and scheme, your own themes, FONT MONO | SANS, STARTUP SCALE and DICE RANGE. Shift + click on the logo rolls a random color scheme and font; DICE RANGE goes from SAFE (always legible) to WILD.
- The keyboard popup (preset and theme names) takes typing from the computer keyboard. In REAPER, enable *Send all keyboard input to plug-in* in the FX window.

## Support and links

- Source code, issues and releases: [github.com/thomchantra/SatComp](https://github.com/thomchantra/SatComp)
- Support the project: [ko-fi.com/thomchantra](https://ko-fi.com/thomchantra)

Found a bug or have an idea? Open an issue on GitHub. Thank you for using SatLim.

## Notes to check (delete before the PDF)

- Header cells: DELTA and BYPASS positions; the window-scale cell.
- Scope SRC and WAVE option names.
- Recipe values are suggestions, not presets.
