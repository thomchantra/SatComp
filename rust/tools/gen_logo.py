#!/usr/bin/env python3
"""Plug-in icons: docs/internal/plugintitles/<NAME>.svg (the lockup: frame, then the icon as filled paths, then the wordmark)
-> rust/satcomp-ui/src/logo_art.rs, each filled shape as convex quads in the SVG's 30 x 30 design units.

    python3 rust/tools/gen_logo.py

Only the straight-line paths before the first curve are used (the icon); the frame is the plate the UI draws itself.
Rings and L-shapes are cut into overlapping quads (overlap keeps the anti-aliased seams invisible)."""
import re, sys, pathlib
root = pathlib.Path(__file__).resolve().parents[2]
src = root / "docs/internal/plugintitles"
PLUGINS = [("SATCOMP", "SatComp"), ("SATXCOMP", "SatXComp"), ("SATLIM", "SatLim"), ("SATDIFF", "SatDiff")]

def subpaths(d):
    out, cur, x, y = [], None, 0.0, 0.0
    for c, args in re.findall(r"([MLHVZ])([^MLHVZ]*)", d):
        n = [float(v) for v in re.findall(r"-?\d*\.?\d+", args)]
        if c == "M": x, y = n[0], n[1]; cur = [(x, y)]; out.append(cur)
        elif c == "L": x, y = n[0], n[1]; cur.append((x, y))
        elif c == "H": x = n[0]; cur.append((x, y))
        elif c == "V": y = n[0]; cur.append((x, y))
    return [p[:-1] if p[0] == p[-1] else p for p in out]

def bbox(p):
    xs, ys = [q[0] for q in p], [q[1] for q in p]
    return min(xs), min(ys), max(xs), max(ys)

def rect(x0, y0, x1, y1): return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]

def frect(*a): return rect(*[float(v) for v in a])

def axis_aligned(p): return all(abs(a[0]-b[0]) < 1e-3 or abs(a[1]-b[1]) < 1e-3 for a, b in zip(p, p[1:]+p[:1]))

def cut_l(p):
    """axis-aligned L (6 corners) -> two overlapping rects: the two arms, each spanning the full extent on its axis.
    The reflex corner is the vertex at the middle value on both axes; the elbow is the bbox corner nearest to it."""
    xs, ys = sorted(set(round(q[0], 4) for q in p)), sorted(set(round(q[1], 4) for q in p))
    if len(xs) != 3 or len(ys) != 3: sys.exit("unsupported L: %r" % (p,))
    (x0, x1, x2), (y0, y1, y2) = xs, ys
    elbow_left = abs(x1 - x0) < abs(x1 - x2)
    elbow_top = abs(y1 - y0) < abs(y1 - y2)
    th_x = (x0, x1) if elbow_left else (x1, x2)
    th_y = (y0, y1) if elbow_top else (y1, y2)
    return [rect(x0, th_y[0], x2, th_y[1]), rect(th_x[0], y0, th_x[1], y2)]

def cut(sp):
    """all subpaths of one <path> -> convex pieces"""
    if len(sp) == 2 and len(sp[0]) == 4 and len(sp[1]) == 4 and all(axis_aligned(s) for s in sp):   # ring
        (a0, b0, a1, b1), (c0, d0, c1, d1) = bbox(sp[0]), bbox(sp[1])
        if c0 > a0 and a1 > c1:
            return [rect(a0, b0, a1, d0), rect(a0, d1, a1, b1), rect(a0, b0, c0, b1), rect(c1, b0, a1, b1)]
    out = []
    for p in sp:
        if len(p) == 4: out.append(p)
        elif len(p) == 6 and axis_aligned(p): out += cut_l(p)
        else: sys.exit("unsupported shape: %r" % (p,))
    return out

def fmt(v):
    t = ("%.4f" % v).rstrip("0").rstrip(".")
    return t if "." in t else t + ".0"

def lim_from_comp(comp):
    """SatLim's own SVG is not symmetric (its top-left bracket and its box sit 0.1 to 0.3 units off the other corners, so at 100 %
    the corners land on different pixel phases). SatLim's icon is SatComp's box plus four brackets, so build it that way:
    SatComp's box and its bottom-left bracket, mirrored into every corner."""
    box, bl = comp[:4], comp[6:8]
    out = list(box)
    for mx in (False, True):
        for my in (False, True):
            for q in bl:
                out.append([(30 - x if mx else x, 30 - y if my else y) for x, y in q])
    return out

def eq_icon():
    """SATEQicon.svg is drawn with 2-unit strokes instead of filled paths (two diagonals, a ring-shaped box and a corner bracket):
    each stroke becomes a quad of the same width (butt caps, a square mitre at the bracket's corner)."""
    r = 2 ** -0.5
    def seg(x0, y0, x1, y1):
        nx, ny = -(y1 - y0), x1 - x0
        n = (nx * nx + ny * ny) ** 0.5
        nx, ny = nx / n, ny / n
        return [(x0 - nx, y0 - ny), (x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny)]
    return [seg(4, 4, 10, 10), seg(26, 26, 20, 20),
            frect(9, 9, 21, 11), frect(9, 19, 21, 21), frect(9, 9, 11, 21), frect(19, 9, 21, 21),
            frect(25, 18, 27, 27), frect(18, 25, 27, 27)]

