# Manual convention

How the per-plug-in manuals (`docs/manual/<Plugin>/<Plugin>.md`) are laid out. `tools/build.py` turns them into
`<Plugin>-Manual-v<version>.pdf`; the PDF is embedded in the plug-in (OPEN MANUAL on the About page) and joined into the
suite manual by CI.

## Page 1

- `# <Plugin> <version>` (build.py writes the front-matter version into it), then one intro paragraph.
- The hero: `<!--hero:<plugin>-->`, the exploded-view screenshot with cyan callouts and brackets (data in
  `tools/figure_specs.py`, drawing in `tools/figures.py`). Never a plain image: a plain `![...]()` gets a grey border and no
  callouts. 1x screenshots go through `_x2()` so their numbers match the retina heroes.
- `**At a glance**` and a short list: the feature highlights of the plug-in's card (`docs/screenshots/<release>/<plugin>-card.png`).
  Drop points if the list would run onto page 2.
- No tagline: the front-matter `tagline` is metadata only and is not printed (it repeated the intro).

## Page 2 on

- `## 1. The idea` always opens page 2: build.py gives the first `##` heading a page break. Keep "The idea" the first `##`
  section of every manual.
- Then numbered sections (layout, the modules, recipes, good to know), `## Support and links`, and
  `## Notes to check ...` last: the author's review list, dropped from the PDF.

## Writing

- US spelling: color, center, equalizer, analyzer, gray.
- Names as the UI prints them, in bold where a control is introduced: **THRESH**, **UP/DWN**, **RESET SCALE**.
- No em dashes: a new sentence, a colon or a semicolon instead.
- The "Good to know" section ends with the shared lines (help mode, window and RESET SCALE, Preferences, keyboard popup);
  keep them identical across the manuals.
