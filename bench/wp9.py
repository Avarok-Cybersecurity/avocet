#!/usr/bin/env python3
"""WP9 measurement driver (design 5.3, reduced for the speed rounds).

  bench/wp9.py avocet <clip.y4m> <frames> <preset> <qp> [--runs N] [--label L]
  bench/wp9.py x264   <clip.y4m> <frames> <preset> <kbps> [--runs N] [--label L]
  bench/wp9.py wasm-node|wasm-chromium <clip.y4m> <frames> <preset> <qp> [--runs N] [--label L]

WP9_DRIVER names another driver binary (a baseline build); WP9_WAIT_S is how long the
load gate waits (default 900 s); WP9_WASM_PKG another built crates/avocet-wasm.

wasm: crates/avocet-wasm/bench/h1.mjs with the simd128 module, keyint 250 like the native
driver, in Node or headless Chromium; its stream must equal the native driver's for the
same cell byte for byte (so its decode equals the reconstruction too).

avocet: the release bench driver (bench/drivers/avocet) times only the encode loop over
frames preloaded in memory. One extra run writes the reconstruction; FFmpeg decodes the
stream and the decode must equal it byte for byte (chapter 4.1), else the cell fails.

x264: the Homebrew CLI, one thread, CRF bisected until the bitrate is within 2% of
<kbps> (design 3.2); fps is x264's own encode-only figure (its y4m read is included).

Quality: one libvmaf pass with the psnr and float_ssim features, mean over frames (5.3.6).
Every cell appends one JSON line to bench/results/wp9-<date>.jsonl with the machine,
`uptime` load before and after, and the git sha. Runs refuse to start above load 6.
"""

import argparse, datetime, json, os, platform, re, statistics, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DRIVER = os.environ.get("WP9_DRIVER", os.path.join(ROOT, "bench/drivers/avocet/target/release/avocet-bench-driver"))
WASM_PKG = os.environ.get("WP9_WASM_PKG", os.path.join(ROOT, "crates/avocet-wasm"))
MAX_LOAD = 6.0


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def load1():
    return float(re.search(r"load averages?: ([\d.]+)", sh(["uptime"])).group(1))


def gate(wait_s=int(os.environ.get("WP9_WAIT_S", "900"))):
    """Waits (polling every 10 s, up to `wait_s`) for the 1-minute load to fall to MAX_LOAD."""
    import time
    deadline = time.time() + wait_s
    while (load := load1()) > MAX_LOAD:
        if time.time() > deadline:
            sys.exit(f"wp9: load {load} > {MAX_LOAD} for {wait_s} s; refusing to time")
        time.sleep(10)
    return load


def y4m_info(path):
    with open(path, "rb") as f:
        header = f.readline().decode()
    w = int(re.search(r" W(\d+)", header).group(1))
    h = int(re.search(r" H(\d+)", header).group(1))
    n, d = re.search(r" F(\d+):(\d+)", header).groups()
    return w, h, int(n) / int(d)


def quality(stream, clip, frames, tmp):
    """Decode `stream` with FFmpeg and score it against the first `frames` source frames."""
    log = os.path.join(tmp, "vmaf.json")
    sh(["ffmpeg", "-v", "error", "-y", "-i", stream, "-i", clip, "-frames:v", str(frames),
        "-lavfi", f"[0:v]setpts=PTS-STARTPTS[d];[1:v]trim=end_frame={frames},setpts=PTS-STARTPTS[r];"
        f"[d][r]libvmaf=feature=name=psnr|name=float_ssim:n_threads=16:log_fmt=json:log_path={log}",
        "-f", "null", "-"])
    pooled = json.load(open(log))["pooled_metrics"]
    return {"vmaf": pooled["vmaf"]["mean"], "psnr_y": pooled["psnr_y"]["mean"],
            "ssim": pooled["float_ssim"]["mean"]}


def bitexact(stream, recon, tmp):
    dec = os.path.join(tmp, "dec.yuv")
    sh(["ffmpeg", "-v", "error", "-y", "-i", stream, "-f", "rawvideo", "-pix_fmt", "yuv420p", dec])
    return subprocess.run(["cmp", "-s", dec, recon]).returncode == 0


def avocet_cell(a, tmp):
    stream, recon = os.path.join(tmp, "a.264"), os.path.join(tmp, "a.yuv")
    opts = a.opts.split() if a.opts else []
    run = lambda *extra: json.loads(sh([DRIVER, a.clip, str(a.frames), a.preset, str(a.value), stream, *opts, *extra]))
    first = run("--recon", recon)
    exact = bitexact(stream, recon, tmp)
    os.remove(recon)
    loads, fps_runs = [], []
    for _ in range(a.runs):
        loads.append(gate())
        fps_runs.append(run()["fps"])
    _, _, clip_fps = y4m_info(a.clip)
    kbps = first["bytes"] * 8 / 1000 / (a.frames / clip_fps)
    return {"encoder": "avocet", "qp": a.value, "options": a.opts, "fps_runs": fps_runs, "kbps": kbps,
            "bitexact_ffmpeg": exact, "loads": loads, **quality(stream, a.clip, a.frames, tmp)}


