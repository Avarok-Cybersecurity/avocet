#!/usr/bin/env python3
"""Suite hull-1t: the equal-quality hull (design 16.1), one thread, native, on this runner.

  bench/ci/hull.py sweep [--clips a,b]
  bench/ci/hull.py time --rounds 5 [--clips a,b]

sweep: for both encoders on this runner (its x264 may differ from earlier rounds'), per clip
and preset, the CRF within 2 % of the clip's target bitrate (bench/wp9r3_hull.py's bisection),
then three points (that CRF and CRF -/+ 3), each scored by one libvmaf pass. avocet's matched
point is also checked against FFmpeg's decode of its reconstruction.

time: per clip, `rounds` rounds visit the seven matched cells in turn, avocet and x264
alternating (avocet ultrafast, x264 ultrafast, avocet superfast, ...), one encode per cell per
round; the figure is the median. Every timed stream must equal the sweep's (SHA-256).
"""

import argparse, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
from wp9 import bitexact  # noqa: E402
from wp9r3_hull import bisect  # noqa: E402

SUITE = "hull-1t"


def sweep(a):
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for clip in a.clips:
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            target = c.TARGETS[clip]
            for encoder in ("x264", "avocet"):
                for preset in c.presets_of(encoder):
                    crf = bisect(encoder, path, c.FRAMES, preset, target, stream, clip_fps)
                    for d in (-c.STEP, 0.0, c.STEP):
                        c.encode(encoder, path, preset, crf + d, 1, stream)
                        size = os.path.getsize(stream)
                        line = {"kind": "point", "encoder": encoder, "clip": clip, "frames": c.FRAMES,
                                "preset": preset, "crf": round(crf + d, 3), "matched": d == 0.0, "bytes": size,
                                "sha256": c.sha256(stream), "kbps": c.kbps_of(size, c.FRAMES, clip_fps),
                                "target_kbps": target, **c.quality(stream, path, c.FRAMES, tmp)}
                        if encoder == "avocet" and d == 0.0:
                            recon = os.path.join(tmp, "r.yuv")
                            c.avocet(path, preset, crf, 1, stream, "--recon", recon)
                            line["bitexact_ffmpeg"] = bitexact(stream, recon, tmp)
                            os.remove(recon)
                        c.emit(SUITE, line)
                        print(f"{encoder:6} {clip[:12]:12} {preset:9} crf {crf + d:6.2f} {line['kbps']:9.1f} "
                              f"kbit/s PSNR-Y {line['psnr_y']:.2f} VMAF {line['vmaf']:.2f}", flush=True)


def time_cells(a):
    sweep_lines = c.read(SUITE)
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "t.264")
        for clip in a.clips:
            path = c.clip_path(clip)
            cells = c.interleaved_cells()
            ref = {cell: c.matched(sweep_lines, cell[0], clip, cell[1]) for cell in cells}
            fps = {cell: [] for cell in cells}
            loads = {cell: [] for cell in cells}
            same = {cell: True for cell in cells}
            c.warm_up(path, ref, stream)
            for _ in range(c.rounds(a)):
                for cell in cells:
                    loads[cell].append(c.load1())
                    fps[cell].append(c.encode(cell[0], path, cell[1], ref[cell]["crf"], 1, stream))
                    same[cell] &= c.sha256(stream) == ref[cell]["sha256"]
            for (encoder, preset), runs in fps.items():
                line = c.emit(SUITE, {"kind": "time", "cell": f"{encoder}-native", "encoder": encoder,
                                      "runtime": "native", "threads": 1, "clip": clip, "frames": c.FRAMES,
                                      "preset": preset, "crf": ref[(encoder, preset)]["crf"], **c.speeds(runs),
                                      "same_stream_as_sweep": same[(encoder, preset)],
                                      "load1": loads[(encoder, preset)], "load1_after": c.load1()})
                print(f"{encoder:6} {clip[:12]:12} {preset:9} {line['wall_fps']:8.2f} fps wall {line['fps']:8.2f} self  same "
                      f"{line['same_stream_as_sweep']}", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("cmd", choices=["sweep", "time"])
    a = c.args_with_clips(p).parse_args()
    a.clips = a.clips.split(",")
    (sweep if a.cmd == "sweep" else time_cells)(a)


if __name__ == "__main__":
    main()
