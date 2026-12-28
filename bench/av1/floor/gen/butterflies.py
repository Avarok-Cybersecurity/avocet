#!/usr/bin/env python3
"""Writes src/generated/*.rs (then run cargo fmt): the 1-D transforms as straight-line code, from the specification's steps.

The inverse DCT is section 7.13.2.3, the inverse ADST8 and ADST16 are 7.13.2.7 and 7.13.2.8, with
every loop unrolled and every permutation a renaming. The forward transforms are the same flow
graphs transposed: steps in reverse order, each rotation by the opposite angle,
and up to 16 points the rotations round to within 1 only (32 points would add up to more).
tests/transform.rs checks the result against the specification's steps written as loops.
"""

import math, os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "generated")


def cos128(angle):
    # 7.13.2.1's note: the table is 4096 * cos(angle * pi / 128), rounded.
    return round(4096 * math.cos(angle * math.pi / 128))


def sin128(angle):
    return cos128(angle - 64)


def brev(bits, x):
    return int(format(x, f"0{bits}b")[::-1], 2) if bits else 0


def dct(n):
    """Steps of 7.13.2.3 up to n = 5: (B, a, b, angle, flip) or (H, a, b)."""
    s, B, H = [], lambda *v: s.append(("B", *v)), lambda a, b, f: s.append(("H", b, a) if f else ("H", a, b))
    if n >= 5: [B(16 + i, 31 - i, 6 + (brev(3, 7 - i) << 3), 0) for i in range(8)]
    if n >= 4: [B(8 + i, 15 - i, 12 + (brev(2, 3 - i) << 4), 0) for i in range(4)]
    if n >= 5: [H(16 + 2 * i, 17 + 2 * i, i & 1) for i in range(8)]
    if n >= 3: [B(4 + i, 7 - i, 56 - 32 * i, 0) for i in range(2)]
    if n >= 4: [H(8 + 2 * i, 9 + 2 * i, i & 1) for i in range(4)]
    if n >= 5: [B(30 - 4 * i - j, 17 + 4 * i + j, 24 + (j << 6) + ((1 - i) << 5), 1) for i in range(2) for j in range(2)]
    [B(2 * i, 2 * i + 1, 32 + 16 * i, 1 - i) for i in range(2)]
    if n >= 3: [H(4 + 2 * i, 5 + 2 * i, i) for i in range(2)]
    if n >= 4: [B(14 - i, 9 + i, 48 + 64 * i, 1) for i in range(2)]
    if n >= 5: [H(16 + 4 * i + j, 19 + 4 * i - j, i & 1) for i in range(4) for j in range(2)]
    [H(i, 3 - i, 0) for i in range(2)]
    if n >= 3: B(6, 5, 32, 1)
    if n >= 4: [H(8 + 4 * i + j, 11 + 4 * i - j, i) for i in range(2) for j in range(2)]
    if n >= 5: [B(29 - i, 18 + i, 48 + (i >> 1) * 64, 1) for i in range(4)]
    if n >= 3: [H(i, 7 - i, 0) for i in range(4)]
    if n >= 4: [B(13 - i, 10 + i, 32, 1) for i in range(2)]
    if n >= 5: [H(16 + i * 8 + j, 23 + i * 8 - j, i) for i in range(2) for j in range(4)]
    if n >= 4: [H(i, 15 - i, 0) for i in range(8)]
    if n >= 5: [B(27 - i, 20 + i, 32, 1) for i in range(4)]
    if n >= 5: [H(i, 31 - i, 0) for i in range(16)]
    size = 1 << n
    return [brev(n, i) for i in range(size)], s, [(i, 1) for i in range(size)]