def wasm_cell(a, tmp):
    runtime = a.encoder.removeprefix("wasm-")
    native, wasm = os.path.join(tmp, "n.264"), os.path.join(tmp, "w.264")
    sh([DRIVER, a.clip, str(a.frames), a.preset, str(a.value), native])
    loads = [gate()]
    r = json.loads(sh(["node", os.path.join(WASM_PKG, "bench/h1.mjs"), runtime, "simd128", a.clip, str(a.frames),
                       str(a.value), str(a.runs), "--preset", a.preset, "--keyint", "250", "--out", wasm]))
    same = subprocess.run(["cmp", "-s", native, wasm]).returncode == 0
    return {"encoder": f"avocet-wasm simd128 ({r['runtime']})", "qp": a.value, "fps_runs":
            [round(a.frames / s, 3) for s in r["wall_s_runs"]], "kbps": r["kbps"], "same_as_native": same,
            "loads": loads, "wasm_pkg": WASM_PKG, **quality(wasm, a.clip, a.frames, tmp)}


def x264_encode(a, crf, stream):
    err = subprocess.run(["x264", "--preset", a.preset, "--threads", "1", "--crf", f"{crf:.3f}",
                          "--frames", str(a.frames), "-o", stream, a.clip],
                         check=True, capture_output=True, text=True).stderr
    m = re.search(r"encoded \d+ frames, ([\d.]+) fps, ([\d.]+) kb/s", err)
    return float(m.group(1)), float(m.group(2))


def x264_cell(a, tmp):
    stream = os.path.join(tmp, "x.264")
    lo, hi, crf = 0.0, 51.0, 23.0
    for _ in range(24):
        _, kbps = x264_encode(a, crf, stream)
        if abs(kbps / a.value - 1) <= 0.02:
            break
        lo, hi = (crf, hi) if kbps > a.value else (lo, crf)
        crf = (lo + hi) / 2
    loads, fps_runs = [], []
    for _ in range(a.runs):
        loads.append(gate())
        fps_runs.append(x264_encode(a, crf, stream)[0])
    _, kbps = x264_encode(a, crf, stream)
    return {"encoder": "x264 0.165 (Homebrew, NEON)", "crf": round(crf, 3), "fps_runs": fps_runs,
            "kbps": kbps, "matched": abs(kbps / a.value - 1) <= 0.02, "loads": loads,
            **quality(stream, a.clip, a.frames, tmp)}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("encoder", choices=["avocet", "x264", "wasm-node", "wasm-chromium"])
    p.add_argument("clip")
    p.add_argument("frames", type=int)
    p.add_argument("preset")
    p.add_argument("value", type=float, help="avocet: QP; x264: target kbit/s")
    p.add_argument("--runs", type=int, default=3)
    p.add_argument("--label", default="")
    p.add_argument("--opts", default="", help="avocet: extra driver options, e.g. '--subme 1'")
    a = p.parse_args()
    if a.encoder != "x264":
        a.value = int(a.value)
    before = gate()
    with tempfile.TemporaryDirectory() as tmp:
        cell = {"avocet": avocet_cell, "x264": x264_cell}.get(a.encoder, wasm_cell)(a, tmp)
    sha = sh(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"]).strip()
    dirty = bool(sh(["git", "-C", ROOT, "status", "--porcelain", "--", "crates"]).strip())
    line = {"schema": "wp9-1", "label": a.label, "clip": os.path.basename(a.clip), "frames": a.frames,
            "preset": a.preset, "threads": 1, **cell, "fps": statistics.median(cell["fps_runs"]),
            "load1": {"before": before, "after": load1()}, "git": sha + ("-dirty" if dirty else ""),
            "driver": "x264" if a.encoder == "x264" else DRIVER,
            "machine": {"cpu": sh(["sysctl", "-n", "machdep.cpu.brand_string"]).strip(),
                        "os": platform.platform()},
            "date": datetime.datetime.now().isoformat(timespec="seconds")}
    out = os.path.join(ROOT, "bench/results", f"wp9-{datetime.date.today().isoformat()}.jsonl")
    with open(out, "a") as f:
        f.write(json.dumps(line) + "\n")
    print(json.dumps({k: line[k] for k in ("label", "clip", "preset", "fps", "kbps", "psnr_y", "vmaf")}
                     | {k: line[k] for k in ("qp", "crf", "bitexact_ffmpeg", "matched", "same_as_native") if k in line}))


if __name__ == "__main__":
    main()
