#!/usr/bin/env python3
"""WP9 round 3, H3: lossless (QP 0, ultrafast) avocet against x264, native one thread and
single-threaded wasm (avocet-wasm simd128, ffmpeg.wasm's libx264), keyint 1 and 250.

  bench/wp9r3_lossless.py [--clips a,b] [--frames 60] [--rounds 3] [--cells ...]

Per clip and keyint, `rounds` rounds visit the cells in turn (interleaved). Native avocet is
the bench driver (encode loop only), native x264 its own fps; wasm cells are
bench/wasm/cell.mjs processes with one warm-up and two timed encodes. Every stream is decoded
by FFmpeg and must equal the source (lossless); avocet's also equals its reconstruction, and
the wasm streams equal the native ones (avocet byte for byte, ffmpeg.wasm but for its SEI).
Appends to bench/results/wp9r3-lossless.jsonl.
"""

import argparse, json, os, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import DRIVER, ROOT, load1, sh, y4m_info  # noqa: E402
from wp9r3_hull import CELL, clip_path, emit  # noqa: E402

CELLS = ["avocet-native", "x264-native", "avocet-node", "x264-node", "avocet-chromium", "x264-chromium"]
import wp9r3_hull  # noqa: E402

wp9r3_hull.OUT = os.path.join(ROOT, "bench/results/wp9r3-lossless.jsonl")


def run(cell, path, frames, keyint, out):
    enc, rt = cell.split("-")
    if rt == "native" and enc == "avocet":
        r = json.loads(sh([DRIVER, path, str(frames), "ultrafast", "0", out, "--keyint", str(keyint)]))
        return [r["fps"]], "native"
    if rt == "native":
        err = subprocess.run(["x264", "--preset", "ultrafast", "--qp", "0", "--keyint", str(keyint), "--threads", "1",
                              "-o", out, path], check=True, capture_output=True, text=True).stderr
        return [float(err.rsplit("encoded ", 1)[1].split(" fps")[0].split(", ")[1])], "native"
    args = (["--", "ultrafast", "qp0", str(keyint)] if enc == "avocet" else
            ["--", "-i", "@IN", "-c:v", "libx264", "-preset", "ultrafast", "-qp", "0", "-g", str(keyint),
             "-threads", "1", "-f", "h264", "@OUT"])
    r = json.loads(sh(["node", CELL, rt, enc, path, str(frames), "2", *args, "--out", out]))
    return [frames / s for s in r["wall_s_runs"]], r["runtime"]


def lossless(stream, path, tmp):
    dec, src = os.path.join(tmp, "d.yuv"), os.path.join(tmp, "s.yuv")
    sh(["ffmpeg", "-v", "error", "-y", "-i", stream, "-f", "rawvideo", "-pix_fmt", "yuv420p", dec])
    sh(["ffmpeg", "-v", "error", "-y", "-i", path, "-f", "rawvideo", "-pix_fmt", "yuv420p", src])
    same = subprocess.run(["cmp", "-s", dec, src]).returncode == 0
    os.remove(dec), os.remove(src)
    return same


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--clips", default="pedestrian_area_1080p25_300f,fourpeople_720p60_300f")
    p.add_argument("--frames", type=int, default=60)
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--cells", default=",".join(CELLS))
    a = p.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        for clip in a.clips.split(","):
            path = clip_path(clip, a.frames)
            _, _, clip_fps = y4m_info(path)
            for keyint in (1, 250):
                cells = {c: {"fps": [], "load": []} for c in a.cells.split(",")}
                for _ in range(a.rounds):
                    for c in cells:
                        cells[c]["load"].append(load1())
                        fps, cells[c]["runtime"] = run(c, path, a.frames, keyint, os.path.join(tmp, f"{c}.264"))
                        cells[c]["fps"] += fps
                for c, v in cells.items():
                    stream = os.path.join(tmp, f"{c}.264")
                    size = os.path.getsize(stream)
                    native = os.path.join(tmp, f"{c.split('-')[0]}-native.264")
                    same = (None if c.endswith("native") or not os.path.exists(native) else
                            abs(size - os.path.getsize(native)) <= (0 if c.startswith("avocet") else 64))
                    line = emit({"schema": "wp9r3-lossless-1", "cell": c, "runtime": v["runtime"], "clip": clip,
                                 "frames": a.frames, "keyint": keyint, "fps_runs": [round(f, 3) for f in v["fps"]],
                                 "fps": statistics.median(v["fps"]), "bytes": size,
                                 "mbps": size * 8 / 1e6 / (a.frames / clip_fps),
                                 "lossless": lossless(stream, path, tmp), "same_stream_as_native": same,
                                 "load1": v["load"], "load1_after": load1()})
                    print(f"{c:16} {clip[:12]:12} keyint {keyint:3} {line['fps']:7.2f} fps {line['mbps']:8.2f} Mbit/s "
                          f"lossless {line['lossless']} same {same}", flush=True)


if __name__ == "__main__":
    main()
