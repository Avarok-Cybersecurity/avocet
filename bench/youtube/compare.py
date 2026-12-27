#!/usr/bin/env python3
"""Compares an H.264 file YouTube made of a clip with avocet's and x264's (bench/youtube/README.md).

  bench/youtube/compare.py --source <clip>.y4m --youtube <file.mp4> [--youtube <another>] --out <dir>
                           [--presets medium,slow,slower] [--max-frames N]

Each delivered file must have the source's size and frame rate. Its frames are lined up with the
source's, and all three encoders' pictures are scored against the same source frames. avocet and x264
get the delivered file's longest key-frame distance, one thread, aq-mode 1 and no other option.
Writes <out>/<source name>.json (for player.html) and .md.
"""

import argparse, json, math, os, re, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "ci"), os.path.join(HERE, "..")]
import media  # noqa: E402
from bdrate import bd_rate  # noqa: E402
from wp9 import DRIVER, quality, sh, y4m_info  # noqa: E402

CRFS = [16.0, 20.0, 24.0, 28.0, 32.0, 36.0]
METRICS = ("vmaf", "xpsnr_y", "psnr_y")
ENCODERS = ("avocet", "x264")
BD_POINTS = 4  # what bdrate.py's cubic needs


def score(stream, ref, n, tmp):
    log = os.path.join(tmp, "xpsnr.log")
    sh(["ffmpeg", "-v", "error", "-y", "-i", stream, "-i", ref, "-lavfi",
        f"[0:v]setpts=PTS-STARTPTS[d];[1:v]setpts=PTS-STARTPTS[r];[d][r]xpsnr=stats_file={log}", "-f", "null", "-"])
    with open(log) as f:
        last = f.read().strip().splitlines()[-1]
    return {**quality(stream, ref, n, tmp), "xpsnr_y": float(re.search(r"y: *([\d.]+)", last).group(1))}


def encode(encoder, ref, n, fps, preset, crf, keyint, stream):
    """The bitrate in kbit/s of `ref` coded into `stream`."""
    if encoder == "x264":
        cmd = ["x264", "--preset", preset, "--aq-mode", "1", "--keyint", str(keyint), "--threads", "1", "--crf",
               f"{crf:.3f}", "-o", stream, ref]
    else:
        cmd = [DRIVER, ref, str(n), preset, f"crf{crf:.3f}", stream, "--aq-mode", "1", "--keyint", str(keyint)]
    subprocess.run(cmd, check=True, capture_output=True, env=dict(os.environ, AVOCET_THREADS="1"))
    return os.path.getsize(stream) * 8 * fps / n / 1000


def closest(rate, target):
    """The CRF in steps of 1/16 whose bitrate is closest to the target, by bisection."""
    lo, hi, tried = 1.0, 51.0, {}
    while hi - lo > 1 / 16:
        mid = round((lo + hi) * 8) / 16
        if mid in tried:
            break
        tried[mid] = rate(mid)
        lo, hi = (mid, hi) if tried[mid] > target else (lo, mid)
    return min(tried, key=lambda x: abs(math.log(tried[x] / target)))


def rate_at(points, metric, value):
    """The bitrate at which `points` reach `value` (straight lines in log rate); None outside them."""
    pts = sorted((p[metric], math.log(p["kbps"])) for p in points)
    for (q0, r0), (q1, r1) in zip(pts, pts[1:]):
        if q0 <= value <= q1:
            return math.exp(r0 if q1 == q0 else r0 + (r1 - r0) * (value - q0) / (q1 - q0))
    return None


