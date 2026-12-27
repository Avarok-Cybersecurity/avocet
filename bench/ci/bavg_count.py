#!/usr/bin/env python3
"""Instructions and time of two driver builds, before and after, in one job: <clip> <crf> <mbs per frame> <before tree>."""

import json, os, re, statistics, subprocess, sys

clip, crf, mbs, before = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
DRIVER = "bench/drivers/avocet/target/release/avocet-bench-driver"
BIN = {"before": f"{before}/{DRIVER}", "after": f"./{DRIVER}"}
print(f"# {clip}\n\n" + re.search(r"model name.*", open("/proc/cpuinfo").read()).group(0), flush=True)


def run(which, frames, preset, pre=()):
    p = subprocess.run([*pre, BIN[which], clip, str(frames), preset, f"crf{crf}", f"{which}.264", "--aq-mode", "1"],
                       check=True, capture_output=True, text=True)
    return json.loads(p.stdout)


for preset in ("ultrafast", "superfast"):
    ir, ns = {}, {"before": [], "after": []}
    for r in range(15):
        for w in (("before", "after"), ("after", "before"))[r % 2]:
            ns[w].append(run(w, 120, preset)["encode_s"] * 1e9 / 120 / mbs)
    same = open("before.264", "rb").read() == open("after.264", "rb").read()
    print(f"\n## {preset}: 120-frame streams {'identical' if same else 'DIFFER'}\n\n| | before | after | change |\n|---|---:|---:|---:|")
    med = {w: statistics.median(v) for w, v in ns.items()}
    low = {w: min(v) for w, v in ns.items()}
    diffs = [a - b for a, b in zip(ns["after"], ns["before"])]
    print(f"| ns/MB, median of 15 | {med['before']:.0f} | {med['after']:.0f} | {med['after'] - med['before']:+.0f} |")
    print(f"| ns/MB, least | {low['before']:.0f} | {low['after']:.0f} | {low['after'] - low['before']:+.0f} |")
    print(f"| paired change, median and quartiles | | | {statistics.quantiles(diffs, n=4)} |")
    for w in BIN:
        run(w, 30, preset, ("valgrind", "--tool=callgrind", f"--callgrind-out-file={w}.cg"))
        text = subprocess.run(["callgrind_annotate", "--threshold=100", f"{w}.cg"], check=True, capture_output=True, text=True).stdout
        total = int(re.search(r"([\d,]+)\s.*PROGRAM TOTALS", text).group(1).replace(",", ""))
        fns = {}
        for l in text.splitlines():
            m = re.match(r"\s*([\d,]+)\s.*?\S+:(.+?)(?: \[|$)", l)
            if m and "PROGRAM" not in l:
                k = next((s for s in ("predict_luma", "predict_chroma", "bpred::", "avg2", "mem", "analyse_with") if s in m.group(2)), None)
                if k:
                    fns[k] = fns.get(k, 0) + int(m.group(1).replace(",", ""))
        ir[w] = {"total": total, **fns}
    for k in sorted(set(ir["before"]) | set(ir["after"])):
        a, b = (ir[w].get(k, 0) / 30 / mbs for w in ("before", "after"))
        print(f"| Ir/MB, {k} | {a:.0f} | {b:.0f} | {b - a:+.0f} |", flush=True)

print("\n## The driver's own input read\n\n| buffer, bytes | read ns/MB, median of 15 |\n|---:|---:|")
for buf in (1 << 20, 1 << 12):
    ns = []
    for _ in range(15):
        p = subprocess.run([BIN["after"], clip, "120", "ultrafast", f"crf{crf}", "r.264", "--aq-mode", "1"], check=True,
                           capture_output=True, text=True, env=dict(os.environ, AVOCET_EXP_BUF=str(buf)))
        ns.append(float(re.search(r"read_s ([0-9.]+)", p.stderr).group(1)) * 1e9 / 120 / mbs)
    print(f"| {buf} | {statistics.median(ns):.1f} |")
