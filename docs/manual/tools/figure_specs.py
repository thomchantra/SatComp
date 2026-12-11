"""The data behind the manual figures (see figures.py): signal-flow charts and exploded-view hero annotations."""

# =================================================================================================== signal flows
# boxes: id -> (x, y, w, h, label, style)   style 0 outlined, 1 filled (shapes the sound), 2 dashed (optional stage)
# arrows: ([points], dashed, label)         the arrowhead is drawn at the last point


def _row(spec, names, x0, y, widths, gap, h=30, filled=(), dashed=()):
    x = x0
    prev = None
    for i, (nm, w) in enumerate(zip(names, widths)):
        st = 1 if nm in filled else (2 if nm in dashed else 0)
        spec["boxes"][f"b{len(spec['boxes'])}"] = (x, y, w, h, nm, st)
        if prev is not None:
            spec["arrows"].append(([(prev, y + h / 2), (x, y + h / 2)], False, ""))
        prev = x + w
        x += w + gap
    return x - gap


LEGEND = "filled = shapes the sound  |  dashed = optional, can be switched off"

# ---- SatComp
sc = {"size": (760, 215), "boxes": {}, "arrows": [], "notes": []}
names = ["IN", "SAT", "PRE EQ", "COMP", "MIX", "POST EQ", "OUT GAIN", "LIM", "OUT"]
widths = [40, 46, 64, 56, 46, 72, 82, 46, 46]
gap = 28
x0 = 14
y = 76
xs, x = [], x0
for w in widths:
    xs.append((x, w))
    x += w + gap
_row(sc, names, x0, y, widths, gap, filled=("SAT", "COMP", "LIM"), dashed=("PRE EQ", "POST EQ"))
# dry path around COMP: leaves after PRE EQ, runs under COMP and rejoins before MIX
xa = xs[2][0] + xs[2][1] + gap / 2
xb = xs[3][0] + xs[3][1] + gap / 2
sc["arrows"].append(([(xa, y + 15), (xa, y + 62), (xb, y + 62), (xb, y + 15)], True, "DRY"))
sc["notes"].append((xa, y + 78, xb - xa, "DRY (MIX knob)", "c"))
# sidechain key
cx = xs[3][0] + xs[3][1] / 2
sc["boxes"]["sck"] = (cx - 70, 8, 140, 28, "SIDECHAIN IN\nGAIN > HP > LP", 2)
sc["arrows"].append(([(cx, 36), (cx, y)], True, ""))
sc["notes"].append((cx + 80, 26, 170, "key for the detector", "l"))
sc["notes"].append((14, 200, 700, LEGEND, "l"))

# ---- SatXComp
H = 262
xc = {"size": (770, H), "boxes": {}, "arrows": [], "notes": []}
cy = 134
xc["boxes"]["in"] = (10, cy - 15, 38, 30, "IN", 0)
xc["boxes"]["xo"] = (66, cy - 15, 72, 30, "X-OVER", 1)
xc["arrows"].append(([(48, cy), (66, cy)], False, ""))
band_x, band_w = 190, 150
ys = [cy - 78 + i * 52 for i in range(4)]
bus1, bus2 = 164, 360
for i, (nm, yy) in enumerate(zip(["LO", "ML", "MH", "HI"], ys)):
    xc["boxes"][f"b{i}"] = (band_x, yy, band_w, 28, f"{nm}  SAT > COMP", 1)
    xc["arrows"].append(([(138, cy), (bus1, cy), (bus1, yy + 14), (band_x, yy + 14)], False, ""))
    xc["arrows"].append(([(band_x + band_w, yy + 14), (bus2, yy + 14), (bus2, cy), (382, cy)], False, ""))
xc["boxes"]["sum"] = (382, cy - 15, 44, 30, "SUM", 0)
x, prev = 444, 426
for nm, w in [("EQ", 34), ("MIX", 40), ("OUT GAIN", 76), ("LIM", 40), ("OUT", 40)]:
    xc["arrows"].append(([(prev, cy), (x, cy)], False, ""))
    xc["boxes"][f"r{nm}"] = (x, cy - 15, w, 30, nm, 1 if nm == "LIM" else (2 if nm == "EQ" else 0))
    prev = x + w
    x += w + 18