def against(source, path, presets, limit, tmp):
    """One delivered file: its facts and scores, and each encoder's at the same bitrate and on a curve."""
    w, h, fps = y4m_info(source)
    got = media.facts(path)
    if (got["width"], got["height"]) != (w, h) or abs(got["fps"] - fps) > 0.01:
        sys.exit(f"{path} is {got['width']}x{got['height']} at {got['fps']:.3f}, the source {w}x{h} at {fps:.3f}: "
                 "take the source made for that size (prepare.py)")
    dec, ref, yt = (os.path.join(tmp, x) for x in ("dec.y4m", "ref.y4m", "yt.y4m"))
    media.to_y4m(path, dec)
    first_src, first_got, n = media.align(media.thumbs(source), media.thumbs(dec))
    n = min(n, limit or n)
    media.cut(source, first_src, n, ref)
    media.cut(dec, first_got, n, yt)
    row = {"file": os.path.basename(path), **got, "first_source_frame": first_src, "first_delivered_frame": first_got,
           "frames_compared": n, **score(yt, ref, n, tmp), "ours": {}}
    s = os.path.join(tmp, "s.264")
    for encoder in ENCODERS:
        for preset in presets:
            def rate(crf):
                return encode(encoder, ref, n, fps, preset, crf, got["gop_max"], s)

            def point(crf):
                return {"crf": crf, "kbps": rate(crf), "bytes": os.path.getsize(s), **score(s, ref, n, tmp)}

            same, curve = point(closest(rate, got["kbps"])), [point(crf) for crf in CRFS]
            need = {m: rate_at([*curve, same], m, row[m]) for m in METRICS}
            row["ours"][f"{encoder} {preset}"] = {"same_bitrate": same, "curve": curve, "bits_at_equal_quality_percent": {
                m: None if r is None else 100 * (r / got["kbps"] - 1) for m, r in need.items()}}
            print(f"{row['file']}: {encoder} {preset} done", flush=True)
    return row


def num(v, sign=False):
    return "outside the curve" if v is None else f"{v:+.1f} %" if sign else f"{v:.2f}"


def text(name, rows):
    out = [f"# {name}: H.264 delivered by YouTube against avocet and x264", ""]
    for r in rows:
        out += [f"## {r['file']}", "", f"{r['width']}x{r['height']} at {r['fps']:.3f} frames per second, {r['profile']} profile, level "
                f"{r['level']}, {r['kbps']:.0f} kbit/s (video only), {r['frames']} frames ({r['types']['I']} I, {r['types']['P']} P, "
                f"{r['types']['B']} B), key frames {r['gop_min']} to {r['gop_max']} frames apart. {r['frames_compared']} frames "
                f"compared, from source frame {r['first_source_frame']}.", "",
                "| encoder | kbit/s | VMAF | XPSNR-Y | PSNR-Y | bits for YouTube's VMAF | for its XPSNR-Y | for its PSNR-Y |",
                "|---|---:|---:|---:|---:|---:|---:|---:|",
                f"| YouTube | {r['kbps']:.0f} | " + " | ".join(num(r[m]) for m in METRICS) + " | | | |"]
        for cell, o in r["ours"].items():
            s = o["same_bitrate"]
            out.append(f"| {cell} | {s['kbps']:.0f} | " + " | ".join(num(s[m]) for m in METRICS) + " | " + " | ".join(
                num(o["bits_at_equal_quality_percent"][m], True) for m in METRICS) + " |")
        out.append("")
    out += ["Bits for YouTube's quality: negative means fewer bits than YouTube's file at the same score."]
    if len(rows) >= BD_POINTS:
        out += ["", f"## BD-rate against YouTube's {len(rows)} files", "", "| encoder | VMAF | XPSNR-Y | PSNR-Y |", "|---|---:|---:|---:|"]
        for cell in rows[0]["ours"]:
            bd = [bd_rate(rows, rows[0]["ours"][cell]["curve"], m) for m in METRICS]
            out.append(f"| {cell} | " + " | ".join(num(b, True) for b in bd) + " |")
    return "\n".join(out) + "\n"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--source", required=True)
    p.add_argument("--youtube", required=True, action="append")
    p.add_argument("--out", required=True)
    p.add_argument("--presets", default="medium,slow,slower")
    p.add_argument("--max-frames", type=int, default=0)
    a = p.parse_args()
    if not os.path.exists(DRIVER):
        sys.exit(f"{DRIVER} is missing: cargo build --release in bench/drivers/avocet")
    name = os.path.splitext(os.path.basename(a.source))[0]
    rows = []
    for path in a.youtube:
        with tempfile.TemporaryDirectory() as tmp:
            try:
                rows.append(against(a.source, path, a.presets.split(","), a.max_frames, tmp))
            except ValueError as e:
                sys.exit(f"{path}: {e}")
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, name + ".json"), "w") as f:
        json.dump({"clip": name, "files": rows}, f, indent=1)
    with open(os.path.join(a.out, name + ".md"), "w") as f:
        f.write(text(name, rows))
    print(text(name, rows))


if __name__ == "__main__":
    main()
