Factory presets for SatFilt: every `*.json` in this folder is embedded at build time and listed under FACTORY in the preset menu.
Save a preset from the plug-in (save icon in the header), then copy the `.satfilt` file here as `Name.json`.
A preset file is `{"format": "satfilt-preset", "version": 1, "name": ..., "params": {id: value}, "curves": [...], "curve_ext": [...]}`;
ids missing from `params` fall back to their defaults. `curves` / `curve_ext` hold scene A's and scene B's drawn waveshape (absent = linear).