kx = band_x + band_w + 40
xc["boxes"]["sck"] = (kx, 6, 120, 24, "SIDECHAIN IN", 2)
xc["arrows"].append(([(kx + 60, 30), (kx + 60, ys[0] + 6), (band_x + band_w, ys[0] + 6)], True, ""))
xc["notes"].append((kx + 130, 22, 200, "key for the bands' detectors", "l"))
xc["notes"].append((10, H - 8, 740, LEGEND + "  |  each band: SAT, then COMP (down, up or both)", "l"))

# ---- SatLim
sl = {"size": (760, 150), "boxes": {}, "arrows": [], "notes": []}
names = ["IN", "SAT", "LIFT", "CLIP", "LIMITER", "OUT GAIN", "OUT"]
widths = [40, 62, 56, 56, 84, 82, 46]
xe = _row(sl, names, 14, 40, widths, 38, filled=("SAT", "CLIP", "LIMITER"))
sl["notes"].append((100, 100, 300, "x1 / x2 / x4 / x8 oversampled", "l"))
sl["notes"].append((14, 136, 720, "LIFT = CEILING minus THRESHOLD, in dB  |  filled = shapes the sound", "l"))

# ---- SatDiff
H = 205
sd = {"size": (800, H), "boxes": {}, "arrows": [], "notes": []}
cy = 84
x = 12
seq = [("IN GAIN", 70, 0), ("PHASE", 52, 0), ("COLOR FX", 74, 2)]
last = None
for nm, w, st in seq:
    sd["boxes"][nm + "1"] = (x, cy - 15, w, 30, nm, st)
    if last is not None:
        sd["arrows"].append(([(last, cy), (x, cy)], False, ""))
    last = x + w
    x += w + 22
# scene A / B stacked, then MORPH
ax = x
sd["boxes"]["A"] = (ax, cy - 38, 86, 28, "SCENE A", 1)
sd["boxes"]["B"] = (ax, cy + 10, 86, 28, "SCENE B", 1)
sd["arrows"].append(([(last, cy), (ax - 11, cy), (ax - 11, cy - 24), (ax, cy - 24)], False, ""))
sd["arrows"].append(([(ax - 11, cy), (ax - 11, cy + 24), (ax, cy + 24)], False, ""))
mx = ax + 86 + 22
sd["boxes"]["M"] = (mx, cy - 15, 62, 30, "MORPH", 0)
sd["arrows"].append(([(ax + 86, cy - 24), (mx - 11, cy - 24), (mx - 11, cy), (mx, cy)], False, ""))
sd["arrows"].append(([(ax + 86, cy + 24), (mx - 11, cy + 24), (mx - 11, cy)], False, ""))
x = mx + 62 + 22
last = mx + 62
for nm, w, st in [("COLOR FX", 74, 2), ("OUT HP", 62, 2), ("OUT GAIN", 78, 0), ("LIMIT", 52, 2), ("OUT", 40, 0)]:
    sd["boxes"][nm + "2"] = (x, cy - 15, w, 30, nm, st)
    sd["arrows"].append(([(last, cy), (x, cy)], False, ""))
    last = x + w
    x += w + 22
sd["notes"].append((ax - 6, cy + 54, 104, "A | B tab edits one;", "l"))
sd["notes"].append((ax - 6, cy + 66, 140, "MORPH decides what you hear", "l"))
sd["notes"].append((12, cy + 54, 190, "COLOR FX: before or after the", "l"))
sd["notes"].append((12, cy + 66, 190, "saturators (PRE-SAT / POST-SAT)", "l"))
sd["notes"].append((12, H - 12, 760, "filled = shapes the sound  |  dashed = optional, can be switched off  |  SAT MIX blends clean and saturated", "l"))

