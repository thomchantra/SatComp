---
title: SatVerb
version: 0.1.0
tagline: Spatial saturation suite: three effect slots from sixteen delays, reverbs and textures, a saturator in every one, and a gate
---

# SatVerb 0.1.0

A spatial saturation suite with three effect slots and a built-in gate. Mix, match and route between sixteen effects from three groups (delay, reverb, texture), each with its own saturator that can sit inside the feedback loop. In space, no one can hear you saturate.

<!--hero:satverb-->

**At a glance**

- 3 routable slots from 16 spatial and textural effects (delay, reverb, texture) and a routable gate
- Gate or envelope triggered by the audio, MIDI, the sidechain or an internal ARP clock
- 16 waveshapers plus a Custom draw mode in every slot, PRE, POST, in the LOOP or WEAR
- Up to x4 oversampling

## 1. The idea

SatVerb is a chain of three **slots** plus a **gate**. Each slot holds one effect from the roster below. The slots run in series, in the order you set under **ROUTING**, and the gate can sit before any of them or last. Each slot has its own saturator strip, movement (MOD) row, band filter, MIX and OUT, so a delay can feed a saturated plate that feeds a shimmer, or a reverb can be gated like it is 1984.

What goes out is the dry input blended with the chain by the main **MIX**, after the output stage (COMP, the FILTER, MONO SUB) and **OUT GAIN**. Loudness is matched across members, so swapping one effect for another does not jump in level.

## 2. The roster

| Group | Member | What it is |
|---|---|---|
| Delay | **DELAY** | four delay flavors: **ECHO** straight repeats, clean or tape-worn; **PING** repeats bouncing left / right; **DUAL** separate L and R times that can cross-feed; **SPRING** a twangy, chirping spring tank |
| | **BOUNCE** | a delay modeled after a falling, bouncing ball |
| | **GRAIN DELAY** | a chop-and-scatter granular delay |
| Reverb | **ROOM** | a small room with clear early reflections |
| | **CHAMBER** | a live room, dense and even |
| | **TILE** | a hard-walled bathroom with flutter echo |
| | **PLATE** | the classic bright, dense plate |
| | **HALL** | a big, smooth space |
| | **CLOUD** | a soft wash that blooms and spreads |
| | **TANK** | a lean, colored four-line tank |
| | **VAST** | huge swells that can ring for minutes |
| Texture | **VAPORIZE** | a pitch-shifting granular unit |
| | **SHIMMER** | a pitch shifter looped inside a reverb |
| | **RESONATOR** | a singing bowl / cymbal ringing infuser |
| | **RAIN** | an ambient noise bed |
| | **WATERDROP** | a water drip and splash generator |

An effect can be in one slot at a time. Each member keeps its own settings while it is not loaded.

## 3. Layout

| Area | What it does |
|---|---|
| Header | logo (themes), title (About, preferences, changelog), oversampling, save icon, preset name with previous / next, `?` help mode, ROUTING and its chips, window scale, CLEAR, BYPASS |
| Slot columns (three) | per slot: the number (its place in the chain), the group tag, the member with arrows; the display and the module meter; the member's controls; the MOD row; MIX and OUT; the SAT strip at the bottom |
| Meter column | MUTE, the I and O meters (faders for IN and OUT GAIN), MIX |
| Output column | the gate's place and its GATE button, the goniometer or spectrum with I>O, FREEZE, FILTER, MONO SUB, IN, COMP, OUT GAIN |

**The GATE button** opens the gate page over the three slot columns; click it again for the slots. The meters and the output column stay.

Turn on help mode with the `?` in the preset field: hovering any control then shows what it does.

## 4. Slots and routing

- **Click** a slot's group tag (DELAY, REVERB, TEXTURE) to switch that effect on or off. **Shift + click** solos it: the slots not soloed pass their input through (two soloed run in series), and the gate still applies. Solo is saved with the project.
- **Click** the member name for the full list, or **right-click** the column head. A member already in another slot swaps places with this one. **INITIALIZE MODULE** (in the right-click menu) resets the effect. The arrows step to the next member of the same group that is not in another slot.
- **Drag** a slot's number onto another column to swap the two effects; dropped on GATE, it moves the gate there.
- **ROUTING** shows the three slots and the gate as chips, left to right as they run. Click a chip to switch it on or off, drag it sideways to change the order, shift + click to solo.

**Where the gate goes.** GATE at the end cuts the whole tail. Before an effect it gates what feeds that effect, and the effect rings out.

## 5. Shared module controls

Every slot carries the same set of controls around the member's own:

| Control | What it does |
|---|---|
| **MIX** | the module's own blend of its effect with what came into it (in series: what goes on to the next slot) |
| **OUT** | the module's output level, after its MIX. Also: drag the module meter. |
| Band graph | **FREQ** across, **BW** up and down (top = open). Inside a feedback loop, each pass loses a little more outside the band. Drag to move both, wheel for BW, double-click to reset. |
| Module meter | the module's output with a peak hold. It turns accent for a second after an over: pull its OUT down. Drag or wheel for OUT, double-click for 0 dB. |
| **MOD row** | how the module moves: a MODE list, **DEPTH**, and **MOD / RATE** (how much and how fast) |

**MOD modes.** DELAY, the reverbs and SHIMMER offer **WOBBLE** (a smooth random on the lines; DEPTH blends a steady sine into it), **DRIFT** (a slower, wider pitch drift), **CHORUS**, **FLANGE** and **PHASER** on the output, and **SHIFT** (the output a few cents up, up to 50). RESONATOR has **VIBRATO**, **WANDER** (the modes drift), **STRIKE** (each attack re-rolls the modes), CHORUS, FLANGE, PHASER and SHIFT; the other members have VIBRATO, CHORUS, FLANGE, PHASER and SHIFT. The reverbs also have a **SHAPE / TARGET** cell: RND or SINE movement on the LINES, the diffusers (DIFF) or BOTH.

### The SAT strip

Each slot's strip at the bottom has a shape (the family's 16 waveshapers or **CUSTOM**), **DRIVE** (level matched, so it adds harmonics, not loudness) and **STAGE**:

| STAGE | Where the saturator sits |
|---|---|
| **PRE** | before the effect |
| **POST** | after the effect |
| **LOOP** | inside the feedback loop, level-neutral: it colors every pass and holds FEEDBACK past 100 % |
| **WEAR** | in the loop with a bit loss per pass, so quiet tails crumble |

**SAT** switches it on or off. The **=** button opens the big view over the column: the curve as heard, **BIAS**, **TILE** (FLAT clips, MIRROR folds back, REPEAT starts over), **ASYM**, and the pencil, which switches the shape to CUSTOM and opens the curve editor (LINEAR or CURVE segments, free, odd and even mirror tools; click to add a point, drag to move it or bend a segment by its hollow handle, double-click to remove). VAPORIZE puts its per-grain **MOD** in this place instead (see 7).

## 6. Delays

| Control | What it does |
|---|---|
| Mode | DELAY's flavor: ECHO, PING, DUAL or SPRING (arrows, or the member menu) |
| **RATE** (L / R) | the delay time, in ms (**FREE**) or a note division at the host tempo (**SYNC**). DUAL has its own RATE R. SPRING: the spring's length. |
| **FEEDBACK** | how loud each repeat is. Past 100 % the repeats grow until the ceiling holds them. |
| **OFFSET** | ECHO / PING: one side up to 50 % longer, for a wider, uneven bounce |
| **XTALK** | DUAL: how much of each side feeds the other |
| **WIDTH** | stereo width of the repeats (0 = mono) |
| **TAPE** | ECHO / PING / DUAL: wow and flutter, each pass a little darker |
| **DUCK** | lowers the repeats while the input plays, so they come up in the gaps |
| **TENSION**, **CHIRP** | SPRING: slack and dark to taut and bright; how strongly the drip sweeps down |
| **PUNCH** | top right of the display: OTT-style three-band compression on the repeats, upward and downward, with auto make-up. The repeats come out dense and even. Lit while on, accent while it is working. |

The display shows the input (faint) with the repeats over it, newest on the right; the ticks mark the delay time back from now.

**BOUNCE**: **DROP** is the time to the first bounce (FREE or SYNC); **ELASTIC** how much each bounce keeps; **HITS** the most bounces (2 to 48); **STIFF** rubber to steel; **SPREAD** how far they wander across the stereo field; **JITTER** each bounce a little early or late.

**GRAIN DELAY**: grains around **TIME** (FREE or SYNC), each **SIZE** long (10 to 500 ms) at **DENSITY** per second; **SPRAY** scatters them from TIME, **FEEDBACK** re-grains each pass, **REVERSE** is the share played backwards, **SPREAD** the stereo scatter. **STACK / RATIO** adds a second grain delay in series at TIME x RATIO.

## 7. Reverbs and textures

**Reverbs** share **PRE-DLY** (space between the hit and its tail), **SIZE**, **FEEDBACK** (the decay, about 0.2 s to 30 s; past 100 % the tail grows until the ceiling or a LOOP sat holds it), **DIFFUSION** (distinct echoes to a dense wash), **WIDTH** and **MOD / RATE**. The display is the reverb's impulse response rendered in the background, with RT60, and the live wet level on its right. Members add their own: **EARLY** (ROOM, CHAMBER: the early reflections), **FLUTTER** (TILE), **BANDWIDTH** (PLATE: how bright it is fed), **SPREAD / BLOOM** (CLOUD: a wider, chorused tail; diffusion inside the loop, so the tail swells), and VAST's FEEDBACK sets how much of the ring comes round again.

