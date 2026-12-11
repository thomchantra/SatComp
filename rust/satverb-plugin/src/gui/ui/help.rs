//! Help overlay for SatVerb: maps what the pointer is over (`HelpKey`) to its bubble. Shared entries come from
//! `satcomp_ui::help::common`. Pass-2 copy: to be drafted properly in docs/internal/helpcopy/satverb.md with the release pass.

use super::Gui;
use crate::gui::{H, W};
use satcomp_ui::help::{common as c, h, Help, HelpKey};
use satcomp_ui::kit::Widgets;

const DLY_ON: Help = h("DELAY", "Switches this delay on or off (its chip under ROUTING does the same). Each delay keeps its own settings.\n[Shift+click] Solo (accent while soloed)\n[Right-click] The member menu");
const RVB_ON: Help = h("REVERB", "Switches this reverb on or off (its chip under ROUTING does the same). Each reverb keeps its own settings.\n[Shift+click] Solo (accent while soloed)\n[Right-click] The member menu");
const TXT_ON: Help = h("TEXTURE", "Switches this texture on or off (its chip under ROUTING does the same). Each texture keeps its own settings.\n[Shift+click] Solo (accent while soloed)\n[Right-click] The member menu");
const MEMBER: Help = h("EMPTY SLOT", "The effect set here already sits in another slot.\n[Click] The member menu");
/// A member's bubble: what it is, then the head's gestures, kept brief (owner, 2026-12-11).
macro_rules! member {
    ($name:literal, $what:literal) => {
        h(
            $name,
            concat!(
                $what,
                "\n\n[Click arrows] The next of its family not in another slot\n[Click name] The member menu; an effect from another slot swaps with this one\n[Right-click] The member menu, with [INITIALIZE MODULE]"
            ),
        )
    };
}
const MEMBERS_HELP: [(&str, Help); 15] = [
    ("ROOM", member!("ROOM", "A small room with clear early reflections. [EARLY] sets their level, [SIZE] the room.")),
    ("CHAMBER", member!("CHAMBER", "A live room, dense and even. [EARLY] sets the level of its early reflections.")),
    ("TILE", member!("TILE", "A hard-walled bathroom. [FLUTTER] sets the ring between its two close walls.")),
    ("PLATE", member!("PLATE", "The classic bright, dense plate. [BANDWIDTH] sets how bright the plate is fed.")),
    ("HALL", member!("HALL", "A big, smooth space.")),
    ("CLOUD", member!("CLOUD", "A soft wash that blooms and spreads.\n[SPREAD] adds movement for a wider, chorused tail; [BLOOM] diffuses inside the loop, so the tail swells.")),
    ("TANK", member!("TANK", "A lean, colored four-line tank.")),
    ("VAST", member!("VAST", "Huge swells that can ring for minutes. [FEEDBACK] sets how much of the ring comes round again.")),
    ("VAPORIZE", member!("VAPORIZE", "A pitch-shifting granular unit. Grains read from up to 2 s back, detuned, reversed, or pitched onto the chord tones of [SET].")),
    ("SHIMMER", member!("SHIMMER", "A pitch shifter looped inside a reverb. Each pass shifts again by [PITCH], so the tail climbs.")),
    ("RESONATOR", member!("RESONATOR", "A singing bowl / cymbal ringing infuser: a bank of modes rung by the input, from [TUNE] up.\n[INHARM] goes from bowl to bell to cymbal; [TRACK] tunes it to MIDI or to the input's pitch.")),
    ("RAIN", member!("RAIN", "An ambient noise bed. [FLOOR] noise follows the input, [GEN] is a steady rain; [CRACKLE] droplets and [GUST] swells on top.")),
    ("WATERDROP", member!("WATERDROP", "A water drip and splash generator. The input makes drops fall ([SENS], [DENSITY]); attacks strike bursts ([STRIKE], [COUNT]).")),
    ("BOUNCE", member!("BOUNCE", "A delay modeled after a falling bouncing ball: each bounce comes sooner and quieter by [ELASTIC], the first after [DROP].")),
    ("GRAIN DELAY", member!("GRAIN DELAY", "A chop-and-scatter granular delay: grains around [TIME], scattered by [SPRAY], re-grained by [FEEDBACK]. [STACK] adds a second one in series.")),
];
const SLOT: Help = h("SLOT", "The effect in this slot (see the member menu: right-click a column's head).");
const GATE_POS: Help = h("GATE POSITION", "Where the gate sits in the chain: before slot 1, 2 or 3, or last.");
const DLY_MODE: Help = h("DELAY MODE", "[ECHO] repeats, [PING] repeats bouncing left / right, [DUAL] two delays with their own RATE, [SPRING] a spring tank (RATE = its length).\n[Click arrows] Steps the mode\n[Click name] The member menu (the modes are listed under DELAY)");
const RATE: Help = h("RATE", "The delay time: in ms ([FREE]) or a note division at the host tempo ([SYNC]). SPRING: the spring's length.");
const SYNC: Help = h("FREE / SYNC", "[FREE] sets the time in ms, [SYNC] as a note division at the host tempo. SPRING has neither.");
const DLY_FB: Help = h("FEEDBACK", "How loud each repeat is. Past 100 % the repeats grow until the ceiling holds them.");
const XTALK: Help = h("XTALK", "DUAL: how much of each side feeds the other.");
const DLY_WIDTH: Help = h("WIDTH", "The stereo width of the repeats: 0 = mono.");
const PUNCH: Help = h("PUNCH", "OTT-style compression on the repeats, in three bands: loud parts are pressed down and quiet decays lifted, so the echoes come out dense and even with a brighter top. The release follows RATE; an auto make-up keeps the level near.\nLit while on; accent while it is working.\n[Click] On / off");
const DUCK: Help = h("DUCK", "Lowers the repeats while the input plays, so they come up in the gaps.");
const FREQ: Help = h("FREQ", "The centre of the band the module lets through (in its loop: each pass loses a little more outside it).");
const BW: Help = h("BW", "The band's width: 100 % = open, lower closes in on FREQ from both sides, down to a narrow band-pass.");
const BAND: Help = h("BAND", "The module's band: FREQ across, BW up and down (top = open).\n[Drag] Moves both\n[Wheel] BW\n[Double-click] Resets");
const MIX_M: Help = h("MIX", "The module's own blend of its effect with what came into it (in series: what goes on to the next module).");
const PRE: Help = h("PRE-DLY", "Delays the reverb: space between the hit and its tail.");
const SIZE: Help = h("SIZE", "The size of the space.");
const RVB_FB: Help = h("FEEDBACK", "The decay: about 0.2 s to 30 s (VAST: how much of the ring comes round again). Past 100 % the tail grows until the ceiling, or a LOOP sat, holds it.");
const DIFF: Help = h("DIFFUSION", "How much the input is smeared: low = distinct echoes, high = a dense wash.");
const RVB_WIDTH: Help = h("WIDTH", "The stereo width of the tail: 0 = mono.");
const MOD: Help = h("MOD / RATE", "Random movement of the lines and the diffusers: a livelier, less metallic tail. [RATE] how fast.");
const IR: Help = h("IR PREVIEW", "The reverb's tail: an impulse rendered in the background, its level against time (the top is its peak, the floor 72 dB under it), with RT60. The accent bar on the right is the live wet level.");
const DSCOPE: Help = h("DELAY SCOPE", "What comes in (faint) and the repeats over it, newest on the right. The ticks mark the delay time back from now: RATE (L) on top, RATE R at the bottom.");
const GRAINS: Help = h("GRAINS", "VAPORIZE's live grains from the middle out: the centre line is now, further out = further back. Forward grains go right, reversed ones left; up / down = pan; a dot swells with its window. The dotted lines are POS, the faint ones how far POS RAND reaches.");
const SHIMMER_VIZ: Help = h("SHIMMER", "The pitches the loop builds: each pass shifts again (DUAL: up and down in turn), fainter by FEEDBACK. The outlined bar is the input's pitch.");
const RESO_VIZ: Help = h("RESONATOR", "The modes: from TUNE up, spaced by INHARM. Taller = rings longer and louder (BRIGHT); the pairs split with DETUNE.");
const SHAPE_G: Help = h("SHAPE", "The grains' window: HANN is the smoothest, the hard shapes click and buzz.");
const DENSITY: Help = h("DENSITY", "How many grains start each second (1 to 200). Past 64 overlapping grains the extra ones are skipped.");
const DETUNE: Help = h("DETUNE", "A random detune per grain, up to 100 cents: the chorus that makes the cloud.");
const REV: Help = h("REV", "The share of grains played backwards.");
const LENGTH: Help = h("LENGTH / RAND", "How long a grain is (10 ms to 2 s); [RAND] how far each grain may stretch from it.");
const SEM: Help = h("PITCH", "Shifts every grain, snapped to the SET.");
const CHANCE: Help = h("CHANCE", "How often a grain leaves PITCH for a chord tone of the SET (the notes above PITCH within its octave; OCT: PITCH itself, for OCTAVE to double).");
const V_OCT: Help = h("OCTAVE", "The octave stack on the chord tones: [-1] some go an octave down, [+1] up, [BOTH] either way. [OFF] they stay in PITCH's octave.\n[Click] The list\n[Wheel] Steps");
const SCALE: Help = h(
    "SET",
    "The intervals PITCH and its random draws land on, counted from what plays: [OCT] octaves, [5TH], [4TH], [SUS] (4th + 5th), the chords [MAJ], [MIN], [7TH] (5th + b7), [DOM7], [MAJ7], [MIN7], or [CHROM] every semitone. Random draws pick only set members, so a set turns any sound into its chord; past 12 st of PITCH RAND the root's octaves come up twice as often.\n[Right-click] The list",
);
const RAND_RATE: Help = h("RAND RATE", "How often the random values change (each parameter has its own): slow = the cloud drifts, [GRAIN] = a fresh draw for every grain.");
const PAN: Help = h("PAN / RAND", "Where the grains sit; [RAND] how far each grain may stray (it spreads a mono source in time too).");
const GAIN: Help = h("GAIN / RAND", "The grains' level; [RAND] each grain a little quieter at random.");
const POS: Help = h("POS / RAND", "How far back the grains start reading (5 ms to 2 s); [RAND] how much further each grain may reach.");
const VAP_FX: Help = h("MOD", "A filter or a saturator on every grain, with its own random amount. [FREQ] / [DRIVE] sets it, [RAND] how much each grain varies.\n[Click MOD] On / off\n[Click name] The list");
const VAP_FX_DRIVE: Help = h("FREQ / DRIVE", "The grain filter's frequency, or the grain saturator's drive.");
const VAP_FX_RAND: Help = h("RAND", "How much each grain's filter or drive varies (and its wet amount).");
const SHIFT: Help = h("PITCH", "The pitch shift on each pass, on the SET (+12 = an octave up).");
const SHM_MODE: Help = h("MODE", "[SINGLE] one shift, [DUAL] up and down in turn, the [REV] modes play the shifted grains backwards (smooth, organ-like).");
const SHM_FB: Help = h("FEEDBACK", "How much comes round the loop to be shifted again. 0 = no pitch heard, only the diffusion.");
const SMOOTH: Help = h("SMOOTH", "Clean grains at 100 %; lower = rougher grains, a noise bed under the chord.");
const SHM_DIFF: Help = h("DIFFUSION", "How much the loop smears what goes round.");
const SHM_SIZE: Help = h("SIZE", "The loop's length: short = a quick climb, long = a slow one.");
const TUNE: Help = h("TUNE", "The lowest mode, as a note.");
const INHARM: Help = h("INHARM", "The spacing of the modes: a singing bowl at 0, a bell at the middle, a cymbal's cluster at 100 %.");
const DECAY_R: Help = h("DECAY", "How long the modes ring (0.2 to 20 s).");
const DETUNE_R: Help = h("DETUNE", "Splits each mode into a beating pair, like a real bowl.");
const BRIGHT: Help = h("BRIGHT", "How long and loud the upper modes ring against the lowest.");
const SAT_ON: Help = h("SAT", "Switches the module's saturator on or off. Its level is matched, so it adds harmonics, not loudness.");
const STRIP_SHAPE: Help = h("SHAPE", "The saturator's curve: the family's shapes, or CUSTOM (your own, drawn in the SAT view). The picture draws it as heard.\n[Click] The list\n[Wheel] Steps");
const STAGE: Help = h("STAGE", "Where the saturator sits: [PRE] before the module, [POST] after it, [LOOP] inside its feedback (level-neutral: it colours every pass and holds FEEDBACK past 100 %), [WEAR] in the loop with a bit loss per pass, so quiet tails crumble.\n[Click] Next\n[Right-click] The list");
const STRIP_DRIVE: Help = h("DRIVE", "How hard the saturator is driven (level matched).");
const MIX: Help = h("MIX", "Blends the whole wet with the dry (in series, the last module's output is the wet).");
const OUT_GAIN: Help = h("OUT", "OUT GAIN: the final output level, dB. Also on the O meter.");
const CLEAR: Help = h("CLEAR", "Wipes every tail at once (a quick fade, then silence): the panic button.");
const FREEZE: Help = h(
    "FREEZE",
    "Holds the sound. [MODE] [TAIL]: the tails ring on, the input muted. [LOOP]: the last [RATE] of the input loops in place of the dry. [L>VRB]: that loop feeds the modules only.\n[Click] Freezes / releases",
);
const FRZ_MODE: Help = h("MODE", "TAIL, LOOP or L>VRB (see FREEZE).");
const FRZ_RATE: Help = h("RATE", "The LOOP freeze's length, in ms ([FREE]) or a note division ([SYNC]). Dimmed for TAIL.");
const FRZ_FILTER: Help = h("FILTER", "Thins the frozen sound pass after pass.");
const OUT_HP: Help = h("HPF", "OUT stage: a high-pass on the effect before MIX, to keep the low end of the tails clean ([20 Hz] = off). The dry is untouched.");
const OUT_LP: Help = h("LPF", "OUT stage: a low-pass on the effect before MIX, to darken or tame the tails ([20 kHz] = off). The dry is untouched.");
const MONO_SUB: Help = h("MONO SUB", "OUT stage: makes the effect mono below this frequency (a high-pass on its side channel), so wide tails keep a centred low end ([20 Hz] = off).");
const SPECTRUM: Help = h("SPECTRUM", "The output's spectrum: its mid as the line, its side as the dotted line, the gap to the input shaded (inverted accent = louder than the input, accent = quieter). The stripe on top shows the stereo width the effect adds, per frequency: the side energy over the input's, white at 0 dB, grey quieter, dark below -60 dB.\n[Click] Back to the goniometer");
const FRZ_PAGE: Help = h("FREEZE PAGE", "[Click] The menu button opens the FREEZE settings (MODE, RATE, FILTER, DECAY) in this column; the cross brings back FREEZE and the OUT filters.");
const FRZ_DECAY: Help = h("DECAY", "How long the frozen sound lasts: 100 % = forever.");
const ROUTING: Help = h("ROUTING", "The three slots and the gate, left to right as they run. GATE at the end cuts the whole tail; before an effect it gates what feeds it, and that effect rings out.");
const CHIP: Help = h("ROUTING", "One slot's effect (or the gate) in the chain. The columns are the slots, left to right.\n[Click] On / off\n[Shift+click] Solo (accent while soloed)\n[Drag sideways] Moves it in the order");
const ROUTE: Help = h("ROUTE #", "Where this slot (or the gate) sits in the chain, 1 to 4.\n[Drag onto another column] Swaps the two effects (onto GATE: moves the gate here)");
const MVU: Help = h("MODULE METER", "The module's own output, left and right, with a peak hold. It turns accent for a second after an over (above 0 dBFS): pull its OUT down. The notches mark OUT.\n[Drag] OUT\n[Wheel] OUT\n[Double-click] OUT back to 0 dB");
const EXT: Help = h("SAT VIEW", "Opens the saturator's big view: the curve as heard, BIAS / TILE and ASYM, and the curve editor (pencil).\n[Click] Opens / closes");
const PLOT: Help = h("SAT CURVE", "The saturator's curve as heard: the shape at DRIVE around BIAS, minus what ASYM takes out, across the input. MAKEUP is the level matching at this DRIVE.");
const PENCIL: Help = h("DRAW", "Draws your own curve: switches the shape to CUSTOM and opens the curve editor. The curve is saved with the project and with presets.");
const CURVE: Help = h(
    "CURVE EDITOR",
    "Your own saturator curve (shape CUSTOM). [LINEAR] / [CURVE] straight or smooth segments; the tools: free, odd mirror, even mirror.\n[Click] Adds a point\n[Drag] Moves a point, or bends a segment by its hollow handle\n[Double-click] Removes a point / straightens a segment\n[x] Closes the editor",
);
const IN_OUT: Help = h("I>O", "The output level against the input level over the last moment, in dB.");
const OS: Help = h("OVERSAMPLING", "The oversampling of every saturator (PRE, POST and the grain saturator). Higher reduces aliasing at a higher CPU cost.");
const GATE: Help = h("GATE", "Opens the GATE page: a gate or ducker on the wet. The square turns accent while the gate is turning the wet down (more than 1 dB), so you can follow its timing.\n[Click] Shows / hides the page\n[Click square] Switches the gate on or off");
const OFFSET: Help = h("OFFSET", "ECHO / PING: makes one side up to 50 % longer (right = the right side) for a wider, uneven bounce.");
const TAPE: Help = h("TAPE", "ECHO / PING / DUAL: tape wow and flutter on the repeats, each pass a little darker.");
const DLY_MOD: Help = h("MOD / RATE", "Smooth random movement of the delay lines (a gentle chorus on the repeats); SPRING: the spring's wobble. [RATE] how fast.");
const TENSION: Help = h("TENSION", "SPRING: slack and dark at 0, taut and bright at 100 %.");
const CHIRP: Help = h("CHIRP", "SPRING: how strongly the spring's drip sweeps down.");
const OUT_M: Help = h("OUT", "The module's output level, after its MIX (also: drag the module's meter).");
const FLT_MODE: Help = h("FILTER", "What HP / LP act on. [MIX] the final blend, dry included; [WET] only what the modules add to the dry, before the blend; [SIDE] the side of the wet alone: LP tames hi sides, HP thins the lows' width.\n[Click] Cycles\n[Drag] Steps through");
const COMP: Help = h("COMP", "One knob on the wet, before MIX. Low: evens the tail out (slow, no pumping); high: punch (the attack passes, then it clamps). The accent bar from the right is the gain reduction as it moves (12 dB = full).");
const MOD_MODE: Help = h(
    "MODE",
    "How the module moves:\n- [WOBBLE]: a smooth random on the lines (DEPTH blends a steady sine into it)\n- [DRIFT]: a slower, wider pitch drift\n- [CHORUS], [FLANGE], [PHASER]: on the module's output\n- [SHIFT]: the output a few cents up (MOD sets how many, up to 50)\n[Click] The list\n[Drag] Steps through the modes",
);
const MOD_MODE_RSO: Help = h(
    "MODE",
    "How the resonator moves:\n- [VIBRATO]: a vibrato on the ring\n- [WANDER]: the modes drift\n- [STRIKE]: each attack re-rolls the modes\n- [CHORUS], [FLANGE], [PHASER]: after the resonator\n- [SHIFT]: the output a few cents up (MOD sets how many, up to 50)\n[Click] The list\n[Drag] Steps through the modes",
);
const MOD_MODE_TXT: Help = h(
    "MODE",
    "How the texture moves:\n- [VIBRATO]: its own movement\n- [CHORUS], [FLANGE], [PHASER]: after the texture\n- [SHIFT]: the output a few cents up (MOD sets how many, up to 50)\n[Click] The list\n[Drag] Steps through the modes",
);
/// MODE lists only the modes of the module it belongs to: the looped engines (DELAY, the reverbs, SHIMMER), RESONATOR, or
/// the other textures (their MOD departments sit at 700 + 4 * texture algo).
fn mod_mode_for(n: usize) -> Help {
    if (700..728).contains(&n) {
        return match (n - 700) / 4 {
            1 => MOD_MODE,
            2 => MOD_MODE_RSO,
            _ => MOD_MODE_TXT,
        };
    }
    MOD_MODE
}
const DEPTH_M: Help = h("DEPTH", "The mode's character, 0 to 100 %: WOBBLE random against sine, DRIFT how far, CHORUS / FLANGE / PHASER the spread and feedback, VIBRATO the left / right offset, SHIFT the shifted share against dry, WANDER / STRIKE how far the modes stray.");
const TX_MOD: Help = h("MOD / RATE", "How much the MODE moves (0 = still) and how fast.");
const MOD_SHAPE: Help = h("SHAPE / TARGET", "The movement's shape: [RND] smooth random, [SINE] a steady swing. [TARGET] what moves: the [LINES], the diffusers ([DIFF]) or [BOTH].");
const BANDWIDTH: Help = h("BANDWIDTH", "PLATE: how bright the plate is fed.");
const SPREAD: Help = h("SPREAD / BLOOM", "CLOUD: [SPREAD] extra movement for a wider, chorused tail; [BLOOM] diffusion inside the loop, so the tail swells.");
const SHM_MOD: Help = h("MOD / RATE", "Random movement of the loop's lines (SHIMMER). [RATE] how fast.");
const RSO_MOD: Help = h("MOD / RATE", "A vibrato on the ring, up to 50 cents. [RATE] how fast.");
const TRACK: Help = h(
    "TRACK",
    "Tunes the RESONATOR to what plays. [MIDI] the last note played (on the GATE page's CH; it holds after release), [AUDIO] the pitch of the input (one note at a time: best on samples and single lines, unsure on chords; it holds when unsure). While tracking, TUNE is a transpose. Until a first note the bank stays at TUNE.\nMost synth plug-ins do not pass MIDI on: in REAPER, send MIDI only from the keyboard's track to SatVerb's.\n[Drag / wheel] Steps\n[Right-click] The list",
);
const RSO_WIDTH: Help = h("WIDTH", "How wide the ring is: 100 % as rung (each mode's pair split across the sides), lower folds it toward mono, 0 = mono.");
const RSO_PAN: Help = h("PAN / RATE", "An autopan: the ring sweeps left and right, PAN how far each way (0 = still), RATE how fast. Movement for the price of a pan, and it breaks the steady image of a long ring.");
const TAME: Help = h("TAME", "Holds down the lowest mode (the accent) and its neighbour while they ring loud, so a tone that lands on them cannot blast. A single strike rings as before.");
const BIAS: Help = h("BIAS", "Shifts the signal along the curve: an uneven, tube-like colour (even harmonics).");
const ASYM: Help = h("ASYM", "How much of the curve's lopsided part is kept: 100 % = the curve as drawn, 0 = only its even half (no thump from BIAS).");
const TILE: Help = h("TILE", "What the curve does past its edge: [FLAT] clips, [MIRROR] folds back, [REPEAT] starts over. The folding shapes tile already.");
const GATE_ON: Help = h("GATE ON", "Switches the gate on the wet on or off.");
const GATE_MODE: Help = h("GATE / DUCK", "[GATE] cuts the tail when the source stops (the 80s gated reverb). [DUCK] lowers the wet while the source plays, so it blooms in the gaps.");
const GATE_SRC: Help = h("SOURCE", "What opens the gate: the dry input ([DRY]), the sidechain bus ([EXT]), held [MIDI] notes, or [ARP]: an internal square at RATE, open for DUTY of each step.");
const NOTE: Help = h("NOTE", "MIDI: only this note opens the gate ([ANY] = every note).");
const CH: Help = h("CH", "MIDI: the channel the gate and RESONATOR TRACK listen on ([ANY] = every channel).");
const SC: Help = h("EXT SC", "The host's sidechain bus, left and right (it reads NO SC while the host sends none). SOURCE EXT keys the gate from it.");
const GATE_OP: Help = h("GATE | ENVELOPE", "What the gate stage does when its key fires. [GATE] opens and closes with ATTACK / HOLD / RELEASE; [ENVELOPE] plays the drawn envelope instead: the same key (or note, or ARP clock) triggers it, REDUCTION is its floor.");
const ENV_MODE: Help = h("ENV MODE", "[Top row] opens the list, [bottom row] drag up / down steps through the modes. How the envelope runs. [ONE-SHOT] plays once over LENGTH per trigger; [RETRIG] loops while the gate is open and restarts on each trigger; [LOOP] loops on the RATE clock (the beat in SYNC) while the gate is open; [CYCLE] loops on the RATE clock whatever the gate does.");
const ENV_LEN_MS: Help = h("LEN / MS", "SYNC: click to switch LENGTH between a note division and ms (MS). In FREE it is always ms.");
const ENV_LEN: Help = h("LENGTH", "How long the drawing takes, in ms, or a note division in [SYNC] (ONE-SHOT, RETRIG). LOOP and CYCLE take their time from RATE.");
const ENV_OFFSET: Help = h("DELAY", "Waits this long after the trigger before the envelope starts (ONE-SHOT, RETRIG).");
const ENV_EDIT: Help = h("ENVELOPE", "The envelope over its length, from closed (bottom) to open (top). The scope is the dim picture behind it; the line over the drawing is the result of DUTY and SMOOTH.\n[Click] Adds a point (on the grid per [LOCK] / [SNAP] / [FREE])\n[Drag] Moves a point (the ends move up / down only) or bends a segment by its hollow handle\n[Double-click] Removes a point / straightens a bend\n[Shift] Placing and moving ignore the grid\n[SQR] Click or drag paints the level of each grid cell");
const ENV_SHAPE: Help = h("SHAPE", "Ready envelopes. Switching keeps the edits of the one you leave; adding or removing a point on a stock shape turns it into CUSTOM.\n[Wheel] Steps");
const ENV_GRID: Help = h("GRID", "The editor's time grid: steps across the length (SQR paints this many cells; OFF = 16).\n[LOCK] points land on a line [SNAP] they snap near one [FREE] no grid");
const ENV_PREVIEW: Help = h("ENVELOPE", "The drawing, small, with the playhead.\n[Double-click] The selected shape's factory form");
const ARP_RETRIG: Help = h("RETRIG", "ARP: each MIDI note (past NOTE / CH) restarts the cycle, so the arp or envelope loop starts on the hit instead of following the host's clock. [SYNC] then sets the length of a cycle only.");
const MIDI_MON: Help = h("MIDI", "The last note event the plug-in received, with its velocity and channel; it flashes on each one (dim = NOTE / CH turn it away). A quick check that the host sends MIDI here. Most synths do not pass MIDI downstream: use a MIDI send from the synth's track.");
const CUE: Help = h("CUE", "Listen to the key: the gate stage outputs what the detector hears, after KEY HPF / LPF (DRY / EXT), so the filters can be set by ear. Switch it off again to hear the gate.");
const GATE_MIX: Help = h("MIX", "The gate stage's blend: the gated signal against the signal going in (100 % = all gated).");
const GATE_GAIN: Help = h("GAIN", "The gate stage's output level, after the mix, dB.");
const KEY_VIZ: Help = h("KEY FILTERS", "The response of KEY HPF and KEY LPF; a dot marks each cutoff.\n[Drag a dot sideways] The cutoff (the ends are OFF)\n[Double-click a dot] Resets that cutoff");
const GM_IN: Help = h("IN", "The level going into the gate (the wet), with the threshold (accent) and the close level marked. The lamp lights after an over.\n[Click] / [Drag] Sets the threshold (Shift = fine)\n[Double-click] Resets the threshold\n[Right-click] Cycles the meter range");
const GM_KEY: Help = h("K", "The key as the detector reads it, after KEY HPF / LPF and RMS SIZE, against the threshold. The lamp lights while the gate is open (MIDI and ARP show the gate itself).\n[Click] / [Drag] Sets the threshold (Shift = fine)\n[Double-click] Resets the threshold\n[Right-click] Cycles the meter range");
const GM_GATE: Help = h("G", "The gain the gate takes off, hanging from the top (nothing taken = empty).\n[Right-click] Cycles the meter range");
const GM_OUT: Help = h("OUT", "The level out of the gate. The lamp lights after an over.\n[Right-click] Cycles the meter range");
const DISPLAY: Help = h("DISPLAY", "How the scope draws the wave: [FILL], [LINE] or [OFF] (the key line and the guides stay).");
const THRESH: Help = h("THRESHOLD", "The level that opens the gate (DUCK: that ducks the wet). It is marked on the scope; drag the scope up / down to set it.");
const HYST: Help = h("HYSTERESIS", "The gate closes this far under [THRESHOLD], so a signal hovering around it does not chatter.");
const RANGE: Help = h("REDUCTION", "How far the wet goes down: the closed gate's level, or how deep DUCK ducks. [-INF] = silent.");
const ATTACK: Help = h("ATTACK", "How fast the gate opens (DUCK: how fast the wet ducks).");
const HOLD: Help = h("HOLD", "How long the gate stays open after the source falls under the close level: the length of a gated reverb.");
const RELEASE: Help = h("RELEASE", "How fast the gate closes (DUCK: how fast the wet comes back).");
const SCOPE: Help = h(
    "SCOPE",
    "The wet after the gate; what the gate removed is drawn on top in the accent color. The faint line is the key (DRY / EXT) as the detector reads it, after KEY HP / LP and RMS. [THR] marks the threshold, [CLOSE] the level the gate closes at.\n[Drag up/down] THRESHOLD (DRY / EXT)\n[Drag left/right] Sets the time window ([WIN])",
);
const CORR: Help = h("CORRELATION", "How alike left and right are: right = mono-like, the middle = wide, left (accent) = out of phase.");
const GONIO: Help = h("GONIOMETER", "The output's stereo picture: up = mid, across = side. A line = mono, a wide cloud = a wide tail.\n[Click] The spectrum view");
const IN_METER: Help = h("I", "The input level, left and right, and IN GAIN (the notches). The lamp lights after an over. Dimmed while MUTE cuts the input.\n[Drag] IN GAIN\n[Double-click] IN GAIN back to 0 dB\n[Right-click] Cycles the meter range");
const OUT_METER: Help = h("O", "The output level, left and right, and OUT GAIN (the notches). The lamp latches after an over.\n[Drag] OUT GAIN\n[Double-click] OUT GAIN back to 0 dB\n[Click lamp] Resets it\n[Right-click] Cycles the meter range");
const IN_GAIN: Help = h("IN", "IN GAIN: the level into the chain, dB, before every module (the dry follows it too). Also on the I meter.");
const MUTE: Help = h("MUTE", "Cuts the input (the dry and what feeds the modules); the tails ring out (not a bypass). The I meter dims while it is on.");
const SOLO: Help = h("SOLO", "Shift+click a module's tag or its chip: solo it to tune it alone; the slots not soloed pass their input through (two soloed run in series). The gate still applies. Saved with the project.");
const RMS: Help = h("RMS", "How the key's level is read: [PEAK] follows every peak, longer windows read the average (steadier on dense material).");
const KEY_HP: Help = h("KEY HP", "Takes the lows out of the key (DRY or EXT) before the detector: the gate ignores the bass. [OFF] at the bottom.");
const KEY_LP: Help = h("KEY LP", "Takes the highs out of the key before the detector: open on the kick, not on the hats. [OFF] at the top.");
const ARP_RATE: Help = h("RATE", "ARP: how fast the square gate steps, in Hz ([FREE]) or a note division locked to the host's beat ([SYNC]).");
const DUTY: Help = h("DUTY", "ARP: how much of each step is open, 5 to 95 % (the square's pulse width): 20/80 = short chops, 80/20 = long notes with short gaps.");
const ARP_SMOOTH: Help = h("SMOOTH", "ARP: tapers the square's edges (0 = a hard square).");
const DROP_DENS: Help = h("DENSITY", "WATERDROP: how many drops fall each second while the input sounds (0.5 to 80; [OFF] = only the attack bursts).");
const STRIKE: Help = h("STRIKE", "WATERDROP: an attack also strikes a burst of COUNT drops over TIME; how loud it is (0 = no bursts).");
const FLUTTER: Help = h("FLUTTER", "TILE: the flutter echo between two hard, close walls (the bathroom ring).");
const EARLY_C: Help = h("EARLY", "ROOM / CHAMBER: the level of the early reflections.");
const DAMP: Help = h("DAMP", "How much faster the high modes die than the low ones: wood and cloth at 100 %, glass and metal at 0.");
const GLIDE: Help = h("GLIDE", "TRACK: how long the bank takes to slide to a new note (0 = a jump).");
const RAIN_MODE: Help = h("FLOOR / GEN", "[FLOOR] noise follows the input, LEVEL under it (silence in, silence out): a floor for the tails to work on. [GEN] a steady rain at LEVEL, whatever plays.");
const RAIN_COLOR: Help = h("COLOR", "The noise: [WHITE] bright hiss, [PINK] even (-3 dB / oct), [BROWN] dark rumble (-6 dB / oct). The band shapes it further.");
const RAIN_LEVEL: Help = h("FLOOR / LEVEL", "FLOOR: how far under the input the noise sits. GEN: the rain's level.");
const RAIN_RESP: Help = h("RESPONSE", "FLOOR: how fast the noise follows the input (5 ms to 2 s): short = it rides every note, long = a slow swell.");
const CRACKLE: Help = h("CRACKLE", "Droplets: sharp single clicks scattered through the noise.");
const RAIN_DENS: Help = h("DENSITY", "How many droplets fall each second (2 to 400).");
const RAIN_WIDTH: Help = h("WIDTH", "The stereo width of the rain: 0 = mono.");
const GUST: Help = h("GUST / RATE", "Slow swells of the noise, like gusts of rain. [RATE] how fast.");
const RAIN_VIZ: Help = h("RAIN", "The droplets falling (DENSITY; CRACKLE strikes some in the accent) over the noise's slope at its LEVEL.");
const SENS: Help = h("SENS", "WATERDROP: how loud the input must be for drops to fall (and an attack to strike a burst). Their level follows the input.");
const DROP_PITCH: Help = h("TONE / RAND", "The drops' size: low = big, deep drops, high = small, high ones. [RAND] how much each drop strays.");
const RISE: Help = h("RISE", "How far each drop's pitch rises (the bubble's bloop).");
const DROP_DECAY: Help = h("DECAY", "How long a drop rings (10 to 400 ms).");
const COUNT: Help = h("COUNT", "How many drops make a cluster (1 to 12): one attack strikes a burst of them (STRIKE), and the steady fall (DENSITY) comes as clusters too, at the same overall density. 1 = single drops.");
const DROP_SPREAD: Help = h("TIME", "How far a cluster's drops scatter after its first (up to 800 ms), for the attack burst and the steady fall alike. 0 = a chord of drops at once.");
const DROP_WIDTH: Help = h("WIDTH", "How far across the stereo field the drops land.");
const CAVE: Help = h("CAVE / SIZE", "Drops in a cave: a short echoing space around them. [SIZE] how big.");
const DROPS_VIZ: Help = h("WATERDROP", "The drops falling at DENSITY (the rate top left), each with its own pitch, pan and level; bigger heads = a lower TONE. Top right in the accent: the attack burst (COUNT over TIME) when STRIKE is up.");
const BNC_DROP: Help = h("DROP", "The time to the first bounce, in ms ([FREE]) or a note division ([SYNC]).");
const ELASTIC: Help = h("ELASTIC", "How much each bounce keeps: low = the ball dies quickly, high = a long, tightening rattle.");
const HITS: Help = h("HITS", "How many bounces at most (2 to 48).");
const STIFF: Help = h("STIFF", "Rubber to steel: soft, dark hits at 0, hard, bright ones at 100 %.");
const BNC_SPREAD: Help = h("SPREAD", "How far the bounces wander across the stereo field.");
const JITTER: Help = h("JITTER", "Uneven bounces: each one a little early or late.");
const BOUNCE_VIZ: Help = h("BOUNCE", "The ball's bounces: each sooner and quieter by ELASTIC, the first after DROP.");
const GD_TIME: Help = h("TIME", "The delay time, in ms ([FREE]) or a note division ([SYNC]).");
const GD_SIZE: Help = h("SIZE", "How long each grain is (10 to 500 ms): short = a stutter, long = a smeared echo.");
const GD_DENS: Help = h("DENSITY", "How many grains start each second (2 to 100).");
const SPRAY: Help = h("SPRAY", "How far each grain may stray from TIME: a blurred, scattered echo.");
const GD_FB: Help = h("FEEDBACK", "How much of the grains come round again: each pass re-grained.");
const GD_REV: Help = h("REVERSE", "The share of grains played backwards.");
const GD_SPREAD: Help = h("SPREAD", "How far the grains scatter across the stereo field.");
const STACK: Help = h("STACK / RATIO", "A second grain delay in series at TIME x [RATIO], for rhythms and longer, denser echoes.");
const GDLY_VIZ: Help = h("GRAIN DELAY", "The grains around TIME (spread by SPRAY, as wide as SIZE) and their repeats fading by FEEDBACK; STACK's second delay in the lower half.");

