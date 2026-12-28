#!/usr/bin/env python3
"""The floor and SVT-AV1's whole time on the same core of the same machine, in turns.

  bench/av1/floor/run.py --clip <id> --clips-dir <dir> --floor <program> --repeats <n> --out <file.jsonl>

Every repeat runs, one after another: our parts at two quantisers, SVT-AV1 presets 8 and 10 at the
two rate factors that match (qindex = 4 x CRF), and FFmpeg reading the clip without encoding. All
pinned to one core. Times are ns per 16x16 area of the picture.
"""

import argparse, json, os, subprocess, sys, time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "ci"))
from clips import CLIPS, FRAMES, cut_name  # noqa: E402

CORE = "1"
RATES = (32, 48)
PRESETS = (8, 10)


def pinned(cmd):
    start = time.monotonic()
    out = subprocess.run(["taskset", "-c", CORE, *cmd], check=True, capture_output=True, text=True).stdout
    return time.monotonic() - start, out


def main():
    p = argparse.ArgumentParser()
    for name in ("clip", "clips-dir", "floor", "repeats", "out"):
        p.add_argument(f"--{name}", required=True)
    a = p.parse_args()
    clip = os.path.join(a.clips_dir, cut_name(a.clip))
    areas = CLIPS[a.clip]["width"] * CLIPS[a.clip]["height"] / 256 * FRAMES
    with open("/proc/cpuinfo") as f:
        cpu = next((l.split(":", 1)[1].strip() for l in f if l.startswith("model name")), None)
    cpu = cpu or subprocess.run("lscpu | sed -n 's/^Model name: *//p'", shell=True, check=True, capture_output=True, text=True).stdout.strip()
    where = {"clip": a.clip, "machine": os.uname().machine, "cpu": cpu}
    read = ["ffmpeg", "-v", "error", "-i", clip]
    stream = a.out + ".ivf"

    with open(a.out, "w") as out:
        def emit(row):
            out.write(json.dumps({**where, **row}) + "\n")
            out.flush()

        for repeat in range(int(a.repeats)):
            for crf in RATES:
                q = 4 * crf
                row = json.loads(pinned([a.floor, clip, str(q), str(q // 8), "1"])[1])
                emit({**row, "crf": crf, "repeat": repeat})
                for preset in PRESETS:
                    wall, _ = pinned([*read, "-y", "-g", "240", "-c:v", "libsvtav1", "-preset", str(preset), "-crf", str(crf),
                                      "-svtav1-params", "lp=1", "-f", "ivf", stream])
                    emit({"kind": "svt", "preset": preset, "crf": crf, "repeat": repeat, "ns": wall * 1e9 / areas,
                          "bytes_per_area": os.path.getsize(stream) / areas})
            emit({"kind": "read", "repeat": repeat, "ns": pinned([*read, "-f", "null", "-"])[0] * 1e9 / areas})
    os.remove(stream)


main()