# ---- SatFilt
H = 200
sf = {"size": (920, H), "boxes": {}, "arrows": [], "notes": []}
cy = 98
sf["boxes"]["in"] = (10, cy - 15, 40, 30, "IN", 0)
sf["boxes"]["peq"] = (68, cy - 15, 66, 30, "PRE EQ", 2)
sf["arrows"].append(([(50, cy), (68, cy)], False, ""))
# the two scenes, one row each: PHASE > COLOR (pre) > FILTER + SAT > COLOR (post)
sx, ra, rb = 172, cy - 44, cy + 16
seq = [("PHASE", 54, 0), ("COLOR\nPRE", 58, 2), ("FILTER + SAT", 120, 1), ("COLOR\nPOST", 58, 2)]
for tag, ry in [("A", ra), ("B", rb)]:
    x, last = sx, None
    for nm, w, st in seq:
        sf["boxes"][tag + nm] = (x, ry, w, 28, nm, st)
        if last is not None:
            sf["arrows"].append(([(last, ry + 14), (x, ry + 14)], False, ""))
        last = x + w
        x += w + 12
    sf["notes"].append((sx - 16, ry + (9 if tag == "A" else 27), 10, "SCENE " + tag, "r"))
    send = last
xs1 = 150
sf["arrows"].append(([(134, cy), (xs1, cy), (xs1, ra + 14), (sx, ra + 14)], False, ""))
sf["arrows"].append(([(xs1, cy), (xs1, rb + 14), (sx, rb + 14)], False, ""))
xm = send + 20
sf["boxes"]["route"] = (xm, cy - 15, 60, 30, "ROUTE", 0)
sf["arrows"].append(([(send, ra + 14), (xm - 10, ra + 14), (xm - 10, cy), (xm, cy)], False, ""))
sf["arrows"].append(([(send, rb + 14), (xm - 10, rb + 14), (xm - 10, cy), (xm, cy)], False, ""))
x, last = xm + 60 + 14, xm + 60
for nm, w, st in [("POST EQ", 64, 2), ("MIX", 40, 0), ("OUT GAIN", 72, 0), ("LIMIT", 50, 2), ("OUT", 36, 0)]:
    sf["boxes"]["t" + nm] = (x, cy - 15, w, 30, nm, st)
    sf["arrows"].append(([(last, cy), (x, cy)], False, ""))
    last = x + w
    x += w + 14
# modulators: four per scene, each with its own source
mx = sx + 54 + 12 + 58 + 12 - 10
sf["boxes"]["mod"] = (mx, 8, 140, 26, "MOD A-D (x2)", 2)
sf["arrows"].append(([(mx + 70, 34), (mx + 70, ra)], True, ""))
sf["notes"].append((mx + 150, 18, 300, "LFO / MIDI / SC INT / SC EXT", "l"))
sf["notes"].append((mx + 150, 30, 300, "-&gt; 9 targets in filter, sat, color", "l"))
sf["notes"].append((xm - 4, rb + 44, 300, "SINGLE | SERIES A&gt;B, A&lt;B | PARALLEL", "l"))
sf["notes"].append((10, H - 8, 900, "filled = shapes the sound  |  dashed = optional, can be switched off  |  EQ shared, everything in a row is per scene", "l"))

FLOWS = {"satcomp": sc, "satxcomp": xc, "satlim": sl, "satdiff": sd, "satfilt": sf}

# =================================================================================================== exploded heroes
# Targets are SCREENSHOT pixels (what an image editor shows on docs/screenshots/v054/*.png). The drop shadow around the window is
# cropped away. Labels: top(...) sits above the window (its line drops down), left(...) / right(...) sit in the side margins.
import pathlib
from PIL import Image

# the screenshots of the release the manuals describe (docs/screenshots/<release>/<plugin>.png)
SHOTS = pathlib.Path(__file__).resolve().parents[2] / "screenshots" / "v054"
_SHOTS = SHOTS
FS = 6.9  # label font, pt (figures.py)


_BUILD = pathlib.Path(__file__).resolve().parent.parent / ".build"  # docs/manual/.build (git-ignored)


def _x2(rel):
    """A 1x screenshot (path relative to docs/screenshots) upscaled 2x into .build, so its canvas numbers match the retina
    v054 heroes (line widths, dots and label sizes are in canvas px). Returns the absolute path."""
    src = SHOTS.parent / rel
    _BUILD.mkdir(exist_ok=True)
    out = _BUILD / ("x2-" + src.name)
    im = Image.open(src)
    im.resize((im.width * 2, im.height * 2), Image.LANCZOS).save(out)
    return str(out)


