#!/usr/bin/env python3
"""B-frames round (design 18): round 3's hull (bench/wp9r3_hull.py), unchanged, writing to
bench/results/bframes-hull.jsonl. x264's sweep points are round 4's (same x264 binary),
copied once with `reused_from`; avocet's rows are re-swept and every cell is re-timed.

  bench/bframes_run.py reuse                      (copy round 4's x264 points)
  bench/bframes_run.py hull sweep|time|report ... (wp9r3_hull.py's arguments)
"""

import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wp9r3_hull  # noqa: E402
from wp9 import ROOT  # noqa: E402

RESULTS = os.path.join(ROOT, "bench/results")
HULL = os.path.join(RESULTS, "bframes-hull.jsonl")
ROUND4 = "bench/results/wp9r4-hull.jsonl"

if __name__ == "__main__":
    what, sys.argv = sys.argv[1], [sys.argv[0], *sys.argv[2:]]
    if what == "reuse":
        if os.path.exists(HULL):
            sys.exit(f"{HULL} exists: the x264 points are copied once")
        with open(os.path.join(ROOT, ROUND4)) as src, open(HULL, "w") as out:
            for line in src:
                p = json.loads(line)
                if p["kind"] == "point" and p["encoder"] == "x264":
                    out.write(json.dumps({**p, "reused_from": ROUND4}) + "\n")
    elif what == "hull":
        wp9r3_hull.OUT = HULL
        wp9r3_hull.main()
    else:
        sys.exit(f"unknown measurement {what}")
