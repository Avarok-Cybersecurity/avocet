#!/usr/bin/env python3
"""Tables from run.py's files: medians over the repeats, with the spread. usage: report.py <file.jsonl>..."""

import json, statistics, sys

rows = [json.loads(line) for path in sys.argv[1:] for line in open(path)]


def med(values):
    return statistics.median(values)


def spread(values):
    return f"{med(values):.0f} ({min(values):.0f}-{max(values):.0f})"


for job in sorted({(r["machine"], r["cpu"], r["clip"]) for r in rows}):
    mine = [r for r in rows if (r["machine"], r["cpu"], r["clip"]) == job]
    read = med([r["ns"] for r in mine if r["kind"] == "read"])
    print(f"\n## {' | '.join(job)}\nreading the clip: {read:.0f} ns per area")
    for crf in sorted({r["crf"] for r in mine if "crf" in r}):
        floor = [r for r in mine if r["kind"] == "floor" and r["crf"] == crf]
        svt = {p: [r for r in mine if r["kind"] == "svt" and r["crf"] == crf and r["preset"] == p] for p in (8, 10)}
        total = med([r["sum"] for r in floor])
        parts = ", ".join(f"{k} {med([r['ns'][k] for r in floor]):.0f}" for k in floor[0]["ns"])
        print(f"CRF {crf}: floor {spread([r['sum'] for r in floor])} [{floor[0]['isa']}, {len(floor)} repeats]\n  {parts}")
        f = floor[0]
        print(f"  bytes/area {f['bytes_per_area']}, intra {f['intra']}, empty {f['empty']}, PSNR {f['psnr_y']}, "
              f"half samples by averages {med([r['averages_ns'] for r in floor]):.0f}")
        for p, s in svt.items():
            whole = med([r["ns"] for r in s])
            print(f"  SVT-AV1 p{p}: {spread([r['ns'] for r in s])}, bytes/area {s[0]['bytes_per_area']:.3f}; "
                  f"floor is {total / whole:.0%} of it, {total / (whole - read):.0%} without reading")
        for size in ("4", "8", "16", "32"):
            ns = {k: med([r["sizes"][size]["ns"][k] for r in floor]) for k in f["sizes"][size]["ns"]}
            print(f"  luma {size}x{size}: " + ", ".join(f"{k} {v:.0f}" for k, v in ns.items()))
