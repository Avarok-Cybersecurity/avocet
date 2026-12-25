"""Per-row costs of avocet's frame-thread driver, read from a reduced trace.

A trace line is: kind, frame, row, thread-CPU nanoseconds (tab separated, gzip). The traces were
taken at 8af1e5d with 2 threads, 720p clips except pedestrian (1080p), 120 frames, on an M3 Max.
Costs are returned in microseconds.
"""
import collections, gzip


def load_costs(path):
    kinds, rowc, frc = {}, collections.defaultdict(lambda: collections.defaultdict(dict)), collections.defaultdict(dict)
    glob = collections.defaultdict(list)
    for l in gzip.open(path, "rt"):
        k, f, r, c = l.rstrip("\n").split("\t")
        f, r, c = int(f), int(r), int(c) / 1000.0
        if k.startswith("kind_"):
            kinds[f] = k[-1]
        elif k in ("a_row", "a_hand", "f_put", "f_deblock", "f_publish", "f_entropy"):
            rowc[f][k][r] = rowc[f][k].get(r, 0.0) + c
        elif k in ("b_code", "f_finish", "f_assemble", "a_aq"):
            frc[f][k] = c
        elif k in ("l_lowres", "l_cost", "m_convert", "m_admit", "m_commit_out"):
            glob[k].append(c)
    rows = 1 + max(r for f in rowc for r in rowc[f]["a_row"])
    frames = []
    for f in sorted(kinds):
        d = {"kind": kinds[f]}
        if kinds[f] == "B":
            d["b"] = frc[f]["b_code"]
        else:
            for k in ("a_row", "a_hand", "f_put", "f_publish", "f_entropy"):
                d[k] = [rowc[f][k].get(r, 0.0) for r in range(rows)]
            d["f_deblock"] = [rowc[f]["f_deblock"].get(r, 0.0) for r in range(rows + 1)]
            d["f_finish"], d["f_assemble"] = frc[f]["f_finish"], frc[f]["f_assemble"]
        frames.append(d)
    med = lambda v: sorted(v)[len(v) // 2]
    g = {k: med(v) for k, v in glob.items()}
    return {"rows": rows, "frames": frames, "g": g}
