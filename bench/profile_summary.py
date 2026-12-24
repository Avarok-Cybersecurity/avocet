#!/usr/bin/env python3
"""Text summary of a samply profile (WP9's profile records).

  samply record --save-only --unstable-presymbolicate -o p.json.gz <driver> <args>
  bench/profile_summary.py p.json.gz [top] [--inline <binary>]

Prints the share of samples by leaf function (self) and by any frame on the stack
(inclusive). Symbols come from the .syms.json sidecar; inlined code is charged to the
function it was inlined into. With --inline, leaf addresses in <binary> are also resolved
through its inlining records (atos -i) and charged to the innermost frame from avocet's own
sources, by function and by source line.
"""

import bisect, collections, glob, gzip, json, os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def inline_report(binary, leaf_addrs, total, top):
    ours = {os.path.basename(f) for f in glob.glob(os.path.join(ROOT, "crates/**/*.rs"), recursive=True)}
    addrs = sorted(leaf_addrs)
    out = subprocess.run(["atos", "-o", binary, "-l", "0x100000000", "-i", *[hex(0x100000000 + a) for a in addrs]],
                         check=True, capture_output=True, text=True).stdout
    groups = [g.strip().splitlines() for g in out.strip().split("\n\n")]
    if len(groups) != len(addrs):
        print(f"\n(atos returned {len(groups)} groups for {len(addrs)} addresses; inline report skipped)")
        return
    by_fn, by_line = collections.Counter(), collections.Counter()
    for a, lines in zip(addrs, groups):
        frame = next((l for l in lines if l.rsplit("(", 1)[-1].split(":")[0] in ours), lines[0] if lines else "?")
        name = frame.split(" (in ")[0]
        loc = frame.rsplit("(", 1)[-1].rstrip(")")
        by_fn[f"{name} [{loc.split(':')[0]}]"] += leaf_addrs[a]
        by_line[f"{loc}  {name[:60]}"] += leaf_addrs[a]
    print("\nself %  innermost avocet function (inlining resolved)")
    for n, c in by_fn.most_common(top):
        print(f"{100 * c / total:6.1f}  {n[:110]}")
    print("\nself %  source line")
    for n, c in by_line.most_common(top):
        print(f"{100 * c / total:6.1f}  {n}")


def main():
    args = sys.argv[1:]
    binary = None
    if "--inline" in args:
        i = args.index("--inline")
        binary = args[i + 1]
        del args[i:i + 2]
    path, top = args[0], int(args[1]) if len(args) > 1 else 25
    prof = json.load(gzip.open(path) if path.endswith(".gz") else open(path))
    syms = json.load(open(path.removesuffix(".gz") + ".syms.json"))
    names = syms["string_table"]
    tables = {}
    for lib in syms["data"]:
        entries = sorted((e["rva"], e["size"], names[e["symbol"]]) for e in lib["symbol_table"])
        tables[lib["debug_name"]] = ([e[0] for e in entries], entries)
    libs = [lib["debugName"] for lib in prof["libs"]]
    self_n, incl_n, total = collections.Counter(), collections.Counter(), 0
    leaf_addrs = collections.Counter()
    for t in prof["threads"]:
        frames, funcs, stacks = t["frameTable"], t["funcTable"], t["stackTable"]
        res = t["resourceTable"]

        def name(frame):
            func = frames["func"][frame]
            r = funcs["resource"][func]
            lib = libs[res["lib"][r]] if r is not None and res["lib"][r] is not None else None
            addr = frames["address"][frame]
            if lib in tables and addr is not None and addr >= 0:
                starts, entries = tables[lib]
                i = bisect.bisect_right(starts, addr) - 1
                if i >= 0 and addr < entries[i][0] + max(entries[i][1], 1):
                    return entries[i][2]
            return t["stringArray"][funcs["name"][func]]

        cache = {}
        for s in t["samples"]["stack"]:
            if s is None:
                continue
            total += 1
            chain, seen = [], set()
            leaf = stacks["frame"][s]
            r = funcs["resource"][frames["func"][leaf]]
            if binary and r is not None and libs[res["lib"][r]] == os.path.basename(binary):
                leaf_addrs[frames["address"][leaf]] += 1
            while s is not None:
                f = stacks["frame"][s]
                n = cache.setdefault(f, name(f))
                chain.append(n)
                s = stacks["prefix"][s]
            self_n[chain[0]] += 1
            for n in chain:
                if n not in seen:
                    seen.add(n)
                    incl_n[n] += 1
    print(f"samples: {total}")
    print("\nself %  function")
    for n, c in self_n.most_common(top):
        print(f"{100 * c / total:6.1f}  {n}")
    print("\nincl %  function")
    for n, c in incl_n.most_common(top):
        print(f"{100 * c / total:6.1f}  {n}")

    if binary:
        inline_report(binary, leaf_addrs, total, top)


if __name__ == "__main__":
    main()
