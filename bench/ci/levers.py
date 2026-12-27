#!/usr/bin/env python3
"""What the ultrafast preset gives up and gains with each named set of options (a one-off
measurement; the predictions are in bench/ci/uf-levers-notes.md).

  BENCH_MODE=<aq|psnr> bench/ci/levers.py run --clip <id> --rounds 7 --min-wall-s 2 --out <jsonl>
  BENCH_MODE=aq bench/ci/levers.py calls --clip <id> --x264 <binary with symbols> --frames 30 --points <jsonl> --out <jsonl>
  bench/ci/levers.py report <dir>

run, one clip and mode in one job: this tree's driver at ultrafast with each of CONFIGS, and x264
at each preset of its hull. Each is encoded at gate.py's CRFs and at its own CRF within 2 % of the
clip's target bitrate, one thread, and scored; then timed at that CRF with 1 and 4 threads, every
round visiting each command once, forwards and backwards in turn. x264's stream can differ with 4
threads, so it is scored again. calls: callgrind, one thread, the calls into and the instructions of
every function that compares pixels, for each configuration and x264 ultrafast.
"""

import argparse, collections, glob, json, math, os, re, statistics as st, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "profile")]
import clock  # noqa: E402
import common as c  # noqa: E402
import parse  # noqa: E402
import quality as q  # noqa: E402
from bdrate import bd_rate  # noqa: E402
from gate import CRFS  # noqa: E402
from wp9r3_hull import search  # noqa: E402

SATD = ["--decision-metric", "satd", "--subpel-metric", "satd"]
NO_NXN = ["--intra-nxn-inter", "0"]
CONFIGS = {
    "a": [],
    "b": SATD,
    "c": [*SATD, *NO_NXN],
    "d": ["--cabac", *NO_NXN],
    "e": ["--cabac", *NO_NXN, "--subme", "0"],
    "f": ["--cabac", *NO_NXN, "--subme", "0", "--weightp", "0"],
}
CLIPS = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f", "johnny_720p60"]
THREADS = (1, 4)
CELLS = [*CONFIGS, *c.X264_PRESETS]
PIXELS = re.compile(r"sad|satd|sa8d|hadamard|lowres_intra", re.I)


def command(cell, path, crf, threads, stream, frames=c.FRAMES, x264="x264"):
    """(argv, environment) of a configuration of avocet, or of a preset of x264."""
    if cell in CONFIGS:
        return [c.DRIVER, path, str(frames), "ultrafast", f"crf{crf:.3f}", stream, *c.MODES[c.mode()]["avocet"],
                *CONFIGS[cell]], dict(os.environ, AVOCET_THREADS=str(threads))
    return [x264, *c.x264_cmd(path, cell, crf, threads, stream, frames=frames)[1:]], dict(os.environ)


def run(a):
    path = c.clip_path(a.clip)
    w, h, fps = c.y4m_info(path)
    mbs = math.ceil(w / 16) * math.ceil(h / 16) * c.FRAMES
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        s = os.path.join(tmp, "s.264")

        def emit(**line):
            out.write(json.dumps({"clip": a.clip, "mode": c.mode(), **line}) + "\n")
            out.flush()

        def rate(cell, crf, threads=1):
            clock.once(*command(cell, path, crf, threads, s))
            return c.kbps_of(os.path.getsize(s), c.FRAMES, fps)

        with open("/proc/cpuinfo") as f:
            emit(kind="machine", cpu=next(l.split(":", 1)[1].strip() for l in f if l.startswith("model name")))
        crfs = {}
        for cell in CELLS:
            for crf in CRFS:
                emit(kind="point", cell=cell, crf=crf, kbps=rate(cell, crf), sha256=c.sha256(s), **c.score(s, path, tmp))
            crfs[cell], tried = search(lambda crf: rate(cell, crf), c.TARGETS[a.clip])
            if crfs[cell] is None:
                sys.exit(f"{cell}: no CRF within 2 % of the target; tried {tried}")
            for t in THREADS if cell in c.X264_PRESETS else (1,):
                emit(kind="matched", cell=cell, threads=t, crf=crfs[cell], kbps=rate(cell, crfs[cell], t), **c.score(s, path, tmp))
            print(f"{cell}: scored, matched at CRF {crfs[cell]:.3f}", flush=True)
        keys = [(cell, t) for t in THREADS for cell in CELLS]
        cmds = {(cell, t): command(cell, path, crfs[cell], t, s) for cell, t in keys}
        reps = {k: clock.encodes_for(clock.once(*cmds[k])[0], a.min_wall_s) for k in keys}
        ns = {k: [] for k in keys}
        for r in range(a.rounds):
            for k in keys if r % 2 == 0 else reversed(keys):
                ns[k].append(1e9 * sum(clock.once(*cmds[k])[0] for _ in range(reps[k])) / reps[k] / mbs)
        for (cell, t), runs in ns.items():
            emit(kind="time", cell=cell, threads=t, crf=crfs[cell], ns_per_mb_runs=runs)


