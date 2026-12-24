#!/usr/bin/env python3
"""WP9 round 2: one decision variant as an RD + speed point on the four clips, against x264
ultrafast at the same bitrate (design 03's equal-quality test, here held to "at or above"),
and next to x264 ultrafast at constant QP (decisions alone, without CRF's frame allocation).

  bench/wp9_suite.py <label> [--preset P] [--rc crf|qp] [--opts=...] [--clips a,b] [--frames N]

The driver is WP9_DRIVER (as bench/wp9.py). Per clip: avocet at five CRFs around x264's
matched CRF (or QPs 26..30 with --rc qp), PSNR-Y, VMAF and SSIM interpolated in log bitrate at the clip's target (avocet ultrafast's QP 28 bitrate in
round 1), next to x264 ultrafast bisected to that bitrate (cached in
bench/results/wp9-x264-refs.json, keyed by clip, frames and target). fps is the median of
three unmeasured-load runs at the middle rate, indicative only; timed cells come from bench/wp9.py.
Appends one line per variant to bench/results/wp9-rd-<date>.jsonl.
"""

import argparse, datetime, json, math, os, statistics, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import DRIVER, ROOT, load1, quality, sh, x264_encode, y4m_info  # noqa: E402

MEDIA = os.environ.get("AVOCET_MEDIA_DIR", os.path.expanduser("~/avarok/avocet-media"))
# clip -> target kbit/s: avocet ultrafast at QP 28, round 1 (bench/results/wp9-2026-12-23.jsonl).
TARGETS = {"pedestrian_area_1080p25_300f": 4983.0, "fourpeople_720p60_300f": 1744.0,
           "sintel_trailer_1080p24_f480_300f": 4213.0, "parkrun_720p50_300f": 33103.0}
QPS = [26, 27, 28, 29, 30]
REFS = os.path.join(ROOT, "bench/results/wp9-x264-refs.json")


def interpolate(points, target):
    points = sorted(points, key=lambda q: q["kbps"])
    for lo, hi in zip(points, points[1:]):
        if lo["kbps"] <= target <= hi["kbps"]:
            t = (math.log(target) - math.log(lo["kbps"])) / (math.log(hi["kbps"]) - math.log(lo["kbps"]))
            return {k: lo[k] + t * (hi[k] - lo[k]) for k in ("psnr_y", "vmaf", "ssim")}
    raise SystemExit(f"target {target} outside {[round(p['kbps']) for p in points]}: widen QPS")


def x264_ref(clip, frames, target, tmp):
    refs = json.load(open(REFS)) if os.path.exists(REFS) else {}
    key = f"{clip} {frames} {target}"
    if key not in refs:
        path, stream = os.path.join(MEDIA, clip + ".y4m"), os.path.join(tmp, "x.264")
        a = argparse.Namespace(preset="ultrafast", frames=frames, clip=path)
        lo, hi, crf = 0.0, 51.0, 23.0
        for _ in range(24):
            _, kbps = x264_encode(a, crf, stream)
            if abs(kbps / target - 1) <= 0.02:
                break
            lo, hi = (crf, hi) if kbps > target else (lo, crf)
            crf = (lo + hi) / 2
        refs[key] = {"crf": round(crf, 3), "kbps": kbps, **quality(stream, path, frames, tmp)}
        json.dump(refs, open(REFS, "w"), indent=1, sort_keys=True)
    return refs[key]


