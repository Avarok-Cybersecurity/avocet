#!/usr/bin/env python3
"""avocet's medium, slow and slower against x264's same presets, and what x264 loses without each
of its tools (a one-off measurement; the predictions are in bench/ci/slow-notes.md).

  BENCH_MODE=<aq|psnr> bench/ci/slow.py run --clip <id> --rounds 3 --out <jsonl>
  bench/ci/slow.py report <dir>

run, one clip and mode in one job: every cell of CELLS is encoded at gate.py's CRFs with one thread
and scored. The six preset cells are then timed at the CRF closest to the clip's target bitrate, one
and four threads, each round visiting every command once, forwards and backwards in turn.
"""

import argparse, glob, json, math, os, statistics as st, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "profile")]
import clock  # noqa: E402
import common as c  # noqa: E402
from bdrate import bd_rate  # noqa: E402
from gate import CRFS  # noqa: E402

PRESETS = ["medium", "slow", "slower"]
WITHOUT = {}
CELLS = {("avocet", p, ""): [] for p in PRESETS} | {("x264", p, ""): [] for p in PRESETS}
MAIN = [k for k in CELLS if not k[2]]
CLIPS = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f", "johnny_720p60",
         "parkrun_720p50_300f", "screen_share_720p30", "wikipedia_1080p30"]
STANDARD = CLIPS[:3]
THREADS = (1, 4)


def command(cell, path, crf, threads, stream):
    """(argv, environment) of a cell."""
    encoder, preset, _ = cell
    if encoder == "x264":
        return c.x264_cmd(path, preset, crf, threads, stream, *CELLS[cell]), dict(os.environ)
    return [c.DRIVER, path, str(c.FRAMES), preset, f"crf{crf:.3f}", stream, *c.MODES[c.mode()]["avocet"],
            *CELLS[cell]], dict(os.environ, AVOCET_THREADS=str(threads))


def closest(rate, target):
    """The CRF (steps of 1/16, by bisection) whose bitrate is closest to the target, and that bitrate."""
    lo, hi, tried = 1.0, 51.0, {}
    while hi - lo > 1 / 16:
        mid = round((lo + hi) * 8) / 16
        if mid in tried:
            break
        tried[mid] = rate(mid)
        lo, hi = (mid, hi) if tried[mid] > target else (lo, mid)
    best = min(tried, key=lambda x: abs(math.log(tried[x] / target)))
    return best, tried[best]


def equal_quality(quality, wanted):
    """The CRF (steps of 1/16, by bisection) whose quality is closest to `wanted`."""
    lo, hi, tried = 1.0, 51.0, {}
    while hi - lo > 1 / 16:
        mid = round((lo + hi) * 8) / 16
        if mid in tried:
            break
        tried[mid] = quality(mid)
        lo, hi = (mid, hi) if tried[mid] > wanted else (lo, mid)
    return min(tried, key=lambda x: abs(tried[x] - wanted))


def run(a):
    path = c.clip_path(a.clip)
    _, _, fps = c.y4m_info(path)
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        s = os.path.join(tmp, "s.264")

        def emit(cell, **line):
            out.write(json.dumps({"clip": a.clip, "mode": c.mode(), "cell": cell, **line}) + "\n")
            out.flush()

        def rate(cell, crf):
            clock.once(*command(cell, path, crf, 1, s))
            return c.kbps_of(os.path.getsize(s), c.FRAMES, fps)

        with open("/proc/cpuinfo") as f:
            emit(None, kind="machine", cpu=next(l.split(":", 1)[1].strip() for l in f if l.startswith("model name")))
        for cell in CELLS:
            for crf in CRFS:
                emit(cell, kind="point", crf=crf, kbps=rate(cell, crf), sha256=c.sha256(s), **c.score(s, path, tmp))
            print(cell, "scored", flush=True)
        cmds, wanted = {}, {}
        for cell in sorted(MAIN, reverse=True):
            metric = c.MODES[c.mode()]["metrics"][0]

            def quality(crf):
                rate(cell, crf)
                return c.score(s, path, tmp)[metric]

            if cell[0] == "x264":
                crf, kbps = closest(lambda x: rate(cell, x), c.TARGETS[a.clip])
                wanted[cell[1]] = quality(crf)
            else:
                crf = equal_quality(quality, wanted[cell[1]])
                kbps = rate(cell, crf)
            emit(cell, kind="matched", crf=crf, kbps=kbps, quality=quality(crf), wanted=wanted[cell[1]])
            cmds |= {(cell, t): command(cell, path, crf, t, s) for t in THREADS}
        runs = {k: [] for k in cmds}
        for r in range(a.rounds):
            for k in cmds if r % 2 == 0 else reversed(cmds):
                runs[k].append(clock.once(*cmds[k])[0])
        for (cell, t), wall in runs.items():
            emit(cell, kind="time", threads=t, wall_s_runs=wall)


