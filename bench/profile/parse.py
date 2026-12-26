"""Readers of the raw profiles: callgrind out files and `perf script` text, both reduced to self
cost per frame chain and then to areas (bench/profile/areas.py).

  parse.py callgrind <callgrind.out> [binary]     (prints the area table)
  parse.py perf <perf-script.txt[.gz]> <binary>   (the same, from cpu-clock samples)
"""

import bisect, collections, gzip, re, subprocess, sys

sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
import closures  # noqa: E402
from areas import AREAS, classify  # noqa: E402

TOP = 60


def _open(path):
    return gzip.open(path, "rt", errors="replace") if path.endswith(".gz") else open(path, errors="replace")


# --- callgrind ----------------------------------------------------------------------------------

_NAME = re.compile(r"^\((\d+)\)(?: (.*))?$")
_KIND = {"fl": "file", "fi": "file", "fe": "file", "cfi": "file", "cfl": "file",
         "fn": "fn", "cfn": "fn", "ob": "ob", "cob": "ob"}


def callgrind_self(path):
    """{(object, function's file, file of the cost line, function): self Ir}, and the total Ir."""
    names = {"file": {}, "fn": {}, "ob": {}}
    cost = collections.Counter()
    ob = fl = cur = fn = ""
    skip_next = False
    total = None

    def name(kind, value):
        m = _NAME.match(value)
        if not m:
            return value
        if m.group(2) is not None:
            names[kind][m.group(1)] = m.group(2)
            return m.group(2)
        return names[kind].get(m.group(1), value)

    with _open(path) as f:
        for line in f:
            line = line.rstrip("\n")
            if not line:
                continue
            c = line[0]
            if c.isdigit() or c in "+-*":
                if skip_next:
                    skip_next = False
                    continue
                parts = line.split()
                if len(parts) >= 2:
                    cost[(ob, fl, cur, fn)] += int(parts[1])
                continue
            key, _, value = line.partition("=")
            if key in _KIND:
                v = name(_KIND[key], value)
                if key == "ob":
                    ob = v
                elif key == "fl":
                    fl = cur = v
                elif key in ("fi", "fe"):
                    cur = v
                elif key == "fn":
                    fn, cur = v, fl
            elif key == "calls":
                skip_next = True
            elif line.startswith(("totals:", "summary:")):
                total = int(line.split()[1])
    measured = sum(cost.values())
    return cost, total if total is not None else measured


def text_symbols(binary):
    """Sorted [(address, name)] of every code symbol, those of size 0 included (valgrind drops
    them, so assembly entry points without a size show up in callgrind as bare addresses)."""
    out = []
    for line in subprocess.run(["nm", "-n", "--defined-only", binary], check=True, capture_output=True,
                               text=True).stdout.splitlines():
        parts = line.split(maxsplit=2)
        if len(parts) == 3 and parts[1] in "tTwW":
            out.append((int(parts[0], 16), parts[2]))
    return out


def unnamed_resolver(binary):
    """Names callgrind's bare addresses in binary (file addresses, as valgrind prints them) by
    the nearest code symbol at or below them."""
    syms = text_symbols(binary)
    starts = [a for a, _ in syms]

    def resolve(fn):
        if not re.fullmatch(r"0x[0-9a-f]+", fn):
            return fn
        i = bisect.bisect_right(starts, int(fn, 16)) - 1
        return syms[i][1] if i >= 0 else fn
    return resolve


def callgrind_areas(path, binaries=()):
    cost, total = callgrind_self(path)
    resolvers = {b.rsplit("/", 1)[-1]: unnamed_resolver(b) for b in binaries}
    areas = collections.Counter()
    top = collections.Counter()
    for (ob, fl, cur, fn), ir in cost.items():
        if ob.rsplit("/", 1)[-1] in resolvers:
            fn = resolvers[ob.rsplit("/", 1)[-1]](fn)
        area = classify([(fn, cur), (fn, fl)], ob)
        areas[area] += ir
        top[(area, fn[:140], short(cur))] += ir
    s = summary(areas, top, total, "Ir")
    s["simd_closures"] = closures.of((fn, ir) for (_, _, _, fn), ir in cost.items())
    s["intra"] = closures.intra((fn, ir) for (_, fn, _), ir in top.items())
    return s


# --- perf ---------------------------------------------------------------------------------------

_SAMPLE = re.compile(r"^\s*([0-9a-f]+)\s+(.*?)\s+\((.*)\)\s*$")


