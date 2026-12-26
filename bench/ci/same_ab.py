#!/usr/bin/env python3
"""Changes to avocet that must leave every stream unchanged, each timed on its exact commit (one-off).

  bench/ci/same_ab.py run --clip <id> --rounds 7 --min-wall-s 2 --cg-frames 30 --out <jsonl>   BENCH_MODE
  bench/ci/same_ab.py report <dir>

BEFORE_DRIVER: the bench driver built in an unmodified checkout of the base; AFTERS: the names of
the changes, each AFTER_<NAME>_DRIVER built likewise from its own commit. Per preset, before's CRF
within 2 % of the clip's target bitrate (every change shares it, their streams being equal) and
x264's own; each change's stream must equal before's at one and four threads. Every round visits
x264 and every avocet build at each preset and thread count, the avocet builds in an order
rotated each round, each visit repeating the encode for min-wall-s (bench/profile/clock.py). Then
the instructions per macroblock of each avocet build at one thread over cg-frames frames
(callgrind; deterministic, so measured once).
"""

import argparse, glob, json, math, os, re, statistics, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "profile")]
import clock  # noqa: E402
import common as c  # noqa: E402
from wp9r3_hull import search  # noqa: E402

PRESETS = ("ultrafast", "superfast")
THREADS = (1, 4)
STANDARD = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f"]


def afters():
    names = c.need("AFTERS").split()
    if not names:
        sys.exit("AFTERS names no change")
    return names


def driver(build):
    return c.need("BEFORE_DRIVER" if build == "before" else f"AFTER_{build.upper()}_DRIVER")


def command(build, path, preset, crf, stream, threads, frames=None):
    frames = str(frames or c.FRAMES)
    if build == "x264":
        return ["x264", "--preset", preset, *c.MODES[c.mode()]["x264"], "--threads", str(threads), "--crf",
                f"{crf:.3f}", "--frames", frames, "-o", stream, path]
    return [driver(build), path, frames, preset, f"crf{crf:.3f}", stream, *c.MODES[c.mode()]["avocet"]]


def once(build, path, preset, crf, stream, threads):
    """(wall s, CPU s) of one encode."""
    env = dict(os.environ, AVOCET_THREADS=str(threads))
    return clock.once(command(build, path, preset, crf, stream, threads), env)


def instructions(build, path, preset, crf, stream, frames, tmp):
    """Instructions of one encode of `frames` frames at one thread (callgrind's total)."""
    out = os.path.join(tmp, "cg.out")
    subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={out}", "--dump-instr=no",
                    *command(build, path, preset, crf, stream, 1, frames)], env=dict(os.environ, AVOCET_THREADS="1"),
                   check=True, capture_output=True)
    with open(out) as f:
        return int(re.search(r"^(?:totals|summary): (\d+)", f.read(), re.M).group(1))


def run(a):
    path = c.clip_path(a.clip)
    w, h, fps = c.y4m_info(path)
    mb = math.ceil(w / 16) * math.ceil(h / 16)
    avocet = ["before", *afters()]
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        s = os.path.join(tmp, "s.264")

        def emit(**line):
            out.write(json.dumps({"clip": a.clip, "mode": c.mode(), **line}) + "\n")
            out.flush()
            print(line, flush=True)

        def sha(build, preset, crf, threads):
            once(build, path, preset, crf, s, threads)
            return c.sha256(s)
        crf = {}
        for p in PRESETS:
            for build in ("x264", "before"):
                def rate(q):
                    once(build, path, p, q, s, 1)
                    return c.kbps_of(os.path.getsize(s), c.FRAMES, fps)
                crf[(build, p)], tried = search(rate, c.TARGETS[a.clip])
                if crf[(build, p)] is None:
                    sys.exit(f"{build} {p}: no CRF within 2 % of the target; tried {tried}")
            for b in avocet[1:]:
                crf[(b, p)] = crf[("before", p)]
            for t in THREADS:
                ref = sha("before", p, crf[("before", p)], t)
                for b in avocet[1:]:
                    emit(kind="equal", build=b, preset=p, threads=t, crf=crf[("before", p)], before_sha256=ref,
                         after_sha256=sha(b, p, crf[(b, p)], t))
        cells = [(b, p, t) for p in PRESETS for t in THREADS for b in ["x264", *avocet]]
        reps = {k: clock.encodes_for(once(k[0], path, k[1], crf[k[:2]], s, k[2])[0], a.min_wall_s) for k in cells}
        runs = {k: ([], []) for k in cells}
        for r in range(a.rounds):
            order = ["x264", *avocet[r % len(avocet):], *avocet[:r % len(avocet)]]
            for p in PRESETS:
                for t in THREADS:
                    for b in order:
                        k = (b, p, t)
                        got = [once(b, path, p, crf[k[:2]], s, t) for _ in range(reps[k])]
                        runs[k][0].append(sum(x for x, _ in got) / reps[k])
                        runs[k][1].append(sum(y for _, y in got) / reps[k])
        for (b, p, t), (walls, cpus) in runs.items():
            emit(kind="time", build=b, preset=p, threads=t, crf=crf[(b, p)], cores=os.cpu_count(),
                 ns_per_mb_runs=[1e9 * x / (mb * c.FRAMES) for x in walls],
                 idle_pct_runs=clock.idle_pct_runs({"wall_s_runs": walls, "cpu_s_runs": cpus}, t))
        for p in PRESETS:
            for b in avocet:
                emit(kind="instructions", build=b, preset=p, frames=a.cg_frames,
                     per_mb=instructions(b, path, p, crf[(b, p)], s, a.cg_frames, tmp) / (mb * a.cg_frames))


