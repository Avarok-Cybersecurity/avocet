#!/usr/bin/env python3
"""The streaming bench driver against the whole-clip driver it replaced (design 22.3).

  bench/ci/driver_identity.py <old driver> <new driver> --clip <clip id> --rounds 5

Identity: for each avocet preset at one and four threads, both drivers encode the clip at
one CRF; their streams must be byte-identical, and at one thread so must their
reconstructions. Any difference exits 1.

Overhead: both drivers then encode ultrafast at one thread, interleaved, `rounds` times; a
driver's overhead is its process wall time minus its own encode-loop time (median). One line
per driver goes to ci-driver-<runner>.jsonl.
"""

import argparse, filecmp, json, os, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

SUITE = "driver"
CRF = 26.0


def run(driver, path, preset, threads, stream, *extra):
    p, wall, _ = c.timed([driver, path, str(c.FRAMES), preset, f"crf{CRF:.3f}", stream, *extra], c.FRAMES,
                         dict(os.environ, AVOCET_THREADS=str(threads)))
    return json.loads(p.stdout)["encode_s"], c.FRAMES / wall  # (encode-loop s, process wall s)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("old")
    p.add_argument("new")
    p.add_argument("--clip", required=True)
    p.add_argument("--rounds", type=int, required=True)
    a = p.parse_args()
    path = c.clip_path(a.clip)
    differ = []
    with tempfile.TemporaryDirectory() as tmp:
        f = {k: os.path.join(tmp, k) for k in ("old.264", "new.264", "old.yuv", "new.yuv")}
        for preset in c.AVOCET_PRESETS:
            for threads in (1, 4):
                recon = threads == 1
                for which, driver in (("old", a.old), ("new", a.new)):
                    run(driver, path, preset, threads, f[f"{which}.264"],
                        *(["--recon", f[f"{which}.yuv"]] if recon else []))
                same = filecmp.cmp(f["old.264"], f["new.264"], shallow=False) and \
                    (not recon or filecmp.cmp(f["old.yuv"], f["new.yuv"], shallow=False))
                print(f"{preset:9} threads {threads}: {'identical' if same else 'DIFFERENT'}", flush=True)
                if not same:
                    differ.append(f"{preset} t{threads}")
        overhead = {"old": [], "new": []}
        for _ in range(c.rounds(a)):
            for which, driver in (("old", a.old), ("new", a.new)):
                encode_s, wall_s = run(driver, path, "ultrafast", 1, f[f"{which}.264"])
                overhead[which].append(wall_s - encode_s)
    for which, runs in overhead.items():
        line = c.emit(SUITE, {"kind": "overhead", "driver": which, "clip": a.clip, "frames": c.FRAMES,
                              "preset": "ultrafast", "threads": 1, "crf": CRF,
                              "overhead_s_runs": [round(x, 4) for x in runs],
                              "overhead_s": statistics.median(runs), "identical": not differ})
        print(f"{which} driver: {line['overhead_s']:.3f} s outside its encode loop (median)", flush=True)
    if differ:
        sys.exit("streams differ: " + ", ".join(differ))


if __name__ == "__main__":
    main()
