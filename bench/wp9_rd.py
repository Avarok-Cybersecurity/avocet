#!/usr/bin/env python3
"""Quality at a target bitrate, for comparing decision changes at fixed QP (WP9 round 1,
before rate control): encodes at each QP, scores PSNR-Y and VMAF, and interpolates both
linearly in log(bitrate) at the target.

  bench/wp9_rd.py <clip.y4m> <frames> <preset> <target_kbps> <qp,qp,...> [--opts '...']

Prints one JSON object; appends nothing (speed cells come from bench/wp9.py).
"""

import argparse, json, math, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import DRIVER, quality, sh, y4m_info  # noqa: E402


def main():
    p = argparse.ArgumentParser()
    p.add_argument("clip")
    p.add_argument("frames", type=int)
    p.add_argument("preset")
    p.add_argument("target", type=float)
    p.add_argument("qps")
    p.add_argument("--opts", default="")
    a = p.parse_args()
    _, _, clip_fps = y4m_info(a.clip)
    points = []
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for qp in [int(q) for q in a.qps.split(",")]:
            r = json.loads(sh([DRIVER, a.clip, str(a.frames), a.preset, str(qp), stream, *a.opts.split()]))
            kbps = r["bytes"] * 8 / 1000 / (a.frames / clip_fps)
            points.append({"qp": qp, "kbps": kbps, "fps": r["fps"], **quality(stream, a.clip, a.frames, tmp)})
    points.sort(key=lambda q: q["kbps"])
    at = {}
    for lo, hi in zip(points, points[1:]):
        if lo["kbps"] <= a.target <= hi["kbps"]:
            t = (math.log(a.target) - math.log(lo["kbps"])) / (math.log(hi["kbps"]) - math.log(lo["kbps"]))
            at = {k: lo[k] + t * (hi[k] - lo[k]) for k in ("psnr_y", "vmaf", "ssim")}
    print(json.dumps({"preset": a.preset, "opts": a.opts, "target_kbps": a.target, "at_target": at,
                      "points": [{k: round(v, 3) for k, v in q.items()} for q in points]}))


if __name__ == "__main__":
    main()
