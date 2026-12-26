"""Bjontegaard rate difference: cubic fit of log rate on quality, averaged over the overlap."""

import math


def fit(xs, ys):
    """Least-squares cubic y(x) (normal equations), coefficients low to high."""
    m = [[sum(x ** (i + j) for x in xs) for j in range(4)] for i in range(4)]
    v = [sum(y * x ** i for x, y in zip(xs, ys)) for i in range(4)]
    for i in range(4):
        p = max(range(i, 4), key=lambda r: abs(m[r][i]))
        m[i], m[p], v[i], v[p] = m[p], m[i], v[p], v[i]
        for r in range(i + 1, 4):
            f = m[r][i] / m[i][i]
            m[r] = [a - f * b for a, b in zip(m[r], m[i])]
            v[r] -= f * v[i]
    coef = [0.0] * 4
    for i in reversed(range(4)):
        coef[i] = (v[i] - sum(m[i][j] * coef[j] for j in range(i + 1, 4))) / m[i][i]
    return coef


def integral(coef, lo, hi):
    return sum(k / (i + 1) * (hi ** (i + 1) - lo ** (i + 1)) for i, k in enumerate(coef))


def bd_rate(ref, test, metric):
    """Percent bitrate change of `test` against `ref` at equal `metric`; None without overlap."""
    qr, qt = [p[metric] for p in ref], [p[metric] for p in test]
    lo, hi = max(min(qr), min(qt)), min(max(qr), max(qt))
    if hi - lo < 1e-6:
        return None
    cr = fit(qr, [math.log(p["kbps"]) for p in ref])
    ct = fit(qt, [math.log(p["kbps"]) for p in test])
    avg = (integral(ct, lo, hi) - integral(cr, lo, hi)) / (hi - lo)
    return 100 * (math.exp(avg) - 1)