def geo(vals):
    return math.exp(statistics.fmean(map(math.log, vals)))


def spread(ratios):
    pct = [100 * (r - 1) for r in ratios]
    return f"{statistics.median(pct):+.1f} % ({min(pct):+.1f} to {max(pct):+.1f})"


def report(a):
    rows = []
    for p in glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            rows += [json.loads(x) for x in f]
    clips = [k for k in c.CLIPS if any(r["clip"] == k for r in rows)]
    names = list(dict.fromkeys(r["build"] for r in rows if r["kind"] == "equal"))
    med = statistics.median
    T = {(r["clip"], r["mode"], r["preset"], r["threads"], r["build"]): r for r in rows if r["kind"] == "time"}
    I = {(r["clip"], r["mode"], r["preset"], r["build"]): r["per_mb"] for r in rows if r["kind"] == "instructions"}
    for i, n in enumerate(names):
        ref = "before" if a.against == "before" or i == 0 else names[i - 1]
        eq = [r for r in rows if r["kind"] == "equal" and r["build"] == n]
        bad = [r for r in eq if r["before_sha256"] != r["after_sha256"]]
        print(f"## {n}\n\nStreams: equal to before's in {len(eq) - len(bad)} of {len(eq)} cells (clip x mode x preset x threads).\n")
        for r in bad:
            print(f"- NOT EQUAL: {r['clip']} {r['mode']} {r['preset']} {r['threads']} threads, CRF {r['crf']:.3f}")
        print(f"Compared with: {ref}.\n")
        print("Time: ns per macroblock (wall), after / before per round, median and range; idle: 1 - CPU / (threads x wall). "
              "Instructions per macroblock at one thread (callgrind), after - before. x264's spread: its rounds over its median.\n")
        print("| clip | mode | preset | threads | before | after | change | before idle | after idle | instructions/MB, "
              "before | change | x264's spread |\n|---|---|---|---:|---:|---:|---|---:|---:|---:|---:|---|")
        for p in PRESETS:
            for t in THREADS:
                for m in ("aq", "psnr"):
                    std = []
                    for k in clips:
                        if (k, m, p, t, n) not in T:
                            continue
                        b, f, x = (T[(k, m, p, t, q)] for q in (ref, n, "x264"))
                        ratios = [v / u for u, v in zip(b["ns_per_mb_runs"], f["ns_per_mb_runs"])]
                        if k in STANDARD:
                            std.append(ratios)
                        ib, ia = I.get((k, m, p, ref)), I.get((k, m, p, n))
                        ins = f"{ib:.0f} | {ia - ib:+.0f} ({100 * (ia / ib - 1):+.2f} %)" if t == 1 and ib and ia else " | "
                        xs = x["ns_per_mb_runs"]
                        print(f"| {k} | {m} | {p} | {t} | {med(b['ns_per_mb_runs']):.0f} | {med(f['ns_per_mb_runs']):.0f} | "
                              f"{spread(ratios)} | {med(b['idle_pct_runs']):.1f} % | {med(f['idle_pct_runs']):.1f} % | {ins} | "
                              f"{spread([v / med(xs) for v in xs])} |")
                    if std:
                        print(f"| **standard clips, geometric mean** | {m} | {p} | {t} | | | "
                              f"**{spread([geo(r) for r in zip(*std)])}** | | | | | |")
        print()


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--clip", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--rounds", type=int, required=True)
    r.add_argument("--min-wall-s", type=float, required=True)
    r.add_argument("--cg-frames", type=int, required=True)
    rep = sub.add_parser("report")
    rep.add_argument("dir")
    rep.add_argument("--against", choices=("before", "previous"), required=True,
                     help="each change against the base, or against the change listed before it in AFTERS")
    a = p.parse_args()
    report(a) if a.cmd == "report" else run(a)


if __name__ == "__main__":
    main()
