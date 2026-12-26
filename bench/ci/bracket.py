"""A target bitrate inside an encoder's rate jump (docs/design/22-ci-bench.md 22.2).

An encoder's rate can jump between neighbouring CRFs with the clip's target inside the jump, so no
CRF is within 2 % of it (x264 veryfast --tune psnr on parkrun: 31697 or 34156 kbit/s around 33103).
The bitrate rule stays: nothing is timed off target. If the CRF search tried two CRFs whose rates
bracket the target, the cell is timed and scored at both, and every figure (fps, each quality
metric) is interpolated linearly in log rate to the target; peak memory takes the larger. No
bracket, no cell. The same for both encoders.

An encoder whose rate stays above the target even at CRF 51 cannot reach it: `floor` gives that
rate. The report records the cell as a loss in every context (avocet), or the sweep fails (x264,
whose whole preset curve the hull needs). Pure functions: no I/O.
"""

import math

MAX_CRF = 51.0


def bracket(tried, target):
    """tried: [(crf, kbit/s)]. ((crf, rate) just below the target, (crf, rate) just above), or None."""
    below = [t for t in tried if t[1] < target]
    above = [t for t in tried if t[1] > target]
    if not below or not above:
        return None
    return max(below, key=lambda t: t[1]), min(above, key=lambda t: t[1])


def weight(k_below, k_above, target):
    """Where the target lies between two rates, linearly in log rate: 0 at k_below, 1 at k_above."""
    return (math.log(target) - math.log(k_below)) / (math.log(k_above) - math.log(k_below))


def at_target(values, rates, target, peak=()):
    """values: a tuple of figures per timing point (one point, or the two bracketing ones);
    rates: each point's kbit/s. (The figures at the target, the weight or None for one point).
    Indices in `peak` take the larger of the two instead (peak memory is not a rate trend)."""
    if len(values) == 1:
        return tuple(values[0]), None
    w = weight(rates[0], rates[1], target)
    return tuple(max(a, b) if i in peak else a + (b - a) * w for i, (a, b) in enumerate(zip(*values))), w


def quality_at(qualities, rates, target):
    """Each metric the two bracketing points share, interpolated to the target as at_target does."""
    w = weight(rates[0], rates[1], target)
    a, b = qualities
    return {m: a[m] + (b[m] - a[m]) * w for m in a if m in b}


def fields(points, weight):
    """What a timed line records about a bracketed cell (none for a matched one)."""
    if weight is None:
        return {}
    return {"bracket": [{"crf": p["crf"], "kbps": p["kbps"]} for p in points], "target_weight": weight}


def floor(tried, target):
    """The rate at CRF 51 if every CRF tried stays above the target and the search reached CRF 51
    (bisection gets within 1e-6 of it); otherwise None."""
    if not tried or any(k <= target for _, k in tried):
        return None
    crf, k = max(tried, key=lambda t: t[0])
    return k if crf >= MAX_CRF - 1e-3 else None
