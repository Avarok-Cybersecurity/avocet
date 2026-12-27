"""The tables of bench/ci/levers.py. Times against x264 are avocet's over x264's: above 1, avocet is slower."""

import glob, json, math, os, statistics as st

import common as c
import quality as q
from bdrate import bd_rate
from gate import CRFS
from levers import CLIPS, CONFIGS, THREADS

STANDARD = CLIPS[:3]


def geomean(v):
    return math.exp(st.fmean(map(math.log, v)))


def at_target(rows, clip, mode, cell, threads):
    """The quality at the clip's target bitrate: the matched stream's, moved there along the CRF curve."""
    of = lambda kind: [r for r in rows if (r["kind"], r["clip"], r["mode"], r.get("cell")) == (kind, clip, mode, cell)]
    m = next(r for r in of("matched") if r["threads"] == (threads if cell in c.X264_PRESETS else 1))
    pts = sorted([*(r for r in of("point") if r["crf"] != m["crf"]), m], key=lambda r: r["kbps"])
    first = min(max(pts.index(m) - 1, 0), len(pts) - 3)
    return q.shifted(pts[first:first + 3], m["kbps"], m, c.TARGETS[clip])


def report(directory):
    rows = []
    for p in glob.glob(os.path.join(directory, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            rows += [json.loads(x) for x in f]
    for r in sorted((r for r in rows if r["kind"] == "machine"), key=lambda r: (r["clip"], r["mode"])):
        print(f"- {r['clip']} {r['mode']}: {r['cpu']}")
    pts = lambda clip, mode, cell: sorted((r for r in rows if (r["kind"], r["clip"], r["mode"], r.get("cell")) == ("point", clip, mode, cell)),
                                          key=lambda r: r["crf"])
    times = {(r["clip"], r["mode"], r["cell"], r["threads"]): r["ns_per_mb_runs"] for r in rows if r["kind"] == "time"}
    head = "| clip | mode | metric | " + " | ".join(CONFIGS) + " |\n|---|---|---|" + "---:|" * len(CONFIGS)
    for ref, title in (("ultrafast", "x264 ultrafast"), ("a", "a")):
        print(f"\n## BD-rate against {title}, percent (negative: fewer bits at equal quality)\n\n{head}")
        for mode in ("aq", "psnr"):
            for metric in c.MODES[mode]["metrics"]:
                every = {k: [] for k in CONFIGS}
                for clip in CLIPS:
                    for k in CONFIGS:
                        x, y = pts(clip, mode, ref), pts(clip, mode, k)
                        whole = [p["crf"] for p in x] == CRFS == [p["crf"] for p in y]
                        every[k].append(bd_rate(x, y, metric) if whole else None)
                    print(f"| {clip} | {mode} | {metric} | " + " | ".join("missing" if every[k][-1] is None else f"{every[k][-1]:+.2f}" for k in CONFIGS) + " |")
                std = {k: every[k][:len(STANDARD)] for k in CONFIGS}
                print(f"| **mean, standard clips** | {mode} | {metric} | " + " | ".join("missing" if None in v else f"**{st.fmean(v):+.2f}**" for v in std.values()) + " |")
    head = "| clip | mode | threads | " + " | ".join(CONFIGS) + " |\n|---|---|---:|" + "---:|" * len(CONFIGS)
    tables = {"Time against a at the target bitrate, percent (negative: faster), median of rounds": lambda clip, mode, t, k:
              st.median(x / y for x, y in zip(times[(clip, mode, k, t)], times[(clip, mode, "a", t)])),
              f"Time against x264 at equal quality, its speed read off its presets {', '.join(c.X264_PRESETS)}": equal_quality(rows, times),
              "Time against x264 ultrafast at the target bitrate": lambda clip, mode, t, k:
              st.median(times[(clip, mode, k, t)]) / st.median(times[(clip, mode, "ultrafast", t)])}
    for title, value in tables.items():
        shown = (lambda v: f"{100 * (v - 1):+.1f}") if "percent" in title else (lambda v: f"{v:.2f}x")
        print(f"\n## {title}\n\n{head}")
        for mode in ("aq", "psnr"):
            for t in THREADS:
                every = {k: [] for k in CONFIGS}
                for clip in [x for x in CLIPS if (x, mode, "a", t) in times]:
                    for k in CONFIGS:
                        every[k].append((clip, value(clip, mode, t, k)))
                    print(f"| {clip} | {mode} | {t} | " + " | ".join(shown(every[k][-1][1]) for k in CONFIGS) + " |")
                std = {k: [v for clip, v in every[k] if clip in STANDARD] for k in CONFIGS}
                if all(len(v) == len(STANDARD) for v in std.values()):
                    print(f"| **geometric mean, standard clips** | {mode} | {t} | " + " | ".join(f"**{shown(geomean(v))}**" for v in std.values()) + " |")
    print("\n## Calls into, and own instructions of, functions that compare pixels, per macroblock (callgrind, 1 thread)\n")
    for r in sorted((r for r in rows if r["kind"] == "calls"), key=lambda r: (r["clip"], r["cell"])):
        name = "x264 ultrafast" if r["cell"] == "ultrafast" else f"avocet {r['cell']}"
        f = sorted(r["functions"].items(), key=lambda x: -x[1][1])
        print(f"\n### {r['clip']} {r['mode']}, {name}: {r['total_per_mb']:.0f} instructions, {sum(v[1] for _, v in f):.0f} of them in {len(f)} such functions\n")
        print("| function | calls | instructions | per call |\n|---|---:|---:|---:|")
        for fn, (n, ir) in f:
            print(f"| `{fn}` | {n:.2f} | {ir:.0f} | {f'{ir / n:.0f}' if n else '-'} |")


def equal_quality(rows, times):
    def value(clip, mode, t, k):
        curve = [(at_target(rows, clip, mode, p, t), 1 / st.median(times[(clip, mode, p, t)])) for p in c.X264_PRESETS]
        speed, _, _ = q.hull(at_target(rows, clip, mode, k, t), curve, c.MODES[mode]["metrics"])
        return speed * st.median(times[(clip, mode, k, t)])
    return value
