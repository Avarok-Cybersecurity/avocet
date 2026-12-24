#!/usr/bin/env python3
"""x264's stage costs by black-box option deltas, one thread (19-native-record §19.2).

  WP9R3_CLIPS=<dir of 120-frame cuts> bench/native_x264_stages.py [--rounds R]

Per clip and preset (ultrafast, superfast at the clip's matched CRF from
bench/results/bframes-hull.jsonl), encodes the preset alone and with one option changed,
rounds interleaved, and records the median fps of each variant. The stage cost of an
option is the time it adds (or removes) per frame. Lines go to
bench/results/native-x264-stages.jsonl.
"""

import argparse, json, os, re, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import ROOT, load1, sh  # noqa: E402

CLIPS = os.environ.get("WP9R3_CLIPS", "")
OUT = os.path.join(ROOT, "bench/results/native-x264-stages.jsonl")
VARIANTS = {
    "ultrafast": [[], ["--subme", "1"], ["--subme", "2"], ["--partitions", "i4x4"], ["--deblock", "0:0"],
                  ["--cabac"], ["--aq-mode", "1"], ["--me", "hex"], ["--bframes", "1"]],
    "superfast": [[], ["--no-deblock"], ["--no-cabac"], ["--subme", "0"], ["--partitions", "none"],
                  ["--no-8x8dct"], ["--weightp", "0"], ["--bframes", "0"]],
}


def matched_crf(clip, preset):
    for line in open(os.path.join(ROOT, "bench/results/bframes-hull.jsonl")):
        r = json.loads(line)
        if r["kind"] == "point" and r["encoder"] == "x264" and r["matched"] and r["clip"] == clip and r["preset"] == preset:
            return r["crf"]
    raise SystemExit(f"no matched x264 point for {clip} {preset}")


def run(path, preset, crf, extra, stream):
    err = subprocess.run(["x264", "--preset", preset, "--threads", "1", "--crf", f"{crf:.3f}", "--frames", "120",
                          *extra, "-o", stream, path], check=True, capture_output=True, text=True).stderr
    return float(re.search(r"encoded \d+ frames, ([\d.]+) fps", err).group(1))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--clips", default="parkrun_720p50_300f,fourpeople_720p60_300f,pedestrian_area_1080p25_300f,"
                                        "sintel_trailer_1080p24_f480_300f")
    a = ap.parse_args()
    version = sh(["x264", "--version"]).split("\n")[0]
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "x.264")
        for clip in a.clips.split(","):
            path = os.path.join(CLIPS, f"{clip}_120.y4m")
            for preset, variants in VARIANTS.items():
                crf = matched_crf(clip, preset)
                fps = {i: [] for i in range(len(variants))}
                loads = [load1()]
                for _ in range(a.rounds):
                    for i, extra in enumerate(variants):
                        fps[i].append(run(path, preset, crf, extra, stream))
                    loads.append(load1())
                base = statistics.median(fps[0])
                for i, extra in enumerate(variants):
                    med = statistics.median(fps[i])
                    line = {"schema": "native-x264-stages-1", "clip": clip, "preset": preset, "crf": crf,
                            "variant": " ".join(extra) or "(preset)", "fps": med, "runs": fps[i],
                            "ms_per_frame_delta": 1000 / med - 1000 / base, "x264": version,
                            "machine": "Apple M3 Max (aarch64)", "load": [min(loads), max(loads)]}
                    with open(OUT, "a") as f:
                        f.write(json.dumps(line) + "\n")
                    print(f"{clip[:10]} {preset} {line['variant']:>16} {med:7.1f} fps  {line['ms_per_frame_delta']:+6.2f} ms/f")


if __name__ == "__main__":
    main()
