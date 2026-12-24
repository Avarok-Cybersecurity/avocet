#!/usr/bin/env python3
"""WP9 round 4: the speed of one byte-identical step against the build before it.

  bench/wp9r4_step.py <step> base=<driver>:<wasm pkg> new=<driver>:<wasm pkg>
                      [--cells native,node,chromium] [--rounds 2] [--lossless]

Per workload, `rounds` rounds visit every build and runtime in turn (interleaved): native is
the bench driver (encode loop only, three encodes), wasm a bench/wasm/cell.mjs process (one
warm-up, three timed encodes). Workloads: pedestrian_area 1080p and fourpeople 720p, 120
frames, ultrafast at round 3's matched CRF (the hull's speed point), and with --lossless QP 0,
keyint 1, 60 frames. Every build's stream must equal the first build's (byte-identical
steps). Clips as wp9r3_hull.py (WP9R3_CLIPS). Lines go to bench/results/wp9r4-steps.jsonl
with the load before every cell.
"""

import argparse, json, os, statistics, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import load1, sh  # noqa: E402
import wp9r3_hull  # noqa: E402
from wp9r3_hull import CELL, clip_path, emit  # noqa: E402

wp9r3_hull.OUT = os.path.join(wp9r3_hull.ROOT, "bench/results/wp9r4-steps.jsonl")
LOSSY = [("pedestrian_area_1080p25_300f", 120, "ultrafast", "crf30.297", "250"),
         ("fourpeople_720p60_300f", 120, "ultrafast", "crf28.417", "250")]
LOSSLESS = [("pedestrian_area_1080p25_300f", 60, "ultrafast", "0", "1"),
            ("fourpeople_720p60_300f", 60, "ultrafast", "0", "1")]


def cell(build, runtime, w, out):
    driver, pkg = build
    clip, frames, preset, rate, keyint = w
    path = clip_path(clip, frames)
    if runtime == "native":
        runs = [json.loads(sh([driver, path, str(frames), preset, rate, out, "--keyint", keyint])) for _ in range(3)]
        return [r["fps"] for r in runs]
    wasm_rate = rate if rate.startswith("crf") else f"qp{rate}"
    r = json.loads(sh(["node", CELL, runtime, "avocet", path, str(frames), "3", "--", preset, wasm_rate, keyint,
                       "--out", out], env=os.environ | {"AVOCET_WASM_PKG": pkg}))
    return [frames / s for s in r["wall_s_runs"]]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("step")
    p.add_argument("builds", nargs="+", help="name=<driver>:<wasm pkg>")
    p.add_argument("--cells", default="native,node,chromium")
    p.add_argument("--rounds", type=int, default=2)
    p.add_argument("--lossless", action="store_true")
    a = p.parse_args()
    builds = {b.split("=", 1)[0]: tuple(b.split("=", 1)[1].split(":")) for b in a.builds}
    runtimes = a.cells.split(",")
    with tempfile.TemporaryDirectory() as tmp:
        for w in LOSSY + (LOSSLESS if a.lossless else []):
            res = {(b, rt): {"fps": [], "load": []} for b in builds for rt in runtimes}
            for _ in range(a.rounds):
                for rt in runtimes:
                    for b in builds:
                        res[(b, rt)]["load"].append(load1())
                        res[(b, rt)]["fps"] += cell(builds[b], rt, w, os.path.join(tmp, f"{b}-{rt}.264"))
            first = open(os.path.join(tmp, f"{next(iter(builds))}-native.264"), "rb").read() if "native" in runtimes else None
            for (b, rt), v in res.items():
                stream = open(os.path.join(tmp, f"{b}-{rt}.264"), "rb").read()
                line = emit({"schema": "wp9r4-step-1", "step": a.step, "build": b, "runtime": rt, "clip": w[0],
                             "frames": w[1], "preset": w[2], "rate": w[3], "keyint": w[4],
                             "fps_runs": [round(f, 3) for f in v["fps"]], "fps": statistics.median(v["fps"]),
                             "bytes": len(stream), "same_stream": None if first is None else stream == first,
                             "load1": v["load"], "load1_after": load1()})
                print(f"{a.step} {b:6} {rt:8} {w[0][:12]:12} {w[3]:9} {line['fps']:8.2f} fps  same {line['same_stream']}"
                      f"  load {min(v['load']):.1f}-{max(v['load']):.1f}", flush=True)


if __name__ == "__main__":
    main()
