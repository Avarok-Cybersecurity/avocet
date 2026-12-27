#!/usr/bin/env python3
"""A deterministic screen-share clip for the benchmark (bench/ci/clips.json "generator"): a desktop
with an editor window whose text scrolls and then gets typed into, a dialog that moves across it,
and a pointer that keeps moving; mostly static, sharp edges, flat colour, repeated glyphs.

  bench/ci/gen_screen.py <out.y4m> <frames>

Integer arithmetic only, no randomness from the system: the same bytes on every machine, so the
manifest's SHA-256 pins it like a downloaded cut. 1280x720, 30 fps, 4:2:0.
"""

import sys

W, H, FPS = 1280, 720, 30
GW, GH = 7, 12  # glyph cell
DESK = (62, 138, 112)  # Y, U, V
WHITE, INK, TITLE, DIALOG, BUTTON = (235, 128, 128), (24, 128, 128), (82, 168, 102), (200, 120, 132), (110, 170, 96)
EDITOR = (40, 40, 760, 600)  # x, y, w, h (even, so chroma edges sit on whole samples)
TEXT_H = 2400


class Lcg:
    def __init__(self, seed):
        self.s = seed

    def next(self, n):
        self.s = (self.s * 1103515245 + 12345) & 0x7FFFFFFF
        return (self.s >> 8) % n


def glyphs():
    """96 glyph masks (5x9 inside a 7x12 cell), fixed patterns that read as text."""
    r, out = Lcg(7), []
    for _ in range(96):
        rows = [[1 if r.next(100) < 42 else 0 for _ in range(5)] for _ in range(9)]
        rows[r.next(9)][r.next(5)] = 1
        out.append(rows)
    return out


def text_canvas(font):
    """The editor's document, luma only (ink on white), TEXT_H rows tall."""
    w = EDITOR[2] - 16
    buf = bytearray([WHITE[0]]) * (w * TEXT_H)
    r = Lcg(11)
    for line in range(TEXT_H // GH):
        x, blank = 4 + GW * 2 * r.next(4), r.next(10) == 0
        if blank:
            continue
        while x < w - 6 * GW:
            word = 2 + r.next(9)
            for _ in range(word):
                g = font[r.next(96)]
                for gy, row in enumerate(g):
                    base = (line * GH + 1 + gy) * w + x
                    for gx, on in enumerate(row):
                        if on:
                            buf[base + gx] = INK[0]
                x += GW
            x += GW
            if r.next(7) == 0:
                break
    return buf, w


def rect(planes, x, y, w, h, colour):
    yp, up, vp = planes
    for row in range(max(0, y), min(H, y + h)):
        x0, x1 = max(0, x), min(W, x + w)
        if x1 > x0:
            yp[row * W + x0:row * W + x1] = bytes([colour[0]]) * (x1 - x0)
    cw = W // 2
    for row in range(max(0, y // 2), min(H // 2, (y + h) // 2)):
        x0, x1 = max(0, x // 2), min(cw, (x + w) // 2)
        if x1 > x0:
            up[row * cw + x0:row * cw + x1] = bytes([colour[1]]) * (x1 - x0)
            vp[row * cw + x0:row * cw + x1] = bytes([colour[2]]) * (x1 - x0)


def window(planes, x, y, w, h, title_colour):
    rect(planes, x - 2, y - 2, w + 4, h + 4, INK)
    rect(planes, x, y, w, 24, title_colour)
    rect(planes, x, y + 24, w, h - 24, WHITE)


POINTER = ["X", "XX", "XWX", "XWWX", "XWWWX", "XWWWWX", "XWWWWWX", "XWWWWWWX", "XWWWWWWWX", "XWWWWWXXXX",
           "XWWXWWX", "XWX XWWX", "XX  XWWX", "X    XWWX", "     XWWX", "      XX"]


def pointer(yp, px, py):
    for dy, row in enumerate(POINTER):
        for dx, ch in enumerate(row):
            x, y = px + dx, py + dy
            if ch != " " and 0 <= x < W and 0 <= y < H:
                yp[y * W + x] = 16 if ch == "X" else 240


def frames(n):
    font = glyphs()
    doc, dw = text_canvas(font)
    desk = [bytearray([DESK[0]]) * (W * H), bytearray([DESK[1]]) * (W * H // 4), bytearray([DESK[2]]) * (W * H // 4)]
    for i in range(6):
        rect(desk, 1180, 40 + 90 * i, 56, 56, (90 + 20 * i, 100 + 12 * i, 150 - 9 * i))
    rect(desk, 0, H - 36, W, 36, (40, 136, 120))
    ex, ey, ew, eh = EDITOR
    window(desk, ex, ey, ew, eh, TITLE)
    typed, r = [], Lcg(23)
    for f in range(n):
        planes = [bytearray(p) for p in desk]
        yp = planes[0]
        scroll = 3 * min(f, 60)
        top = ey + 24 + 4
        for row in range(eh - 24 - 8 - GH * 2):
            src = (scroll + row) * dw
            yp[(top + row) * W + ex + 8:(top + row) * W + ex + 8 + dw] = doc[src:src + dw]
        if f >= 60 and f % 2 == 0:
            typed.append(font[r.next(96)] if r.next(6) else None)
        cy = ey + eh - GH * 2
        for k, g in enumerate(typed):
            for gy, grow in enumerate(g or []):
                for gx, on in enumerate(grow):
                    if on:
                        yp[(cy + 1 + gy) * W + ex + 12 + k * GW + gx] = INK[0]
        if 30 <= f < 110:
            t = f - 30
            dx, dy = 860 - 6 * t, 120 + 4 * t
            window(planes, dx, dy, 300, 160, DIALOG)
            rect(planes, dx + 190, dy + 120, 90, 28, BUTTON)
        pointer(yp, 300 + (f * 7) % 600, 200 + (f * 13) % 300)
        yield planes


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    with open(sys.argv[1], "wb") as out:
        out.write(f"YUV4MPEG2 W{W} H{H} F{FPS}:1 Ip A1:1 C420jpeg\n".encode())
        for planes in frames(int(sys.argv[2])):
            out.write(b"FRAME\n")
            for p in planes:
                out.write(p)


if __name__ == "__main__":
    main()
