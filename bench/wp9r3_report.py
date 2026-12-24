"""WP9 round 3: tables and hull ratios from bench/results/wp9r3-hull.jsonl (bench/wp9r3_hull.py report).

Quality at the clip's target bitrate: PSNR-Y, VMAF and SSIM interpolated linearly in log
bitrate between the sweep's points. Speed: the timed cell at the matched CRF (its bitrate is
the target within 2 %).

The hull (design 03, H2): x264's presets, fastest first, form a curve of speed against
quality at the target. For each avocet row and metric, the x264 speed at the quality avocet
equals within the 3.2 tolerance (x264 quality = avocet's + 0.1 dB PSNR-Y, + 0.5 VMAF) is
interpolated along that curve (log speed linear in quality between neighbouring presets). The
slowest x264 that avocet still equals on both metrics runs at the larger of the two speeds;
the hull ratio is avocet's speed over it. Where avocet does not reach x264 ultrafast's quality
on a metric (beyond the tolerance), the x264 speed is ultrafast's and the ratio, marked "<uf",
is an upper bound; where it is above the slowest preset measured, the x264 speed is that
preset's and the ratio, marked ">", is a lower bound.
"""

import math
from collections import defaultdict

TOL = {"psnr_y": 0.1, "vmaf": 0.5}
ORDER = ["ultrafast", "superfast", "veryfast", "faster"]


def at_target(points, target):
    pts = sorted(points, key=lambda p: p["kbps"])
    for lo, hi in zip(pts, pts[1:]):
        if lo["kbps"] <= target <= hi["kbps"]:
            t = (math.log(target) - math.log(lo["kbps"])) / (math.log(hi["kbps"]) - math.log(lo["kbps"]))
            return {k: lo[k] + t * (hi[k] - lo[k]) for k in ("psnr_y", "vmaf", "ssim")}
    raise ValueError(f"target {target} outside {[round(p['kbps']) for p in pts]}")


def hull_speed(curve, q, metric):
    """curve: [(quality, fps)] fastest preset first. The x264 speed at quality q."""
    if q <= curve[0][0]:
        return curve[0][1], "<uf"
    for (q0, f0), (q1, f1) in zip(curve, curve[1:]):
        if q0 < q <= q1 and q1 > q0:
            t = (q - q0) / (q1 - q0)
            return math.exp(math.log(f0) + t * (math.log(f1) - math.log(f0))), ""
    return min(f for _, f in curve), ">"


def report(lines, frames):
    points, times = defaultdict(list), {}
    for l in lines:
        if l.get("frames") != frames:
            continue
        if l["kind"] == "point":
            points[(l["encoder"], l["clip"], l["preset"])].append(l)
        elif l["kind"] == "time":
            times[(l["cell"], l["clip"], l["preset"])] = l  # the last run of a cell wins
    clips = sorted({k[1] for k in points})
    runtimes = sorted({c.split("-")[1] for c, _, _ in times})
    for clip in clips:
        target = next(iter(points[next(k for k in points if k[1] == clip)]))["target_kbps"]
        q = {}
        for (enc, c, preset), pts in points.items():
            if c == clip:
                # The latest sweep of a cell: its three points, appended together.
                q[(enc, preset)] = at_target(pts[-3:], target)
        print(f"\n### {clip} (target {target:.0f} kbit/s)\n")
        print("| encoder | preset | PSNR-Y | VMAF | SSIM | " + " | ".join(f"fps {r}" for r in runtimes) + " |")
        print("|---|---|---:|---:|---:|" + "---:|" * len(runtimes))
        for (enc, preset), v in sorted(q.items(), key=lambda kv: (kv[0][0], ORDER.index(kv[0][1]))):
            fps = [times.get((f"{enc}-{r}", clip, preset), {}).get("fps") for r in runtimes]
            cells = " | ".join("—" if f is None else f"{f:.1f}" for f in fps)
            print(f"| {enc} | {preset} | {v['psnr_y']:.2f} | {v['vmaf']:.2f} | {v['ssim']:.4f} | {cells} |")
        print("\n| avocet row | runtime | avocet fps | x264 speed at its PSNR-Y | at its VMAF | hull ratio |")
        print("|---|---|---:|---:|---:|---:|")
        for preset in ORDER:
            if ("avocet", preset) not in q:
                continue
            for r in runtimes:
                a = times.get((f"avocet-{r}", clip, preset))
                curve = [(q[("x264", p)], times.get((f"x264-{r}", clip, p), {}).get("fps")) for p in ORDER
                         if ("x264", p) in q]
                if a is None or any(f is None for _, f in curve):
                    continue
                s = {m: hull_speed([(qq[m], f) for qq, f in curve], q[("avocet", preset)][m] + TOL[m], m)
                     for m in TOL}
                worst = max(s.values(), key=lambda t: t[0])
                print(f"| {preset} | {r} | {a['fps']:.1f} | {s['psnr_y'][1]}{s['psnr_y'][0]:.1f} | "
                      f"{s['vmaf'][1]}{s['vmaf'][0]:.1f} | {worst[1]}{a['fps'] / worst[0]:.2f}x |")