class _H:
    def __init__(self, image, ml, mr, mt, mb):
        im = Image.open(_SHOTS / image)
        bb = im.split()[-1].point(lambda v: 255 if v > 100 else 0).getbbox()
        self.image, self.ox, self.oy = image, bb[0], bb[1]
        self.iw, self.ih = bb[2] - bb[0], bb[3] - bb[1]
        self.ml, self.mr, self.mt, self.mb = ml, mr, mt, mb
        self.cw, self.ch = self.iw + ml + mr, self.ih + mt + mb
        self.lh = self.cw * 0.01367 * 1.28 * FS / 6.9
        self.gapr = 24  # gap between the window and the right-hand labels (more where dog-leg lines run in it)
        self.leaders, self.brackets, self.notes = [], [], []

    def T(self, x, y):
        return (x - self.ox + self.ml, y - self.oy + self.mt)

    def top(self, text, lx, row, target, width=360):
        n = text.count("\n") + 1
        tx, ty = self.T(*target)
        ax = self.T(lx, 0)[0]
        ay = 8 + row * (self.lh * 2.3)
        sy = ay + n * self.lh + 4
        pts = [(ax, sy), (ax, sy + 16), (tx, sy + 16), (tx, ty)] if abs(ax - tx) > 2 else [(ax, sy), (tx, ty)]
        self.leaders.append((text, (ax - width / 2, ay, width, "c"), pts))

    def side(self, left, text, ly, target, width, elbow=None, xe=None):
        """ly: screenshot y of the label's first line centre"""
        tx, ty = self.T(*target)
        n = text.count("\n") + 1
        sy = self.T(0, ly)[1]
        top = sy - self.lh * 0.5
        # the label's first line sits on the line that leaves it
        if left:
            box = (self.ml - 24 - width, top, width, "r")
            x0 = self.ml - 18
        else:
            box = (self.ml + self.iw + self.gapr, top, width, "l")
            x0 = self.ml + self.iw + self.gapr - 6
        ey = self.T(0, elbow)[1] if elbow is not None else None
        if xe is not None:
            # dog-leg: out of the label, along the margin at x = xe px from the window, then in to the target
            ex = (self.ml - xe) if left else (self.ml + self.iw + xe)
            pts = [(x0, sy), (ex, sy), (ex, ty), (tx, ty)]
        elif ey is not None:
            pts = [(x0, sy), (x0 + (10 if left else -10), sy), (x0 + (10 if left else -10), ey), (tx, ey)]
        elif abs(ty - sy) <= 2:
            pts = [(x0, sy), (tx, ty)]
        else:
            pts = [(x0, sy), (tx, sy), (tx, ty)]
        self.leaders.append((text, box, pts))

    def left(self, text, ly, target, width, elbow=None, xe=None):
        self.side(True, text, ly, target, width, elbow, xe)

    def right(self, text, ly, target, width, elbow=None, xe=None):
        self.side(False, text, ly, target, width, elbow, xe)

    def bracket(self, text, x0, x1, y, width=None):
        a, b = self.T(x0, y), self.T(x1, y)
        self.brackets.append((text, a[0], b[0], a[1], width or (b[0] - a[0])))

    def note(self, text, x, y, width):
        px, py = self.T(x, y)
        self.notes.append((text, px, py, width))

    def spec(self):
        return {"image": self.image, "crop": (self.ox, self.oy, self.ox + self.iw, self.oy + self.ih), "at": (self.ml, self.mt),
                "canvas": (self.cw, self.ch), "leaders": self.leaders, "brackets": self.brackets, "notes": self.notes}


# ---- SatComp (v054: 1492 x 1038; window x 46-1446, y 32-978)
h = _H("satcomp.png", 250, 330, 200, 300)
h.left("waveshaper\nselector", 243, (72, 243), 200)
h.top("oversample", 575, 0, (575, 224), 220)
h.top("? = help mode:\npoint at any control", 940, 0, (950, 162), 300)
h.top("enter custom shaper\ndraw mode", 300, 1, (373, 286), 400)
h.top("toggle sidechain input\nfrom channel 3/4", 780, 1, (830, 224), 460)
h.top("eq page", 1100, 1, (1013, 224), 160)
h.right("viewport mode:\nscope / transient", 300, (1068, 270), 300, elbow=270)
h.right("drag the curve:\nabove threshold = ratio\nbelow it = threshold", 412, (806, 412), 330)
h.right("drag CEIL / FLOOR\nto rescale the plot", 560, (845, 612), 330, elbow=612)
h.left("shaper hp/lp\npre filter", 785, (72, 785), 250)
h.left("tone is another\nlow-pass filter", 880, (318, 838), 250, elbow=838)
h.bracket("waveshaper module", 72, 396, 1000)
h.bracket("compressor module", 427, 1090, 1000)
h.bracket("output module", 1122, 1420, 1000)
h.note("k.shape = knee shape\nff>fb = feedforward / feedback\ngr dist = gain reduction distortion", 427, 1070, 800)
_sc = h.spec()

