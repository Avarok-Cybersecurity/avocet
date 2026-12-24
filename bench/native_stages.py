#!/usr/bin/env python3
"""Buckets a profile_summary.py "self %" listing into encoder stages (19-native-record).

  bench/profile_summary.py p.json.gz 400 > p.txt; bench/native_stages.py p.txt [q.txt ...]

Each self-time function is charged to the first stage whose pattern its name contains;
the rest is "other". Prints one column per listing.
"""

import re, sys

STAGES = [
    ("SAD", ["kernels::sad", "simd::sad", "sad16", "sad8", "sad_x"]),
    ("SATD", ["satd"]),
    ("motion search (rest)", ["inter::search", "inter::refine", "analysis::motion", "mvpred", "bmb", "bpred::luma"]),
    ("sub-pel interpolation / MC", ["interp", "chroma_mc", "bpred::pixels", "predict_mb", "simd::avg", "simd::hpel", "simd::mc"]),
    ("intra prediction + decision", ["intra::", "luma16", "luma4", "luma8", "analysis::chroma::choose", "analyse_mb_with",
                                     "decide::", "neighbours", "simd::pred"]),
    ("DCT / quant / recon", ["transform::", "inter_code", "block_levels", "component_levels", "encode_pred",
                             "codes_nothing", "analysis::block", "simd::dct", "simd::quant", "simd::idct"]),
    ("deblock", ["deblock"]),
    ("entropy (CAVLC / CABAC)", ["entropy::", "bitstream::"]),
    ("rate control / lowres", ["ratecontrol", "frame_cost"]),
    ("copies / allocation", ["memmove", "memset", "memcpy", "madvise", "mach_vm", "put_block", "fill_from", "RefPicture>::new",
                             "Picture>::new", "pad_row", "free", "malloc"]),
]


def parse(path):
    out = {}
    lines = open(path).read().split("\n")
    i = lines.index("self %  function") + 1
    while i < len(lines) and lines[i].strip():
        m = re.match(r"\s*([\d.]+)\s+(.*)", lines[i])
        out[m.group(2)] = out.get(m.group(2), 0) + float(m.group(1))
        i += 1
    return out


def bucket(fns):
    tot = {name: 0.0 for name, _ in STAGES} | {"other": 0.0}
    for fn, pct in fns.items():
        stage = next((name for name, pats in STAGES if any(p in fn for p in pats)), "other")
        tot[stage] += pct
    return tot


def main():
    cols = [(p.rsplit("/", 1)[-1].removesuffix(".txt"), bucket(parse(p))) for p in sys.argv[1:]]
    print("| stage | " + " | ".join(c for c, _ in cols) + " |")
    print("|---|" + "---:|" * len(cols))
    for name in [n for n, _ in STAGES] + ["other"]:
        print(f"| {name} | " + " | ".join(f"{t[name]:.1f}" for _, t in cols) + " |")


if __name__ == "__main__":
    main()
