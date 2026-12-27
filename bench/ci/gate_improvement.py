"""The gate's "improvement" verdict (bench/ci/gate.py, stream-changes/README.md): for a preset that
is still behind x264, a change that improves its quality for what it costs.

A preset passes only if
  (a) BD-rate of after against before improves on the mean of the standard clips in every metric of
      METRICS, and no standard clip is worse than WORST in any of them; and
  (b) speed at equal quality against x264 (bench/ci/ab_report.py's hull, this run's ab jobs on
      RUNNER) does not fall by more than SLOWER: the geometric mean of after's ratio over before's,
      over the standard clips, both modes and every thread count of THREADS.
A missing cell fails. The other metrics are shown and not judged.
"""

import math, os, statistics

import ab_report
import common as c
from bdrate import bd_rate
from clips import headline

METRICS = ("vmaf", "psnr_y")
# Percent. The encodes are deterministic, so this is the uncertainty of the BD-rate itself: gate.py's
# cubic fit and a piecewise linear one differ by at most 0.54 (vmaf) and 0.26 (psnr_y) over the 24
# avocet-against-avocet cells of bench-ab run 52032551406.
WORST = 0.6
# Percent. The timing noise of a mean over the standard clips on GitHub's runners.
SLOWER = 1.0
RUNNER = "ubuntu-24.04"
THREADS = (1, 4)


def quality(points, modes, clips, preset, crfs):
    """[(mode, metric, clip, BD-rate of after against before or None)]; points(mode, clip, preset, encoder)."""
    out = []
    for mode in modes:
        for clip in clips:
            before, after = (points(mode, clip, preset, e) for e in ("avocet", "avocet-after"))
            whole = all([p["crf"] for p in pts] == crfs for pts in (before, after))
            for metric in c.MODES[mode]["metrics"]:
                out.append((mode, metric, clip, bd_rate(before, after, metric) if whole else None))
    return out


def speed(directory, modes, clips, preset):
    """[(mode, clip, threads, before's ratio against x264, after's)], None where the run has no such cell."""
    os.environ["BENCH_RESULTS"] = directory
    out = []
    for mode in modes:
        sweep, lines = c.read("hull-1t", RUNNER, mode, "all"), c.read("ab", RUNNER, mode, "all")
        times = [x for x in lines if x.get("kind") == "time"]
        cells = [ab_report.against_x264(sweep, mode, times, e) if times else {} for e in ("avocet", "avocet-after")]
        for clip in clips:
            for threads in THREADS:
                out.append((mode, clip, threads, *((x.get((clip, preset, threads)) or {}).get("ratio") or None for x in cells)))
    return out


def geomean(values):
    return math.exp(statistics.fmean(map(math.log, values)))


def judge(bd, ratios):
    """The reasons one preset fails; none: it passes."""
    why = []
    for metric in METRICS:
        got = [(clip, v) for _, m, clip, v in bd if m == metric]
        if not got or any(v is None for _, v in got):
            why.append(f"{metric}: a cell is missing")
            continue
        mean = statistics.fmean(v for _, v in got)
        if mean >= 0:
            why.append(f"{metric}: the mean BD-rate against before is {mean:+.2f} %, not an improvement")
        why += [f"{metric}: {clip} is {v:+.2f} % worse than before, over the {WORST} % allowed" for clip, v in got if v > WORST]
    if not ratios or any(b is None or a is None for *_, b, a in ratios):
        return why + ["speed at equal quality: a cell is missing"]
    fall = 100 * (1 - geomean([a / b for *_, b, a in ratios]))
    if fall > SLOWER:
        why.append(f"speed at equal quality against x264 falls by {fall:.2f} % on the mean, over the {SLOWER} % allowed")
    return why


def report(preset, bd, ratios):
    """Prints the preset's tables and returns the reasons it fails."""
    shown = lambda v: "missing" if v is None else f"{v:+.2f} %"
    print(f"### {preset}: BD-rate of after against before (negative: fewer bits at equal quality)\n")
    print("| mode | metric | clip | BD-rate | judged |\n|---|---|---|---:|---|")
    for mode, metric, clip, v in bd:
        print(f"| {mode} | {metric} | {clip} | {shown(v)} | {'yes' if metric in METRICS else 'no'} |")
    for metric in dict.fromkeys(m for _, m, _, _ in bd):
        got = [v for _, m, _, v in bd if m == metric]
        print(f"| | {metric} | **mean** | {shown(None if None in got else statistics.fmean(got))} | {'yes' if metric in METRICS else 'no'} |")
    print(f"\n### {preset}: speed at equal quality against x264 on {RUNNER} (above 1: faster than x264)\n")
    print("| mode | clip | threads | before | after | after / before |\n|---|---|---:|---:|---:|---:|")
    for mode, clip, threads, b, a in ratios:
        vals = (f"{b:.3f} | {a:.3f} | {a / b:.3f}") if a and b else "missing | missing | missing"
        print(f"| {mode} | {clip} | {threads} | {vals} |")
    for name, sel in [*((f"{t}", (t,)) for t in THREADS), ("all (judged)", THREADS)]:
        got = [(b, a) for _, _, t, b, a in ratios if t in sel]
        whole = got and all(a and b for b, a in got)
        print(f"| | **geometric mean** | {name} | | | {f'{geomean([a / b for b, a in got]):.4f}' if whole else 'missing'} |")
    why = judge(bd, ratios)
    print(f"\n{preset}: {'pass' if not why else 'FAIL: ' + '; '.join(why)}.\n")
    return why