# ---- SatXComp (v054: 1752 x 1198; window x 46-1706, y 32-1138)
h = _H("satxcomp.png", 250, 290, 200, 260)
h.left("multiband tabs", 651, (72, 651), 220)
h.top("? = help mode:\npoint at any control", 780, 0, (900, 160), 300)
h.top("eq page", 1330, 0, (1310, 160), 160)
h.top("toggle sidechain input\nfrom channel 3/4", 1120, 1, (1145, 160), 460)
h.right("xov = crossover range\n24 dB = slope selector", 431, (1680, 431), 280)
h.right("oversample", 596, (1680, 596), 280)
h.right("l.ahead = lookahead", 651, (1680, 651), 280)
h.right("compression mode:\ndown, up, down/up", 740, (1063, 683), 280, elbow=683)
h.bracket("waveshaper module", 72, 585, 1160)
h.bracket("compressor module", 606, 1355, 1160)
h.bracket("output module", 1380, 1680, 1160)
h.note("3 compression modes\ndown: normal compression\nup: upward compression\ndown/up: both, OTT style", 606, 1230, 560)
_xc = h.spec()

# ---- SatLim (v054: 942 x 1458; window x 46-896, y 32-1398)
h = _H("satlim.png", 290, 330, 30, 150)
h.right("? = help mode", 237, (871, 237), 300)
h.right("oversample", 600, (871, 627), 300, elbow=627)
h.right("shaper meter and\nclip meter", 690, (500, 655), 300, elbow=655)
h.right("l.ahead = lookahead", 811, (871, 811), 300)
h.right("CLIP | LIMIT: switch\nthe clipper and limiter", 868, (871, 868), 300)
h.right("clip curve, with KNEE", 968, (871, 968), 300)
h.right("release: drag, or AUTO", 1180, (871, 1180), 300)
h.left("waveform scope:\ndrag it for the\nwindow and ceiling", 420, (72, 420), 260)
h.left("scope settings: source,\nwave, window, ceiling", 566, (72, 566), 260)
h.bracket("waveshaper\nmodule", 72, 396, 1420)
h.bracket("limiter / clipper\noutput module", 410, 871, 1420)
_sl = h.spec()

# ---- SatDiff (v054: 882 x 1644; window x 46-836, y 32-1584)
h = _H("satdiff.png", 360, 480, 110, 80)
h.gapr = 64
h.left("LMB: cycle color theme\ndouble-LMB: dark / light\nRMB: theme dropdown", 178, (80, 178), 330)
h.top("LMB plugin title:\nabout page", 218, 0, (218, 160), 300)
h.top("? = help mode", 614, 0, (614, 222), 220)
h.left("scene A / B toggle:\nwaveshaper config tab", 294, (72, 294), 330)
h.left("enter custom shaper\ndraw mode", 470, (608, 410), 330)
h.left("waveshaper module\nparameters", 1010, (72, 1010), 330)
h.left("bias tile: no tiling,\nmirror tile, repeat tile", 1138, (72, 1138), 330)
h.left("color effects module:\ndiffusor, phaser, flanger,\nringmod, frequency shifter", 1240, (72, 1195), 330)
h.left("output module: hpf mid/side\nfor cleaning up low end\nor a mono sub", 1480, (545, 1449), 330, elbow=1449)
h.right("A/B morph module\nLMB cycles the mode, RMB lists it\nXFADE: blends the 2 scenes\nMORPH: a detector drives the blend\n(A on silence, B on loud peaks)", 428, (810, 428), 400)
h.right("depth: interpolation\nintensity", 600, (810, 522), 400, xe=44)
h.right("speed: attack / release\nof the detector", 680, (810, 615), 400, xe=30)
h.right("vertical meter: LMB cycles\nthe timing windows,\nRMB the spectrum", 810, (810, 810), 400)
h.right("I>O: output level\nagainst the input", 1290, (810, 1292), 400)
_sd = h.spec()

