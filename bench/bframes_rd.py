#!/usr/bin/env python3
"""B-frames round (design 18): avocet's RD points per preset row and B setting, the data
the preset rows were chosen from.

  bench/bframes_rd.py <preset> "<driver args>" ... [--clips a,b] [--frames N]

Per clip, row and argument set (e.g. "--bframes 1 --pbratio 1.6"): the CRF that lands on
the clip's target bitrate (bench/wp9r3_hull.py's targets, bisected within 2 %), scored by
one libvmaf pass (PSNR-Y, VMAF, SSIM) and timed by the driver (one encode: indicative, the
hull's timed cells are the speed figures). Lines go to bench/results/bframes-rd.jsonl.
"""

import argparse, json, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wp9r3_hull  # noqa: E402
from wp9 import DRIVER, ROOT, load1, quality, sh, y4m_info  # noqa: E402
from wp9r3_hull import TARGETS, clip_path, kbps_of  # noqa: E402


def matched(path, frames, preset, args, target, clip_fps, stream):
    lo, hi, crf = 0.0, 51.0, 26.0
    for _ in range(24):
        r = json.loads(sh([DRIVER, path, str(frames), preset, f"crf{crf:.3f}", stream, *args]))
        k = kbps_of(os.path.getsize(stream), frames, clip_fps)
        if abs(k / target - 1) <= 0.02:
            return crf, k, r["fps"]
        lo, hi = (crf, hi) if k > target else (lo, crf)
        crf = (lo + hi) / 2
    raise SystemExit(f"{path} {preset} {args}: no CRF within 2 % of {target}")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("preset")
    p.add_argument("sets", nargs="+")
    p.add_argument("--clips", default=",".join(TARGETS))
    p.add_argument("--frames", type=int, default=120)
    a = p.parse_args()
    if not wp9r3_hull.CLIPS:
        sys.exit("WP9R3_CLIPS is not set")
    wp9r3_hull.OUT = os.path.join(ROOT, "bench/results/bframes-rd.jsonl")
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for clip in a.clips.split(","):
            path = clip_path(clip, a.frames)
            _, _, clip_fps = y4m_info(path)
            for s in a.sets:
                args, before = s.split(), load1()
                crf, k, fps = matched(path, a.frames, a.preset, args, TARGETS[clip], clip_fps, stream)
                q = quality(stream, path, a.frames, tmp)
                line = wp9r3_hull.emit({"schema": "bframes-rd-1", "clip": clip, "frames": a.frames,
                                        "preset": a.preset, "args": args, "crf": round(crf, 3),
                                        "kbps": round(k, 1), "target_kbps": TARGETS[clip], "fps": fps,
                                        **{m: round(v, 4) for m, v in q.items()},
                                        "load1": before, "load1_after": load1()})
                print(f"{clip[:12]:12} {a.preset:9} {s:28} crf {crf:6.2f} {k:9.1f} kbit/s "
                      f"PSNR {line['psnr_y']:.2f} VMAF {line['vmaf']:.2f} {fps:.1f} fps", flush=True)


if __name__ == "__main__":
    main()
