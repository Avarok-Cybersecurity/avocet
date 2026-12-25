#!/usr/bin/env python3
"""Suite hull-1t: the equal-quality hull (design 16.1), one thread, native, on this runner.

  bench/ci/hull.py sweep --clips a,b
  bench/ci/hull.py time --rounds 5 --clips a,b

sweep: for both encoders on this runner (its x264 may differ from earlier rounds'), per clip
and preset, the CRF within 2 % of the clip's target bitrate (bench/wp9r3_hull.py's search),
then three points (that CRF and CRF -/+ 3), each scored by one libvmaf pass. If the target lies
inside a rate jump, the two CRFs that bracket it instead (bench/ci/bracket.py). avocet's timed
points are also checked against FFmpeg's decode of their reconstruction.

time: per clip, `rounds` rounds visit the seven matched cells in turn, avocet and x264
alternating (avocet ultrafast, x264 ultrafast, avocet superfast, ...), one encode per cell per
round; the figure is the median. Every timed stream must equal the sweep's (SHA-256).
"""

import argparse, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bracket  # noqa: E402
import common as c  # noqa: E402
from wp9 import bitexact  # noqa: E402

SUITE = "hull-1t"


def plan(encoder, path, preset, target, stream, clip_fps, clip):
    """The sweep's three CRFs and their roles: the matched CRF and CRF -/+ 3, or, inside a rate jump,
    the two bracketing CRFs and one more on the lower-rate side (bench/ci/bracket.py)."""
    crf, tried = c.search(encoder, path, preset, target, stream, clip_fps)
    if crf is not None:
        return [(crf + d, {"matched": d == 0.0}) for d in (-c.STEP, 0.0, c.STEP)]
    pair = bracket.bracket(tried, target)
    if pair is None:
        sys.exit(f"{encoder} {clip} {preset}: no CRF within 2 % of {target} kbit/s and no two whose rates "
                 "bracket it; tried (CRF, kbit/s) " + ", ".join(f"{q:.4f}: {k:.0f}" for q, k in tried))
    (below, k_below), (above, k_above) = pair
    print(f"{encoder:6} {clip[:12]:12} {preset:9} no CRF within 2 %: bracketing CRF {below:.4f} ({k_below:.0f}) "
          f"and {above:.4f} ({k_above:.0f}) around {target}", flush=True)
    return [(below + c.STEP, {"matched": False}), (below, {"matched": False, "bracket": "below"}),
            (above, {"matched": False, "bracket": "above"})]


def sweep(a):
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for clip in a.clips:
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            target = c.TARGETS[clip]
            for encoder in ("x264", "avocet"):
                for preset in c.presets_of(encoder):
                    for crf, role in plan(encoder, path, preset, target, stream, clip_fps, clip):
                        c.encode(encoder, path, preset, crf, 1, stream)
                        size = os.path.getsize(stream)
                        line = {"kind": "point", "encoder": encoder, "clip": clip, "frames": c.FRAMES,
                                "preset": preset, "crf": round(crf, 4), **role, "bytes": size,
                                "sha256": c.sha256(stream), "kbps": c.kbps_of(size, c.FRAMES, clip_fps),
                                "target_kbps": target, **c.score(stream, path, tmp)}
                        if encoder == "avocet" and (role["matched"] or "bracket" in role):
                            recon = os.path.join(tmp, "r.yuv")
                            c.avocet(path, preset, crf, 1, stream, "--recon", recon)
                            line["bitexact_ffmpeg"] = bitexact(stream, recon, tmp)
                            os.remove(recon)
                        c.emit(SUITE, line)
                        print(f"{encoder:6} {clip[:12]:12} {preset:9} crf {crf:6.2f} {line['kbps']:9.1f} "
                              f"kbit/s PSNR-Y {line['psnr_y']:.2f} VMAF {line['vmaf']:.2f}", flush=True)


def time_cells(a):
    sweep_lines = c.read(SUITE)
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "t.264")
        for clip in a.clips:
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            cells = c.interleaved_cells()
            ref = {cell: c.timing_points(sweep_lines, cell[0], clip, cell[1]) for cell in cells}
            fps = {cell: [] for cell in cells}
            loads = {cell: [] for cell in cells}
            same = {cell: True for cell in cells}
            weights = {}
            c.warm_up(path, ref, stream)
            for _ in range(c.rounds(a)):
                for cell in cells:
                    loads[cell].append(c.load1())
                    done = c.encode_points(cell[0], path, cell[1], ref[cell], 1, stream)
                    figures, weights[cell] = bracket.at_target(
                        [d[0] for d in done], [c.kbps_of(d[2], c.FRAMES, clip_fps) for d in done],
                        c.TARGETS[clip], peak=(2,))
                    fps[cell].append(figures)
                    same[cell] &= all(d[1] == p["sha256"] for d, p in zip(done, ref[cell]))
            for (encoder, preset), runs in fps.items():
                pts = ref[(encoder, preset)]
                line = c.emit(SUITE, {"kind": "time", "cell": f"{encoder}-native", "encoder": encoder,
                                      "runtime": "native", "threads": 1, "clip": clip, "frames": c.FRAMES,
                                      "preset": preset, "crf": pts[0]["crf"], **c.speeds(runs),
                                      **bracket.fields(pts, weights[(encoder, preset)]),
                                      "same_stream_as_sweep": same[(encoder, preset)],
                                      "load1": loads[(encoder, preset)], "load1_after": c.load1()})
                print(f"{encoder:6} {clip[:12]:12} {preset:9} {line['wall_fps']:8.2f} fps wall {line['fps']:8.2f} self  same "
                      f"{line['same_stream_as_sweep']}", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("cmd", choices=["sweep", "time"])
    a = c.args_with_clips(p).parse_args()
    a.clips = c.selected(a)
    (sweep if a.cmd == "sweep" else time_cells)(a)


if __name__ == "__main__":
    main()
