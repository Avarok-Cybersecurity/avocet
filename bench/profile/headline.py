#!/usr/bin/env python3
"""The profile run's headline: avocet's wall time over x264's at the matched rate, from the same job.

  bench/profile/headline.py <dir with *.json, searched recursively> <out.jsonl>

Per cell (clip, preset, mode, threads): the median untraced wall time of each encoder at its own
CRF within 2 % of the clip's target bitrate (bench/profile/run.py), and their ratio; > 1 means
avocet is slower. One JSONL line per cell goes to <out.jsonl>; the Markdown table printed is the
geometric mean per preset and thread count over clips and modes, with the cells' range.
"""

import glob, json, math, os, statistics, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from report import load  # noqa: E402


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
        out.append({"schema": "profile-headline-1", "commit": commit, "clip": clip, "preset": preset,
                    "mode": mode, "threads": threads, "cores": a["cores"],
                    "avocet_wall_s": a["timing"]["wall_s"], "x264_wall_s": x["timing"]["wall_s"],
                    "avocet_kbps": a["kbps"], "x264_kbps": x["kbps"], "target_kbps": a["target_kbps"],
                    "wall_ratio": a["timing"]["wall_s"] / x["timing"]["wall_s"]})
    return out


def table(rows, commit):
    out = [f"## Headline: avocet wall time / x264 wall time at the matched rate (commit {commit})\n",
           "Same job, untraced runs, median of the repetitions; > 1 means avocet is slower.\n",
           "| preset | threads | ratio (geometric mean) | range over cells | cells |", "|---|---:|---:|---|---:|"]
    for key in sorted({(r["preset"], r["threads"]) for r in rows}):
        rs = [r["wall_ratio"] for r in rows if (r["preset"], r["threads"]) == key]
        gm = math.exp(statistics.fmean(map(math.log, rs)))
        out.append(f"| {key[0]} | {key[1]} | {gm:.2f}x | {min(rs):.2f}-{max(rs):.2f} | {len(rs)} |")
    return "\n".join(out) + "\n"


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
