#!/usr/bin/env python3
"""One native speed step's before/after, one thread (19-native-record).

  WP9R3_CLIPS=<dir> bench/native_step.py <step> a=<driver>[:<AVOCET_SIMD>] b=... [--rounds R]
      [--presets ultrafast,superfast] [--clips ...] [--frames N]

Each side is a bench driver binary and optionally the AVOCET_SIMD value it runs with.
Per clip and preset (each clip's matched avocet CRF from bench/results/bframes-hull.jsonl),
the sides run interleaved for `rounds` rounds; every stream must equal the first side's
(the step is byte-identical), else the cell fails. The median fps per side and the 1-minute
load before and after go to bench/results/native-steps.jsonl.
"""

import argparse, json, os, statistics, subprocess, sys, tempfile, filecmp

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import ROOT, load1, sh  # noqa: E402

CLIPS = os.environ.get("WP9R3_CLIPS", "")
# A later round's steps may go to their own file (NATIVE_STEP_OUT).
OUT = os.environ.get("NATIVE_STEP_OUT", os.path.join(ROOT, "bench/results/native-steps.jsonl"))
ALL = "parkrun_720p50_300f,fourpeople_720p60_300f,pedestrian_area_1080p25_300f,sintel_trailer_1080p24_f480_300f"


def matched_crf(clip, preset):
    for line in open(os.path.join(ROOT, "bench/results/bframes-hull.jsonl")):
        r = json.loads(line)
        if r["kind"] == "point" and r["encoder"] == "avocet" and r["matched"] and r["clip"] == clip and r["preset"] == preset:
            return r["crf"]
    raise SystemExit(f"no matched avocet point for {clip} {preset}")


def run(side, path, frames, preset, crf, stream):
    env = dict(os.environ)
    if side["simd"] is not None:
        env["AVOCET_SIMD"] = side["simd"]
    out = subprocess.run([side["driver"], path, str(frames), preset, f"crf{crf:.3f}", stream],
                         check=True, capture_output=True, text=True, env=env).stdout
    return json.loads(out)["fps"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("step")
    ap.add_argument("sides", nargs="+")
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--frames", type=int, default=120)
    ap.add_argument("--presets", default="ultrafast,superfast")
    ap.add_argument("--clips", default=ALL)
    a = ap.parse_args()
    sides = []
    for s in a.sides:
        name, spec = s.split("=", 1)
        driver, _, simd = spec.partition(":")
        sides.append({"name": name, "driver": driver, "simd": simd or None})
    sha = sh(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"]).strip()
    with tempfile.TemporaryDirectory() as tmp:
        for clip in a.clips.split(","):
            path = os.path.join(CLIPS, f"{clip}_120.y4m")
            for preset in a.presets.split(","):
                crf = matched_crf(clip, preset)
                fps = {s["name"]: [] for s in sides}
                loads = [load1()]
                same = True
                for _ in range(a.rounds):
                    for i, s in enumerate(sides):
                        stream = os.path.join(tmp, f"{i}.264")
                        fps[s["name"]].append(run(s, path, a.frames, preset, crf, stream))
                        if i > 0:
                            same &= filecmp.cmp(os.path.join(tmp, "0.264"), stream, shallow=False)
                    loads.append(load1())
                med = {k: statistics.median(v) for k, v in fps.items()}
                line = {"schema": "native-step-1", "step": a.step, "clip": clip, "preset": preset, "crf": crf,
                        "frames": a.frames, "sides": [{"name": s["name"], "simd": s["simd"]} for s in sides],
                        "fps": med, "runs": fps, "same_stream": same, "load": [min(loads), max(loads)],
                        "git": sha, "machine": "Apple M3 Max (aarch64)"}
                with open(OUT, "a") as f:
                    f.write(json.dumps(line) + "\n")
                names = [s["name"] for s in sides]
                delta = (med[names[-1]] / med[names[0]] - 1) * 100
                print(f"{clip[:10]} {preset:9} " + " ".join(f"{n} {med[n]:6.1f}" for n in names)
                      + f"  {delta:+5.1f}%  same={same}  load {min(loads):.1f}-{max(loads):.1f}")
                if not same:
                    sys.exit("streams differ: the step is not byte-identical")


if __name__ == "__main__":
    main()