# ---- SatEQ (v054: 2068 x 1008; window x 46-2022, y 32-948)
h = _H("sateq.png", 330, 400, 250, 260)
h.top("A / B scenes", 124, 0, (124, 217), 220)
h.top("analyzer: OFF | SPEC\nspeed: RMS SLOW MED FAST", 869, 0, (869, 217), 440)
h.top("SUM / SIDE sets\n(right-click: MID / SIDE)", 1700, 0, (1558, 217), 380)
h.top("oversample", 1130, 1, (1301, 217), 220)
h.top("? = help mode", 1490, 1, (1391, 160), 220)
h.left("band inspector:\nfilter of the\nselected band", 300, (72, 300), 280)
h.left("hamburger icon:\nopens the full DYNAMIC\nor SATURATE page", 470, (316, 440), 280, elbow=440)
h.left("band saturator:\nshape, drive, OD", 860, (72, 860), 280)
h.right("B.SOLO: the selected\nband alone", 236, (1996, 236), 360)
h.right("PIVOT / TILT: tilts\nthe whole set", 470, (1996, 470), 360)
h.right("GAIN MATCH: from the\nEQ curve, never pumps", 718, (1996, 718), 360)
h.bracket("inspector", 72, 340, 970)
h.bracket("band row", 362, 1686, 970)
h.bracket("output", 1706, 1996, 970)
h.note("band row: number = on / off, label = select, glyphs = filter kind\nviewport: drag a node for frequency and gain, the brackets for Q,\ndouble-click to reset; press the curve to add the next band", 362, 1040, 1300)
_se = h.spec()

# ---- SatFilt (v054: 1142 x 1570; window x 46-1096, y 32-1510)
h = _H("satfilt.png", 380, 420, 170, 120)
h.top("filter family", 560, 0, (620, 212), 300)
h.top("? = help mode", 1000, 0, (1050, 157), 220)
h.top("LMB plugin title:\nabout page", 218, 1, (218, 160), 300)
h.top("pre / post EQ:\nlabel = view, square = on", 840, 1, (840, 212), 380)
h.left("LMB: cycle color theme\ndouble-LMB: dark / light\nRMB: theme dropdown", 150, (80, 178), 330)
h.left("scene A / B: what\nthe tabs below edit", 275, (72, 235), 330)
h.left("drag F: cutoff + res\nside brackets: slope\ntop bracket: gain", 450, (72, 450), 330)
h.left("filter rows: their\ncontrols follow the family", 780, (72, 780), 330)
h.left("tabs: label = view,\nsquare = on / off", 997, (72, 997), 330)
h.left("transfer view; the\npencil draws a curve", 1250, (72, 1250), 330)
h.right("oversampling\n(* = raised by the family)", 358, (1070, 358), 400)
h.right("routing: SINGLE,\nSERIES, PARALLEL", 455, (1070, 455), 400)
h.right("filter wet per scene", 565, (1070, 565), 400)
h.right("LIMIT: safety limiter", 752, (1070, 752), 400)
h.right("IN / OUT meters", 1060, (1070, 1060), 400)
h.bracket("saturate / modulate / color, per scene", 72, 895, 1530)
h.bracket("output", 916, 1070, 1530)
_sf = h.spec()

