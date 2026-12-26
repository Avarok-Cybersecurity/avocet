"""Closures of avocet_simd that the compiler kept as functions of their own, and the intra search's
functions, both without the function lists' cutoff.

An intrinsic called from a closure is inlined into a #[target_feature] kernel only if the closure
is; kept apart, it costs a call per use. Counted by the profile's own symbols (callgrind's
function, perf's symbol), not by inlining records, so an inlined closure never shows here.
"""

import collections, math, re, sys

sys.path.insert(0, __import__("os").path.join(__import__("os").path.dirname(__import__("os").path.abspath(__file__)), "..", "ci"))
from clips import CLIPS  # noqa: E402

_CLOSURE = re.compile(r"\{\{?closure")
_CRATE_HASH = re.compile(r"\[[0-9a-f]{16}\]")  # in perf's symbols, not in callgrind's
# The intra search, split into prediction, distortion (SATD) and the rest of a mode's trial.
INTRA = re.compile(r"avocet_core::(?:intra::|analysis::(?:intra|luma4|luma8))|avocet_core::.*::distortion"
                   r"|avocet_(?:core|simd)::.*(?:satd|sa8d)")


def of(costs):
    """{symbol: cost} of the closures under avocet_simd in (symbol, cost) pairs."""
    return _select(costs, lambda s: "avocet_simd" in s and _CLOSURE.search(s))


def intra(costs):
    """{symbol: cost} of the intra search's functions in (symbol, cost) pairs."""
    return _select(costs, INTRA.search)


def _select(costs, keep):
    out = collections.Counter()
    for symbol, cost in costs:
        symbol = _CRATE_HASH.sub("", symbol)
        if keep(symbol):
            out[symbol] += cost
    return dict(out)


def _per_mb(cell, source):
    """What one unit of a source's cost is worth per macroblock: ns for perf, Ir for callgrind."""
    clip = CLIPS[cell["clip"]]
    mbs = math.ceil(clip["width"] / 16) * math.ceil(clip["height"] / 16)
    if source == "callgrind":
        return 1 / (mbs * cell["callgrind"]["frames"])
    return 1e9 * cell["timing"]["cpu_s"] / cell["perf"]["total"] / (mbs * cell["frames"])


def table(cells, key="simd_closures"):
    """Markdown: per preset and symbol of `key`, the mean ns and instructions per macroblock at one thread."""
    sums, of_preset = collections.defaultdict(lambda: {"perf": 0.0, "callgrind": 0.0}), collections.Counter()
    for c in cells:
        if c["encoder"] != "avocet" or c["threads"] != 1:
            continue
        of_preset[c["preset"]] += 1
        for source in ("perf", "callgrind"):
            for symbol, cost in c[source].get(key, {}).items():
                sums[(c["preset"], symbol)][source] += cost * _per_mb(c, source)
    if not of_preset:
        return "No one-thread avocet cell in this run."
    if not sums:
        return f"None in {sum(of_preset.values())} one-thread cells ({', '.join(sorted(of_preset))})."
    lines = ["| preset | symbol | ns/MB | instructions/MB |", "|---|---|---:|---:|"]
    for (preset, symbol), v in sorted(sums.items(), key=lambda kv: -kv[1]["perf"]):
        n = of_preset[preset]
        lines.append(f"| {preset} | `{symbol}` | {v['perf'] / n:.1f} | {v['callgrind'] / n:.1f} |")
    return "\n".join(lines)
