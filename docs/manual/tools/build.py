#!/usr/bin/env python3
"""Build the manual PDFs: docs/manual/<Plugin>/<Plugin>.md -> docs/manual/<Plugin>/<Plugin>-Manual-v<version>.pdf

A4, solid black pages, white Fira Sans (Fonts/Fira_Sans). Needs `pip install weasyprint markdown` (and pango: `brew install pango`;
on macOS run with DYLD_FALLBACK_LIBRARY_PATH=/opt/homebrew/lib). Usage: build.py [Plugin ...]  (default: all)
The section "## Notes to check ..." is the author's review list and is dropped from the PDF. Layout rules: ../CONVENTION.md.
"""
import pathlib, re, sys
import markdown
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import figures
from weasyprint import HTML

HERE = pathlib.Path(__file__).resolve().parent  # docs/manual/tools
MANUAL = HERE.parent  # one folder per plug-in: <Plugin>/<Plugin>.md and its PDFs
FONTS = MANUAL.parent.parent / "Fonts" / "Fira_Sans"  # the help bubbles' face: easier to read than the mono UI font in a document

CSS = """
@font-face { font-family: 'Fira Sans'; font-weight: 400; src: url('%(f)s/FiraSans-Regular.ttf'); }
@font-face { font-family: 'Fira Sans'; font-weight: 700; src: url('%(f)s/FiraSans-Bold.ttf'); }
@page {
  size: A4; margin: 18mm 16mm 20mm 16mm; background: #000;
  @bottom-left { content: '%(title)s %(version)s'; font: 7.5pt 'Fira Sans'; color: #888; }
  @bottom-right { content: counter(page); font: 7.5pt 'Fira Sans'; color: #888; }
}
@page :first { @bottom-left { content: ''; } @bottom-right { content: ''; } }
html { background: #000; color: #fff; font: 9.4pt/1.5 'Fira Sans', sans-serif; }
body { margin: 0; }
h1 { font-size: 22pt; margin: 0 0 4mm; padding: 2mm 3mm; background: #fff; color: #000; }
h2 { font-size: 11.5pt; margin: 8mm 0 2.5mm; padding-bottom: 1mm; border-bottom: 1.5px solid #fff; page-break-after: avoid; }
h3 { font-size: 9.6pt; margin: 5mm 0 1.5mm; page-break-after: avoid; }
h3::before { content: '> '; }
p { margin: 0 0 2.5mm; }
em { font-style: normal; text-decoration: underline; }
strong { font-weight: 700; }
a { color: #fff; }
img { display: block; max-width: 100%%; max-height: 118mm; width: auto; height: auto; margin: 4mm auto; border: 1px solid #555; }
code { font: inherit; border: 1px solid #555; padding: 0 1mm; }
pre { border: 1px solid #fff; padding: 2.5mm 3mm; margin: 2mm 0 4mm; white-space: pre-wrap; page-break-inside: avoid; }
pre code { border: 0; padding: 0; }
ul, ol { margin: 0 0 3mm; padding-left: 5mm; }
li { margin-bottom: 1mm; }
table { width: 100%%; border-collapse: collapse; margin: 2mm 0 4mm; font-size: 8pt; }
th { background: #fff; color: #000; text-align: left; padding: 1mm 2mm; }
td { border: 1px solid #555; padding: 1mm 2mm; vertical-align: top; }
tr { page-break-inside: avoid; }
td:first-child { white-space: nowrap; font-weight: 700; }
.hero, .flow { position: relative; margin: 4mm 0 5mm; page-break-inside: avoid; }
.tagline { color: #bbb; margin: -2mm 0 4mm; }
h2.first { page-break-before: always; margin-top: 0; }
"""

def split_front(text):
    m = re.match(r"---\n(.*?)\n---\n", text, re.S)
    meta = dict(l.split(": ", 1) for l in m.group(1).splitlines()) if m else {}
    return meta, text[m.end():] if m else text

def build(md_path):
    meta, body = split_front(md_path.read_text())
    body = re.split(r"\n## Notes to check", body)[0]
    # the heading always carries the front-matter version (the one the PDF is named after)
    body = re.sub(r"^# %s [0-9.]+$" % re.escape(meta["title"]), "# %s %s" % (meta["title"], meta["version"]), body, count=1, flags=re.M)
    html = markdown.markdown(body, extensions=["tables", "fenced_code"])
    html = figures.expand(html)
    # page 1 = title, intro, hero and the at-a-glance list; the first section ("1. The idea") always opens page 2
    # (docs/manual/CONVENTION.md). The front-matter tagline is metadata only: it is not printed.
    html = html.replace("<h2>", "<h2 class='first'>", 1)
    css = CSS % {"f": FONTS.as_uri(), "title": meta["title"], "version": "v" + meta["version"]}
    out = md_path.with_name("%s-Manual-v%s.pdf" % (meta["title"], meta["version"]))
    HTML(string="<html><body>%s</body></html>" % html, base_url=str(md_path.parent) + "/").write_pdf(out, stylesheets=[__import__("weasyprint").CSS(string=css)])
    print("wrote", out.name)

if __name__ == "__main__":
    names = sys.argv[1:] or ["SatComp", "SatXComp", "SatLim", "SatDiff", "SatEQ", "SatFilt", "SatGate", "SatVerb"]
    for n in names:
        build(MANUAL / n / (n + ".md"))
