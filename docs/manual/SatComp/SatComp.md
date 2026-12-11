---
title: SatComp
version: 0.5.5
tagline: waveshaping saturator with compressor and 2-stage 3-band EQ
screenshot: ../../screenshots/v054/satcomp.png
---

# SatComp 0.5.5

A waveshaping saturator with a compressor and a 2-stage 3-band EQ. Give the compressor more spice to squash. Made with bricking intentions.

<!--hero:satcomp-->

**At a glance**

- 3 compression modes: DWNWARD, UPWARD and UP/DWN (both)
- 16 waveshapers plus a Custom draw mode
- 3-band EQ before and after the compressor
- Up to x4 oversampling
- True-peak output limiter

## 1. The idea

SatComp is a single strip: a saturator that feeds a compressor, with an EQ stage on either side of the compressor and a true-peak limiter at the end. The compressor sees what the saturator and the pre EQ made of the signal. MIX blends the compressor's input back in, in parallel.

<!--flow:satcomp-->

The saturator comes first on purpose: driving the shaper changes what the compressor hears, so the harder you saturate, the more there is to squash.

## 2. Layout

| Area | What it does |
|---|---|
| Header | logo (themes), preset bar with `?` help mode, window scale, SAT, oversampling, SIDECHAIN, EQ page, LIM, DELTA, BYPASS |
| Saturator (left) | shaper, DRIVE, BIAS, ASYM, HP, LP, TONE, SAT MIX, SAT GAIN and the transfer plot |
| Compressor plot (middle) | transfer curve with the live operating point, the threshold dot and the ratio square; the range is adjustable and a dashed line marks 0 dB. The corner icon swaps it for the waveform scope. |
| Compressor cells | THRESH, RATIO, ATTACK, RELEASE, the mode switch with RNGE, KNEE, K.SHAPE, PEAK>RMS, LOW CUT, L.AHEAD, SPEED, FF>FB, GR DIST |
| Output column | LIM / TRIM / PK / RMS readouts, GAIN MATCH, IN>OUT, MAKEUP, MIX, OUT GAIN |
| Meters | post-saturator level meter (drag it for THRESH), gain reduction meter, output meter |

## 3. Saturator

| Control | What it does |
|---|---|
| SAT | the header switch for the whole saturator. Off, the compressor works on the clean signal, at the same latency. |
| Shaper | 16 waveshapers plus **Custom**: Tube, Soft, Rational, Atan, Hard, Tri Fold, Sine Fold, Crossover, Cheby, Wrap, Rectify, Bitcrush, Asym Fold, Diode, Ratio 2:1, Ratio 4:1 and Custom |
| DRIVE | how hard the signal is pushed into the shaper |
| BIAS | shifts the signal off-center before the shaper: more even harmonics |
| ASYM | how much of the shaper's even-order part is kept. Lowering it stops lopsided curves from dragging DC and sub-bass pulses into the signal. Stored per shaper. |
| HP / LP | decide which part of the signal is saturated; the rest passes clean |
| TONE | low-pass on the shaped signal only |
| SAT MIX | blend between clean and saturated |
| SAT GAIN | level after the saturator, which is also the compressor's input level. Click the **SAT** readout in the plot corner to auto-match it. |
| x1 / x2 / x4 | oversampling of the saturator (less aliasing, more latency) |

**Custom curve.** Click the pencil icon in the plot corner to draw your own curve (up to 20 points). The ODD and EVEN tools draw one half and mirror it, point-symmetric (ODD) or across the Y axis (EVEN). The plot highlights the stretch of the curve the signal actually reaches.

## 4. Compressor

| Control | What it does |
|---|---|
| THRESH / RATIO | where compression starts and how much. You can also drag the dot (threshold) and the square (ratio) in the plot, or grab the curve itself: the line above the threshold drags the ratio, the line below it the threshold. The thin level meter left of THRESH and the scope (up and down) set the threshold too. |
| DWNWARD / UPWARD / UP/DWN | the compressor mode: **DWNWARD** squashes what is above the threshold, **UPWARD** lifts the quiet parts below it, **UP/DWN** does both. **RNGE** caps how far the lift goes. The GR meter, the plot and the scope follow the mode. |
| ATTACK / RELEASE | how fast the gain reacts |
| KNEE / K.SHAPE | width and curve of the transition around the threshold |
| PEAK>RMS | detector type: 0 % peak, 100 % RMS |
| LOW CUT | high-pass in the detector only, so kicks and bass stop driving the reduction. The audio is untouched. |
| L.AHEAD | lookahead: the detector sees the signal before the gain is applied, so the compressor is already down when a transient arrives |
| SPEED | scales attack and release together |
| FF>FB | detector topology: 0 % feed-forward, 100 % feedback |
| GR DIST | soft saturation after the gain reduction, growing with how hard the compressor works |

### The plot

Both axes show the same range in dB. **CEIL** (0 to +18 dB) and **FLOOR** (-12 to -72 dB), the two small labels in its lower right corner, set that range: drag them up or down, use the wheel, or double-click to reset. With the ceiling above 0 the plot shows what a hot signal does: dashed lines mark 0 dB, and the live level can run past them. The range is saved with the project.