def adst(n):
    s, B, H = [], lambda *v: s.append(("B", *v)), lambda a, b: s.append(("H", a, b))
    size = 1 << n
    if n == 3:
        [B(2 * i, 2 * i + 1, 60 - 16 * i, 1) for i in range(4)]
        [H(i, 4 + i) for i in range(4)]
        [B(4 + 3 * i, 5 + i, 48 - 32 * i, 1) for i in range(2)]
        [H(4 * j + i, 2 + 4 * j + i) for i in range(2) for j in range(2)]
        [B(2 + 4 * i, 3 + 4 * i, 32, 1) for i in range(2)]
    else:
        [B(2 * i, 2 * i + 1, 62 - 8 * i, 1) for i in range(8)]
        [H(i, 8 + i) for i in range(8)]
        for i in range(2):
            B(8 + 2 * i, 9 + 2 * i, 56 - 32 * i, 1)
            B(13 + 2 * i, 12 + 2 * i, 8 + 32 * i, 1)
        [H(8 * j + i, 4 + 8 * j + i) for i in range(4) for j in range(2)]
        [B(4 + 8 * j + 3 * i, 5 + 8 * j + i, 48 - 32 * i, 1) for i in range(2) for j in range(2)]
        [H(4 * j + i, 2 + 4 * j + i) for i in range(2) for j in range(4)]
        [B(2 + 4 * i, 3 + 4 * i, 32, 1) for i in range(4)]
    first = [i - 1 if i & 1 else size - i - 1 for i in range(size)]
    last = []
    for i in range(size):
        a, b, c, d = i >> 3 & 1, (i >> 2 ^ i >> 3) & 1, (i >> 1 ^ i >> 2) & 1, (i ^ i >> 1) & 1
        last.append(((d << 3 | c << 2 | b << 1 | a) >> (4 - n), -1 if i & 1 else 1))
    return first, s, last


def emit(name, size, graph, forward):
    first, steps, last = graph
    body, count = [], 0
    t = [None] * size
    if forward:
        for i, (idx, sign) in enumerate(last):
            t[idx] = f"x[{i}]" if sign > 0 else f"x[{i}].neg()"
        steps = steps[::-1]
    else:
        t = [f"x[{k}]" for k in first]
    for op, a, b, *rest in steps:
        if op == "H":
            call = f"half({t[a]}, {t[b]})"
        else:
            angle, flip = rest
            if forward and flip:
                t[a], t[b] = t[b], t[a]
            call = f"{'rot_near' if forward and size < 32 else 'rot'}({t[a]}, {t[b]}, {cos128(angle)}, {-sin128(angle) if forward else sin128(angle)})"
        x, y = f"t{count}", f"t{count + 1}"
        count += 2
        body.append(f"    let ({x}, {y}) = {call};")
        t[a], t[b] = (y, x) if op == "B" and not forward and rest[1] else (x, y)
    if forward:
        out = [None] * size
        for i, k in enumerate(first):
            out[k] = t[i]
    else:
        out = [t[k] if sign > 0 else f"{t[k]}.neg()" for k, sign in last]
    return [f"#[inline(always)]", f"pub fn {name}(x: [V16; {size}]) -> [V16; {size}] {{", *body, f"    [{', '.join(out)}]", "}"]


for direction in ("forward", "inverse"):
    for kind, make, sizes in (("dct", dct, (2, 3, 4, 5)), ("adst", adst, (3, 4))):
        small = [n for n in sizes if n < 5]
        for part in (small, [5] if 5 in sizes else []):
            if not part:
                continue
            lines = ["// Written by gen/butterflies.py from the steps of the AV1 specification, 7.13.2; do not edit.",
                     f"use crate::lanes::{{V16, half, {'rot_near' if direction == 'forward' and part != [5] else 'rot'}}};"]
            for n in part:
                lines += ["", *emit(f"{direction[0]}{kind}{1 << n}", 1 << n, make(n), direction == "forward")]
            with open(os.path.join(OUT, f"{direction}_{kind}{'32' if part == [5] else ''}.rs"), "w") as f:
                f.write("\n".join(lines) + "\n")
