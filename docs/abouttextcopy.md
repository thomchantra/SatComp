About page copy, all six plug-ins (synced to the plug-ins 2026-11-27, draft for the owner's vetting)
===
Formatting follows the help bubbles (docs/internal/helpcopy/README.md): brackets hold a gesture ([Click], [Double-click],
[Right-click], [Shift+Click], [Drag]) or text exactly as the UI prints it (controls and values in caps: [DRIVE], [UPWARD];
shaper names as the dropdown prints them: [Tube], [Tri Fold]). Gesture lines sit on their own lines. US spelling.
Tone stays the owner's: second person, cheeky taglines.

Shared Misc Controls block (every plug-in; its own meter lines follow it)
===
**== Misc Controls ==**
[Click] [?] at the end of the preset bar to toggle help, then point at any control to see what it does
[Double-click] a slider to reset it to its default value
[Click] the logo to cycle the color scheme
[Right-click] the logo for the color scheme list
[Double-click] the logo to switch between dark and light mode
[Shift+Click] the logo to roll a random color scheme and font
[Click] the title to open or close this page

SatComp about copy
===
A waveshaping saturator with compressor and 2-stage 3-band EQ.
Made with bricking intentions (:

Use the saturator module to give the compressor more spice to squash.
[Click] the top-right pencil icon to enter custom draw mode
[Click] the lower-right [SAT] value to auto-match the gain

Squash it [DWNWARD], lift the quiet bits [UPWARD], or have it both ways with [UP/DWN]. [RNGE] caps how far the lift goes.

Refine tone with the [PRE-COMP] / [POST-COMP] 3-band EQ, then dial in the desired gain in the output module.
[Drag] a node in the EQ view for frequency and gain, the brackets of the node clicked last for Q

**== Misc Controls ==**
(shared block, then:)
[Click] the GR meter to cycle its range
[Click] the output meter to reset its peak and clip readout

*insert attributions / Fira Code here*
thomchantra

SatXComp about copy
===
A 4-band compressor with waveshaping saturator and 5-band EQ.
For surgical baking intentions :3

Set the crossover ranges with [XOV1] to [XOV3] (12, 24, 48 and 96 dB slopes), then drive each band to taste.

Use [SIDECHAIN] for dynamic EQ style ducking, then cook hard with waveshaping distortion.
[Click] the top-right pencil icon to enter custom draw mode
[Click] the lower-right [SAT] value to auto-match the gain

Slower [ATTACK] and [RELEASE] suit low frequencies, faster ones suit high frequencies. Each band can squash [DWNWARD], lift [UPWARD] or do both with [UP/DWN].

Refine tone with the post-compressor 5-band [EQ], or sculpt with notch, bandpass and allpass blended against the dry signal with [EQ MIX].

**== Spectrum Viewport ==**
Accent: gain reduction vs dry
Inverted accent: gain increase vs dry

**== Band Handles ==**
Top horizontal bar: in/out gain difference
Vertical bar above it: gain increase (upward compression)
Vertical bar below it: gain reduction

**== Misc Controls ==**
(shared block, then:)
[Click] a band's GR meter to cycle its range
[Click] the output meter to reset its peak and clip readout

*insert attributions / Fira Code here*
thomchantra

SatLim about copy
===
A 2-stage clipper/limiter with waveshaping saturator.
When you need to nuke it from orbit B)

Use [Tube] with low [DRIVE] for warm saturation, opt for destruction with [Tri Fold], or annihilate with a custom asymmetric waveshape.
[Click] the top-right pencil icon to enter custom draw mode
[Click] the lower-right [SAT] value to auto-match the gain

[CLIP] and [LIMIT] switch each stage: the clipper alone, the limiter alone, or the clipper ahead of the limiter.

With both on, the [CLIP] row sets the clip point against the ceiling: below 0 the clipper bricks more transients, above 0 the limiter takes them. [CLIP TYPE] picks the bite ([HARD CLIP], [SOFT CLIP], [2:1], [4:1]) and [KNEE] rounds the bend.

Turn on [LOOKAHEAD] for brickwall, true peak limiting. Lowering [THRESH] chews the input signal deeper.

A shorter [RELEASE] gives a denser, punchier result while introducing distortion artifacts, a longer one is smoother with lower distortion. [AUTO] lets the material decide.

**== Meters ==**
[SAT] / [GR] / [OUT]: saturator output, gain reduction, final output
On [GR]: solid = limiter gain reduction, hatched = clipper gain reduction

**== Misc Controls ==**
(shared block, then:)
[Click] a meter to cycle its range

*insert attributions / Fira Code here*
thomchantra

SatDiff about copy
===
A waveshaper saturator with phase coloration effects.
Dedicated to sweet saturated sounds :>

Use [Tube] with low [DRIVE] for warm saturation, opt for destruction with [Tri Fold], or annihilate with a custom asymmetric waveshape.
[Click] the top-right pencil icon to enter custom draw mode
[Click] the lower-right [SAT] value to auto-match the gain

Draw up to 30 points and drag the hollow handles to bend a segment. Pick [LINEAR] or [CURVE], and mirror the curve with [ODD] or [EVEN] at the top right of the plot. [TILE] folds or repeats the curve so [BIAS] walks through copies of it.

[A | B] holds two complete saturators, each with its own shape, drive, bias, filters and tone. [A>B] ([B>A]) copies the scene you are editing over the other one, [INIT A] ([INIT B]) resets it.

[MORPH] blends them: [XFADE] is a static crossfade, the detect modes let the input level move it, and [SPEED] sets how fast it follows.

[PHASE] rotates the signal before the saturator. The color slot adds a [DIFFUSOR], [PHASER], [FLANGER], [RINGMOD] or [FREQ SHIFT] before ([PRE-SAT]) or after ([POST-SAT]) the saturator, and [COLOR MIX] sets how much of it you hear.

[LIMIT] is a true-peak output limiter, the box under it shows its gain reduction. The output [HPF] cleans up the low end, on the mid, the side or both.

**== Meters ==**
[IN] hatched, [OUT] solid

**== Misc Controls ==**
(shared block, then:)
[Click] a meter to cycle its range
[Right-click] the view under [MORPH] to switch between spectrum and scope

*insert attributions / Fira Code here*
thomchantra

SatEQ about copy
===
A 7-band EQ, each with a saturator and dynamics module.
For mixing, mastering, or mashing to mush B)

