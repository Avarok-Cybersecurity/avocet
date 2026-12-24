#!/usr/bin/env python3
"""WP9 round 3: the multi-thread native rows (WP7's threads) next to x264 --threads auto, at
the hull sweep's matched CRFs (bench/wp9r3_hull.py), so the equal-quality tables carry them.

  bench/wp9r3_threads.py [--threads 8] [--rounds 3] [--clips ..]

avocet: the bench driver with AVOCET_THREADS (encode loop only); its stream must equal the
one-thread sweep's byte for byte (WP7 is deterministic). x264: its own fps, --threads auto.
Interleaved rounds, median. Appends to bench/results/wp9r3-threads.jsonl (WP9R3_THREADS_OUT
when set); the sweep is read as bench/wp9r3_hull.py reads it (WP9R3_ROUND_OUT).
"""

import argparse, os, re, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wp9r3_hull  # noqa: E402
from wp9 import DRIVER, ROOT, load1, sh  # noqa: E402

THREADS_OUT = os.environ.get("WP9R3_THREADS_OUT", os.path.join(ROOT, "bench/results/wp9r3-threads.jsonl"))
PRESETS = {"avocet": ["ultrafast", "superfast", "veryfast"], "x264": ["ultrafast", "superfast", "veryfast", "faster"]}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--threads", type=int, default=8)
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--clips", default=",".join(wp9r3_hull.TARGETS))
    a = p.parse_args()
    ref = {(e, c, pr): wp9r3_hull.matched(e, c, 120, pr) for c in a.clips.split(",") for e in PRESETS
           for pr in PRESETS[e]}
    wp9r3_hull.ROUND_OUT = THREADS_OUT  # the sweep is read; the lines go to the threads file
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for clip in a.clips.split(","):
            path = wp9r3_hull.clip_path(clip, 120)
            cells = [(e, pr) for e in PRESETS for pr in PRESETS[e]]
            fps, loads, same = {c: [] for c in cells}, {c: [] for c in cells}, {}
            for _ in range(a.rounds):
                for enc, pr in cells:
                    crf = ref[(enc, clip, pr)]["crf"]
                    loads[(enc, pr)].append(load1())
                    if enc == "avocet":
                        r = sh([DRIVER, path, "120", pr, f"crf{crf:.3f}", stream],
                               env=dict(os.environ, AVOCET_THREADS=str(a.threads)))
                        fps[(enc, pr)].append(float(re.search(r'"fps":([\d.]+)', r).group(1)))
                    else:
                        err = subprocess.run(["x264", "--preset", pr, "--threads", "auto", "--crf", f"{crf:.3f}",
                                              "-o", stream, path], check=True, capture_output=True, text=True).stderr
                        fps[(enc, pr)].append(float(re.search(r"encoded \d+ frames, ([\d.]+) fps", err).group(1)))
                    same[(enc, pr)] = os.path.getsize(stream) == ref[(enc, clip, pr)]["bytes"]
            for (enc, pr), f in fps.items():
                line = wp9r3_hull.emit({"schema": "wp9r3-threads-1", "encoder": enc, "clip": clip, "frames": 120,
                                        "preset": pr, "threads": a.threads if enc == "avocet" else "auto",
                                        "crf": ref[(enc, clip, pr)]["crf"], "fps_runs": f, "fps": statistics.median(f),
                                        "same_size_as_one_thread": same[(enc, pr)], "load1": loads[(enc, pr)],
                                        "load1_after": load1()})
                print(f"{enc:6} {clip[:12]:12} {pr:9} threads {line['threads']!s:4} {line['fps']:7.1f} fps "
                      f"same size as 1 thread {same[(enc, pr)]}", flush=True)


if __name__ == "__main__":
    main()
