#!/usr/bin/env python3
"""Suite mt: native multi-thread, avocet's frame threads against x264's, at the hull-1t sweep's
matched CRFs.

  bench/ci/mt.py --rounds 5 --clips a,b

Thread settings: 1, 4 (within the hosted runners' capacity) and 16, and automatic (avocet AVOCET_THREADS=auto,
x264 --threads auto, a reference column), each for both encoders. On a hosted runner with fewer
logical cores than a setting (4 vCPU on ubuntu-24.04, 3 on macos-15: 16 everywhere, 4 on macos-15)
that setting oversubscribes the machine; every line records the cores and the report marks such rows. avocet ultrafast,
superfast and veryfast; x264 ultrafast..faster, so each thread setting has its own x264 preset
curve for the hull. Per clip,
`rounds` rounds visit every (threads, cell) in turn, avocet and x264 alternating; median.

avocet's stream is the same at every thread count (design 20.1): each must equal the one-thread
sweep's. x264's frame threads change its stream slightly, so a differing x264 stream is scored
once (one libvmaf pass) and the report moves it to the target bitrate (bench/ci/quality.py). A
cell whose target lies inside a rate jump is timed at both bracketing CRFs (bench/ci/timing.py).
"""

import argparse, os, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bracket  # noqa: E402
import common as c  # noqa: E402
import timing  # noqa: E402

SUITE = "mt"
THREADS = [1, 4, 16, "auto"]


def main():
    a = c.args_with_clips(argparse.ArgumentParser()).parse_args()
    sweep = c.read("hull-1t")
    settings = THREADS
    cells = c.interleaved_cells()
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "m.264")
        for clip in c.selected(a):
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            target = c.TARGETS[clip]
            ref = {cell: c.timing_points(sweep, cell[0], clip, cell[1]) for cell in cells}
            keys = [(t, cell) for t in settings for cell in cells]
            fps = {k: [] for k in keys}
            loads = {k: [] for k in keys}
            seen, weights = {}, {}
            c.warm_up(path, ref, stream)
            for _ in range(c.rounds(a)):
                for t, (encoder, preset) in keys:
                    k = (t, (encoder, preset))
                    loads[k].append(c.load1())
                    done = c.encode_points(encoder, path, preset, ref[(encoder, preset)], t, stream)
                    figures, weights[k] = timing.at_target(done, clip_fps, target, peak=(2,))
                    fps[k].append(figures)
                    if k not in seen:
                        seen[k] = timing.record(encoder, done, ref[(encoder, preset)], clip_fps, target, path, tmp)
                    seen[k]["same_every_round"] &= timing.same(seen[k], done)
            for (t, (encoder, preset)), runs in fps.items():
                s = seen[(t, (encoder, preset))]
                pts = ref[(encoder, preset)]
                line = c.emit(SUITE, {
                    "kind": "time", "cell": f"{encoder}-native-t{t}", "encoder": encoder, "runtime": "native",
                    "threads": t, "cores": os.cpu_count(), "clip": clip, "frames": c.FRAMES, "preset": preset,
                    "crf": pts[0]["crf"], **c.speeds(runs), **bracket.fields(pts, weights[(t, (encoder, preset))]),
                    "bytes": s["bytes"], "sha256": s["sha256"], "kbps": s["kbps"],
                    **({"stream_kbps": s["stream_kbps"]} if "stream_kbps" in s else {}),
                    "same_stream_as_sweep": s["same_as_sweep"],
                    "same_stream_every_round": s["same_every_round"],
                    **({"quality": s["quality"]} if "quality" in s else {}),
                    "load1": loads[(t, (encoder, preset))], "load1_after": c.load1()})
                print(f"{encoder:6} t={t!s:4} {clip[:12]:12} {preset:9} {line['wall_fps']:8.2f} fps wall {line['fps']:8.2f} self  same as 1t "
                      f"{line['same_stream_as_sweep']}", flush=True)


if __name__ == "__main__":
    main()
