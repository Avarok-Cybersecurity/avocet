#!/usr/bin/env python3
"""Who waits on whom at N threads: runs the bench driver built with the `waits` feature and the
plain one on one clip, both presets, at given CRFs, and prints fps, futex calls and the wait table.

  bench/threads/waits.py --clip <id> --plain <driver> --waits <driver> --threads 4 \
                         --crf ultrafast=27.95,superfast=26.78 --mode aq --reps 3
Needs BENCH_CLIPS.
"""

import argparse, json, os, statistics, subprocess, sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "ci"))
from clips import FRAMES, cut_name  # noqa: E402
from common import MODES  # noqa: E402

STREAM = "/dev/shm/waits.264"


def run(driver, clip, preset, crf, threads, mode, prefix=(), extra=None):
    cmd = [*prefix, driver, os.path.join(os.environ["BENCH_CLIPS"], cut_name(clip)), str(FRAMES), preset,
           f"crf{crf}", STREAM, *MODES[mode]["avocet"]]
    p = subprocess.run(cmd, env=dict(os.environ, AVOCET_THREADS=str(threads), **(extra or {})), capture_output=True, text=True)
    if p.returncode:
        sys.exit(f"exit {p.returncode}: {' '.join(cmd)}\n{p.stderr[-3000:]}")
    return p


def futex(driver, clip, preset, crf, threads, mode):
    out = "/dev/shm/waits.strace"
    run(driver, clip, preset, crf, threads, mode, ["strace", "-f", "-c", "-w", "-o", out, "-e", "trace=futex,sched_yield"])
    rows = {}
    for line in open(out):
        p = line.split()
        if len(p) >= 5 and p[0][0].isdigit() and p[-1] != "total":
            rows[p[-1]] = (float(p[1]), int(p[3]))
    return rows


def main():
    ap = argparse.ArgumentParser()
    for n in ("--clip", "--plain", "--waits", "--crf", "--mode"):
        ap.add_argument(n, required=True)
    ap.add_argument("--threads", type=int, required=True)
    ap.add_argument("--reps", type=int, required=True)
    ap.add_argument("--flight", default="")
    ap.add_argument("--slack", default="")
    a = ap.parse_args()
    for item in a.crf.split(","):
        preset, crf = item.split("=")
        fps = {}
        for t in (1, a.threads):
            fps[t] = statistics.median(json.loads(run(a.plain, a.clip, preset, crf, t, a.mode).stdout)["fps"]
                                       for _ in range(a.reps))
        print(f"## {a.clip} {preset} {a.mode} crf {crf}")
        print(f"fps 1t {fps[1]:.2f}, {a.threads}t {fps[a.threads]:.2f} (x{fps[a.threads] / fps[1]:.2f})")
        for f in filter(None, a.flight.split(",")):
            v = statistics.median(json.loads(run(a.plain, a.clip, preset, crf, a.threads, a.mode,
                                                 extra={"AVOCET_IN_FLIGHT": f}).stdout)["fps"] for _ in range(a.reps))
            print(f"in flight {f}: {a.threads}t {v:.2f} fps")
        for k in filter(None, a.slack.split(",")):
            v = statistics.median(json.loads(run(a.plain, a.clip, preset, crf, a.threads, a.mode,
                                                 extra={"AVOCET_SLACK": k}).stdout)["fps"] for _ in range(a.reps))
            print(f"slack {k}: {a.threads}t {v:.2f} fps")
        for name, (s, calls) in futex(a.plain, a.clip, preset, crf, a.threads, a.mode).items():
            print(f"{name}: {s:.2f} s blocked, {calls} calls")
        p = run(a.waits, a.clip, preset, crf, a.threads, a.mode)
        print("```\n" + p.stderr.strip() + "\n```\n", flush=True)


if __name__ == "__main__":
    main()
