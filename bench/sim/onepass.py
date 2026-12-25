#!/usr/bin/env python3
"""One-pass against split entropy (docs/design/23b-mb-steps.md, 23b.1). SIMULATED figures.

one pass: the entropy cost is added to the row task, on the reference chain; no entropy job.
split:    the row keeps KEEP of the entropy cost (binarisation) plus OVERHEAD (writing the bin
          stream); an entropy job off the chain runs the rest plus OVERHEAD (reading it).
          "refs" splits the reference pictures only (the rule of 23b.1), "all" the B pictures too.

Usage: python3 bench/sim/onepass.py [out.json]     all cells of 23b.1
       python3 bench/sim/onepass.py --check        today's driver against the quiet 16-thread runs
"""
import copy, json, pathlib, sys

from costs import load_costs
from model import MACHINES, simulate

TRACES = pathlib.Path(__file__).parent / "traces"
CELLS = [("fourpeople", "ultrafast"), ("parkrun", "ultrafast"), ("pedestrian", "ultrafast"),
         ("fourpeople", "superfast"), ("parkrun", "superfast")]
WORKERS = [("gh-4vcpu", 4), ("x86-4c", 4), ("x86-8c", 8), ("m3max", 16), ("x86-32c", 32)]
ENTROPY_SCALE = [(1.0, "today's entropy"), (0.5, "entropy x0.5 (target)")]
KEEP, OVERHEAD = 0.15, 0.10
QUIET_16_THREADS = {"fourpeople": 1150, "parkrun": 675}  # fps measured on a quiet machine


def costs(clip, preset):
    return load_costs(TRACES / f"{clip}-{preset}.tsv.gz")


def xform(c, mode, keep, ovh, ent_scale):
    c = copy.deepcopy(c)
    for f in c["frames"]:
        if f["kind"] == "B": continue
        for r in range(len(f["a_row"])):
            e = f["f_entropy"][r] * ent_scale
            if mode == "one":
                f["a_row"][r] += e; f["f_entropy"][r] = 0.0
            else:
                f["a_row"][r] += e * (keep + ovh); f["f_entropy"][r] = e * (1 - keep + ovh)
    return c


BASE = dict(alloc="none", hand=0.0, merged=True, b_mode="rows", policy="prio")


def run(c, cores, T, mode, keep, ovh, ent_scale, flight):
    b_inline = 0.8 + 0.2*(keep+ovh) if mode == "all" else 1.0  # entropy is a fifth of a B picture
    kw = dict(BASE, flight=flight, slots=8*T, entropy="own", b_analysis=b_inline)
    r = simulate(xform(c, mode, keep, ovh, ent_scale), 120, cores, threads=T, **kw)
    return r["fps"], r["busy_cores"]


def cells():
    for clip, preset in CELLS:
        c = costs(clip, preset)
        for scale, tag in ENTROPY_SCALE:
            for machine, workers in WORKERS:
                cores = MACHINES[machine]
                for flight in (workers, (3 * workers) // 2):
                    one, one_busy = run(c, cores, workers, "one", KEEP, OVERHEAD, scale, flight)
                    refs, refs_busy = run(c, cores, workers, "refs", KEEP, OVERHEAD, scale, flight)
                    every, _ = run(c, cores, workers, "all", KEEP, OVERHEAD, scale, flight)
                    yield dict(clip=clip, preset=preset, ent=tag, machine=machine, T=workers,
                               flight=flight, one=round(one), one_busy=round(one_busy, 1),
                               refs=round(refs), refs_busy=round(refs_busy, 1),
                               gain_refs=round(refs / one, 3), gain_all=round(every / one, 3),
                               cores=round(sum(cores), 1))


def check():
    for clip, quiet in QUIET_16_THREADS.items():
        fps = simulate(costs(clip, "ultrafast"), 120, MACHINES["m3max"], threads=16)["fps"]
        print(f"{clip}: simulated {fps:.1f} fps, measured {quiet} ({fps / quiet - 1:+.1%})")


def main(args):
    if args == ["--check"]:
        return check()
    out = []
    for row in cells():
        out.append(row)
        print(json.dumps(row), flush=True)
    if args:
        pathlib.Path(args[0]).write_text(json.dumps(out, indent=1) + "\n")


if __name__ == "__main__":
    main(sys.argv[1:])
