#!/usr/bin/env python3
"""The same-job A/B's tables (bench/ci/ab.py): per runner and mode, avocet-after over avocet-before
per cell with its band, whether their streams were identical, and each against x264 at equal
quality (bench/ci/tables.py's hull, on the same job's x264 timings). When after was swept on its
own (hull.py sweep --with-after: its streams differ), its hull uses its own points, and each judged
metric's after - before difference at the target bitrate is shown. Then the geometric mean of
after / before per preset and thread count, and each build's best and worst cell against x264.

  bench/ci/ab_report.py <results dir>
"""

import io, math, os, statistics, sys
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import quality as q  # noqa: E402
import report  # noqa: E402
import tables as t  # noqa: E402


def band(runs):
    """The interquartile range of the per-round ratios (the middle half of the rounds)."""
    if len(runs) < 4:
        return min(runs), max(runs)
    q1, _, q3 = statistics.quantiles(runs, n=4)
    return q1, q3


def swept_as_avocet(sweep, which):
    """The sweep as the hull reads it for one build: which's own points as avocet's when it was
    swept, else before's (both builds then share before's CRFs and streams)."""
    if which == "avocet" or not any(p.get("encoder") == which for p in sweep):
        return [p for p in sweep if p.get("encoder") != "avocet-after"]
    return [p for p in sweep if p.get("encoder") not in ("avocet", which)] + \
        [{**p, "encoder": "avocet"} for p in sweep if p.get("encoder") == which]


def quality_gap(sweep, mode, clip, preset):
    """After - before per judged metric at the clip's target bitrate, '' if after shares before's sweep."""
    if not any(p.get("encoder") == "avocet-after" for p in sweep):
        return ""
    try:
        b, a = (q.at_target(q.latest_three(sweep, e, clip, preset), c.TARGETS[clip])
                for e in ("avocet", "avocet-after"))
    except ValueError:
        return "floor"
    return ", ".join(f"{m} {a[m] - b[m]:+.3f}" for m in c.MODES[mode]["metrics"])


def against_x264(sweep, mode, times, which):
    """{(clip, preset, threads): hull cell} for one avocet build against this job's x264."""
    sweep = swept_as_avocet(sweep, which)
    lines = [x for x in times if x["encoder"] == "x264"] + \
        [{**x, "encoder": "avocet"} for x in times if x["encoder"] == which]
    cells = {}
    with redirect_stdout(io.StringIO()):
        t.suite_table("ab", "ab", mode, sweep, lines, [], cells)
    return {(k[0], k[1], k[4]): v for k, v in cells.items()}


def table(runner, mode):
    sweep = c.read("hull-1t", runner, mode, "all")
    lines = c.read("ab", runner, mode, "all")
    times = [x for x in lines if x.get("kind") == "time"]
    pairs = [x for x in lines if x.get("kind") == "pair"]
    if not pairs:
        return []
    before, after = against_x264(sweep, mode, times, "avocet"), against_x264(sweep, mode, times, "avocet-after")
    out = [f"### {runner}, mode {mode}: {t.env_line(lines)}\n",
           "| clip | preset | threads | after / before (median of rounds) | band (IQR) | streams identical | "
           "after - before quality at the target | before vs x264 | after vs x264 |",
           "|---|---|---:|---:|---|---|---|---|---|"]
    for p in pairs:
        lo, hi = band(p["ratio_runs"])
        k = (p["clip"], p["preset"], p["threads"])
        vs = [t.ratio_text(x[k], "") if k in x else "—" for x in (before, after)]
        out.append(f"| {p['clip']} | {p['preset']} | {p['threads']} | {p['ratio']:.3f} | {lo:.3f}-{hi:.3f} | "
                   f"{'yes' if p['identical'] else '**NO**'} | {quality_gap(sweep, mode, *k[:2])} | "
                   f"{vs[0]} | {vs[1]} |")
    return out + [""] + summary(pairs, before, after)


def summary(pairs, before, after):
    """Geometric mean of after / before per preset and threads; each build's best and worst hull cell."""
    out = ["| preset | threads | geometric mean after / before | cells |", "|---|---:|---:|---:|"]
    for preset in c.AVOCET_PRESETS:
        for threads in sorted({p["threads"] for p in pairs}):
            rs = [p["ratio"] for p in pairs if (p["preset"], p["threads"]) == (preset, threads)]
            if rs:
                out.append(f"| {preset} | {threads} | {math.exp(statistics.fmean(map(math.log, rs))):.3f} | {len(rs)} |")
    for name, cells in (("before", before), ("after", after)):
        ranked = sorted(cells.items(), key=lambda kv: kv[1]["ratio"])
        if ranked:
            (lo_k, lo), (hi_k, hi) = ranked[0], ranked[-1]
            out.append(f"\n{name} vs x264: best {hi_k[0]} {hi_k[1]} t{hi_k[2]} {t.ratio_text(hi, '')}, "
                       f"worst {lo_k[0]} {lo_k[1]} t{lo_k[2]} {t.ratio_text(lo, '')}")
    return out + [""]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    os.environ["BENCH_RESULTS"] = sys.argv[1]
    print("## avocet after / before, same job, interleaved with x264\n")
    print("Ratio > 1: after is faster. Wall clock of the whole process, input in RAM, both builds at the "
          "same CRFs (one sweep), or, when their streams differ, each at its own CRFs at the target bitrate. "
          "Band: the middle half of the per-round ratios.\n")
    for runner in report.runners_in(sys.argv[1]):
        for mode in report.JUDGED:
            print("\n".join(table(runner, mode)))


if __name__ == "__main__":
    main()