def filt_icon():
    """SATFILTicon.svg is SatEQ's icon with the first diagonal at the bottom left (4, 26) -> (10, 20) instead of the top left."""
    quads = eq_icon()
    r = 2 ** -0.5
    x0, y0, x1, y1 = 4, 26, 10, 20
    nx, ny = -(y1 - y0), x1 - x0
    n = (nx * nx + ny * ny) ** 0.5
    nx, ny = nx / n, ny / n
    quads[0] = [(x0 - nx, y0 - ny), (x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny)]
    return quads

def stroked_icon(stem):
    """<NAME>icon.svg drawn with 2-unit strokes (SatGate, SatVerb): every stroked <rect> becomes a ring of four quads, every
    <path> polyline (M / L / H / V) a quad per segment, butt caps at the ends, square mitres at the joints (an axis-aligned
    segment runs on by half the stroke into a joint). The 1-unit frame (no stroke-width) is the plate the UI draws itself."""
    svg = (src / (stem + "icon.svg")).read_text()
    out = []
    for a in re.findall(r"<rect ([^>]*)/>", svg):
        if "stroke-width" not in a: continue
        g = lambda k: float(re.search(k + r'="([-\d.]+)"', a).group(1))
        x, y, w, h, s = g("x"), g("y"), g("width"), g("height"), g("stroke-width") / 2
        out += [frect(x - s, y - s, x + w + s, y + s), frect(x - s, y + h - s, x + w + s, y + h + s),
                frect(x - s, y - s, x + s, y + h + s), frect(x + w - s, y - s, x + w + s, y + h + s)]
    for d, sw in re.findall(r'<path d="([^"]+)" stroke-width="([\d.]+)"', svg):
        s = float(sw) / 2
        for p in subpaths(d):
            for i in range(len(p) - 1):
                (x0, y0), (x1, y1) = p[i], p[i + 1]
                if abs(x0 - x1) < 1e-6 or abs(y0 - y1) < 1e-6:
                    ux, uy = (x1 > x0) - (x1 < x0), (y1 > y0) - (y1 < y0)
                    e0 = s if i > 0 else 0.0
                    e1 = s if i + 1 < len(p) - 1 else 0.0
                    ax, ay, bx, by = x0 - ux * e0, y0 - uy * e0, x1 + ux * e1, y1 + uy * e1
                    out.append(frect(min(ax, bx) - (s if ux == 0 else 0), min(ay, by) - (s if uy == 0 else 0),
                                     max(ax, bx) + (s if ux == 0 else 0), max(ay, by) + (s if uy == 0 else 0)))
                else:
                    nx, ny = -(y1 - y0), x1 - x0
                    n = (nx * nx + ny * ny) ** 0.5
                    nx, ny = nx / n * s, ny / n * s
                    out.append([(x0 - nx, y0 - ny), (x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny)])
    return out

lines = ["//! GENERATED by rust/tools/gen_logo.py from docs/internal/plugintitles/*.svg: do not edit.",
         "//! Each plug-in icon as convex quads (x0, y0 .. x3, y3) in the SVG's 30 x 30 design units (the plate is 20 pt: scale 2/3).", ""]
names = []
comp_quads = None
for stem, disp in PLUGINS:
    svg = (src / (stem + ".svg")).read_text()
    paths = re.findall(r'<path d="([^"]+)"', svg)
    quads = []
    for d in paths:
        if "C" in d: break
        quads += cut(subpaths(d))
    if stem == "SATCOMP": comp_quads = quads
    if stem == "SATLIM": quads = lim_from_comp(comp_quads)
    const = "LOGO_" + stem[3:]
    names.append(const)
    lines.append("pub const %s: [[f32; 8]; %d] = [" % (const, len(quads)))
    for q in quads:
        lines.append("    [" + ", ".join(fmt(v) for p in q for v in p) + "],")
    lines.append("];\n")
quads = eq_icon()
names.append("LOGO_EQ")
lines.append("pub const LOGO_EQ: [[f32; 8]; %d] = [" % len(quads))
for q in quads:
    lines.append("    [" + ", ".join(fmt(v) for p in q for v in p) + "],")
lines.append("];\n")
quads = filt_icon()
names.append("LOGO_FILT")
lines.append("pub const LOGO_FILT: [[f32; 8]; %d] = [" % len(quads))
for q in quads:
    lines.append("    [" + ", ".join(fmt(v) for p in q for v in p) + "],")
lines.append("];\n")
for stem, const in [("SATGATE", "LOGO_GATE"), ("SATVERB", "LOGO_VERB")]:
    quads = stroked_icon(stem)
    names.append(const)
    lines.append("pub const %s: [[f32; 8]; %d] = [" % (const, len(quads)))
    for q in quads:
        lines.append("    [" + ", ".join(fmt(v) for p in q for v in p) + "],")
    lines.append("];\n")
(root / "rust/satcomp-ui/src/logo_art.rs").write_text("\n".join(lines))
print("wrote logo_art.rs:", ", ".join(names))
