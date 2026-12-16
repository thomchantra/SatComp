// Suite changelog, newest first. Condensed from docs/releases/<tag>.md: keep each entry to a few short bullets and let
// the release page carry the detail. Add the new version at the top of the list.
export const changelog = [
  {
    v: '0.6.1', date: '2026-12-16',
    summary: 'Patch for SatXComp, SatVerb and SatGate.',
    items: [
      'SatXComp: MIX no longer phases; the dry path now passes the crossover all-pass too',
      'SatVerb: loading a preset clears the old tails instead of carrying them over',
      'SatGate: MIDI OUT dropdown outline no longer hidden behind the dimmed boxes',
    ],
  },
  {
    v: '0.6.0', date: '2026-12-12',
    summary: 'SatGate and SatVerb join: eight plug-ins.',
    items: [
      'New SatGate: gate and envelope shaper with a saturator the hits push, a one-knob compressor and MIDI out',
      'New SatVerb: three slots from sixteen delays, reverbs and textures, a saturator in each, and a gate',
      '75 % window size, RESET SCALE for blurry windows, sharper lines, DICE RANGE for random colour schemes',
      'New factory presets in every plug-in; saturators settle faster and idle cheaper',
      'SatComp: SAT on / off, threshold drag on the meter and scope, scope DISPLAY modes',
      'SatLim: EL MATCH for fair A/B against bypass',
      'Experimental command-line renderer ships in the suite zips',
    ],
  },
  {
    v: '0.5.4', date: '2026-11-29',
    summary: 'SatEQ and SatFilt join: six plug-ins.',
    items: [
      'New SatEQ: 7-band EQ with a saturator and dynamics in every band',
      'New SatFilt: creative filter with a saturator in the loop, 13 families, two scenes, four modulators each',
      'Help mode, sans-serif font mode, startup scale, rewritten manuals for every plug-in',
      'Two new Ratio shapers and one ASYM per saturator',
      'SatComp: UPWARD and UP/DWN compression; SatLim: clipper / limiter section',
      'Windows installer script; binaries about a quarter smaller',
    ],
  },
  {
    v: '0.5.3', date: '2026-11-17',
    summary: 'SatDiff joins; a UI pass and a lot less CPU.',
    items: [
      'New SatDiff: A/B waveshaper with morph, a phase rotator and colour effects',
      'Draw view takes 20 points, with an EVEN tool next to ODD',
      'Buttons light up under the pointer; three new colour schemes (30 in all)',
      'SatXComp went from about 1.9 % to 0.6 % of a core at defaults',
      'One all-in-one download per platform and a macOS installer',
    ],
  },
  {
    v: '0.5.2', date: '2026-11-14',
    summary: 'SatXComp and SatLim make their first appearance.',
    items: [
      'New SatXComp: 4-band multiband compressor with a saturator per band and a 5-band post EQ',
      'New SatLim: saturator into an oversampled clipper and a true-peak limiter',
      'SatComp: output true-peak limiter and a post-saturator level meter',
    ],
  },
  {
    v: '0.5.1', date: '2026-11-10',
    summary: 'Thump fix, themes and a scope.',
    items: [
      'Fixed a loud thump when the plug-in is switched on or the window regains focus',
      'Appearance tab with custom themes and six fonts',
      'Waveform scope (transient meter) on the compressor plot',
    ],
  },
  {
    v: '0.5.0', date: '2026-11-09',
    summary: 'Sidechain input and light mode.',
    items: [
      'External sidechain with key gain, HP / LP, SOLO and KEY MIX',
      'Light mode for all 20 colour schemes',
      'Scrolling About and Changelog text boxes',
    ],
  },
  {
    v: '0.4.1', date: '2026-11-09',
    summary: 'First public build of SatComp.',
    items: [
      'Saturator with 15 shapers and a drawable Custom curve, compressor and a 2-stage 3-band EQ',
      'VST3 and CLAP for macOS and Windows, 20 colour schemes, six Drums presets',
    ],
  },
];
