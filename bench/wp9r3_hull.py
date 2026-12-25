#!/usr/bin/env python3
"""WP9 round 3: the equal-quality hull (design 03 H2) and the timed cells, native and wasm.

  bench/wp9r3_hull.py sweep x264|avocet [--clips a,b] [--presets p,q] [--frames N]
  bench/wp9r3_hull.py time <cells> [--clips ..] [--presets ..] [--rounds R] [--frames N]
  bench/wp9r3_hull.py report [--tag T]

sweep: per clip and preset, the CRF that lands on the clip's target bitrate (bisected
within 2 %), then three points: that CRF and CRF -/+ 3 (x264) or -/+ 3 (avocet). Each point
is one encode scored by one libvmaf pass (PSNR-Y, VMAF, SSIM); avocet's matched point is also
checked against FFmpeg's decode of its reconstruction. x264's quality is the same in every
runtime: ffmpeg.wasm's libx264 writes the same stream (checked per timed cell by size).

time: <cells> is a comma list of x264-native, x264-node, x264-chromium, avocet-native,
avocet-node, avocet-chromium. At each clip/preset's matched CRF, `rounds` rounds visit the
cells in turn (interleaved); a wasm cell is one process with one warm-up and three timed
encodes (bench/wasm/cell.mjs), a native cell three encodes (x264's own fps; avocet's driver
times only its encode loop). The figure is the median over every timed encode.

Clips are 120-frame cuts in WP9R3_CLIPS (<clip>_<frames>.y4m); FFMPEG_CORE_DIR names
@ffmpeg/core's dist/umd. Lines go to bench/results/wp9r3-hull.jsonl (to WP9R3_ROUND_OUT
when set) with machine, versions, load and git sha.
"""

import argparse, datetime, json, math, os, platform, re, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wp9 import DRIVER, ROOT, bitexact, load1, quality, sh, y4m_info  # noqa: E402

CLIPS = os.environ.get("WP9R3_CLIPS", "")
OUT = os.path.join(ROOT, "bench/results/wp9r3-hull.jsonl")
# A later round's lines (sweeps and timed cells) may go to their own file; every command
# reads this file after the round 3 file, and the last sweep or timing of a cell wins.
ROUND_OUT = os.environ.get("WP9R3_ROUND_OUT", OUT)
TARGETS = {"pedestrian_area_1080p25_300f": 4983.0, "fourpeople_720p60_300f": 1744.0,
           "sintel_trailer_1080p24_f480_300f": 4213.0, "parkrun_720p50_300f": 33103.0}
CELL = os.path.join(ROOT, "bench/wasm/cell.mjs")
STEP = 3.0


def clip_path(clip, frames):
    return os.path.join(CLIPS, f"{clip}_{frames}.y4m")


def emit(line):
    line |= {"git": sh(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"]).strip()
             + ("-dirty" if sh(["git", "-C", ROOT, "status", "--porcelain", "--", "crates"]).strip() else ""),
             "machine": {"cpu": sh(["sysctl", "-n", "machdep.cpu.brand_string"]).strip(), "os": platform.platform()},
             "date": datetime.datetime.now().isoformat(timespec="seconds")}
    with open(ROUND_OUT, "a") as f:
        f.write(json.dumps(line) + "\n")
    return line


def kbps_of(nbytes, frames, clip_fps):
    return nbytes * 8 / 1000 / (frames / clip_fps)


def x264_native(path, frames, preset, crf, stream):
    err = subprocess.run(["x264", "--preset", preset, "--threads", "1", "--crf", f"{crf:.3f}", "--frames", str(frames),
                          "-o", stream, path], check=True, capture_output=True, text=True).stderr
    m = re.search(r"encoded \d+ frames, ([\d.]+) fps", err)
    return float(m.group(1))


def avocet_native(path, frames, preset, crf, stream, *extra):
    return json.loads(sh([DRIVER, path, str(frames), preset, f"crf{crf:.3f}", stream, *extra]))["fps"]


def encode(encoder, path, frames, preset, crf, stream):
    return (x264_native if encoder == "x264" else avocet_native)(path, frames, preset, crf, stream)


def bisect(encoder, path, frames, preset, target, stream, clip_fps, encode_fn=None):
    """encode_fn: another encode(encoder, path, frames, preset, crf, stream), e.g. with extra options."""
    lo, hi, crf = 0.0, 51.0, 26.0
    tried = []
    for _ in range(24):
        (encode_fn or encode)(encoder, path, frames, preset, crf, stream)
        k = kbps_of(os.path.getsize(stream), frames, clip_fps)
        if abs(k / target - 1) <= 0.02:
            return crf
        tried.append((crf, k))
        lo, hi = (crf, hi) if k > target else (lo, crf)
        crf = (lo + hi) / 2
    # An encoder's rate can jump between neighbouring CRFs, with the target inside the jump: then
    # the nearest rate tried is the match, up to 5 % off (quality is interpolated at the target).
    crf, k = min(tried, key=lambda t: abs(t[1] / target - 1))
    if abs(k / target - 1) <= 0.05:
        return crf
    raise SystemExit(f"{encoder} {preset}: no CRF within 5 % of {target}; tried (CRF, kbit/s) " +
                     ", ".join(f"{q:.4f}: {k:.0f}" for q, k in tried))


def sweep(a):
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "s.264")
        for clip in a.clips:
            path = clip_path(clip, a.frames)
            _, _, clip_fps = y4m_info(path)
            for preset in a.presets:
                crf = bisect(a.encoder, path, a.frames, preset, TARGETS[clip], stream, clip_fps)
                for d in (-STEP, 0.0, STEP):
                    encode(a.encoder, path, a.frames, preset, crf + d, stream)
                    line = {"schema": "wp9r3-hull-1", "kind": "point", "encoder": a.encoder, "clip": clip,
                            "frames": a.frames, "preset": preset, "crf": round(crf + d, 3), "matched": d == 0.0,
                            "bytes": os.path.getsize(stream),
                            "kbps": kbps_of(os.path.getsize(stream), a.frames, clip_fps),
                            "target_kbps": TARGETS[clip], **quality(stream, path, a.frames, tmp)}
                    if a.encoder == "avocet" and d == 0.0:
                        recon = os.path.join(tmp, "r.yuv")
                        avocet_native(path, a.frames, preset, crf, stream, "--recon", recon)
                        line["bitexact_ffmpeg"] = bitexact(stream, recon, tmp)
                        os.remove(recon)
                    emit(line)
                    print(f"{a.encoder} {clip[:12]:12} {preset:9} crf {crf + d:6.2f} {line['kbps']:9.1f} kbit/s "
                          f"PSNR {line['psnr_y']:.2f} VMAF {line['vmaf']:.2f}", flush=True)


