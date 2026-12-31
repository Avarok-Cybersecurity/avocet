#!/usr/bin/env python3
"""The quality gate of a declared stream change (stream-changes/README.md), run by bench-ab.yml.

  AB_AFTER_DRIVER=<after build> bench/ci/gate.py run --presets "<p ...>" --kind <kind> --out <jsonl>   BENCH_MODE
  bench/ci/gate.py verdict <dir> --presets "<p ...>" --kind <kind> [--timing <ab results dir>]

run: for each standard clip (bench/ci/clips.json, headline "standard") and declared preset, x264
at the same preset and the after build are encoded at CRFS, one thread, in this job's mode, and
scored; for an improvement the before build is encoded too. verdict, by kind:
trade: the BD-rate of after against x264 for every metric each mode judges (common.MODES) must be
at most 0 in every cell. It decides quality only: whether the change is fast enough is judged from
the same run's timing.
improvement: for presets still behind x264, bench/ci/gate_improvement.py's two rules, which also
read the same run's timing.
Every cell must be present; a preset outside ALLOWED, no preset, or an unknown kind fails too.
"""

import argparse, glob, json, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import gate_improvement  # noqa: E402
from bdrate import bd_rate  # noqa: E402
from clips import headline  # noqa: E402

CRFS = [18.0, 22.0, 26.0, 30.0, 34.0]
ALLOWED = ("ultrafast", "superfast", "veryfast")
JUDGED_MODES = ("aq", "psnr")
KINDS = {"trade": ("x264", "avocet-after"), "improvement": ("x264", "avocet", "avocet-after")}  # and what each encodes


def presets(text):
    got = text.split()
    if not got:
        sys.exit("gate: a stream change must name the presets it changes (AB_GATE_PRESETS)")
    bad = [p for p in got if p not in ALLOWED]
    if bad:
        sys.exit(f"gate: {' '.join(bad)} may not change streams; only {' '.join(ALLOWED)} may")
    return got


def run(a):
    if c.mode() not in JUDGED_MODES:
        sys.exit(f"gate: BENCH_MODE must be one of {' '.join(JUDGED_MODES)}")
    c.need("AB_AFTER_DRIVER")
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        stream = os.path.join(tmp, "g.264")
        for clip in headline("standard"):
            path = c.clip_path(clip)
            _, _, fps = c.y4m_info(path)
            for preset in presets(a.presets):
                for encoder in KINDS[a.kind]:
                    for crf in CRFS:
                        c.encode(encoder, path, preset, crf, 1, stream)
                        line = {"kind": "gate", "mode": c.mode(), "clip": clip, "preset": preset, "encoder": encoder,
                                "crf": crf, "kbps": c.kbps_of(os.path.getsize(stream), c.FRAMES, fps),
                                "sha256": c.sha256(stream), **c.score(stream, path, tmp)}
                        out.write(json.dumps(line) + "\n")
                        out.flush()
                        print(f"{clip[:12]:12} {preset:9} {encoder:12} crf {crf:4.1f} {line['kbps']:9.1f} kbit/s", flush=True)


def points(rows, mode, clip, preset, encoder):
    return sorted((r for r in rows if (r["mode"], r["clip"], r["preset"], r["encoder"]) == (mode, clip, preset, encoder)),
                  key=lambda r: r["crf"])


def cells(rows, wanted):
    """[(mode, clip, preset, metric, BD-rate or None)] for every cell the gate needs."""
    out = []
    for mode in JUDGED_MODES:
        for clip in headline("standard"):
            for preset in wanted:
                pts = {e: points(rows, mode, clip, preset, e) for e in ("x264", "avocet-after")}
                whole = all([p["crf"] for p in pts[e]] == CRFS for e in pts)
                for metric in c.MODES[mode]["metrics"]:
                    out.append((mode, clip, preset, metric, bd_rate(pts["x264"], pts["avocet-after"], metric) if whole else None))
    return out


def verdict(a):
    wanted = presets(a.presets)
    rows = []
    for p in glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            rows += [r for r in map(json.loads, f) if r.get("kind") == "gate"]
    if a.kind == "improvement":
        return improvement(rows, wanted, a.timing)
    got = cells(rows, wanted)
    print("## Quality gate: BD-rate of after against x264 at the same preset (negative: fewer bits at equal quality)\n")
    print("| mode | clip | preset | metric | BD-rate | passes |\n|---|---|---|---|---:|---|")
    for mode, clip, preset, metric, bd in got:
        shown = "missing" if bd is None else f"{bd:+.2f} %"
        print(f"| {mode} | {clip} | {preset} | {metric} | {shown} | {'yes' if bd is not None and bd <= 0 else 'NO'} |")
    failed = [g for g in got if g[4] is None or g[4] > 0]
    print(f"\nGate: {'pass' if not failed else 'FAIL'} ({len(got) - len(failed)} of {len(got)} cells at most 0).")
    if failed:
        sys.exit(1)


def improvement(rows, wanted, timing):
    if not timing:
        sys.exit("gate: an improvement is judged on the run's timing too (--timing)")
    clips = headline("standard")
    print("## Quality gate, improvement: after against before, and speed at equal quality against x264\n")
    failed = [p for p in wanted if gate_improvement.report(
        p, gate_improvement.quality(lambda *k: points(rows, *k), JUDGED_MODES, clips, p, CRFS),
        gate_improvement.speed(timing, JUDGED_MODES, clips, p))]
    print(f"Gate: {'pass' if not failed else 'FAIL (' + ' '.join(failed) + ')'}.")
    if failed:
        sys.exit(1)


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--presets", required=True)
    r.add_argument("--out", required=True)
    v = sub.add_parser("verdict")
    v.add_argument("dir")
    v.add_argument("--presets", required=True)
    v.add_argument("--timing")
    for x in (r, v):
        x.add_argument("--kind", required=True, choices=KINDS)
    a = p.parse_args()
    run(a) if a.cmd == "run" else verdict(a)


if __name__ == "__main__":
    main()
