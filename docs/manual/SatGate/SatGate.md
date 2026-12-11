---
title: SatGate
version: 0.1.0
tagline: Gate and envelope shaper with a saturator the hits push, and MIDI out
---

# SatGate 0.1.0

A gate and envelope shaper for drums, pads and anything that should breathe in time. The gate can follow the input, a sidechain, MIDI notes or its own clock, play a drawn envelope instead of opening and closing, push a saturator harder on every hit, glue the result with a one-knob compressor, and send MIDI from the hits.

<!--hero:satgate-->

**At a glance**

- Gate or envelope triggered by the audio, MIDI, the sidechain or an internal ARP clock
- MIDI out with velocity and CC mapping
- 16 waveshapers with 8 hit-driven modes
- A 2-knob compressor (COMP and SPEED)
- Up to x4 oversampling

## 1. The idea

Three things happen to every hit:

1. **The gate** decides when the sound plays. **SOURCE** says what opens it: the input (**DRY**), the sidechain (**EXT**), held **MIDI** notes, or **ARP**, an internal square on a clock.
2. **The saturator** colors the sound, and **DEPTH** lets each opening push it towards a hotter **MODE**: dirt on the hits, clean in between.
3. **COMP** evens it out afterwards.

**VOL>GATE** and **VOL>SAT** make all of this follow how hard each hit is (MIDI: its velocity). **MIDI OUT** turns the hits into notes or a controller for another instrument.

## 2. Layout

| Area | What it does |
|---|---|
| Header | logo (themes), title (About, preferences, changelog), oversampling (OFF by default), save icon, preset name with previous / next, `?` help mode, window scale, BYPASS |
| Second row | CUE, SOURCE, NOTE, CH (with the incoming velocity as a faint bar), EXT SC level or the MIDI monitor (ARP: RETRIG), MIDI MAP, I>O |
| Left column | I peak readout and K square over the input and key meters (drag them for THRESHOLD; right-click any meter for its range); THRESHOLD, RMS SIZE, IN GAIN |
| Key column | L.AHEAD, the key filter view, HPF / LPF |
| Viewport | the scope (gated signal, what the gate removed in the accent color, the key as a faint line) with its display row; the drawn envelope in ENVELOPE; the map graph in MIDI MAP |
| Hub | the gate or envelope controls (two rows), then the sat row: curve thumbnail, SAT / PRE-GTE, shape / DRIVE, MODE / DEPTH, COMP / SPEED |
| Right column | G square and O peak readout over the gate and output meters, MUTE; MIDI out, INV GATE, MIX, OUT GAIN |

Turn on help mode with the `?` in the preset field: hovering any control then shows what it does.

## 3. The gate

Set **THRESHOLD** by dragging the I or K meter (the line jumps to the pointer; shift for fine steps, double-click resets), the scope up and down, or its cell; the threshold and the close level (**HYSTERESIS** under it) are marked on the I and K meters and on the scope. **ATTACK**, **HOLD** and **RELEASE** shape the opening and closing; **REDUCTION** is how far a closed gate turns the sound down (**-INF** = silence). **L.AHEAD** delays the audio so the gate is already open when the hit arrives (it adds latency).

The key can be filtered: **HPF** keeps a bass line from opening a hi-hat gate, **LPF** keeps cymbals off a kick. Drag the dots in the key filter view, or listen to the key with **CUE**. **RMS SIZE** reads the key's body instead of its peaks.

| SOURCE | What opens the gate |
|---|---|
| **DRY** | the input itself |
| **EXT** | the sidechain bus (the EXT SC cell shows its level, or NO SC) |
| **MIDI** | held notes, filtered by NOTE and CH |
| **ARP** | an internal square at RATE (FREE in Hz, SYNC in note divisions locked to the host), open for DUTY of each step, SMOOTH rounding its edges; with **RETRIG** a MIDI note restarts the cycle |

**INV GATE** turns it into a ducker: the sound drops while the key is over the threshold.

## 4. The envelope

Switch **GATE | ENVELOPE** to ENVELOPE and the gate plays your drawing instead of opening and closing. The same key, note or clock triggers it; REDUCTION is its floor.

| ENV MODE | How the drawing runs |
|---|---|
| **ONE-SHOT** | once over LEN per trigger |
| **RETRIG** | loops while the gate is open, restarting on each trigger |
| **LOOP** | loops on the RATE clock while the gate is open |
| **CYCLE** | loops on the RATE clock, whatever the gate does |

**LEN** is in ms in FREE; in SYNC it is a note division, or ms after a click on its label (**LEN / MS**). **DLY** delays the start. **SHAPE** loads a ready envelope (your edits to each shape are kept while you try the others), **SMOOTH** rounds the corners and **DUTY** leans the drawing earlier or later.

In the editor: click to add a point, drag to move it or to bend a segment by its hollow handle, double-click to remove. **LIN / CRV / SQR** draws straight lines, curves or steps (SQR paints one level per grid cell); **GRID** with **LOCK / SNAP / FREE** sets how points land on the grid. Hold shift to ignore the grid.