/// The bubble for a help target, if it has one.
pub(crate) fn copy(key: &HelpKey) -> Option<Help> {
    Some(match key {
        HelpKey::Slot(n) if super::canon(*n) == 137 => mod_mode_for(*n),
        HelpKey::Slot(n) => match super::canon(*n) {
            140 => PUNCH,
            3..=5 => SLOT,
            6 => GATE_POS,
            7 => OS,
            10 => FREEZE,
            11 => FRZ_MODE,
            12 | 42 => SYNC,
            13 | 14 => FRZ_RATE,
            15 => FRZ_FILTER,
            16 => FRZ_DECAY,
            17 => OUT_HP,
            18 => OUT_LP,
            19 => MONO_SUB,
            9 => FLT_MODE,
            8 => COMP,
            20 => GATE_ON,
            21 => GATE_MODE,
            22 => OUT_GAIN,
            23 => GATE_SRC,
            24 => THRESH,
            25 => HYST,
            27 => ATTACK,
            28 => HOLD,
            29 => RELEASE,
            30 => RANGE,
            31 => NOTE,
            32 => CH,
            35 => RMS,
            36 => KEY_HP,
            37 => KEY_LP,
            38 | 39 | 59 => ARP_RATE,
            60 => DUTY,
            61 => ARP_SMOOTH,
            139 => CUE,
            168 => ARP_RETRIG,
            163 => GATE_OP,
            164 => ENV_MODE,
            165 | 166 => ENV_LEN,
            158 => ENV_LEN_MS,
            167 => ENV_OFFSET,
            148 => GATE_MIX,
            149 => GATE_GAIN,
            632 => DROP_DENS,
            633 => STRIKE,
            47 => MIX,
            40 => DLY_ON,
            41 => DLY_MODE,
            43..=46 => RATE,
            48 => DLY_FB,
            49 => XTALK,
            50 => DLY_WIDTH,
            51 | 69 | 116 => FREQ,
            52 | 70 | 117 => BW,
            53 | 71 | 82 => MIX_M,
            54 => DUCK,
            55 | 72 | 83 => SAT_ON,
            56 | 73 | 84 => STRIP_SHAPE,
            57 | 74 | 85 => STRIP_DRIVE,
            58 | 75 | 86 => STAGE,
            60 => RVB_ON,
            62 => PRE,
            63 => SIZE,
            64 => RVB_FB,
            65 => DIFF,
            66 => RVB_WIDTH,
            67 | 68 => MOD,
            80 => TXT_ON,
            90 => SHAPE_G,
            91 => DENSITY,
            92 => DETUNE,
            93 => REV,
            94 | 95 => LENGTH,
            96 => SEM,
            97 => CHANCE,
            109 => V_OCT,
            98 | 99 => POS,
            100 | 101 => PAN,
            102 | 103 => GAIN,
            104 => RAND_RATE,
            105 | 106 => VAP_FX,
            107 => VAP_FX_DRIVE,
            108 => VAP_FX_RAND,
            110 => SHIFT,
            111 => SHM_MODE,
            112 => SHM_FB,
            113 => SHM_DIFF,
            114 => SHM_SIZE,
            115 => SMOOTH,
            120 => TUNE,
            121 => INHARM,
            122 => DECAY_R,
            123 => DETUNE_R,
            124 => BRIGHT,
            130 => OFFSET,
            131 => TAPE,
            132 | 133 => DLY_MOD,
            134 => TENSION,
            135 => CHIRP,
            136 | 146 | 150 => OUT_M,
            140 | 141 => MOD_SHAPE,
            137 => MOD_MODE,
            138 => DEPTH_M,
            702 | 703 => TX_MOD,
            142 => EARLY_C,
            147 => FLUTTER,
            143 => BANDWIDTH,
            144 | 145 => SPREAD,
            151 | 152 => SCALE,
            153 | 154 => SHM_MOD,
            155 | 156 => RSO_MOD,
            157 => TAME,
            169 => RSO_WIDTH,
            170 | 171 => RSO_PAN,
            430 => TRACK,
            33 => IN_GAIN,
            34 => MUTE,
            431 => DAMP,
            432 => GLIDE,
            600 => RAIN_MODE,
            601 => RAIN_COLOR,
            602 => RAIN_LEVEL,
            603 => RAIN_RESP,
            604 => CRACKLE,
            605 => RAIN_DENS,
            606 => RAIN_WIDTH,
            607 | 608 => GUST,
            609 | 630 | 648 | 671 => FREQ,
            610 | 631 | 649 | 672 => BW,
            620 => SENS,
            621 | 622 => DROP_PITCH,
            623 => RISE,
            624 => DROP_DECAY,
            625 => COUNT,
            626 => DROP_SPREAD,
            627 => DROP_WIDTH,
            628 | 629 => CAVE,
            640 | 660 => SYNC,
            641 | 642 => BNC_DROP,
            643 => ELASTIC,
            644 => HITS,
            645 => STIFF,
            646 => BNC_SPREAD,
            647 => JITTER,
            661 | 662 => GD_TIME,
            663 => GD_SIZE,
            664 => GD_DENS,
            665 => SPRAY,
            666 => GD_FB,
            667 => GD_REV,
            668 => GD_SPREAD,
            669 | 670 => STACK,
            160 | 163 | 166 => BIAS,
            161 | 164 | 167 => ASYM,
            162 | 165 | 168 => TILE,
            _ => return None,
        },
        HelpKey::Id(id) => match id.as_str() {
            "?" => c::HELP,
            "logo" => c::COLOR_SWITCHER,
            "title" => c::TITLE,
            "ui_scale" => c::UI_SCALE,
            "save" => c::SAVE,
            "preset" => c::PRESET,
            "prev_next" => c::PREV_NEXT,
            "BYPASS" => c::BYPASS,
            "os" => OS,
            "DELAY" => DLY_ON,
            "REVERB" => RVB_ON,
            "TEXTURE" => TXT_ON,
            "SAT" => SAT_ON,
            "MOD" => VAP_FX,
            "FREE" | "SYNC" => SYNC,
            "in_out" => IN_OUT,
            "routing" => ROUTING,
            "chip" => CHIP,
            "CLEAR" => CLEAR,
            "FREEZE" => FREEZE,
            "frz_page" => FRZ_PAGE,
            "spectrum" => SPECTRUM,
            "GATE" | "gate_sq" | "  GATE" => GATE,
            "GATE ON" => GATE_ON,
            "DUCK" => GATE_MODE,
            "sc" => SC,
            "CUE" => CUE,
            "RETRIG" => ARP_RETRIG,
            "midi_mon" => MIDI_MON,
            "env_edit" => ENV_EDIT,
            "env_shape" => ENV_SHAPE,
            "env_mode_cell" => ENV_MODE,
            "env_grid" => ENV_GRID,
            "env_preview" => ENV_PREVIEW,
            "key_viz" => KEY_VIZ,
            "gm_in" => GM_IN,
            "gm_key" => GM_KEY,
            "gm_gate" => GM_GATE,
            "gm_out" => GM_OUT,
            "DISPLAY" => DISPLAY,
            "scope" => SCOPE,
            "SRC" => c::SRC,
            "WAVE" => c::WAVE,
            "WIN" => c::WIN,
            "CEIL" => c::CEIL,
            "ir" => IR,
            "dscope" => DSCOPE,
            "grains" => GRAINS,
            "shimmer" => SHIMMER_VIZ,
            "reso" => RESO_VIZ,
            "band" => BAND,
            "corr" => CORR,
            "gonio" => GONIO,
            "in_meter" => IN_METER,
            "out_meter" => OUT_METER,
            "route" => ROUTE,
            "member" => MEMBER,
            m if m.starts_with("member:") => MEMBERS_HELP.iter().find(|(k, _)| *k == &m[7..]).map(|(_, h)| *h).unwrap_or(MEMBER),
            "mvu" => MVU,
            "ext" => EXT,
            "plot" => PLOT,
            "pencil" => PENCIL,
            "curve" | "LINEAR" | "CURVE" => CURVE,
            "MUTE" => MUTE,
            "solo" | "S" | "SOLO" => SOLO,
            "OFF" | "MIDI" | "AUDIO" => TRACK,
            "rain" => RAIN_VIZ,
            "drops" => DROPS_VIZ,
            "bounce" => BOUNCE_VIZ,
            "gdly" => GDLY_VIZ,
            "FLOOR" | "GEN" => RAIN_MODE,
            "WHITE" | "PINK" | "BROWN" => RAIN_COLOR,
            _ => return None,
        },
    })
}

