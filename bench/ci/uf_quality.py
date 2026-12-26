#!/usr/bin/env python3
"""Quality cost of candidate ultrafast stream changes against x264 ultrafast (a one-off measurement).

  bench/ci/uf_quality.py sweep --clip <id> --out <jsonl>     one clip, this job's BENCH_MODE
  bench/ci/uf_quality.py report <dir>                        BD-rate tables from every jsonl

sweep: x264 ultrafast and avocet ultrafast in each configuration of CONFIGS at the CRFs of CRFS,
one thread, each stream scored (PSNR-Y, VMAF, XPSNR-Y). It first checks that the baseline
configuration's stream equals the main branch driver's (MAIN_DRIVER) at one CRF, so the switches
are inert when off. report: per configuration and clip, the BD-rate against x264 ultrafast of
each judged metric (Bjontegaard: cubic fit of log rate on quality, averaged over the overlap).
"""

import argparse, glob, json, math, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

PRESET = "ultrafast"
CRFS = [18.0, 22.0, 26.0, 30.0, 34.0]
CONFIGS = {
    "baseline": [],
    "1 full-sample vectors (subme 0)": ["--subme", "0"],
    "2 no Intra_4x4 in P/B": ["--exp", "2"],
    "3 no weighted prediction": ["--exp", "4"],
    "4 SAD for every decision": ["--exp", "1"],
    "5 skip-first on SAD alone": ["--exp", "8"],
    "6 no B frames": ["--bframes", "0"],
    "bundle 1-6": ["--subme", "0", "--bframes", "0", "--exp", "15"],
}
STANDARD = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f"]


def sweep(a):
    path = c.clip_path(a.clip)
    _, _, fps = c.y4m_info(path)
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        s = os.path.join(tmp, "s.264")
        c.avocet(path, PRESET, 26.0, 1, s)
        mine = c.sha256(s)
        c.avocet(path, PRESET, 26.0, 1, s, driver=c.need("MAIN_DRIVER"))
        if c.sha256(s) != mine:
            sys.exit(f"{a.clip}: the baseline stream differs from main's; the switches are not inert")
        out.write(json.dumps({"kind": "identity", "clip": a.clip, "mode": c.mode(), "same_as_main": True}) + "\n")
        runs = [("x264", None)] + [("avocet", k) for k in CONFIGS]
        for encoder, config in runs:
            for crf in CRFS:
                if encoder == "x264":
                    c.x264(path, PRESET, crf, 1, s)
                else:
                    c.avocet(path, PRESET, crf, 1, s, *CONFIGS[config])
                line = {"kind": "point", "clip": a.clip, "mode": c.mode(), "encoder": encoder, "config": config,
                        "crf": crf, "kbps": c.kbps_of(os.path.getsize(s), c.FRAMES, fps), **c.score(s, path, tmp)}
                out.write(json.dumps(line) + "\n")
                out.flush()
                print(f"{encoder} {config or ''} crf {crf}: {line['kbps']:.0f} kbit/s PSNR-Y {line['psnr_y']:.2f} "
                      f"VMAF {line['vmaf']:.2f} XPSNR-Y {line['xpsnr_y']:.2f}", flush=True)


def fit(xs, ys):
    """Least-squares cubic y(x) (normal equations), coefficients low to high."""
    m = [[sum(x ** (i + j) for x in xs) for j in range(4)] for i in range(4)]
    v = [sum(y * x ** i for x, y in zip(xs, ys)) for i in range(4)]
    for i in range(4):
        p = max(range(i, 4), key=lambda r: abs(m[r][i]))
        m[i], m[p], v[i], v[p] = m[p], m[i], v[p], v[i]
        for r in range(i + 1, 4):
            f = m[r][i] / m[i][i]
            m[r] = [a - f * b for a, b in zip(m[r], m[i])]
            v[r] -= f * v[i]
    coef = [0.0] * 4
    for i in reversed(range(4)):
        coef[i] = (v[i] - sum(m[i][j] * coef[j] for j in range(i + 1, 4))) / m[i][i]
    return coef


def integral(coef, lo, hi):
    return sum(k / (i + 1) * (hi ** (i + 1) - lo ** (i + 1)) for i, k in enumerate(coef))


def bd_rate(ref, test, metric):
    """Percent bitrate change of `test` against `ref` at equal `metric`; None without overlap."""
    qr, qt = [p[metric] for p in ref], [p[metric] for p in test]
    lo, hi = max(min(qr), min(qt)), min(max(qr), max(qt))
    if hi - lo < 1e-6:
        return None
    cr = fit(qr, [math.log(p["kbps"]) for p in ref])
    ct = fit(qt, [math.log(p["kbps"]) for p in test])
    avg = (integral(ct, lo, hi) - integral(cr, lo, hi)) / (hi - lo)
    return 100 * (math.exp(avg) - 1)


def report(a):
    pts = []
    for p in glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            pts += [json.loads(x) for x in f]
    ident = [p for p in pts if p["kind"] == "identity"]
    pts = [p for p in pts if p["kind"] == "point"]
    clips = [k for k in c.CLIPS if any(p["clip"] == k for p in pts)]
    print("## avocet ultrafast configurations: BD-rate against x264 ultrafast\n")
    print(f"Negative is better (fewer bits at equal quality). CRFs {CRFS}, one thread, 120 frames. aq: both "
          "encoders AQ on, judged on VMAF and XPSNR-Y; psnr: x264 --tune psnr, avocet --aq-mode 0, judged on "
          f"PSNR-Y. Pass: every judged value <= 0 on every standard clip. Baseline equal to main's stream: "
          f"{all(i['same_as_main'] for i in ident)} ({len(ident)} checks).\n")
    head = " | ".join(f"{k} aq VMAF / XPSNR / psnr PSNR" for k in clips)
    print(f"| configuration | {head} | average over standard clips (VMAF / XPSNR / PSNR) | pass |")
    print("|---|" + "---|" * len(clips) + "---|---|")
    judged = (("aq", "vmaf"), ("aq", "xpsnr_y"), ("psnr", "psnr_y"))
    for config in CONFIGS:
        cells, std = [], {j: [] for j in judged}
        for clip in clips:
            vals = []
            for mode, metric in judged:
                sel = lambda e, k: sorted((p for p in pts if p["clip"] == clip and p["mode"] == mode
                                           and p["encoder"] == e and p["config"] == k), key=lambda p: p["crf"])
                ref, test = sel("x264", None), sel("avocet", config)
                v = bd_rate(ref, test, metric) if len(ref) >= 4 and len(test) >= 4 else None
                vals.append(v)
                if clip in STANDARD and v is not None:
                    std[(mode, metric)].append(v)
            cells.append(" / ".join("—" if v is None else f"{v:+.1f} %" for v in vals))
        avg = " / ".join(f"{sum(v) / len(v):+.1f} %" if v else "—" for v in std.values())
        ok = all(len(v) == len(STANDARD) and max(v) <= 0 for v in std.values())
        print(f"| {config} | " + " | ".join(cells) + f" | {avg} | {'pass' if ok else 'fail'} |")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sweep")
    s.add_argument("--clip", required=True)
    s.add_argument("--out", required=True)
    r = sub.add_parser("report")
    r.add_argument("dir")
    a = p.parse_args()
    (sweep if a.cmd == "sweep" else report)(a)


if __name__ == "__main__":
    main()
