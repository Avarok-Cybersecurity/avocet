#!/usr/bin/env python3
"""What decoding ultrafast's CABAC streams costs against its CAVLC ones (a one-off measurement).

  BENCH_MODE=aq bench/ci/decode_cost.py run --rounds 15 --out <jsonl>
  bench/ci/decode_cost.py report <jsonl>

One job. For each clip the driver codes ultrafast as it is (CABAC) and with --no-cabac (the stream
it had before) at gate.py's CRFs; x264's ultrafast (CAVLC) is a third reference. FFmpeg's software
H.264 decoder then decodes each stream with one thread and drops the pictures; every round visits
every stream once, forwards and backwards in turn. The figure is CPU time per picture less that of
decoding a one-picture stream, and the comparison at equal quality reads each side's cost at the
same VMAF (straight lines between CRFs).
"""

import argparse, json, os, statistics as st, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "profile")]
import clock  # noqa: E402
import common as c  # noqa: E402
from gate import CRFS  # noqa: E402

CELLS = {"cabac": [], "cavlc": ["--no-cabac"], "x264": None}
CLIPS = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f", "parkrun_720p50_300f"]
LOOPS = 4


def coded(cell, path, crf, stream, frames):
    if cell == "x264":
        return c.x264_cmd(path, "ultrafast", crf, 1, stream, frames=frames)
    return [c.DRIVER, path, str(frames), "ultrafast", f"crf{crf:.3f}", stream, *c.MODES[c.mode()]["avocet"], *CELLS[cell]]


def cpu(stream):
    env = dict(os.environ)
    cmd = ["ffmpeg", "-v", "error", "-threads", "1", "-i", stream, "-map", "0:v", "-f", "null", "-"]
    return sum(clock.once(cmd, env)[1] for _ in range(LOOPS)) / LOOPS


def run(a):
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "w") as out:
        with open("/proc/cpuinfo") as f:
            print(json.dumps({"cpu": next(l.split(":", 1)[1].strip() for l in f if l.startswith("model name"))}), file=out)
        for clip in CLIPS:
            path = c.clip_path(clip)
            _, _, fps = c.y4m_info(path)
            streams, facts = {}, {}
            for cell in CELLS:
                for crf in CRFS:
                    s = os.path.join(tmp, f"{cell}-{crf}.264")
                    clock.once(coded(cell, path, crf, s, c.FRAMES), dict(os.environ, AVOCET_THREADS="1"))
                    streams[cell, crf] = s
                    facts[cell, crf] = {"kbps": c.kbps_of(os.path.getsize(s), c.FRAMES, fps), **c.score(s, path, tmp)}
            one = os.path.join(tmp, "one.264")
            clock.once(coded("cavlc", path, 26.0, one, 1), dict(os.environ, AVOCET_THREADS="1"))
            streams["start", 0.0] = one
            runs = {k: [] for k in streams}
            for r in range(a.rounds):
                for k in streams if r % 2 == 0 else reversed(streams):
                    runs[k].append(cpu(streams[k]))
            start = st.median(runs.pop(("start", 0.0)))
            for (cell, crf), v in runs.items():
                ms = [1000 * (x - start) / (c.FRAMES - 1) for x in v]
                q = st.quantiles(ms, n=4)
                print(json.dumps({"clip": clip, "cell": cell, "crf": crf, "ms": st.median(ms), "low": q[0], "high": q[2],
                                  **facts[cell, crf]}), file=out, flush=True)
            print(clip, "done", flush=True)


def at(points, key, vmaf):
    pts = sorted((p["vmaf"], p[key]) for p in points)
    for (q0, y0), (q1, y1) in zip(pts, pts[1:]):
        if q0 <= vmaf <= q1:
            return y0 + (y1 - y0) * (vmaf - q0) / (q1 - q0)
    return None


def report(a):
    with open(a.file) as f:
        cpu_line, *rows = map(json.loads, f)
    print(f"{cpu_line['cpu']}; milliseconds of CPU time per picture, median (middle half of the rounds)\n")
    print("| clip | CRF | CABAC ms | CAVLC ms | CABAC / CAVLC | kbit/s CABAC | kbit/s CAVLC | x264 ultrafast ms |\n|---" + "|---:" * 7 + "|")
    same, equal = [], []
    for clip in CLIPS:
        by = {cell: {r["crf"]: r for r in rows if (r["clip"], r["cell"]) == (clip, cell)} for cell in CELLS}
        for crf in CRFS:
            n, o, x = (by[k][crf] for k in ("cabac", "cavlc", "x264"))
            same.append(n["ms"] / o["ms"])
            print(f"| {clip} | {crf:.0f} | {n['ms']:.2f} ({n['low']:.2f}-{n['high']:.2f}) | {o['ms']:.2f} ({o['low']:.2f}-{o['high']:.2f}) "
                  f"| {same[-1]:.2f}x | {n['kbps']:.0f} | {o['kbps']:.0f} | {x['ms']:.2f} |")
        for crf in CRFS[1:-1]:
            vmaf = by["cavlc"][crf]["vmaf"]
            vals = [at(by[k].values(), "ms", vmaf) for k in CELLS]
            equal.append((clip, vmaf, *vals))
    print(f"\nSame CRF: {st.geometric_mean(same):.2f}x on the mean, {min(same):.2f}x to {max(same):.2f}x.\n")
    print("| clip | VMAF | CABAC ms | CAVLC ms | ratio | x264 ultrafast ms | CABAC over x264 |\n|---" + "|---:" * 6 + "|")
    for clip, v, n, o, x in equal:
        print(f"| {clip} | {v:.1f} | " + ("| | |" if n is None else f"{n:.2f} | {o:.2f} | {n / o:.2f}x |") +
              (" | |" if x is None or n is None else f" {x:.2f} | {n / x:.2f}x |"))
    got = [n / o for _, _, n, o, _ in equal if n is not None]
    print(f"\nEqual VMAF: {st.geometric_mean(got):.2f}x on the mean of {len(got)} points, {min(got):.2f}x to {max(got):.2f}x.")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r, s = sub.add_parser("run"), sub.add_parser("report")
    r.add_argument("--rounds", type=int, required=True)
    r.add_argument("--out", required=True)
    s.add_argument("file")
    a = p.parse_args()
    {"run": run, "report": report}[a.cmd](a)


if __name__ == "__main__":
    main()
