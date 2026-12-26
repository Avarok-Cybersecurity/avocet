#!/usr/bin/env python3
"""The same-job A/B's tables (bench/ci/ab.py): per runner and mode, avocet-after over avocet-before
per cell with its band, whether their streams were identical, and each against x264 at equal
quality (bench/ci/tables.py's hull, on the same job's x264 timings).

  bench/ci/ab_report.py <results dir>
"""

import io, os, statistics, sys
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import report  # noqa: E402
import tables as t  # noqa: E402


def band(runs):
    """The interquartile range of the per-round ratios (the middle half of the rounds)."""
    if len(runs) < 4:
        return min(runs), max(runs)
    q1, _, q3 = statistics.quantiles(runs, n=4)
    return q1, q3


def against_x264(sweep, mode, times, which):
    """{(clip, preset, threads): hull cell} for one avocet build against this job's x264."""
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
           "before vs x264 | after vs x264 |", "|---|---|---:|---:|---|---|---|---|"]
    for p in pairs:
        lo, hi = band(p["ratio_runs"])
        k = (p["clip"], p["preset"], p["threads"])
        vs = [t.ratio_text(x[k], "") if k in x else "—" for x in (before, after)]
        out.append(f"| {p['clip']} | {p['preset']} | {p['threads']} | {p['ratio']:.3f} | {lo:.3f}-{hi:.3f} | "
                   f"{'yes' if p['identical'] else '**NO**'} | {vs[0]} | {vs[1]} |")
    return out + [""]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    os.environ["BENCH_RESULTS"] = sys.argv[1]
    print("## avocet after / before, same job, interleaved with x264\n")
    print("Ratio > 1: after is faster. Wall clock of the whole process, input in RAM, both builds at the "
          "same CRFs (one sweep). Band: the middle half of the per-round ratios.\n")
    for runner in report.runners_in(sys.argv[1]):
        for mode in report.JUDGED:
            print("\n".join(table(runner, mode)))


if __name__ == "__main__":
    main()
