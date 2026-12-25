#!/usr/bin/env python3
"""Makes macos.icns, windows.ico and x11.png of icon.svg, all beside this file; run it after a change of the picture.

Needs librsvg, cairo and their Python bindings (Ubuntu: python3-gi-cairo, gir1.2-rsvg-2.0).
"""
import io
import struct
from pathlib import Path

import cairo
import gi

gi.require_version("Rsvg", "2.0")
from gi.repository import Rsvg  # noqa: E402

HERE = Path(__file__).parent
PICTURE = Rsvg.Handle.new_from_file(str(HERE / "icon.svg"))
# The empty edge of the picture, as a share of its side: macOS wants it, elsewhere it only makes the icon small.
EDGE = 100 / 1024
# The type of a PNG picture in an .icns file and its side in pixels: 16 and 32 points for a Retina screen only, 128, 256
# and 512 points for both kinds of screen.
MACOS = {"ic11": 32, "ic12": 64, "ic07": 128, "ic13": 256, "ic08": 256, "ic14": 512, "ic09": 512, "ic10": 1024}
WINDOWS = [16, 20, 24, 32, 40, 48, 64, 256]


def draw(side, edge=EDGE):
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, side, side)
    whole = Rsvg.Rectangle()
    whole.width = whole.height = side / (1 - 2 * edge)
    whole.x = whole.y = -edge * whole.width
    PICTURE.render_document(cairo.Context(surface), whole)
    return surface


def png(side, edge=EDGE):
    data = io.BytesIO()
    draw(side, edge).write_to_png(data)
    return data.getvalue()


def bitmap(side):
    """The form of an icon's small pictures that every Windows program reads: rows from the bottom, an empty mask."""
    surface = draw(side)
    surface.flush()
    data, stride = bytes(surface.get_data()), surface.get_stride()
    rows = bytearray(struct.pack("<IiiHHIIiiII", 40, side, 2 * side, 1, 32, 0, 0, 0, 0, 0, 0))
    for y in reversed(range(side)):
        for x in range(side):
            blue, green, red, alpha = data[y * stride + 4 * x:][:4]  # cairo keeps the colours multiplied by the alpha
            rows += bytes([min(255, round(c * 255 / alpha)) if alpha else 0 for c in (blue, green, red)] + [alpha])
    return bytes(rows) + bytes((side + 31) // 32 * 4 * side)


def icns():
    pictures = ((kind, png(side, edge=0)) for kind, side in MACOS.items())
    body = b"".join(kind.encode() + struct.pack(">I", len(data) + 8) + data for kind, data in pictures)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def ico():
    pictures = [(side, bitmap(side) if side < 256 else png(side)) for side in WINDOWS]
    at = 6 + 16 * len(pictures)
    head = struct.pack("<HHH", 0, 1, len(pictures))
    for side, data in pictures:
        head += struct.pack("<BBBBHHII", side % 256, side % 256, 0, 0, 1, 32, len(data), at)
        at += len(data)
    return head + b"".join(data for _, data in pictures)


(HERE / "macos.icns").write_bytes(icns())
(HERE / "windows.ico").write_bytes(ico())
(HERE / "x11.png").write_bytes(png(128))