impl Gui<'_> {
    /// End of frame: the bubble for whatever the pointer is over (none during a menu, a resize or the theme editor).
    pub(super) fn help_draw(&mut self) {
        let busy = self.menu.is_some() || self.resizing || self.app.editing();
        self.help_overlay(busy, W, H, copy);
    }

    /// Report a non-parameter area as a help target (`id` as `copy` knows it).
    pub(super) fn help_area(&mut self, id: &str, x: f32, y: f32, w: f32, hh: f32) {
        self.help_id(id, x, y, w, hh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_param_on_screen_and_every_named_widget_has_copy() {
        for &(n, id, ..) in crate::params::TABLE {
            // BYPASS / CLEAR are buttons (ids)
            if ["bypass", "clear"].contains(&id) {
                continue;
            }
            assert!(copy(&HelpKey::Slot(n)).is_some(), "slot {n} ({id})");
        }
        for id in [
            "?", "logo", "title", "ui_scale", "save", "preset", "prev_next", "BYPASS", "os", "DELAY", "REVERB", "TEXTURE", "SAT", "MOD", "FREE", "SYNC", "in_out", "routing",
            "chip", "CLEAR", "FREEZE", "frz_page", "spectrum", "GATE", "gate_sq", "GATE ON", "DUCK", "sc", "CUE", "RETRIG", "midi_mon", "env_edit", "env_shape", "env_mode_cell", "env_grid", "env_preview", "key_viz", "gm_in", "gm_key", "gm_gate", "gm_out", "DISPLAY", "scope", "SRC", "WAVE", "WIN", "CEIL", "ir", "dscope", "grains", "shimmer", "reso", "band",
            "corr", "gonio", "in_meter", "out_meter", "route", "member", "mvu", "ext", "plot", "pencil", "curve", "LINEAR", "CURVE", "MUTE", "solo", "S", "SOLO", "OFF", "MIDI", "AUDIO", "rain",
            "drops", "bounce", "gdly", "FLOOR", "GEN", "WHITE", "PINK", "BROWN",
        ] {
            assert!(copy(&HelpKey::Id(id.into())).is_some(), "{id}");
        }
    }

    #[test]
    fn every_member_but_delay_has_its_own_bubble_and_mode_follows_the_family() {
        for name in satverb_dsp::chain::MEMBER_NAMES.iter().skip(1) {
            let hp = copy(&HelpKey::Id(format!("member:{name}"))).unwrap();
            assert_eq!(hp.title, *name);
        }
        assert!(copy(&HelpKey::Slot(137)).unwrap().body.contains("WOBBLE"));
        assert!(copy(&HelpKey::Slot(700 + 4 * 2)).unwrap().body.contains("STRIKE"));
        assert!(copy(&HelpKey::Slot(700)).unwrap().body.contains("VIBRATO"));
        assert!(!copy(&HelpKey::Slot(700)).unwrap().body.contains("WOBBLE"));
    }
}