def mean(xs):
    xs = list(xs)
    return None if any(x is None for x in xs) else st.mean(xs)


def report(a):
    rows = []
    for p in sorted(glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True)):
        with open(p) as f:
            rows += [dict(r, cell=tuple(r["cell"]) if r["cell"] else None) for r in map(json.loads, f)]
    judged = [(m, metric) for m in ("aq", "psnr") for metric in c.MODES[m]["metrics"]]

    def points(clip, mode, cell):
        return sorted((r for r in rows if r["kind"] == "point" and (r["clip"], r["mode"], r["cell"]) == (clip, mode, cell)),
                      key=lambda r: r["crf"])

    def bd(ref, cell, clip, mode, metric):
        x, y = points(clip, mode, ref), points(clip, mode, cell)
        return bd_rate(x, y, metric) if len(x) == len(y) == len(CRFS) else None

    def table(title, pairs):
        print(f"\n## {title}\n\n| clip | " + " | ".join(f"{n}, {m}" for n, _, _ in pairs for _, m in judged) + " |")
        print("|---" * (1 + len(pairs) * len(judged)) + "|")
        grid = {clip: [bd(ref, cell, clip, *j) for _, ref, cell in pairs for j in judged] for clip in CLIPS}
        grid["**mean, standard clips**"] = [mean(col) for col in zip(*(grid[x] for x in STANDARD))]
        grid["**mean, all clips**"] = [mean(col) for col in zip(*(grid[x] for x in CLIPS))]
        for clip, vals in grid.items():
            print(f"| {clip} | " + " | ".join("no result" if v is None else f"{v:+.1f}" for v in vals) + " |")

    for r in rows:
        if r["kind"] == "machine":
            print(f"- {r['clip']} {r['mode']}: {r['cpu']}")
    table("BD-rate of avocet against x264's same preset, percent (positive: more bits at equal quality)",
          [(p, ("x264", p, ""), ("avocet", p, "")) for p in PRESETS])
    print("\n## Wall time of avocet over x264's same preset, at equal quality (x264 at the target bitrate; above 1: slower)\n")
    print("| clip | mode | threads | " + " | ".join(PRESETS) + " | quality off by at most |\n|---" + "|---" * 6 + "|")
    for clip in CLIPS:
        for mode in ("aq", "psnr"):
            here = [r for r in rows if (r["clip"], r["mode"]) == (clip, mode)]
            off = [abs(r["quality"] - r["wanted"]) for r in here if r["kind"] == "matched"]
            for t in THREADS:
                wall = {r["cell"]: st.median(r["wall_s_runs"]) for r in here if r["kind"] == "time" and r["threads"] == t}
                if len(wall) == len(MAIN):
                    print(f"| {clip} | {mode} | {t} | " + " | ".join(
                        f"{wall[('avocet', p, '')] / wall[('x264', p, '')]:.2f}x" for p in PRESETS) + f" | {max(off):.2f} |")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r, s = sub.add_parser("run"), sub.add_parser("report")
    r.add_argument("--clip", required=True, choices=CLIPS)
    r.add_argument("--rounds", type=int, required=True)
    r.add_argument("--out", required=True)
    s.add_argument("dir")
    a = p.parse_args()
    {"run": run, "report": report}[a.cmd](a)


if __name__ == "__main__":
    main()
