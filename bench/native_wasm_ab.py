#!/usr/bin/env python3
"""The wasm build before and after a change: avocet-wasm (simd128) packages A and B, in Node
or Chromium, interleaved per round at each clip/preset's matched CRF (the latest avocet sweep
in bench/wp9r3_hull.py's files). One cell is one process: a warm-up and three timed encodes
(bench/wasm/cell.mjs). Lines go to bench/results/native-wasm-ab.jsonl.

  bench/native_wasm_ab.py <label> A=<pkg dir> B=<pkg dir> [--runtime node] [--presets ..]
      [--rounds R] [--frames N]
"""

import argparse, datetime, json, os, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import ROOT, load1, sh  # noqa: E402
from wp9r3_hull import CELL, TARGETS, clip_path, matched  # noqa: E402

OUT = os.environ.get("NATIVE_WASM_AB_OUT", os.path.join(ROOT, "bench/results/native-wasm-ab.jsonl"))


def cell(pkg, runtime, path, frames, preset, crf, out):
    env = dict(os.environ, AVOCET_WASM_PKG=pkg)
    r = subprocess.run(["node", CELL, runtime, "avocet", path, str(frames), "3", "--", preset, f"crf{crf:.3f}",
                        "250", "--out", out], check=True, capture_output=True, text=True, env=env).stdout
    return json.loads(r)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("label")
    p.add_argument("sides", nargs=2)
    p.add_argument("--runtime", default="node")
    p.add_argument("--clips", default=",".join(TARGETS))
    p.add_argument("--presets", default="ultrafast,superfast")
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--frames", type=int, default=120)
    a = p.parse_args()
    sides = [dict(zip(("name", "pkg"), s.split("=", 1))) for s in a.sides]
    git = sh(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"]).strip()
    with tempfile.TemporaryDirectory() as tmp:
        for clip in a.clips.split(","):
            path = clip_path(clip, a.frames)
            for preset in a.presets.split(","):
                crf = matched("avocet", clip, a.frames, preset)["crf"]
                fps = {s["name"]: [] for s in sides}
                streams, load = {}, []
                for _ in range(a.rounds):
                    for s in sides:
                        load.append(load1())
                        out = os.path.join(tmp, s["name"] + ".264")
                        r = cell(s["pkg"], a.runtime, path, a.frames, preset, crf, out)
                        fps[s["name"]] += [a.frames / w for w in r["wall_s_runs"]]
                        streams[s["name"]] = open(out, "rb").read()
                med = {k: round(statistics.median(v), 3) for k, v in fps.items()}
                same = len(set(streams.values())) == 1
                line = {"schema": "native-wasm-ab-1", "label": a.label, "runtime": r["runtime"], "clip": clip,
                        "preset": preset, "crf": crf, "frames": a.frames, "fps": med,
                        "runs": {k: [round(x, 3) for x in v] for k, v in fps.items()}, "same_stream": same,
                        "load": [min(load), max(load)], "git": git,
                        "machine": sh(["sysctl", "-n", "machdep.cpu.brand_string"]).strip(),
                        "date": datetime.datetime.now().isoformat(timespec="seconds")}
                with open(OUT, "a") as f:
                    f.write(json.dumps(line) + "\n")
                n = [s["name"] for s in sides]
                print(f"{clip[:10]} {preset:9} {n[0]} {med[n[0]]:7.2f} {n[1]} {med[n[1]]:7.2f} "
                      f"{100 * (med[n[1]] / med[n[0]] - 1):+6.1f}%  same={same}  load {min(load):.1f}-{max(load):.1f}",
                      flush=True)


if __name__ == "__main__":
    main()