# ---- SatGate (v060 1x screen, upscaled: 1592 x 1168; window x 46-1546, y 32-1108)
h = _H(_x2("v060/satgate-screen.png"), 330, 380, 240, 260)
h.top("SOURCE: DRY / EXT /\nMIDI / ARP", 380, 0, (380, 218), 300)
h.top("? = help mode", 1145, 0, (1145, 158), 240)
h.top("LMB plugin title:\nabout page", 215, 1, (215, 160), 300)
h.top("oversampling", 550, 1, (550, 158), 240)
h.top("MIDI MAP page", 1240, 1, (1240, 218), 260)
h.left("LMB: cycle color theme\ndouble-LMB: dark / light\nRMB: theme dropdown", 178, (74, 178), 300)
h.left("drag the I / K meters:\nTHRESHOLD\nRMB: meter range", 480, (72, 480), 300)
h.left("key filter view:\ndrag a dot for HPF / LPF\ndouble-click resets it", 860, (258, 930), 300, xe=40)
h.left("sat row: shape, DRIVE,\nPRE-GTE / POST-GTE,\nMODE and DEPTH", 1045, (448, 1045), 300, xe=40)
h.right("I>O: output level\nagainst the input", 236, (1520, 236), 330)
h.right("drag the scope up / down:\nTHRESHOLD (dashed THR)", 380, (1290, 610), 330, xe=40)
h.right("drag the O meter:\nOUT GAIN", 520, (1520, 520), 330)
h.right("MUTE: audio off,\nMIDI out keeps going", 726, (1520, 726), 330)
h.right("MIDI out: AUDIO /\nMIDI / BOTH", 850, (1520, 800), 330, elbow=800)
h.right("COMP: one-knob\ncompressor, SPEED", 1045, (1324, 1045), 330, xe=40)
h.bracket("input and key", 72, 416, 1130)
h.bracket("gate / envelope, then the sat row", 446, 1326, 1130)
h.bracket("output", 1352, 1522, 1130)
h.note("GATE | ENVELOPE swaps the scope for the envelope editor; VOL>GATE and VOL>SAT follow how hard each hit is", 72, 1215, 1450)
_sg = h.spec()

# ---- SatVerb (v060 1x screen, upscaled: 2278 x 1308; window x 46-2232, y 32-1248)
h = _H(_x2("v060/satverb-screen.png"), 340, 400, 370, 300)
h.top("slot number: drag onto\nanother column to swap", 95, 0, (95, 238), 340)
h.top("group tag: on / off,\nshift-click = solo", 790, 0, (790, 238), 300)
h.top("member: click = list,\narrows = next in its group", 1636, 0, (1636, 238), 380)
h.top("oversampling", 578, 1, (578, 158), 240)
h.top("ROUTING chips: click =\non / off, drag = order", 1420, 1, (1600, 158), 330)
h.top("I / O meters:\ndrag = IN / OUT GAIN", 2050, 1, (1872, 340), 300)
h.top("? = help mode", 1205, 2, (1205, 158), 240)
h.right("CLEAR: wipes every tail", 150, (2090, 150), 360)
h.left("LMB: cycle color theme\ndouble-LMB: dark / light\nRMB: theme dropdown", 178, (74, 178), 310)
h.left("member display", 420, (74, 420), 310)
h.left("band graph: FREQ across,\nBW up / down", 755, (74, 755), 310)
h.left("MOD row: MODE, DEPTH,\nMOD / RATE; MIX / OUT", 1005, (74, 1005), 310)
h.left("SAT strip: shape, STAGE,\nDRIVE; = opens the big view", 1150, (74, 1150), 310)
h.right("GATE: square = on / off,\nlabel = the gate page", 256, (2205, 256), 360)
h.right("goniometer (click: spectrum)\nand I>O", 430, (2205, 430), 360)
h.right("FREEZE; the menu icon\nopens its settings", 600, (2205, 600), 360)
h.right("FILTER: on MIX / WET / SIDE", 730, (2205, 730), 360)
h.right("COMP: one knob on the wet", 1022, (2205, 1022), 360)
h.bracket("slot 1", 72, 632, 1270)
h.bracket("slot 2", 666, 1226, 1270)
h.bracket("slot 3", 1262, 1822, 1270)
h.bracket("meters", 1846, 1952, 1270, 200)
h.bracket("output", 1976, 2206, 1270)
h.note("each slot: display and module meter (drag = OUT), the member's controls, the MOD row, MIX / OUT and the SAT strip\n(VAPORIZE: the grain MOD in its place); the GATE page covers the three slots", 72, 1355, 2100)
_sv = h.spec()

HEROES = {"satcomp": _sc, "satxcomp": _xc, "satlim": _sl, "satdiff": _sd, "sateq": _se, "satfilt": _sf, "satgate": _sg, "satverb": _sv}
