#!/usr/bin/env python3
"""Area tables of a profile run (bench/profile/run.py's JSON cells), as Markdown.

  bench/profile/report.py <dir with *.json, searched recursively> > report.md

Per clip set (bench/ci/clips.json "headline": the standard clips, then the extra ones), preset and
thread count, summed over clips and modes: instructions (callgrind) and time per
area for avocet and x264, their ratio, each area's share of the encoder's total, and the gap
(avocet's cost minus x264's) as a share of avocet's total, by which the rows are ranked.
Time: the perf cpu-clock shares scaled to the untraced runs' CPU time; at more than one thread
the core time nobody used (threads x wall - CPU) is added to "threading sync and idle", so that
shares are of threads x wall time.
"""

import collections, glob, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "ci")]
import clips  # noqa: E402
import closures  # noqa: E402
from areas import AREAS  # noqa: E402

SYNC = "threading sync and idle"


def load(root):
    cells = []
    for p in sorted(glob.glob(os.path.join(root, "**", "*.json"), recursive=True)):
        with open(p) as f:
            c = json.load(f)
        if c.get("schema") == "profile-1":
            cells.append(c)
    return cells


def time_areas(c):
    t, perf = c["timing"], c["perf"]
    n = perf["total"] or 1
    out = {a: t["cpu_s"] * v / n for a, v in perf["areas"].items()}
    out[SYNC] += max(0.0, c["threads"] * t["wall_s"] - t["cpu_s"])
    return out


def sums(cells, key):
    out = {"avocet": collections.Counter(), "x264": collections.Counter()}
    for c in cells:
        vals = c["callgrind"]["areas"] if key == "ir" else time_areas(c)
        out[c["encoder"]].update(vals)
    return out


def pct(v, total):
    return f"{100 * v / total:.1f} %" if total else "—"


def table(cells, key, unit):
    s = sums(cells, key)
    av, xx = s["avocet"], s["x264"]
    ta, tx = sum(av.values()), sum(xx.values())
    rows = sorted(AREAS, key=lambda a: -(av[a] - xx[a]))
    scale, fmt = (1e9, "{:.2f}") if key == "ir" else (1.0, "{:.2f}")
    lines = [f"| rank | area | avocet {unit} | x264 {unit} | avocet / x264 | avocet share | x264 share | gap, % of avocet total |",
             "|---:|---|---:|---:|---:|---:|---:|---:|"]
    for i, a in enumerate(rows, 1):
        ratio = f"{av[a] / xx[a]:.2f}x" if xx[a] else "—"
        lines.append(f"| {i} | {a} | {fmt.format(av[a] / scale)} | {fmt.format(xx[a] / scale)} | {ratio} | "
                     f"{pct(av[a], ta)} | {pct(xx[a], tx)} | {pct(av[a] - xx[a], ta)} |")
    lines.append(f"| | **total** | {fmt.format(ta / scale)} | {fmt.format(tx / scale)} | "
                 f"{ta / tx:.2f}x | | | {pct(ta - tx, ta)} |" if tx else "")
    return "\n".join(lines)


def cells_table(cells):
    lines = ["| clip | preset | mode | threads | encoder | CRF | kbit/s | fps (wall) | CPU / wall | G Ir (callgrind frames) | blocked in futex, s (calls) |",
             "|---|---|---|---:|---|---:|---:|---:|---:|---:|---:|"]
    for c in sorted(cells, key=lambda c: (c["preset"], c["threads"], c["clip"], c["mode"], c["encoder"])):
        t = c["timing"]
        fx = (c.get("blocked") or {}).get("futex")
        futex = "%.2f (%d)" % (fx["seconds"], fx["calls"]) if fx else "—"
        lines.append(f"| {c['clip']} | {c['preset']} | {c['mode']} | {c['threads']} | {c['encoder']} | {c['crf']:.2f} | "
                     f"{c['kbps']:.0f} | {c['frames'] / t['wall_s']:.1f} | {t['cpu_s'] / t['wall_s']:.2f} | "
                     f"{c['callgrind']['total'] / 1e9:.2f} ({c['callgrind']['frames']}) | "
                     f"{futex} |")
    return "\n".join(lines)


def top_functions(cells, encoder, source, n=40):
    tot = collections.Counter()
    grand = 0
    for c in cells:
        if c["encoder"] != encoder:
            continue
        s = c[source]
        grand += s["total"]
        for t in s["top"]:
            tot[(t["area"], t["function"], t["file"])] += t["cost"]
    lines = ["| share | area | function | file |", "|---:|---|---|---|"]
    for (a, fn, fl), v in tot.most_common(n):
        lines.append(f"| {pct(v, grand)} | {a} | `{fn[:90]}` | {fl} |")
    return "\n".join(lines)


def main():
    cells = load(sys.argv[1])
    if not cells:
        sys.exit(f"no profile cells under {sys.argv[1]}")
    env = next((c for c in cells if c["encoder"] == "x264"), cells[0])
    print("# Function-level profile: avocet against x264\n")
    print(f"Cores: {env['cores']}; x264 CPU capabilities: {env.get('x264_cpu')}; "
          f"hardware counters: {'available' if any(c.get('counters') for c in cells) else 'not available (no PMU)'}.\n")
    kind = {c["clip"]: clips.CLIPS[c["clip"]]["headline"] for c in cells}
    groups = sorted({(kind[c["clip"]] != "standard", c["preset"], c["threads"]) for c in cells})
    for extra, preset, threads in groups:
        sel = [c for c in cells if (kind[c["clip"]] != "standard", c["preset"], c["threads"]) == (extra, preset, threads)]
        names = sorted({c["clip"] for c in sel})
        modes = sorted({c["mode"] for c in sel})
        print(f"## {preset}, {threads} thread{'s' if threads > 1 else ''} ({', '.join(names)}; modes {', '.join(modes)})\n")
        print("### Instructions (callgrind, G Ir summed over cells)\n")
        print(table(sel, "ir", "G Ir") + "\n")
        print("### Time (cpu-clock samples scaled to untraced CPU time, plus idle core time; seconds summed over cells)\n")
        print(table(sel, "time", "s") + "\n")
    print("## Cells\n")
    print(cells_table(cells) + "\n")
    print("## Closures of avocet_simd compiled as separate functions (one thread, mean over cells)\n")
    print(closures.table(cells) + "\n")
    print("## Intra search: prediction, distortion and mode trials, every symbol (one thread, mean over cells)\n")
    print("perf: the innermost inlined function of each sample; callgrind: the compiled function.\n")
    print(closures.table(cells, "intra") + "\n")
    for enc in ("avocet", "x264"):
        for src in ("callgrind", "perf"):
            print(f"## Top functions, {enc}, {src} (all cells)\n")
            print(top_functions(cells, enc, src) + "\n")


if __name__ == "__main__":
    main()
