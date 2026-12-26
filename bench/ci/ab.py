#!/usr/bin/env python3
"""Same-job A/B: avocet before and after a change, interleaved with x264 (docs/design/22-ci-bench.md 22.8).

  AB_AFTER_DRIVER=<after build> AB_SAME_STREAMS=true|false bench/ci/ab.py --clips <ids> --rounds 7

This tree's driver is "before"; AB_AFTER_DRIVER is the same driver source built on the "after"
encoder. Both run at the CRFs of this runner's one sweep (hull.py sweep, before's streams), in one
job: each round visits every cell at threads 1 and 4: avocet-before and avocet-after, then x264 at
the same preset, and so on, so both builds see the same machine. The two builds swap places every
round (ABBA: before first on even rounds, after first on odd ones), so neither always runs second. Per cell: every timed
line as mt.py writes it (avocet-after's encoder is "avocet-after"), and one "pair" line with the
after/before wall-clock ratio of each round, and whether after's streams were byte-identical to
before's in every round. With AB_SAME_STREAMS=true any difference exits 1 after the results are
written. With AB_SAME_STREAMS=false (a change that alters the bitstream) after is timed at its own
sweep's CRFs ("avocet-after" in hull.py sweep --with-after), so each build is at the target bitrate,
and identity is only recorded.
"""

import argparse, os, statistics, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bracket  # noqa: E402
import common as c  # noqa: E402
import timing  # noqa: E402

SUITE = "ab"
THREADS = [1, 4]


def order(cells, ref, own):
    """The timed cells with avocet-after right after each avocet (before) cell: at before's points,
    or at its own (own: {preset: points or None}; None, a floor, is not timed)."""
    out = []
    for cell in cells:
        out.append(cell)
        pts = ref[cell] if own is None or cell[0] != "avocet" else own[cell[1]]
        if cell[0] == "avocet" and pts:
            out.append(("avocet-after", cell[1]))
            ref[("avocet-after", cell[1])] = pts
    return out


def swapped(keys):
    """The round's visiting order with each before/after pair the other way round."""
    out = list(keys)
    for i in range(len(out) - 1):
        (t, (e, p)), (u, (f, q)) = out[i], out[i + 1]
        if e == "avocet" and f == "avocet-after" and (t, p) == (u, q):
            out[i], out[i + 1] = out[i + 1], out[i]
    return out


def main():
    a = c.args_with_clips(argparse.ArgumentParser()).parse_args()
    c.need("AB_AFTER_DRIVER")
    same_streams = {"true": True, "false": False}[c.need("AB_SAME_STREAMS")]
    sweep = c.read("hull-1t")
    differ = []
    with tempfile.TemporaryDirectory() as tmp:
        stream = os.path.join(tmp, "ab.264")
        for clip in c.selected(a):
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            target = c.TARGETS[clip]
            cells, ref = timing.timed_cells(sweep, clip)
            own = None if same_streams else \
                {p: timing.timing_points(sweep, "avocet-after", clip, p) for p in c.AVOCET_PRESETS}
            keys = [(t, cell) for t in THREADS for cell in order(cells, ref, own)]
            fps = {k: [] for k in keys}
            seen, weights, shas = {}, {}, {k: [] for k in keys}
            c.warm_up(path, ref, stream)
            first = next((cell for cell in cells if cell[0] == "avocet"), None)
            if first is not None:
                c.encode("avocet-after", path, first[1], ref[first][0]["crf"], 1, stream)
            for r in range(c.rounds(a)):
                for t, (encoder, preset) in (swapped(keys) if r % 2 else keys):
                    k = (t, (encoder, preset))
                    done = timing.encode_points(encoder, path, preset, ref[(encoder, preset)], t, stream)
                    figures, weights[k] = timing.at_target(done, clip_fps, target, peak=(2,))
                    fps[k].append(figures)
                    shas[k].append([d[1] for d in done])
                    if k not in seen:
                        seen[k] = timing.record(encoder, done, ref[(encoder, preset)], clip_fps, target, path, tmp)
                    seen[k]["same_every_round"] &= timing.same(seen[k], done)
            for (t, (encoder, preset)), runs in fps.items():
                s, pts = seen[(t, (encoder, preset))], ref[(encoder, preset)]
                c.emit(SUITE, {"kind": "time", "cell": f"{encoder}-native-t{t}", "encoder": encoder,
                               "runtime": "native", "threads": t, "cores": os.cpu_count(), "clip": clip,
                               "frames": c.FRAMES, "preset": preset, "crf": pts[0]["crf"], **c.speeds(runs),
                               **bracket.fields(pts, weights[(t, (encoder, preset))]), "bytes": s["bytes"],
                               "sha256": s["sha256"], "kbps": s["kbps"], "same_stream_as_sweep": s["same_as_sweep"],
                               "same_stream_every_round": s["same_every_round"],
                               **({"quality": s["quality"]} if "quality" in s else {})})
            for t in THREADS:
                for preset in c.AVOCET_PRESETS:
                    b, f = (t, ("avocet", preset)), (t, ("avocet-after", preset))
                    if b not in fps or f not in fps:
                        continue
                    ratios = [y[1] / x[1] for x, y in zip(fps[b], fps[f])]
                    same = shas[b] == shas[f]
                    c.emit(SUITE, {"kind": "pair", "clip": clip, "preset": preset, "threads": t,
                                   "ratio_runs": [round(r, 4) for r in ratios], "ratio": statistics.median(ratios),
                                   "identical": same, "order": "ABBA"})
                    print(f"{clip[:12]:12} {preset:9} t{t}: after/before {statistics.median(ratios):.3f} "
                          f"(rounds {', '.join(f'{r:.3f}' for r in ratios)})  streams "
                          f"{'identical' if same else 'DIFFERENT'}", flush=True)
                    if not same and same_streams:
                        differ.append(f"{clip} {preset} t{t}")
    if differ:
        sys.exit("after's streams differ from before's: " + ", ".join(differ))


if __name__ == "__main__":
    main()
