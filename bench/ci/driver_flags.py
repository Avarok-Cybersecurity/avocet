#!/usr/bin/env python3
"""The bench driver's options against its preset rows: what each option does, and that adding
options changed nothing else.

  bench/ci/driver_flags.py <base driver> <driver> [<declared presets>]

On a generated clip (moving texture, a flat area, a cut and a scroll; integer arithmetic, no files):
1. Without options, <driver> writes the same stream as <base driver> (the merge base's build)
   for every preset at one thread, except the presets the change declares it changes
   (bench/ci/declared-changes.sh, stream-changes/README.md), which must write a different one.
2. An option set to the row's own value writes the row's stream (NOOP).
3. An option set to another value writes a different stream (EFFECTIVE).
Any failure exits 1.
"""

import filecmp, os, subprocess, sys, tempfile

W, H, N, FPS = 352, 288, 40, 30
NOOP = [("ultrafast", "--cabac"), ("superfast", "--cabac"), ("ultrafast", "--no-8x8dct"),
        ("superfast", "--8x8dct"), ("ultrafast", "--no-deblock"), ("superfast", "--deblock", "0:0"),
        ("ultrafast", "--ref", "1"), ("ultrafast", "--me", "dia"), ("ultrafast", "--scenecut", "0"),
        ("superfast", "--scenecut", "40"), ("ultrafast", "--fast-pskip"), ("superfast", "--aq-strength", "1.0"),
        ("ultrafast", "--subpel-ring", "cross"), ("superfast", "--subpel-ring", "cross"),
        ("superfast", "--subpel-metric", "satd"), ("ultrafast", "--decision-metric", "sad"),
        ("ultrafast", "--intra-nxn-inter", "0"), ("ultrafast", "--weightp", "1")]
EFFECTIVE = [("ultrafast", "--no-cabac"), ("superfast", "--no-cabac"), ("ultrafast", "--8x8dct"),
             ("superfast", "--no-8x8dct"), ("ultrafast", "--deblock", "0:0"), ("superfast", "--deblock", "2:2"),
             ("ultrafast", "--ref", "2"), ("ultrafast", "--me", "hex"), ("ultrafast", "--scenecut", "40"),
             ("ultrafast", "--no-fast-pskip"), ("superfast", "--aq-strength", "0.5"),
             ("ultrafast", "--subpel-ring", "square"), ("superfast", "--subpel-ring", "square"),
             ("superfast", "--subpel-metric", "sad"),
             ("ultrafast", "--decision-metric", "satd"), ("ultrafast", "--intra-nxn-inter", "1"),
             ("ultrafast", "--weightp", "0")]
PRESETS = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium"]


def texture(seed, w, h):
    x, out = seed, bytearray(w * h)
    for i in range(w * h):
        x = (x * 1103515245 + 12345) & 0x7FFFFFFF
        out[i] = 40 + (x >> 16) % 176
    return out


def clip(path):
    big = [texture(s, W + 64, H + 64) for s in (7, 11)]
    with open(path, "wb") as f:
        f.write(f"YUV4MPEG2 W{W} H{H} F{FPS}:1 Ip A1:1 C420jpeg\n".encode())
        for k in range(N):
            t, src = (k, big[0]) if k < N // 2 else (k - N // 2, big[1])
            # The first half moves diagonally, the second scrolls: rows repeat exactly, 3 rows a frame.
            dx, dy = ((2 * t) % 64, t % 64) if k < N // 2 else (0, (3 * t) % 64)
            y = bytearray()
            for row in range(H):
                line = bytearray(src[(row + dy) * (W + 64) + dx:(row + dy) * (W + 64) + dx + W])
                if row < H // 3:
                    line[:W // 2] = bytes([96 + (row + k) % 8]) * (W // 2)
                y += line
            f.write(b"FRAME\n" + bytes(y) + bytes([128]) * (W * H // 2))


def encode(driver, path, preset, out, *opts):
    subprocess.run([driver, path, str(N), preset, "crf26.000", out, *opts], check=True, capture_output=True,
                   env=dict(os.environ, AVOCET_THREADS="1"))


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    base, new = sys.argv[1:3]
    declared = set(sys.argv[3].split()) if len(sys.argv) == 4 else set()
    unknown = declared - set(PRESETS)
    if unknown:
        sys.exit(f"declared presets this check does not encode: {' '.join(sorted(unknown))}")
    bad = []
    with tempfile.TemporaryDirectory() as tmp:
        path, a, b = (os.path.join(tmp, n) for n in ("clip.y4m", "a.264", "b.264"))
        clip(path)
        for preset in PRESETS:
            encode(base, path, preset, a)
            encode(new, path, preset, b)
            same = filecmp.cmp(a, b, shallow=False)
            changes = preset in declared
            print(f"{preset} without options, equal to the base driver: {same}"
                  f"{' (declared as changed)' if changes else ''}", flush=True)
            if same == changes:
                bad.append(f"{preset}: declared as changed, but equal to the base driver" if changes
                           else f"{preset}: differs from the base driver")
        for cases, want in ((NOOP, True), (EFFECTIVE, False)):
            for preset, *opts in cases:
                encode(new, path, preset, a)
                encode(new, path, preset, b, *opts)
                same = filecmp.cmp(a, b, shallow=False)
                print(f"{preset} {' '.join(opts)}: {'same stream' if same else 'different stream'}", flush=True)
                if same != want:
                    bad.append(f"{preset} {' '.join(opts)}: expected {'the same' if want else 'a different'} stream")
    if bad:
        sys.exit("\n".join(bad))


if __name__ == "__main__":
    main()
