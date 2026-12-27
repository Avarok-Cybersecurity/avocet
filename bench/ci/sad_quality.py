#!/usr/bin/env python3
"""Quality of a stream change on the standard clips and johnny, against x264 and avocet before it
(a one-off measurement beside bench-ab.yml's gate, which covers the standard clips and x264 only).

  AB_AFTER_DRIVER=<after build> bench/ci/sad_quality.py sweep --clip <id> --presets "<p ...>" --out <jsonl>   BENCH_MODE
  bench/ci/sad_quality.py report <dir> --presets "<p ...>"

sweep: x264, avocet (this tree) and avocet-after at each preset and gate.py's CRFs, one thread,
scored. report: BD-rate of after and of before against x264, and of after against before, for the
metrics each mode judges; per preset, whether after is at most 0 against x264 in every cell.
"""

import argparse, glob, json, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
from bdrate import bd_rate  # noqa: E402
from gate import CRFS, JUDGED_MODES, presets  # noqa: E402

CLIPS = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f", "johnny_720p60"]
ENCODERS = ("x264", "avocet", "avocet-after")


def sweep(a):
    path = c.clip_path(a.clip)
    _, _, fps = c.y4m_info(path)
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        s = os.path.join(tmp, "s.264")
        for preset in presets(a.presets):
            for encoder in ENCODERS:
                for crf in CRFS:
                    c.encode(encoder, path, preset, crf, 1, s)
                    line = {"mode": c.mode(), "clip": a.clip, "preset": preset, "encoder": encoder, "crf": crf,
                            "kbps": c.kbps_of(os.path.getsize(s), c.FRAMES, fps), "sha256": c.sha256(s), **c.score(s, path, tmp)}
                    out.write(json.dumps(line) + "\n")
                    out.flush()
                    print(f"{preset} {encoder} crf {crf}: {line['kbps']:.0f} kbit/s", flush=True)


def report(a):
    rows = []
    for p in glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            rows += [json.loads(x) for x in f]
    shown = lambda v: "missing" if v is None else f"{v:+.2f} %"
    for preset in presets(a.presets):
        bad = []
        print(f"## {preset}: BD-rate (negative: fewer bits at equal quality)\n")
        print("| clip | mode | metric | after vs x264 | before vs x264 | after vs before | CRFs with changed streams |\n|---|---|---|---:|---:|---:|---:|")
        for clip in CLIPS:
            for mode in JUDGED_MODES:
                pts = {e: sorted((r for r in rows if (r["clip"], r["mode"], r["preset"], r["encoder"]) == (clip, mode, preset, e)),
                                 key=lambda r: r["crf"]) for e in ENCODERS}
                whole = all([p["crf"] for p in pts[e]] == CRFS for e in ENCODERS)
                changed = sum(x["sha256"] != y["sha256"] for x, y in zip(pts["avocet"], pts["avocet-after"]))
                for metric in c.MODES[mode]["metrics"]:
                    v = [bd_rate(pts[r], pts[t], metric) if whole else None
                         for r, t in (("x264", "avocet-after"), ("x264", "avocet"), ("avocet", "avocet-after"))]
                    if v[0] is None or v[0] > 0:
                        bad.append(f"{clip} {mode} {metric} {shown(v[0])}")
                    print(f"| {clip} | {mode} | {metric} | {' | '.join(map(shown, v))} | {changed} of {len(CRFS)} |")
        print(f"\n{preset}: after is {'at most 0 against x264 in every cell' if not bad else 'NOT at most 0 in: ' + '; '.join(bad)}.\n")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sweep")
    s.add_argument("--clip", required=True, choices=CLIPS)
    s.add_argument("--out", required=True)
    r = sub.add_parser("report")
    r.add_argument("dir")
    for x in (s, r):
        x.add_argument("--presets", required=True)
    a = p.parse_args()
    (sweep if a.cmd == "sweep" else report)(a)


if __name__ == "__main__":
    main()
