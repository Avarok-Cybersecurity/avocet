#!/usr/bin/env python3
"""Suite mt: native multi-thread, avocet's frame threads against x264's, at the hull-1t sweep's
matched CRFs.

  bench/ci/mt.py --rounds 5 [--clips a,b]

Thread settings: 1, 2, N (N = this runner's logical cores) and automatic (avocet
AVOCET_THREADS=auto, x264 --threads auto), each for both encoders; counts above N are not run
(they measure oversubscription on a small runner). avocet ultrafast and superfast; x264
ultrafast..faster, so each thread setting has its own x264 preset curve for the hull. Per clip,
`rounds` rounds visit every (threads, cell) in turn, avocet and x264 alternating; median.

avocet's stream is the same at every thread count (design 20.1): each must equal the one-thread
sweep's. x264's frame threads change its stream slightly, so a differing x264 stream is scored
once (one libvmaf pass) and the report moves it to the target bitrate (bench/ci/quality.py).
"""

import argparse, os, statistics, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

SUITE = "mt"
AVOCET_MT_PRESETS = ["ultrafast", "superfast"]


def thread_settings():
    n = os.cpu_count()
    return [t for t in sorted({1, 2, n}) if t <= n] + ["auto"]


def main():
    a = c.args_with_clips(argparse.ArgumentParser()).parse_args()
    sweep = c.read("hull-1t")
    settings = thread_settings()
    cells = [cell for cell in c.interleaved_cells() if cell[0] == "x264" or cell[1] in AVOCET_MT_PRESETS]
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "m.264")
        for clip in a.clips.split(","):
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            ref = {cell: c.matched(sweep, cell[0], clip, cell[1]) for cell in cells}
            keys = [(t, cell) for t in settings for cell in cells]
            fps = {k: [] for k in keys}
            loads = {k: [] for k in keys}
            seen = {}
            for _ in range(c.rounds(a)):
                for t, (encoder, preset) in keys:
                    k = (t, (encoder, preset))
                    loads[k].append(c.load1())
                    fps[k].append(c.encode(encoder, path, preset, ref[(encoder, preset)]["crf"], t, stream))
                    digest, size = c.sha256(stream), os.path.getsize(stream)
                    if k not in seen:
                        seen[k] = {"sha256": digest, "bytes": size, "kbps": c.kbps_of(size, c.FRAMES, clip_fps),
                                   "same_every_round": True}
                        if encoder == "x264" and digest != ref[(encoder, preset)]["sha256"]:
                            seen[k]["quality"] = c.quality(stream, path, c.FRAMES, tmp)
                    seen[k]["same_every_round"] &= digest == seen[k]["sha256"]
            for (t, (encoder, preset)), runs in fps.items():
                s = seen[(t, (encoder, preset))]
                line = c.emit(SUITE, {
                    "kind": "time", "cell": f"{encoder}-native-t{t}", "encoder": encoder, "runtime": "native",
                    "threads": t, "cores": os.cpu_count(), "clip": clip, "frames": c.FRAMES, "preset": preset,
                    "crf": ref[(encoder, preset)]["crf"], "fps_runs": runs, "fps": statistics.median(runs),
                    "bytes": s["bytes"], "sha256": s["sha256"], "kbps": s["kbps"],
                    "same_stream_as_sweep": s["sha256"] == ref[(encoder, preset)]["sha256"],
                    "same_stream_every_round": s["same_every_round"],
                    **({"quality": s["quality"]} if "quality" in s else {}),
                    "load1": loads[(t, (encoder, preset))], "load1_after": c.load1()})
                print(f"{encoder:6} t={t!s:4} {clip[:12]:12} {preset:9} {line['fps']:8.2f} fps  same as 1t "
                      f"{line['same_stream_as_sweep']}", flush=True)


if __name__ == "__main__":
    main()