def called(path):
    """{function: times called} of a callgrind file."""
    names, out, callee = {}, collections.Counter(), None
    with open(path, errors="replace") as f:
        for line in f:
            m = re.match(r"c?fn=\((\d+)\)(?: (.*))?$", line.rstrip("\n"))
            if m:
                if m.group(2) is not None:
                    names[m.group(1)] = m.group(2)
                if line.startswith("cfn="):
                    callee = m.group(1)
            elif line.startswith("calls="):
                out[names[callee]] += int(line[6:].split()[0])
    return out


def calls(a):
    path = c.clip_path(a.clip)
    w, h, _ = c.y4m_info(path)
    mbs = math.ceil(w / 16) * math.ceil(h / 16) * a.frames
    with open(a.points) as f:
        crfs = {r["cell"]: r["crf"] for r in map(json.loads, f) if r["kind"] == "matched"}
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        for cell in [*CONFIGS, "ultrafast"]:
            cg = os.path.join(tmp, "cg.out")
            cmd, env = command(cell, path, crfs[cell], 1, os.path.join(tmp, "s.264"), a.frames, a.x264)
            subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={cg}", "--dump-instr=no", *cmd],
                           env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            named = parse.unnamed_resolver(cmd[0])
            cost, total = parse.callgrind_self(cg)
            ir, n = collections.Counter(), collections.Counter()
            for (_, _, _, fn), v in cost.items():
                ir[named(fn)] += v
            for fn, v in called(cg).items():
                n[named(fn)] += v
            got = {fn: [n[fn] / mbs, ir[fn] / mbs] for fn in {*ir, *n} if PIXELS.search(fn)}
            if not got:
                sys.exit(f"{cell}: no function that compares pixels has a name")
            out.write(json.dumps({"kind": "calls", "clip": a.clip, "mode": c.mode(), "cell": cell, "frames": a.frames,
                                  "total_per_mb": total / mbs, "functions": got}) + "\n")
            print(f"{cell}: {total / mbs:.0f} instructions/MB, {len(got)} functions", flush=True)
            os.remove(cg)


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r, k, s = sub.add_parser("run"), sub.add_parser("calls"), sub.add_parser("report")
    for x in (r, k):
        x.add_argument("--clip", required=True, choices=CLIPS)
        x.add_argument("--out", required=True)
    r.add_argument("--rounds", type=int, required=True)
    r.add_argument("--min-wall-s", type=float, required=True)
    k.add_argument("--x264", required=True)
    k.add_argument("--frames", type=int, required=True)
    k.add_argument("--points", required=True)
    s.add_argument("dir")
    a = p.parse_args()
    if a.cmd == "report":
        from levers_report import report
        return report(a.dir)
    {"run": run, "calls": calls}[a.cmd](a)


if __name__ == "__main__":
    main()
