import struct
import zlib

# ---- the shapes the mod's screens are drawn with ----

# Rounded panels, dots and a few icons, made as small pictures when they are
# first asked for, so the mod needs no files of its own.

PANEL, RAISED, HOVER, LINE = "#1d2027", "#2a2e38", "#383d4a", "#3a3f4c"
TEXT, MUTED, ACCENT, INK = "#eef0f4", "#a3abbb", "#8da2ff", "#141621"
FACES = ("#b4486a", "#2f6f8f", "#7a5ab5", "#8a6a2f", "#3f7d57")

_made = python_dict()

# A length given for a screen 720 high.
def px(n):
    return int(round(n * renpy.config.screen_height / 720.0))

def _png(width, height, color, cover):
    color = color.lstrip("#")
    red, green, blue = (int(color[i:i + 2], 16) for i in (0, 2, 4))
    most = int(color[6:8], 16) if len(color) == 8 else 255
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            share = max(0.0, min(1.0, cover(x + 0.5, y + 0.5)))
            rows.extend((red, green, blue, int(most * share + 0.5)))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(rows))) + chunk(b"IEND", b""))

def _image(name, width, height, color, cover):
    if name not in _made:
        _made[name] = renpy.store.im.Data(_png(width, height, color, cover), name + ".png")
    return _made[name]

# How much of the pixel at (x, y) a rounded box covers. `corners` says which of
# top left, top right, bottom right and bottom left are round.
def _inside(x, y, width, height, radius, corners):
    which = (0 if x < width / 2.0 else 1) if y < height / 2.0 else (3 if x < width / 2.0 else 2)
    r = radius if corners[which] == "1" else 0
    qx = abs(x - width / 2.0) - (width / 2.0 - r)
    qy = abs(y - height / 2.0) - (height / 2.0 - r)
    out = (max(qx, 0.0) ** 2 + max(qy, 0.0) ** 2) ** 0.5
    return 0.5 - (out + min(max(qx, qy), 0.0) - r)

# A background with rounded corners that stretches to any size.
def skin(color, radius, corners="1111"):
    r = max(1, px(radius))
    side = 2 * r + 2
    name = "zz_emend_skin_%s_%d_%s" % (color.lstrip("#"), r, corners)
    picture = _image(name, side, side, color, lambda x, y: _inside(x, y, side, side, r, corners))
    return renpy.store.Frame(picture, r, r)

def dot(color, across):
    d = max(2, px(across))
    name = "zz_emend_dot_%s_%d" % (color.lstrip("#"), d)
    return _image(name, d, d, color, lambda x, y: _inside(x, y, d, d, d / 2.0, "1111"))

def _arc(cx, cy, r, start, end, steps=10):
    import math
    points = []
    for i in range(steps + 1):
        a = math.radians(start + (end - start) * i / float(steps))
        points.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return points

# Line drawings on a 24 by 24 grid.
def _strokes(name):
    if name == "eye":
        return [[(2, 12), (6, 7.2), (12, 5.6), (18, 7.2), (22, 12), (18, 16.8), (12, 18.4), (6, 16.8), (2, 12)],
                _arc(12, 12, 3, 0, 360)]
    if name == "book":
        return [[(5, 4), (19, 4), (19, 20), (6.5, 20), (5, 18.5), (5, 4)], [(5, 18.5), (6.5, 16.5), (19, 16.5)]]
    body = [(5.5, 11), (18.5, 11), (18.5, 20), (5.5, 20), (5.5, 11)]
    if name == "lock":
        return [body, [(8, 11), (8, 8)] + _arc(12, 8, 4, 180, 360) + [(16, 11)]]
    if name == "unlock":
        return [body, [(8, 11), (8, 8)] + _arc(12, 8, 4, 180, 335)]
    return []

def icon(name, across, color):
    s = max(8, px(across))
    lines = [(a, b) for path in _strokes(name) for a, b in zip(path, path[1:])]
    scale = s / 24.0
    half = max(0.7, 1.1 * scale)

    def cover(x, y):
        nearest = 1e9
        for (ax, ay), (bx, by) in lines:
            ax, ay, bx, by = ax * scale, ay * scale, bx * scale, by * scale
            dx, dy = bx - ax, by - ay
            long = dx * dx + dy * dy
            t = max(0.0, min(1.0, ((x - ax) * dx + (y - ay) * dy) / long)) if long else 0.0
            nearest = min(nearest, ((x - ax - t * dx) ** 2 + (y - ay - t * dy) ** 2) ** 0.5)
        return half + 0.5 - nearest

    return _image("zz_emend_icon_%s_%s_%d" % (name, color.lstrip("#"), s), s, s, color, cover)