### Sidechain

**SIDECHAIN** keys the compressor from the second stereo input, with key gain, HP and LP and a **SOLO** to listen to the key. **KEY MIX** takes the place of FF>FB and blends the key with the signal's own level. Routing belongs to the track, so the switch is saved with the project but not in presets.

## 5. EQ

The **EQ** button opens two EQ stages, one before and one after the compressor. Each has three bands plus a tilt, with a live spectrum. Use the pre stage to change what the compressor reacts to, the post stage to refine the tone.

In the view, drag a node for its frequency and gain (a cut filter has no gain). The node you clicked last shows two **Q brackets**: drag one sideways to set the band's Q, closed for narrow, open for broad. The wheel sets the Q of the nearest node. Drag the dotted pivot line to move the tilt's pivot, and drag anywhere else to tilt. Double-click a node, the pivot or an empty spot to reset it.

## 6. Output

| Control | What it does |
|---|---|
| MAKEUP | gain after the compressor |
| MIX | parallel blend of the processed signal with the dry input |
| OUT GAIN | final level |
| LIM | true-peak brickwall output limiter at -0.2 dBTP, on by default. Its reduction is the LIM readout. |
| GAIN MATCH | measures the loudness change for 3 seconds and stores a trim so processed and dry levels match |
| IN>OUT | net loudness change across the plug-in |
| DELTA | listen to what the compressor removes |
| BYPASS | plain bypass at the plug-in's latency: your dry signal at its own level |

The **gain reduction meter** on the right shows the compressor's work: in DWNWARD the reduction grows from the top, in UPWARD the lift rises from the bottom, in UP/DWN both grow from the center. **Click** it to cycle its range. The number at the top is the reduction. The thin meter left of THRESH is the level after the saturator, which is what the compressor hears; the accent line on it is the threshold. Click or drag it to set THRESH (Shift for fine steps, double-click resets). It turns accent for a second when the saturator output passes 0 dBFS. **Click** the output meter's top block to reset the clip lamp and the peak readout.

**Waveform scope.** Click the icon in the corner of the compressor plot for a half or full wave view of the output with the gain reduction stacked on top in the accent color, and the lift in its inverse (a transient meter). The dashed **THR** line is the threshold: drag the scope up and down to set it, sideways for the time window (**WIN**). **CEIL** under it sets the top of the view. The **DISPLAY** square left of the scope icon cycles the wave between FILL, LINE and OFF.

## 7. Recipes

**Thick drums.** Pick Tube or Diode, drive to 30-40 %, set ASYM to around 50 %, then compress with a fast attack and a medium release. Let the compressor squash what the saturator added.

**Grit that follows the level.** Raise GR DIST. The distortion grows with how hard the compressor works and vanishes when it is not reducing.

**Ducking.** Turn SIDECHAIN on and key from a kick. Raise LOW CUT to keep bass from fighting the key.

**Lift the room.** Switch to UPWARD, set the threshold just under the body of the hits and RNGE to 6-10 dB. The tails and the room come up, the hits stay where they are.

## 8. Good to know

- **Latency** is constant (about 2.2 ms at 48 kHz) and reported to the host, whether the limiter is on or off.
- **Presets:** seven factory presets ship with the plug-in; yours are saved to `SatComp/Presets` in your application-support folder. A name in asterisks means the preset has been modified.
- **Themes:** click the logo for the next scheme, double-click it for dark/light, right-click for the list. The title opens About, Preferences and the changelog.
- **About page:** click the title. **OPEN MANUAL (PDF)** opens this manual. The signal flow is live, and its PRE EQ, POST EQ and LIM blocks are switches you can click to bypass them.
- Double-click any slider to reset it.
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it.
- **Window:** pick a scale from 75 % to 250 % in the header, or drag the corner. **STARTUP SCALE** (Preferences) is the size new instances open at. If the window comes back blurry or the wrong size (after a Mac wakes, or a move to another screen), right-click an empty part of the panel and pick **RESET SCALE**.
- **Preferences** (About page): color mode and scheme, your own themes, FONT MONO | SANS, STARTUP SCALE and DICE RANGE. Shift + click on the logo rolls a random color scheme and font; DICE RANGE goes from SAFE (always legible) to WILD.
- The keyboard popup (preset and theme names) takes typing from the computer keyboard. In REAPER, enable *Send all keyboard input to plug-in* in the FX window.

## Support and links

- Source code, issues and releases: [github.com/thomchantra/SatComp](https://github.com/thomchantra/SatComp)
- Support the project: [ko-fi.com/thomchantra](https://ko-fi.com/thomchantra)

Found a bug or have an idea? Open an issue on GitHub. Thank you for using SatComp.

## Notes to check (delete before the PDF)

- Order of the pre and post EQ relative to the saturator (diagram assumes sat > comp, pre EQ first in the chain).
- Hero figure is still the v054 screenshot (layout unchanged in 0.5.5 apart from SAT in the header).
- Recipe values are suggestions.
