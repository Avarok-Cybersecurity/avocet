#!/usr/bin/env python3
"""Frame threads (design 20): speed per thread count, and the equal-quality hull against x264
at the same thread counts and at --threads auto.

  bench/mt_scaling.py time [--clips a,b] [--presets ultrafast,superfast] [--rounds 5] [--tag T]
  bench/mt_scaling.py report [--tag T]

time: per clip, every cell (avocet at each preset of --presets, x264 at ultrafast to faster;
each at 1, 2, 4, 8, 16 threads and auto) at the hull sweep's matched CRF on the 120-frame
cuts, visited in turn for `rounds` interleaved rounds, one encode per visit; the figure is
the median. avocet's driver times its encode loop; x264 reports its own fps. Every avocet
stream must equal its one-thread stream byte for byte (decision D2) and the sweep's size.
Each line records machine, versions, git sha and the 1-minute load before and after.
Lines go to bench/results/mt-scaling[-T].jsonl.

report: quality at the target bitrate from the sweeps (bench/wp9r3_report.at_target), speed
from this file; the hull ratio is avocet's fps over the x264 speed at avocet's quality
(bench/wp9r3_report.hull_speed), with x264's curve at --threads auto and at avocet's count.

The sweeps are read as bench/wp9r3_hull.py reads them (WP9R3_ROUND_OUT names the latest);
WP9R3_CLIPS names the directory of the cuts.
"""

import argparse, json, os, platform, re, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wp9r3_hull  # noqa: E402
from wp9 import DRIVER, ROOT, load1, sh  # noqa: E402
from wp9r3_report import ORDER, TOL, at_target, hull_speed  # noqa: E402

THREADS = ["1", "2", "4", "8", "16", "auto"]
FRAMES = 120


def out_path(tag):
    return os.path.join(ROOT, "bench/results", f"mt-scaling{'-' + tag if tag else ''}.jsonl")


def versions():
    x = subprocess.run(["x264", "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    return {"x264": x, "rustc": sh(["rustc", "--version"]).strip(),
            "cpu": sh(["sysctl", "-n", "machdep.cpu.brand_string"]).strip(),
            "cores": int(sh(["sysctl", "-n", "hw.ncpu"]).strip()), "os": platform.platform(),
            "git": sh(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"]).strip()
            + ("-dirty" if sh(["git", "-C", ROOT, "status", "--porcelain", "--", "crates"]).strip() else "")}


def run_cell(enc, path, preset, crf, threads, stream):
    if enc == "avocet":
        r = sh([DRIVER, path, str(FRAMES), preset, f"crf{crf:.3f}", stream], env=dict(os.environ, AVOCET_THREADS=threads))
        return float(re.search(r'"fps":([\d.]+)', r).group(1))
    err = subprocess.run(["x264", "--preset", preset, "--threads", threads, "--crf", f"{crf:.3f}", "-o", stream, path],
                         check=True, capture_output=True, text=True).stderr
    return float(re.search(r"encoded \d+ frames, ([\d.]+) fps", err).group(1))


def time_cells(a):
    presets = {"avocet": a.presets.split(","), "x264": ORDER}
    meta = versions()
    with tempfile.TemporaryDirectory() as tmp, open(out_path(a.tag), "a") as out:
        for clip in a.clips.split(","):
            path = wp9r3_hull.clip_path(clip, FRAMES)
            ref = {(e, p): wp9r3_hull.matched(e, clip, FRAMES, p) for e in presets for p in presets[e]}
            cells = [(e, p, t) for e in presets for p in presets[e] for t in THREADS]
            fps = {c: [] for c in cells}
            loads = {c: [] for c in cells}
            size = {}
            for _ in range(a.rounds):
                for c in cells:
                    enc, preset, t = c
                    stream = os.path.join(tmp, f"{enc}-{preset}-{t}.264")
                    loads[c].append(load1())
                    fps[c].append(run_cell(enc, path, preset, ref[(enc, preset)]["crf"], t, stream))
                    with open(stream, "rb") as f:
                        size[c] = f.read()
            for c in cells:
                enc, preset, t = c
                one = size[(enc, preset, "1")]
                line = {"schema": "mt-scaling-1", "encoder": enc, "clip": clip, "frames": FRAMES, "preset": preset,
                        "threads": t, "crf": ref[(enc, preset)]["crf"], "fps_runs": fps[c],
                        "fps": statistics.median(fps[c]), "bytes": len(size[c]),
                        "same_stream_as_one_thread": size[c] == one,
                        "same_size_as_sweep": len(size[c]) == ref[(enc, preset)]["bytes"],
                        "load1": loads[c], "load1_after": load1(), **meta}
                out.write(json.dumps(line) + "\n")
                out.flush()
                print(f"{enc:6} {clip[:12]:12} {preset:9} t {t:4} {line['fps']:8.1f} fps  "
                      f"same as 1 thread {line['same_stream_as_one_thread']}  sweep size {line['same_size_as_sweep']}",
                      flush=True)


def report(a):
    sweeps = wp9r3_hull.read_lines()
    times = {}
    for l in map(json.loads, open(out_path(a.tag))):
        times[(l["encoder"], l["clip"], l["preset"], l["threads"])] = l
    clips = sorted({k[1] for k in times})
    print("| clip | avocet preset | threads | avocet fps | x264 auto at its quality | hull (auto) "
          "| x264 same threads | hull (same) |")
    print("|---|---|---:|---:|---:|---:|---:|---:|")
    for clip in clips:
        pts = [p for p in sweeps if p.get("kind") == "point" and p["clip"] == clip and p["frames"] == FRAMES]
        target = pts[0]["target_kbps"]
        q = {}
        for enc, preset in {(p["encoder"], p["preset"]) for p in pts}:
            mine = [p for p in pts if (p["encoder"], p["preset"]) == (enc, preset)]
            q[(enc, preset)] = at_target(mine[-3:], target)
        for preset in ORDER:
            for t in THREADS:
                av = times.get(("avocet", clip, preset, t))
                if av is None:
                    continue
                cols = []
                for xt in ("auto", t):
                    curve = [(q[("x264", p)], times[("x264", clip, p, xt)]["fps"]) for p in ORDER]
                    s = [hull_speed([(qq[m], f) for qq, f in curve], q[("avocet", preset)][m] + TOL[m], m) for m in TOL]
                    speed, mark = max(s, key=lambda v: v[0])
                    cols += [f"{speed:.1f}", f"{mark}{av['fps'] / speed:.2f}x"]
                print(f"| {clip[:12]} | {preset} | {t} | {av['fps']:.1f} | " + " | ".join(cols) + " |")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("time")
    t.add_argument("--clips", default=",".join(wp9r3_hull.TARGETS))
    t.add_argument("--presets", default="ultrafast,superfast")
    t.add_argument("--rounds", type=int, default=5)
    t.add_argument("--tag", default="")
    r = sub.add_parser("report")
    r.add_argument("--tag", default="")
    a = p.parse_args()
    if a.cmd == "time":
        if not wp9r3_hull.CLIPS:
            sys.exit("WP9R3_CLIPS is not set")
        time_cells(a)
    else:
        report(a)


if __name__ == "__main__":
    main()