def matched(encoder, clip, frames, preset):
    pts = [p for p in read_lines() if p.get("kind") == "point" and p["encoder"] == encoder and p["clip"] == clip
           and p["frames"] == frames and p["preset"] == preset and p["matched"]]
    if not pts:
        raise SystemExit(f"no sweep for {encoder} {clip} {preset}")
    return pts[-1]


def wasm_cell(runtime, encoder, path, frames, preset, crf, out):
    args = (["--", preset, f"crf{crf:.3f}", "250"] if encoder == "avocet" else
            ["--", "-i", "@IN", "-c:v", "libx264", "-preset", preset, "-crf", f"{crf:.3f}", "-threads", "1",
             "-f", "h264", "@OUT"])
    return json.loads(sh(["node", CELL, runtime, encoder, path, str(frames), "3", *args, "--out", out]))


def time_cells(a):
    with tempfile.TemporaryDirectory() as tmp:
        for clip in a.clips:
            path = clip_path(clip, a.frames)
            for preset in a.presets:
                cells = {c: {"fps": [], "load": [], "bytes": None} for c in a.cells}
                ref = {e: matched(e, clip, a.frames, preset) for e in {c.split("-")[0] for c in a.cells}}
                for _ in range(a.rounds):
                    for c in a.cells:
                        enc, rt = c.split("-")
                        crf, out = ref[enc]["crf"], os.path.join(tmp, f"{c}.264")
                        cells[c]["load"].append(load1())
                        if rt == "native":
                            cells[c]["fps"] += [encode(enc, path, a.frames, preset, crf, out) for _ in range(3)]
                            cells[c]["bytes"], cells[c]["runtime"] = os.path.getsize(out), "native"
                        else:
                            r = wasm_cell(rt, enc, path, a.frames, preset, crf, out)
                            cells[c]["fps"] += [a.frames / s for s in r["wall_s_runs"]]
                            cells[c]["bytes"], cells[c]["runtime"] = r["bytes"], r["runtime"]
                for c, v in cells.items():
                    enc = c.split("-")[0]
                    # ffmpeg.wasm's stream differs from the CLI's only in the version SEI.
                    same = abs(v["bytes"] - ref[enc]["bytes"]) <= (64 if enc == "x264" else 0)
                    line = emit({"schema": "wp9r3-hull-1", "kind": "time", "cell": c, "runtime": v["runtime"],
                                 "clip": clip, "frames": a.frames, "preset": preset, "crf": ref[enc]["crf"],
                                 "fps_runs": [round(f, 3) for f in v["fps"]], "fps": statistics.median(v["fps"]),
                                 "bytes": v["bytes"], "same_stream_as_sweep": same, "load1": v["load"],
                                 "load1_after": load1()})
                    print(f"{c:16} {clip[:12]:12} {preset:9} {line['fps']:8.2f} fps  same {same}  "
                          f"load {min(v['load']):.1f}-{max(v['load']):.1f}", flush=True)


def read_lines():
    paths = [OUT] + ([ROUND_OUT] if ROUND_OUT != OUT else [])
    return [json.loads(l) for p in paths if os.path.exists(p) for l in open(p)]


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    for name in ("sweep", "time"):
        s = sub.add_parser(name)
        s.add_argument("encoder" if name == "sweep" else "cells")
        s.add_argument("--clips", default=",".join(TARGETS))
        s.add_argument("--presets", default="ultrafast,superfast,veryfast,faster")
        s.add_argument("--frames", type=int, default=120)
        s.add_argument("--rounds", type=int, default=2)
    r = sub.add_parser("report")
    r.add_argument("--frames", type=int, default=120)
    a = p.parse_args()
    if a.cmd == "report":
        from wp9r3_report import report  # noqa: E402
        report(read_lines(), a.frames)
        sys.exit(0)
    if not CLIPS:
        sys.exit("WP9R3_CLIPS is not set")
    a.clips, a.presets = a.clips.split(","), a.presets.split(",")
    if a.cmd == "sweep":
        sweep(a)
    else:
        a.cells = a.cells.split(",")
        time_cells(a)


if __name__ == "__main__":
    main()
