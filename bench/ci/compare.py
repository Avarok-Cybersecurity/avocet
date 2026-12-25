#!/usr/bin/env python3
"""Before and after: the like-for-like tables of two CI benchmark result sets (docs/design/22-ci-bench.md).

  bench/ci/compare.py <before results dir> <after results dir>

Each directory is a downloaded set of ci-*.jsonl, as bench/ci/report.py reads. Prints, per judged
mode (aq, psnr), one row per clip, avocet preset and runner: the hull ratio and its band at 1, 4 and
16 threads (native, mt suite), in wasm Node and Chromium, and both encoders' peak memory at 1 and 16
threads, each "before -> after". Then a verdict per clip: won in a context only if won in both aq
and psnr with the same preset. The bar counts the in-capacity contexts (native 1 and 4 threads,
wasm Node and Chromium) on every runner; 16 threads oversubscribes the hosted runners and is shown,
not counted.
"""

import argparse, io, os, sys
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import report  # noqa: E402

RATIOS = [("mt", "native", 1), ("mt", "native", 4), ("mt", "native", 16),
          ("hull-wasm", "node", 1), ("hull-wasm", "chromium", 1)]
COUNTED = [k for k in RATIOS if k[2] != 16]
MEMORY = [("mt", "native", 1), ("mt", "native", 16)]


def cells_of(results):
    """{runner: {mode: {(clip, preset, suite, runtime, threads): cell}}} and the integrity problems."""
    os.environ["BENCH_RESULTS"] = results
    out, problems = {}, []
    for runner in report.runners_in(results):
        out[runner] = {}
        with redirect_stdout(io.StringIO()):
            report.runner_report(runner, problems, out[runner])
    return out, problems


def ratio(cell):
    if cell is None:
        return "—"
    star = "*" if cell["cores"] and cell.get("threads", 0) > cell["cores"] else ""
    return f"{cell['mark']}{cell['ratio']:.2f}{star} [{cell['lo']:.2f}-{cell['hi']:.2f}]"


def memory(cell, key):
    return "—" if cell is None or cell.get(key) is None else f"{cell[key]:.0f}"


def pair(before, after):
    return before if before == after else f"{before} → {after}"


def get(cells, runner, mode, clip, preset, col):
    cell = cells.get(runner, {}).get(mode, {}).get((clip, preset, *col))
    return None if cell is None else {**cell, "threads": col[2]}


def mode_table(mode, before, after, runners):
    out = [f"## Mode {mode}: judged on {', '.join(c.MODES[mode]['metrics'])}\n",
           "Ratio [band] = avocet fps / x264 fps at avocet's quality; * = more threads than the runner's vCPUs. "
           "Peak MiB = maximum resident set size; x264 at the same preset name.\n",
           "| clip | preset | runner | t1 | t4 | t16 | wasm Node | wasm Chromium | avocet MiB t1 / t16 | "
           "x264 MiB t1 / t16 |", "|---|---|---|---|---|---|---|---|---|---|"]
    for clip in c.TARGETS:
        for preset in c.AVOCET_PRESETS:
            for runner in runners:
                b = [get(before, runner, mode, clip, preset, k) for k in RATIOS]
                a = [get(after, runner, mode, clip, preset, k) for k in RATIOS]
                if not any(b + a):
                    continue
                row = [pair(ratio(x), ratio(y)) for x, y in zip(b, a)]
                for key in ("amb", "xmb"):
                    parts = [pair(memory(get(before, runner, mode, clip, preset, k), key),
                                  memory(get(after, runner, mode, clip, preset, k), key)) for k in MEMORY]
                    row.append(" / ".join(parts))
                out.append(f"| {clip} | {preset} | {runner} | " + " | ".join(row) + " |")
    return out + [""]


def wasm_default_table(before, after, runners):
    """wasm in the default mode: the only mode a tree whose wasm package has no AQ option can run."""
    cols = [k for k in RATIOS if k[0] == "hull-wasm"]
    out = ["## wasm, default mode (each encoder's preset defaults): a reference, never counted as won\n",
           "\"—\" in the aq and psnr tables' wasm columns: that tree's wasm package has no AQ or tune option, so "
           "only this mode was measured for it.\n",
           "| clip | preset | runner | wasm Node | wasm Chromium |", "|---|---|---|---|---|"]
    for clip in c.TARGETS:
        for preset in c.AVOCET_PRESETS:
            for runner in runners:
                row = [(get(before, runner, "default", clip, preset, k), get(after, runner, "default", clip, preset, k))
                       for k in cols]
                if any(x or y for x, y in row):
                    out.append(f"| {clip} | {preset} | {runner} | " +
                               " | ".join(pair(ratio(x), ratio(y)) for x, y in row) + " |")
    return out + [""]


def won(cells, runner, clip, col):
    """(won, text): the preset that wins col in both judged modes, "no", or "not measured"."""
    measured = False
    for preset in c.AVOCET_PRESETS:
        judged = [get(cells, runner, m, clip, preset, col) for m in report.JUDGED]
        if all(judged):
            measured = True
            if all(x["ok"] for x in judged):
                return True, preset
    return False, "no" if measured else "not measured"


def verdict(before, after, runners):
    names = {("mt", "native", 1): "t1", ("mt", "native", 4): "t4", ("mt", "native", 16): "t16*",
             ("hull-wasm", "node", 1): "Node", ("hull-wasm", "chromium", 1): "Chromium"}
    out = ["## Verdict per clip (won = faster at equal quality in both aq and psnr, same preset)\n",
           "Each context: the winning preset or no, before → after. Meets the bar: won in t1, t4, Node and "
           "Chromium on every runner (t16 oversubscribes and is not counted).\n",
           "| clip | runner | " + " | ".join(names[k] for k in RATIOS) + " | meets the bar |",
           "|---|---|" + "---|" * len(RATIOS) + "---|"]
    for clip in c.TARGETS:
        bars = {"before": True, "after": True}
        rows = []
        for runner in runners:
            row = []
            for col in RATIOS:
                wb, wa = won(before, runner, clip, col), won(after, runner, clip, col)
                row.append(pair(wb[1], wa[1]))
                if col in COUNTED:
                    bars["before"] &= wb[0]
                    bars["after"] &= wa[0]
            rows.append((runner, row))
        if not any(get(x, r, m, clip, p, col) for x in (before, after) for r in runners for m in report.JUDGED
                   for p in c.AVOCET_PRESETS for col in RATIOS):
            continue
        bar = pair("yes" if bars["before"] else "no", "yes" if bars["after"] else "no")
        out += [f"| {clip} | {runner} | " + " | ".join(row) + f" | {bar} |" for runner, row in rows]
    return out + [""]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("before")
    p.add_argument("after")
    a = p.parse_args()
    before, pb = cells_of(a.before)
    after, pa = cells_of(a.after)
    runners = sorted(set(before) | set(after))
    lines = []
    for mode in report.JUDGED:
        lines += mode_table(mode, before, after, runners)
    lines += wasm_default_table(before, after, runners)
    lines += verdict(before, after, runners)
    print("\n".join(lines))
    problems = [f"before: {x}" for x in pb] + [f"after: {x}" for x in pa]
    if problems:
        print("### Integrity failures\n\n" + "\n".join(f"- {x}" for x in problems))
        sys.exit(1)


if __name__ == "__main__":
    main()
