#!/usr/bin/env python3
"""WP9 round 4: round 3's hull, lossless and thread measurements (bench/wp9r3_hull.py,
wp9r3_lossless.py, wp9r3_threads.py), unchanged, writing to bench/results/wp9r4-*.jsonl.

  bench/wp9r4_run.py hull sweep|time|report ...   (wp9r3_hull.py's arguments)
  bench/wp9r4_run.py lossless ...                 (wp9r3_lossless.py's)
  bench/wp9r4_run.py threads ...                  (wp9r3_threads.py's; reads wp9r4-hull.jsonl)
"""

import os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wp9r3_hull  # noqa: E402
from wp9 import ROOT  # noqa: E402

RESULTS = os.path.join(ROOT, "bench/results")
HULL = os.path.join(RESULTS, "wp9r4-hull.jsonl")

if __name__ == "__main__":
    what, sys.argv = sys.argv[1], [sys.argv[0], *sys.argv[2:]]
    if what == "hull":
        wp9r3_hull.OUT = HULL
        wp9r3_hull.main()
    elif what == "lossless":
        import wp9r3_lossless  # noqa: E402

        wp9r3_hull.OUT = os.path.join(RESULTS, "wp9r4-lossless.jsonl")
        wp9r3_lossless.main()
    elif what == "threads":
        import wp9r3_threads  # noqa: E402

        wp9r3_hull.OUT, wp9r3_threads.SWEEP = os.path.join(RESULTS, "wp9r4-threads.jsonl"), HULL
        wp9r3_threads.main()
    else:
        sys.exit(f"unknown measurement {what}")
