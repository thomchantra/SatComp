// One entry per plug-in, in the family's order (inception, first to last).
// Audio: five dry/wet pairs per plug-in in public/audio/, named <id>-0<n>-dry.m4a and -wet.m4a (AAC 160k, made
// from the 32-bit WAV bounces). With no clips the player runs on a generated test tone.
const clips = (id) => [1, 2, 3, 4, 5].map((n) => ({
  dry: `./audio/${id}-0${n}-dry.m4a`,
  wet: `./audio/${id}-0${n}-wet.m4a`,
}));

export const plugins = [
  {
    id: 'satcomp', name: 'SatComp', version: '0.5.5',
    tagline: 'Give the comp more spice to squash.',
    features: [
      '3 Compression Modes (Downward/Upward/Both)',
      '16 Waveshapers + Custom Draw Mode',
      '3-band EQ before and after the compressor',
      'Up to x4 Oversampling',
      'True-peak Output Limiter',
    ],
    clips: clips('satcomp'),
  },
  {
    id: 'satxcomp', name: 'SatXComp', version: '0.1.4',
    tagline: 'For surgical baking intentions.',
    features: [
      '4-Band Crossover Compressor',
      '3 Compression Modes (Downward/Upward/Both)',
      '16 Waveshapers + Custom Draw Mode',
      'A Post-Comp 5-band EQ',
      'Output Limiter',
    ],
    clips: clips('satxcomp'),
  },
  {
    id: 'satlim', name: 'SatLim', version: '0.3.0',
    tagline: 'Listen once, brick thrice.',
    features: [
      '4 Clipper Curves: Hard, Soft, 2:1 and 4:1',
      'True-peak Limiter with Lookahead',
      '16 Waveshapers + Custom Draw Mode',
      'Delta and Equal-loudness Monitoring',
      'Up to x8 Oversampling',
    ],
    clips: clips('satlim'),
  },
  {
    id: 'satdiff', name: 'SatDiff', version: '0.1.2',
    tagline: 'Dedicated to salty saturated sounds.',
    features: [
      '2 Saturator Scenes, Crossfade or Level-driven Morph',
      '5 Phase Coloration Effects',
      '16 Waveshapers + 30-point Custom Draw per scene',
      'Up to x8 Oversampling',
      'Output Limiter',
    ],
    clips: clips('satdiff'),
  },
  {
    id: 'sateq', name: 'SatEQ', version: '0.1.1',
    tagline: 'For mixing, mastering, or mangling to mush.',
    features: [
      '7-band EQ for Sum (or Mid) and Side',
      '6 Band Types',
      '3 Dynamic Modes per band',
      '16 Waveshapers + Custom, 4 stages per band',
    ],
    clips: clips('sateq'),
  },
  {
    id: 'satfilt', name: 'SatFilt', version: '0.1.1',
    tagline: 'Squelch responsibly.',
    features: [
      '2 Filter Scenes, Series or Parallel',
      '13 Filter Types and 5 Color Effects',
      '4 Modulators per scene',
      '3-band EQ before and after the filter',
      'Up to x8 Oversampling and Output Limiter',
    ],
    clips: clips('satfilt'),
  },
  {
    id: 'satgate', name: 'SatGate', version: '0.1.1',
    tagline: 'Slice and sear with saturation.',
    features: [
      'Triggered by Audio, MIDI, Sidechain or ARP Clock',
      'MIDI Out with Velocity and CC Mapping',
      '16 Waveshapers with 8 hit-driven modes',
      '2-knob Compressor',
      'Up to x4 Oversampling',
    ],
    clips: clips('satgate'),
  },
  {
    id: 'satverb', name: 'SatVerb', version: '0.1.1',
    tagline: 'In space, no one can hear you saturate.',
    features: [
      '3 Routable Slots, 16 Delays, Reverbs and Textures',
      'Routable Gate: Audio, MIDI, Sidechain or ARP',
      'A Saturator in every slot: Pre, Post, Loop or Wear',
      'Up to x4 Oversampling',
    ],
    clips: clips('satverb'),
  },
];

export const manualUrl = (p) =>
  `https://github.com/thomchantra/SatComp/blob/main/docs/manual/${p.name}/${p.name}-Manual-v${p.version}.pdf`;