def perf_samples(path):
    """Counter of (dso, symbol, offset or None) over `perf script -F ip,sym,symoff,dso` lines."""
    out = collections.Counter()
    with _open(path) as f:
        for line in f:
            m = _SAMPLE.match(line)
            if not m:
                continue
            sym, dso = m.group(2), m.group(3)
            off = None
            if "+0x" in sym:
                sym, o = sym.rsplit("+0x", 1)
                off = int(o, 16)
            out[(dso, sym, off)] += 1
    return out


def symbol_table(binary):
    """{mangled symbol: address}, symbols defined once only."""
    addrs = collections.defaultdict(set)
    for line in subprocess.run(["nm", "--defined-only", binary], check=True, capture_output=True,
                               text=True).stdout.splitlines():
        parts = line.split(maxsplit=2)
        if len(parts) == 3:
            addrs[parts[2]].add(int(parts[0], 16))
    return {s: a.pop() for s, a in addrs.items() if len(a) == 1}


def inline_chains(binary, addrs):
    """{address: [(function, file)], innermost first}, from addr2line's inlining records."""
    if not addrs:
        return {}
    text = "\n".join(hex(a) for a in addrs) + "\n"
    out = subprocess.run(["addr2line", "-e", binary, "-a", "-i", "-f", "-C"], input=text, check=True,
                         capture_output=True, text=True).stdout.splitlines()
    chains, cur, i = {}, None, 0
    while i < len(out):
        line = out[i]
        if re.fullmatch(r"0x[0-9a-f]+", line):
            cur = int(line, 16)
            chains[cur] = []
            i += 1
            continue
        fn = line
        loc = out[i + 1] if i + 1 < len(out) else "??:0"
        chains[cur].append((fn, loc.rsplit(":", 1)[0]))
        i += 2
    return chains


def perf_areas(path, binaries, period_ns):
    """binaries: paths of the encoder executables whose samples are resolved through inlining."""
    samples = perf_samples(path)
    total = sum(samples.values())
    resolved = {}
    for binary in binaries:
        base = binary.rsplit("/", 1)[-1]
        mine = [(k, n) for k, n in samples.items() if k[0].rsplit("/", 1)[-1] == base and k[2] is not None]
        table = symbol_table(binary)
        want = {k: table[k[1]] + k[2] for k, _ in mine if k[1] in table}
        chains = inline_chains(binary, sorted(set(want.values())))
        for k, addr in want.items():
            resolved[k] = chains.get(addr)
    areas = collections.Counter()
    top = collections.Counter()
    for k, n in samples.items():
        dso, sym, _ = k
        chain = resolved.get(k) or [(demangle(sym), "")]
        area = classify(chain, dso)
        areas[area] += n
        inner = next((fr for fr in chain if fr[1] and "/library/core/" not in fr[1]), chain[0])
        top[(area, inner[0][:140], short(inner[1]))] += n
    s = summary(areas, top, total, "samples")
    s["simd_closures"] = closures.of((demangle(k[1]), n) for k, n in samples.items())
    s["intra"] = closures.intra((fn, n) for (_, fn, _), n in top.items())
    s["period_ns"] = period_ns
    s["cpu_s"] = total * period_ns / 1e9
    return s


_DEMANGLED = {}


def demangle(sym):
    if sym not in _DEMANGLED:
        if sym.startswith("_Z") or sym.startswith("_R"):
            r = subprocess.run(["c++filt", sym], capture_output=True, text=True)
            _DEMANGLED[sym] = r.stdout.strip() or sym
        else:
            _DEMANGLED[sym] = sym
    return _DEMANGLED[sym]


# --- shared -------------------------------------------------------------------------------------

def short(path):
    for mark in ("/crates/", "/x264-src/", "/library/", "/bench/"):
        if mark in path:
            return mark.strip("/") + "/" + path.split(mark, 1)[1]
    return path


def summary(areas, top, total, unit):
    return {"unit": unit, "total": total, "areas": {a: areas.get(a, 0) for a in AREAS},
            "top": [{"area": a, "function": fn, "file": fl, "cost": c} for (a, fn, fl), c in top.most_common(TOP)]}


def print_summary(s):
    total = s["total"] or 1
    for a, v in sorted(s["areas"].items(), key=lambda kv: -kv[1]):
        if v:
            print(f"{100 * v / total:6.2f}  {a}")
    print()
    for t in s["top"][:30]:
        print(f"{100 * t['cost'] / total:6.2f}  {t['area']:24} {t['function'][:70]}  [{t['file']}]")


if __name__ == "__main__":
    if sys.argv[1:2] == ["callgrind"]:
        print_summary(callgrind_areas(sys.argv[2], sys.argv[3:]))
    elif sys.argv[1:2] == ["perf"]:
        print_summary(perf_areas(sys.argv[2], sys.argv[3:], 0))
    else:
        sys.exit(__doc__)
