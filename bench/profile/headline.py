#!/usr/bin/env python3
"""The profile run's headline: avocet's wall time over x264's at the matched rate, from the same job.

  bench/profile/headline.py <dir with *.json, searched recursively> <out.jsonl>

Per cell (clip, preset, mode, threads): the median untraced wall time of each encoder at its own
CRF within 2 % of the clip's target bitrate (bench/profile/run.py), and their ratio; > 1 means
avocet is slower. Idle is each encoder's unused thread time, 1 - CPU / (threads x wall), median
of the repetitions (bench/profile/clock.py). One JSONL line per cell goes to <out.jsonl>. The
Markdown tables printed: the geometric mean per preset and thread count over the standard clips
(bench/ci/clips.json "headline") and the modes, with the cells' range; then every clip by itself,
the extra ones included, which the headline mean leaves out.
"""

import glob, json, math, os, statistics, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from clock import idle_pct_runs  # noqa: E402
from report import clips, load  # noqa: E402


def subject(root):
    """The commit profiled (written by the workflow next to the cells), or None."""
    for p in sorted(glob.glob(os.path.join(root, "**", "subject.txt"), recursive=True)):
        with open(p) as f:
            return f.read().strip()
    return None


def lines(cells, commit):
    by = {(c["clip"], c["preset"], c["mode"], c["threads"], c["encoder"]): c for c in cells}
    out = []
    for (clip, preset, mode, threads, encoder), a in sorted(by.items()):
        x = by.get((clip, preset, mode, threads, "x264"))
        if encoder != "avocet" or x is None:
            continue
        idle = {e: idle_pct_runs(k["timing"], threads) for e, k in (("avocet", a), ("x264", x))}
        out.append({"schema": "profile-headline-1", "commit": commit, "clip": clip,
                    "headline": clips.CLIPS[clip]["headline"], "preset": preset, "mode": mode, "threads": threads, "cores": a["cores"],
                    "avocet_wall_s": a["timing"]["wall_s"], "x264_wall_s": x["timing"]["wall_s"],
                    "avocet_kbps": a["kbps"], "x264_kbps": x["kbps"], "target_kbps": a["target_kbps"],
                    "wall_ratio": a["timing"]["wall_s"] / x["timing"]["wall_s"],
                    **{f"{e}_idle_pct": statistics.median(v) for e, v in idle.items()},
                    **{f"{e}_idle_pct_runs": v for e, v in idle.items()}})
    return out


def geomean(values):
    return math.exp(statistics.fmean(map(math.log, values)))


def table(rows, commit):
    standard = [r for r in rows if r["headline"] == "standard"]
    names = ", ".join(sorted({r["clip"] for r in standard}))
    out = [f"## Headline: avocet wall time / x264 wall time at the matched rate (commit {commit})\n",
           "Same job, untraced runs, median of the repetitions; > 1 means avocet is slower.\n",
           "Idle: the share of threads x wall time without CPU use, mean of the cells (range over cells).\n",
           f"Standard clips in this run: {names or 'none'}.\n",
           "| preset | threads | ratio (geometric mean) | range over cells | avocet idle, % | x264 idle, % | cells |",
           "|---|---:|---:|---|---|---|---:|"]
    for key in sorted({(r["preset"], r["threads"]) for r in standard}):
        sel = [r for r in standard if (r["preset"], r["threads"]) == key]
        rs = [r["wall_ratio"] for r in sel]
        idle = [[r[f"{e}_idle_pct"] for r in sel] for e in ("avocet", "x264")]
        shown = " | ".join(f"{statistics.fmean(v):.1f} ({min(v):.1f}-{max(v):.1f})" for v in idle)
        out.append(f"| {key[0]} | {key[1]} | {geomean(rs):.2f}x | {min(rs):.2f}-{max(rs):.2f} | {shown} | {len(rs)} |")
    return "\n".join(out + [""] + per_clip(rows)) + "\n"


def per_clip(rows):
    """One row per clip: the ratio (geometric mean over the modes) per preset and thread count."""
    cols = sorted({(r["preset"], r["threads"]) for r in rows})
    out = ["### Per clip (extra clips are not in the headline mean)\n",
           "| clip | set | " + " | ".join(f"{p}, {t}t" for p, t in cols) + " |", "|---|---|" + "---:|" * len(cols)]
    shown = [k for k in clips.headline("standard") + clips.headline("extra") if any(r["clip"] == k for r in rows)]
    for clip in shown:
        cells = []
        for col in cols:
            rs = [r["wall_ratio"] for r in rows if r["clip"] == clip and (r["preset"], r["threads"]) == col]
            cells.append(f"{geomean(rs):.2f}x" if rs else "—")
        out.append(f"| {clip} | {clips.CLIPS[clip]['headline']} | " + " | ".join(cells) + " |")
    return out


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    cells = load(sys.argv[1])
    rows = lines(cells, subject(sys.argv[1]))
    if not rows:
        sys.exit(f"no avocet/x264 cell pairs under {sys.argv[1]}")
    with open(sys.argv[2], "w") as f:
        f.writelines(json.dumps(r) + "\n" for r in rows)
    print(table(rows, rows[0]["commit"]))


if __name__ == "__main__":
    main()