## 5. Saturate

**SAT** switches the saturator on; **PRE-GTE / POST-GTE** (click to flip) puts it before the gate, so the gate also cuts the distortion's tail, or after it, so it shapes the gated hits. Pick one of the family shapes and set **DRIVE**.

**DEPTH** is how far each opening (or the envelope) pushes the saturator towards **MODE**:

| MODE | Where the hits push it |
|---|---|
| **MORPH** | along TUBE > DIODE > SINE FOLD > TRI FOLD from the chosen shape |
| **DRIVE** | more of the same shape |
| **CLIP** | towards a hard clip |
| **FOLD** | towards a sine fold |
| **PHASE** | a phase wobble that follows the signal |
| **BIAS** | an uneven, even-harmonic tilt |
| **CRUSH** | bit and rate reduction |
| **RECT** | rectified, an octave-up buzz |

The thumbnail shows the curve as it is pushed; the faint bar in DEPTH shows the push moving. Oversampling (header, OFF by default) tames the aliasing of the folding modes at a little latency and CPU.

## 6. Loudness follows the hit

**VOL>GATE** lets soft hits open the gate less; **VOL>SAT** lets hard hits push the saturator further. With MIDI (and ARP RETRIG) they read the note's velocity and their labels say VEL>. **VOL SPEED** sets how quickly the loudness is read: slow follows a hit's body, fast catches every transient. The faint accent bar in both cells is that loudness live, so VOL SPEED can be set by eye.

## 7. COMP, MIX and the output

**COMP** is the family's one-knob compressor after the gate and the saturator; its cell shows the gain reduction. **SPEED** sets its timing: slow glues, fast flattens. **MIX** blends the result with the dry input (the faint bar is the share), **OUT GAIN** sets the level. The **O** readout holds an over in the accent color until clicked; **I>O** compares the output with the input.

## 8. MIDI out

The OUT list in the right column: **AUDIO** sends no MIDI, **MIDI** sends MIDI only and passes the audio through untouched, **BOTH** sends both. Each opening sends a note on **NOTE / CH**, timed with the hit as heard (L.AHEAD included); it ends when the gate closes or after **NOTE LEN**.

**MUTE** (under the O meter) silences the audio while the MIDI keeps going: drums on a track triggering a sampler on the same track. BYPASS overrides it.

**MIDI MAP** shows the MIDI page: the map graph in the viewport, its settings in the hub.

| Control | What it does |
|---|---|
| **FIXED / MAPPED** | every note at VELOCITY, or the hit's level through the graph |
| **TARGET** | MAPPED: the note's velocity (**VEL**), a controller (**CC**, with **CC#**), channel aftertouch (**AT**) or pitch bend (**PB**) |
| **LO / HI** (IN) | the levels (dB) that map to the bottom and top of the output; the graph's handles across |
| **OUT LO / OUT HI** | the output range; the handles up and down |
| **CURVE** | bends the map (wheel on the graph) |
| **SMOOTH** | slews the controllers |

The controllers are sent while the gate is open and return to OUT LO when it closes. REAPER and Bitwig take MIDI out from an audio effect; Live and Logic do not.

## 9. Presets

The preset field lists the factory presets, then yours; the save icon stores the current settings, the drawn envelope and its shape included. A preset name in stars (`*NAME*`) means something has changed since it was loaded. Twelve factory presets ship with the plug-in; yours are saved to `SatGate/Presets` in your application-support folder.

## 10. Good to know

- **Latency** is reported to the host: L.AHEAD and the oversampling add to it.
- **Themes:** click the logo for the next theme, double-click it for dark / light, right-click for the list. The title opens About, Preferences and the changelog. **VIZ FILL** (Preferences) draws the scope solid or as an outline.
- Double-click any slider to reset it.
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it.
- **Window:** pick a scale from 75 % to 250 % in the header, or drag the corner. **STARTUP SCALE** (Preferences) is the size new instances open at. If the window comes back blurry or the wrong size (after a Mac wakes, or a move to another screen), right-click an empty part of the panel and pick **RESET SCALE**.
- **Preferences** (About page): color mode and scheme, your own themes, FONT MONO | SANS, STARTUP SCALE and DICE RANGE. Shift + click on the logo rolls a random color scheme and font; DICE RANGE goes from SAFE (always legible) to WILD.
- The keyboard popup (preset and theme names) takes typing from the computer keyboard. In REAPER, enable *Send all keyboard input to plug-in* in the FX window.

## Support and links

- Source code, issues and releases: [github.com/thomchantra/SatComp](https://github.com/thomchantra/SatComp)
- Support the project: [ko-fi.com/thomchantra](https://ko-fi.com/thomchantra)

Found a bug or have an idea? Open an issue on GitHub. Thank you for using SatGate.

## Notes to check (author's review list, not in the PDF)

- MODE target mappings are assumed (spec 14.3), judged by ear in REAPER.
- MIDI out timing against REAPER's PDC is untested (spec 7.2 [test]).