Pick a band along the bottom row or in the viewport.
[Drag] a node for frequency and gain, an HPF / LPF node up and down to step its slope
[Drag] the brackets for Q
[Double-click] a node to reset it

[Right-click] on [SUM]/[MID] to switch EQ operating mode between summed stereo signal or isolated mid signal. 

[SATURATE] adds harmonics made from the band. 
[DELTA-H], [DELTA] and [RESID] keep the EQ clean and add only what the shaper makes of it.
[EXCITE] keeps harmonics above twice the band's frequency.

[Click] the hamburger icon for extended saturation/dynamics parameters: [ASYM], a custom drawn curve (pencil) and the stage

[DYNAMIC] lets a bell or shelf follow the key level, [DOWNWARD], [UPWARD] or [UP+DOWN]. Key it from the signal ([INT]) or the host's sidechain ([EXT]). [GR DELTA] lets you hear the difference between compressed and dry signal.

[TILT] shifts high or low frequencies balance. [PIVOT] sets the tilting point. [GAIN MATCH] compensates output loudness depending on the EQ curve. [B.SOLO] lets you isolate and preview a particular band.

[A | B] holds two complete settings: [A>B] copies the one you edit over the other, [RESET A] goes back to the loaded preset.

**== Viewport ==**
The spectrum of the output.
Accent: gain reduction
Inverted accent: gain lift
Hatched: the other set
[RMS] is a slow, smooth master view; [SLOW], [MED] and [FAST] set how fast the picture moves

**== Misc Controls ==**
(shared block, then:)
[Right-click] the first set tab to flip [SUM] / [MID]
[Click] the output meter to reset its peak and clip readout

*insert attributions / Fira Code here*
thomchantra

SatFilt about copy
===
A creative filter with a saturator in the loop.
Squelch responsibly ;)

[LADDER], [K35], [SVF] and [WARP] cores, plus [DUAL] and [TRIPLE] spreads, [ALLPASS], [COMB], [RINGMOD], [FSHIFT], [CRUSH], [FORMANT] and a [TANK] reverb.

Two scenes, [A] and [B], each with its own filter, drawn waveshaper, color effect and four modulators. Run them alone ([SINGLE]), in series either way ([SERIES]) or side by side ([PARALLEL]); each scene has its own filter wet. A three-band [EQ] wraps both, before and after the filter.

Put the saturator in the [LOOP] for a resonance that growls and compresses, or before ([PRE]) or after ([POST]) the filter. The modulators move nine targets from an [LFO], [MIDI] notes or a sidechain ([SC INT], [SC EXT]): [FREE], locked to the host ([SYNC]) or once per hit ([ENVELOPE]), with cycles you can draw.
[Drag] the node for cutoff and resonance
[Drag] the side brackets for slope (closed = steep, open = broad)
[Drag] the top bracket for gain
[Click] the pencil on the saturator curve to open the draw view for a custom waveshape

**== Misc Controls ==**
(shared block, then:)
[Click] a meter to cycle its range

*insert attributions / Fira Code here*
thomchantra

***========***
Readme copy draft
***========***

old:
Three saturator-based dynamics plug-ins in one black-and-white (or any colour you like) monospace UI. Made with bricking intentions.

new:
Saturator-infused plug-ins suite


old about:
3 saturator-based dynamics plug-ins suite (VST3/CLAP): a compressor, 4-band compressor, and a limiter

new about:
Waveshaper saturation DSP plug-ins suite (VST3/CLAP): a compressor, 4-band compressor, and phase diffusor.
