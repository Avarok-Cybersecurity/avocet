#!/usr/bin/env python3
"""Named configurations of both encoders, each swept over CRF and scored in one run, run by
.github/workflows/sweep.yml. A configuration is an encoder, a preset and options after the
mode's (bench/ci/sweeps/*.json); one with "against" is compared with that configuration (or
each of a list of them).

  BENCH_MODE=<aq|psnr> BENCH_CLIPS=<dir> bench/ci/sweep.py run <sweep.json> --clip <id> --out <jsonl>
  bench/ci/sweep.py report <sweep.json> <dir of jsonl>

report prints, per mode, clip and metric of the mode: each configuration's BD-rate against the
one it names, and avocet's against x264 for every pair of an x264 and an avocet configuration in
"pairs" (how much of the gap between the encoders a switch explains).
"""

import argparse, glob, json, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bdrate import bd_rate  # noqa: E402

CRFS = [18.0, 22.0, 26.0, 30.0, 34.0]
ENCODERS = ("x264", "avocet")


def load(text):
    """A sweep's definition, checked: every name once, encoders and comparisons known."""
    d = json.loads(text)
    for key in ("preset", "clips", "configs", "pairs", "notes"):
        if key not in d:
            raise ValueError(f"a sweep needs {key!r}")
    names = [c["name"] for c in d["configs"]]
    if len(set(names)) != len(names):
        raise ValueError(f"configuration names repeat: {names}")
    for c in d["configs"]:
        if c["encoder"] not in ENCODERS:
            raise ValueError(f"{c['name']}: encoder {c['encoder']!r} is not one of {ENCODERS}")
        if not set(against(c)) <= set(names):
            raise ValueError(f"{c['name']}: compared with unknown {c['against']!r}")
        if not set(c.get("clips", d["clips"])) <= set(d["clips"]):
            raise ValueError(f"{c['name']}: clips outside the sweep's")
    for x, a in d["pairs"]:
        if (by_name(d, x)["encoder"], by_name(d, a)["encoder"]) != ENCODERS:
            raise ValueError(f"pair {x}, {a}: an x264 configuration, then an avocet one")
    return d


def against(c):
    """The configurations `c` is compared with: none, one, or a list."""
    a = c.get("against", [])
    return [a] if isinstance(a, str) else a


def by_name(d, name):
    return next(c for c in d["configs"] if c["name"] == name)


def of_clip(d, clip):
    """The configurations a clip is encoded with."""
    return [c for c in d["configs"] if clip in c.get("clips", d["clips"])]


def points(rows, mode, clip, name):
    pts = sorted((r for r in rows if (r["mode"], r["clip"], r["config"]) == (mode, clip, name)), key=lambda r: r["crf"])
    return pts if [p["crf"] for p in pts] == CRFS else None


def speed(t, r):
    """Wall-clock speed of `t` against `r` in percent: the geometric mean over the CRFs of the
    ratio of their wall-clock fps, minus one; None where a point has no time."""
    if any("wall_fps" not in p for p in t + r):
        return None
    prod = 1.0
    for a, b in zip(t, r):
        prod *= a["wall_fps"] / b["wall_fps"]
    return 100 * (prod ** (1 / len(t)) - 1)


def cells(d, rows, metrics):
    """[(mode, clip, metric, label, BD-rate or None, speed or None)]: each comparison the sweep
    defines; speed (`speed`) at the same CRFs, not at equal quality."""
    out = []
    for mode in sorted({r["mode"] for r in rows}):
        for clip in d["clips"]:
            names = [c["name"] for c in of_clip(d, clip)]
            comps = [(c["name"], a) for c in of_clip(d, clip) for a in against(c)]
            comps += [(a, x) for x, a in d["pairs"] if x in names and a in names]
            for metric in metrics[mode]:
                for test, ref in comps:
                    t, r = points(rows, mode, clip, test), points(rows, mode, clip, ref)
                    bd, sp = (bd_rate(r, t, metric), speed(t, r)) if t and r else (None, None)
                    out.append((mode, clip, metric, f"{test} vs {ref}", bd, sp))
    return out


def run(a):
    import common as c
    d = load(open(a.sweep).read())
    path = c.clip_path(a.clip)
    _, _, clip_fps = c.y4m_info(path)
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        stream = os.path.join(tmp, "s.264")
        for conf in of_clip(d, a.clip):
            for crf in CRFS:
                own_fps, wall_fps, _ = c.encode(conf["encoder"], path, d["preset"], crf, 1, stream, *conf.get("extra", []))
                line = {"kind": "sweep", "mode": c.mode(), "clip": a.clip, "config": conf["name"], "crf": crf,
                        "fps": own_fps, "wall_fps": wall_fps,
                        "kbps": c.kbps_of(os.path.getsize(stream), c.FRAMES, clip_fps), "sha256": c.sha256(stream),
                        **c.score(stream, path, tmp)}
                out.write(json.dumps(line) + "\n")
                out.flush()
                print(f"{a.clip[:12]:12} {conf['name']:20} crf {crf:4.1f} {line['kbps']:9.1f} kbit/s", flush=True)


def report(a):
    import common as c
    d = load(open(a.sweep).read())
    rows = []
    for p in glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            rows += [r for r in map(json.loads, f) if r.get("kind") == "sweep"]
    metrics = {m: c.MODES[m]["metrics"] for m in c.MODES}
    print(f"## Sweep at {d['preset']}: BD-rate (negative: fewer bits at equal quality)\n\n{d['notes']}\n")
    print("Speed: wall-clock fps of one thread at the same CRFs (geometric mean), not at equal quality.\n")
    print("| mode | clip | metric | comparison | BD-rate | speed |\n|---|---|---|---|---:|---:|")
    show = lambda v: "missing" if v is None else f"{v:+.2f} %"
    for mode, clip, metric, label, bd, sp in cells(d, rows, metrics):
        print(f"| {mode} | {clip} | {metric} | {label} | {show(bd)} | {show(sp)} |")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("sweep")
    r.add_argument("--clip", required=True)
    r.add_argument("--out", required=True)
    v = sub.add_parser("report")
    v.add_argument("sweep")
    v.add_argument("dir")
    a = p.parse_args()
    run(a) if a.cmd == "run" else report(a)


if __name__ == "__main__":
    main()
