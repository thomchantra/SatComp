Factory presets for SatEQ: every `*.json` in this folder is embedded at build time and listed under FACTORY in the preset menu.
Save a preset from the plug-in (save icon in the header), then copy the `.sateq` file here as `Name.json`.
A preset file is `{"format": "sateq-preset", "version": 1, "name": ..., "params": {id: value}, "curves": [...]}`; ids missing from
`params` fall back to their defaults.
