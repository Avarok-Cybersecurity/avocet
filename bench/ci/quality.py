"""Quality at the clip's target bitrate, and the hull ratio, for the CI suites' report.

Method of design 16.1 / bench/wp9r3_report.py (reused, not copied): a sweep's three points are
interpolated linearly in log bitrate to the target; x264's presets form a speed-against-quality
curve; avocet's speed is divided by x264's speed at avocet's quality plus the tolerance (TOL),
the slower bound of PSNR-Y and VMAF.

Additions: metrics are those of the job's mode (bench/ci/common.py MODES; XPSNR-Y joins PSNR-Y
and VMAF), and every ratio carries an uncertainty band (`band`). A stream timed in another context (ffmpeg.wasm's libx264, or x264 with frame
threads) can differ from the one-thread CLI stream the sweep measured. Such a stream is scored
once, and its single point is moved to the target bitrate along the CLI sweep's slope between
the two sweep points around it (`shifted`). Its bitrate is within a few percent of the
target, so the move is small; the report shows how far.
"""

import math
import statistics

from wp9r3_report import hull_speed

METRICS = ("psnr_y", "vmaf", "ssim", "xpsnr_y")
TOL = {"psnr_y": 0.1, "vmaf": 0.5, "xpsnr_y": 0.1}  # design 03 3.2; XPSNR in dB like PSNR


def at_target(points, target):
    """Every metric the points share, interpolated linearly in log bitrate to `target`."""
    pts = sorted(points, key=lambda p: p["kbps"])
    keys = [m for m in METRICS if all(m in p for p in pts)]
    for lo, hi in zip(pts, pts[1:]):
        if lo["kbps"] <= target <= hi["kbps"]:
            t = (math.log(target) - math.log(lo["kbps"])) / (math.log(hi["kbps"]) - math.log(lo["kbps"]))
            return {k: lo[k] + t * (hi[k] - lo[k]) for k in keys}
    raise ValueError(f"target {target} outside {[round(p['kbps']) for p in pts]}")


def latest_three(sweep, encoder, clip, preset):
    pts = [p for p in sweep if p.get("kind") == "point" and p["encoder"] == encoder and p["clip"] == clip
           and p["preset"] == preset]
    if len(pts) < 3:
        raise ValueError(f"sweep for {encoder} {clip} {preset} has {len(pts)} points")
    return pts[-3:]


def shifted(points, kbps, measured, target):
    """`measured` (a quality dict at `kbps`) moved to `target` along the sweep's local slope."""
    pts = sorted(points, key=lambda p: p["kbps"])
    lo, hi = (pts[0], pts[1]) if kbps <= pts[1]["kbps"] else (pts[1], pts[2])
    span = math.log(hi["kbps"]) - math.log(lo["kbps"])
    move = math.log(target) - math.log(kbps)
    return {m: measured[m] + (hi[m] - lo[m]) / span * move for m in METRICS if m in measured and m in lo}


def x264_quality(sweep, clip, preset, target, timed):
    """x264's quality at the target for a timed cell: the sweep's, or the timed stream's own."""
    points = latest_three(sweep, "x264", clip, preset)
    if timed.get("same_stream_as_sweep", True) or "quality" not in timed:
        return at_target(points, target), 0.0
    return shifted(points, timed["kbps"], timed["quality"], target), timed["kbps"] / target - 1


def speed_at(avocet_q, curve, metrics, offset):
    """x264's speed where it equals avocet's quality plus offset x TOL on every metric (the slowest)."""
    s = {m: hull_speed([(q[m], f) for q, f in curve], avocet_q[m] + offset * TOL[m], m) for m in metrics}
    metric = max(s, key=lambda m: s[m][0])
    return s[metric][0], s[metric][1], metric


def hull(avocet_q, curve, metrics):
    """curve: [(x264 quality dict, x264 fps)] fastest preset first. (x264 speed, mark, binding)."""
    return speed_at(avocet_q, curve, metrics, 1.0)


def spread(runs):
    """Half the interquartile range over the median: the run-to-run noise of a timed cell."""
    if len(runs) < 4:
        return 0.0
    q1, _, q3 = statistics.quantiles(runs, n=4)
    return (q3 - q1) / 2 / statistics.median(runs)


def band(avocet_fps, avocet_runs, avocet_q, curve, x264_runs, metrics):
    """The ratio's uncertainty: avocet's quality taken TOL lower and higher (hull interpolation and
    per-clip quality noise; x264 then runs at its quality without and with twice the tolerance)
    combined with the run-to-run spread of avocet's cell and the noisiest x264 cell."""
    sa, sx = spread(avocet_runs), max((spread(r) for r in x264_runs), default=0.0)
    fast, _, _ = speed_at(avocet_q, curve, metrics, 0.0)
    slow, _, _ = speed_at(avocet_q, curve, metrics, 2.0)
    ends = (avocet_fps * (1 - sa) / (fast * (1 + sx)), avocet_fps * (1 + sa) / (slow * (1 - sx)))
    return min(ends), max(ends)


def passes(ratio, mark):
    """The owner's bar: faster than x264 at equal quality; "<uf" (below x264 ultrafast's quality)
    can never pass, ">" (above the slowest x264 measured) is a lower bound and may."""
    return ratio > 1.0 and mark != "<uf"