**VAPORIZE** reads grains from up to 2 s back. **LEN** (10 ms to 2 s), **POS** (how far back), **PAN** and **GAIN** each have a **RAND** amount; **RAND RATE** sets how often the random values change, up to a fresh draw per **GRAIN**. **DENSITY** (1 to 200 grains per second), **DETUNE** (up to 100 cents per grain), **REV** (the share played backwards) and the window **SHAPE** (HANN is the smoothest) sit on the display. **PITCH** shifts every grain, snapped to the **SET** (OCT, 5TH, 4TH, SUS, MAJ, MIN, 7TH, DOM7, MAJ7, MIN7 or CHROM); **CHANCE** sends grains to the chord tones of the SET, and **OCTAVE** stacks them an octave down, up or both. The grain **MOD** at the bottom puts a filter (LPF, BPF, HPF) or a saturator on every grain, with its own RAND.

**SHIMMER** loops a pitch shifter inside a reverb: each pass shifts again by **PITCH** (on the SET), so the tail climbs. **MODE** is SINGLE, DUAL (up and down in turn) or the REV modes (shifted grains backwards, organ-like). **FEEDBACK** (0 = no pitch heard, only the diffusion), **SMOOTH** (rough grains and a noise bed below 100 %), **DIFFUSION** and **SIZE** (a quick or slow climb).