def x264_cqp_ref(clip, frames, target, tmp):
    """x264 ultrafast at constant QP, interpolated at `target`: the reference for decisions
    alone, without CRF's allocation between frames (avocet has no rate control yet)."""
    refs = json.load(open(REFS)) if os.path.exists(REFS) else {}
    key = f"{clip} {frames} {target} cqp"
    if key not in refs:
        path, stream = os.path.join(MEDIA, clip + ".y4m"), os.path.join(tmp, "x.264")
        _, _, clip_fps = y4m_info(path)
        points = []
        for qp in range(22, 35):
            sh(["x264", "--preset", "ultrafast", "--threads", "1", "--qp", str(qp), "--frames", str(frames),
                "-o", stream, path])
            kbps = os.path.getsize(stream) * 8 / 1000 / (frames / clip_fps)
            points.append({"qp": qp, "kbps": kbps, **quality(stream, path, frames, tmp)})
            if kbps < target:
                break
        refs[key] = interpolate(points[-2:], target)
        json.dump(refs, open(REFS, "w"), indent=1, sort_keys=True)
    return refs[key]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("label")
    p.add_argument("--preset", default="ultrafast")
    p.add_argument("--opts", default="")
    p.add_argument("--clips", default=",".join(TARGETS))
    p.add_argument("--frames", type=int, default=120)
    p.add_argument("--rc", choices=["crf", "qp"], default="crf",
                   help="crf: CRF around x264's matched CRF (AQ as the row has it); qp: QP 26..30")
    a = p.parse_args()
    rows, ok = [], True
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for clip in a.clips.split(","):
            path, target = os.path.join(MEDIA, clip + ".y4m"), TARGETS[clip]
            _, _, clip_fps = y4m_info(path)
            enc = lambda rate: json.loads(sh([DRIVER, path, str(a.frames), a.preset, rate, stream, *a.opts.split()]))
            ref = x264_ref(clip, a.frames, target, tmp)
            rates = [str(q) for q in QPS] if a.rc == "qp" else [f"crf{ref['crf'] + d:.3f}" for d in (-3, -1.5, 0, 1.5, 3)]
            points = []

            def point(rate):
                r = enc(rate)
                points.append({"rate": rate, "kbps": r["bytes"] * 8 / 1000 / (a.frames / clip_fps),
                               **quality(stream, path, a.frames, tmp)})

            for rate in rates:
                point(rate)
            # CRF: widen until the target is bracketed (avocet's CRF scale is not x264's).
            while a.rc == "crf" and len(points) < 12 and not (
                    min(p["kbps"] for p in points) <= target <= max(p["kbps"] for p in points)):
                low = min(points, key=lambda p: p["kbps"])["kbps"] > target
                edge = max(float(p["rate"][3:]) for p in points) if low else min(float(p["rate"][3:]) for p in points)
                point(f"crf{edge + (1.5 if low else -1.5):.3f}")
            fps = statistics.median(enc(rates[2])["fps"] for _ in range(3))
            at = interpolate(points, target)
            cqp = x264_cqp_ref(clip, a.frames, target, tmp)
            d = {"psnr_y": at["psnr_y"] - ref["psnr_y"], "vmaf": at["vmaf"] - ref["vmaf"]}
            dq = {"psnr_y": at["psnr_y"] - cqp["psnr_y"], "vmaf": at["vmaf"] - cqp["vmaf"]}
            ok &= d["psnr_y"] >= 0 and d["vmaf"] >= 0
            rows.append({"clip": clip, "target_kbps": target, "fps_qp28": fps, "at_target": at,
                         "x264": ref, "delta": d, "x264_cqp": cqp, "delta_cqp": dq, "points": points})
            print(f"{a.label:24} {clip[:14]:14} fps {fps:7.2f}  PSNR {at['psnr_y']:.2f} ({d['psnr_y']:+.2f})"
                  f"  VMAF {at['vmaf']:.2f} ({d['vmaf']:+.2f})  vs CQP ({dq['psnr_y']:+.2f}, {dq['vmaf']:+.2f})", flush=True)
    line = {"schema": "wp9-rd-2", "label": a.label, "preset": a.preset, "rc": a.rc, "opts": a.opts, "driver": DRIVER,
            "frames": a.frames, "at_or_above_x264": ok, "load1_end": load1(), "clips": rows,
            "git": sh(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"]).strip(),
            "date": datetime.datetime.now().isoformat(timespec="seconds")}
    with open(os.path.join(ROOT, "bench/results", f"wp9-rd-{datetime.date.today().isoformat()}.jsonl"), "a") as f:
        f.write(json.dumps(line) + "\n")
    print(f"{a.label:24} at or above x264 ultrafast on every clip: {ok}")


if __name__ == "__main__":
    main()
