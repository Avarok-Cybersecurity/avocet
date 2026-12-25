"""Quality at the clip's target bitrate, and the hull ratio, for the CI suites' report.

Method of design 16.1 / bench/wp9r3_report.py (reused, not copied): a sweep's three points are
interpolated linearly in log bitrate to the target; x264's presets form a speed-against-quality
curve; avocet's speed is divided by x264's speed at avocet's quality plus the tolerance (TOL),
the slower bound of PSNR-Y and VMAF.

One addition: a stream timed in another context (ffmpeg.wasm's libx264, or x264 with frame
threads) can differ from the one-thread CLI stream the sweep measured. Such a stream is scored
once, and its single point is moved to the target bitrate along the CLI sweep's slope between
the two sweep points around it (`shifted`). Its bitrate is within a few percent of the
target, so the move is small; the report shows how far.
"""

import math

from wp9r3_report import TOL, at_target, hull_speed  # noqa: F401

METRICS = ("psnr_y", "vmaf", "ssim")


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
    return {m: measured[m] + (hi[m] - lo[m]) / span * move for m in METRICS}


def x264_quality(sweep, clip, preset, target, timed):
    """x264's quality at the target for a timed cell: the sweep's, or the timed stream's own."""
    points = latest_three(sweep, "x264", clip, preset)
    if timed.get("same_stream_as_sweep", True) or "quality" not in timed:
        return at_target(points, target), 0.0
    return shifted(points, timed["kbps"], timed["quality"], target), timed["kbps"] / target - 1


def hull(avocet_q, curve):
    """curve: [(x264 quality dict, x264 fps)] fastest preset first. (x264 speed, mark, binding)."""
    s = {m: hull_speed([(q[m], f) for q, f in curve], avocet_q[m] + TOL[m], m) for m in TOL}
    metric = max(s, key=lambda m: s[m][0])
    return s[metric][0], s[metric][1], metric


def passes(ratio, mark):
    """The owner's bar: faster than x264 at equal quality; "<uf" (below x264 ultrafast's quality)
    can never pass, ">" (above the slowest x264 measured) is a lower bound and may."""
    return ratio > 1.0 and mark != "<uf"