**RESONATOR** is a bank of modes the input rings. **TUNE** is the lowest mode, as a note; **INHARM** goes from singing bowl (0) to bell to cymbal (100 %); **DECAY** 0.2 to 20 s; **DETUNE** splits each mode into a beating pair; **BRIGHT** how long and loud the upper modes ring; **DAMP** how much faster the highs die. **TRACK** tunes it to the last **MIDI** note (on the gate page's CH) or to the pitch of the **AUDIO** (one note at a time), with **GLIDE**; TUNE then transposes. **WIDTH**, **PAN / RATE** (an autopan) and **TAME** (holds down the lowest modes while they ring loud) finish it.

**RAIN** is a noise bed: **FLOOR** follows the input at a LEVEL under it (silence in, silence out), **GEN** is a steady rain. **COLOR** (WHITE, PINK, BROWN), **RESPONSE**, **CRACKLE** droplets with their **DENSITY**, **WIDTH** and **GUST / RATE** swells.

**WATERDROP** makes drops fall while the input sounds above **SENS**, at **DENSITY** per second; **STRIKE** fires a burst of **COUNT** drops over **TIME** on each attack. **TONE / RAND** (big and deep to small and high), **RISE** (the bloop), **DECAY**, **WIDTH** and **CAVE / SIZE** (a short echoing space around them).

## 8. The gate page

The gate works on the wet, wherever it sits in the chain. The square on the GATE button switches it on; it turns accent while the gate is turning the wet down.

- **GATE / DUCK:** GATE cuts the tail when the source stops (the 80s gated reverb). DUCK lowers the wet while the source plays, so it blooms in the gaps.
- **SOURCE:** what opens it: the dry input (**DRY**), the sidechain (**EXT**), held **MIDI** notes (filtered by NOTE and CH), or **ARP**, an internal square at RATE (FREE or SYNC), open for DUTY of each step, SMOOTH rounding its edges. With **RETRIG** a MIDI note restarts the cycle.
- **THRESHOLD**, **HYSTERESIS**, **REDUCTION** (-INF = silent), **ATTACK**, **HOLD** (the length of a gated reverb) and **RELEASE**. Drag the I or K meter, or the scope up and down, to set the threshold.
- **The key:** KEY HP and KEY LP keep the bass or the cymbals from opening it (drag the dots in the filter view, double-click to reset), **RMS** reads the body instead of the peaks, and **CUE** lets you hear the key.
- **GATE | ENVELOPE:** ENVELOPE plays a drawn envelope on each trigger instead of opening and closing: ONE-SHOT, RETRIG, LOOP or CYCLE, over **LENGTH** (a division, or ms after a click on **LEN / MS**), with DELAY, SHAPE, GRID (LOCK, SNAP, FREE) and SQR painting. It is SatGate's envelope editor.
- **MIX** and **GAIN** set the gate stage's blend and level. The scope shows the wet after the gate, what it removed in the accent color, and the key as a faint line; **DISPLAY** draws it FILL, LINE or OFF.

## 9. Output, FREEZE and meters

| Control | What it does |
|---|---|
| **IN** | the level into the chain, before every module (the dry follows it). Also the I meter. |
| **COMP** | one knob on the wet, before MIX. Low evens the tail out without pumping; high punches (the attack passes, then it clamps). The bar shows the gain reduction. |
| **FILTER** | HP and LP on **MIX** (the final blend, dry included), **WET** (only what the modules add) or **SIDE** (the side of the wet: LP tames hissy sides, HP thins the width of the lows) |
| **MONO SUB** | makes the effect mono below this frequency, so wide tails keep a centered low end |
| **MIX** | the whole wet against the dry |
| **OUT GAIN** | the final level. Also the O meter. |
| **MUTE** | cuts the input and lets the tails ring out (not a bypass) |
| **CLEAR** | wipes every tail at once: the panic button |
| **BYPASS** | plain bypass |
| Oversampling | 1x, 2x or 4x for every saturator, the grain saturator included |

**FREEZE** holds the sound. The menu button beside it opens its settings in place of the filter cells: **MODE** **TAIL** (the tails ring on, the input muted), **LOOP** (the last RATE of the input loops in place of the dry) or **L>VRB** (that loop feeds the modules only), **RATE**, **FILTER** (thins the frozen sound pass after pass) and **DECAY** (100 % = forever).

**Meters.** I (hatched) and O (solid) are faders: drag them for IN and OUT GAIN, double-click for 0 dB, right-click to cycle the range. The goniometer shows the stereo picture with the correlation above it; click it for the spectrum (mid as the line, side dotted, the gap to the input shaded, and a stripe for the width the effect adds per frequency). **I>O** reads the output against the input.

## 10. Recipes

**Gated drum room.** Slot 1 CHAMBER, SIZE high, FEEDBACK 60 %. Gate last, GATE mode, SOURCE DRY, HOLD 120 ms, a short RELEASE. Pull KEY HP up so only the snare opens it.

**Dub delay into spring.** Slot 1 DELAY ECHO, SYNC 1/8D, FEEDBACK 70 %, TAPE 35 %, SAT on LOOP with Tube. Slot 2 DELAY SPRING after it at a low MIX. Ride FEEDBACK past 100 % and let the LOOP sat hold it.

**Bowl pad.** Slot 1 RESONATOR, TRACK MIDI, INHARM 0, DECAY 8 s. Slot 2 CLOUD with BLOOM up. Send MIDI from the keyboard track and play the bowl along.

**Shimmer that does not fizz.** SHIMMER at +12 with FILTER on SIDE and LP around 6 kHz, MONO SUB at 150 Hz.

## 11. Good to know

- **Latency:** SatVerb reports none to the host, at every oversampling setting.
- **Presets:** 23 factory presets ship with the plug-in; yours are saved to `SatVerb/Presets` in your application-support folder. They keep every member's settings, drawn curves and the envelope. A name in asterisks means the preset has been modified.
- **Themes:** click the logo for the next theme, double-click it for dark / light, right-click for the list. The title opens About, Preferences and the changelog. **VIZ FILL** (Preferences) draws the displays solid or as an outline.
- Most synth plug-ins do not pass MIDI on. For SOURCE MIDI or TRACK MIDI in REAPER, send MIDI from the keyboard's track to SatVerb's.
- Double-click any slider to reset it.
- **Help mode:** click **?** at the end of the preset bar, then point at any control for a short description of it.
- **Window:** pick a scale from 75 % to 250 % in the header, or drag the corner. **STARTUP SCALE** (Preferences) is the size new instances open at. If the window comes back blurry or the wrong size (after a Mac wakes, or a move to another screen), right-click an empty part of the panel and pick **RESET SCALE**.
- **Preferences** (About page): color mode and scheme, your own themes, FONT MONO | SANS, STARTUP SCALE and DICE RANGE. Shift + click on the logo rolls a random color scheme and font; DICE RANGE goes from SAFE (always legible) to WILD.
- The keyboard popup (preset and theme names) takes typing from the computer keyboard. In REAPER, enable *Send all keyboard input to plug-in* in the FX window.

## Support and links

- Source code, issues and releases: [github.com/thomchantra/SatComp](https://github.com/thomchantra/SatComp)
- Support the project: [ko-fi.com/thomchantra](https://ko-fi.com/thomchantra)

Found a bug or have an idea? Open an issue on GitHub. Thank you for using SatVerb.

## Notes to check (author's review list, not in the PDF)

- First draft, written from the help copy and the code (2026-12-11). Recipes are suggestions, not tried by ear.
- No signal-flow figure.
- Latency line: the plug-in calls no set_latency_samples; check the oversampled saturators really add none.
- MOD menus from modfx.rs (LOOP / RSO / TXT); which members fall under "the other members" (BOUNCE, GRAIN DELAY?).
