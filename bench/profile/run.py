#!/usr/bin/env python3
"""Profiles avocet's bench driver and x264 on one clip and preset, at the matched rate of the CI
benchmark's modes (bench/ci/common.py MODES, CRF searched at one thread as the hull does).

  bench/profile/run.py --clip <id> --preset <p> --modes aq,psnr --x264 <x264> --out <dir>
                       --cg-frames N --reps N --threads 1,4

Per mode and encoder: the CRF search (one thread, all frames of the cut), then per thread count
wall and CPU time of untraced runs (median of --reps), cpu-clock samples (perf record), callgrind
on the first --cg-frames frames, and at more than one thread the time blocked in futex and
sched_yield (strace -f -c -w). Writes one JSON summary per cell and the raw profiles to --out.
Needs BENCH_CLIPS (the directory of cuts) in the environment.
"""

import argparse, gzip, json, os, re, shutil, statistics, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "ci"))
sys.path.insert(0, os.path.dirname(HERE))
import parse  # noqa: E402
from clips import FRAMES, cut_name, target  # noqa: E402
from common import MODES  # noqa: E402
from wp9 import DRIVER  # noqa: E402
from wp9r3_hull import kbps_of, search  # noqa: E402

PERIOD_NS = 250_000  # one cpu-clock sample per 250 us of CPU time (4 kHz per busy thread)
STREAM = "/dev/shm/profile-stream.264"


def command(encoder, a, mode, crf, threads, frames):
    path = os.path.join(os.environ["BENCH_CLIPS"], cut_name(a.clip))
    if encoder == "x264":
        return [a.x264, "--preset", a.preset, *MODES[mode]["x264"], "--threads", str(threads),
                "--crf", f"{crf:.3f}", "--frames", str(frames), "-o", STREAM, path], dict(os.environ)
    env = dict(os.environ, AVOCET_THREADS=str(threads))
    return [DRIVER, path, str(frames), a.preset, f"crf{crf:.3f}", STREAM, *MODES[mode]["avocet"]], env


def run(cmd, env, prefix=()):
    p = subprocess.run([*prefix, *cmd], env=env, capture_output=True, text=True)
    if p.returncode:
        sys.exit(f"exit {p.returncode}: {' '.join([*prefix, *cmd])}\n{p.stderr[-3000:]}")
    return p


def matched_crf(encoder, a, mode):
    with open(os.path.join(os.environ["BENCH_CLIPS"], cut_name(a.clip)), "rb") as f:
        head = f.readline().decode()
    num, den = re.search(r" F(\d+):(\d+)", head).groups()
    clip_fps = int(num) / int(den)

    def rate_of(crf):
        run(*command(encoder, a, mode, crf, 1, FRAMES))
        return kbps_of(os.path.getsize(STREAM), FRAMES, clip_fps)
    crf, tried = search(rate_of, target(a.clip))
    if crf is None:
        sys.exit(f"{encoder} {a.preset} {mode}: no CRF within 2 % of {target(a.clip)} kbit/s")
    return crf, tried[-1][1], tried


def timed(cmd, env, reps, out):
    walls, cpus = [], []
    for _ in range(reps):
        run(cmd, env, ["/usr/bin/time", "-o", out, "-f", "%e %U %S"])
        with open(out) as f:
            e, u, s = (float(x) for x in f.read().split()[-3:])
        walls.append(e)
        cpus.append(u + s)
    return {"wall_s_runs": walls, "cpu_s_runs": cpus, "wall_s": statistics.median(walls),
            "cpu_s": statistics.median(cpus)}


def counters(cmd, env):
    """Hardware instruction and cycle totals, or None where the VM exposes no PMU."""
    p = subprocess.run(["perf", "stat", "-x", ",", "-e", "instructions:u,cycles:u", "--", *cmd], env=env,
                       capture_output=True, text=True)
    vals = {}
    for line in p.stderr.splitlines():
        f = line.split(",")
        if len(f) > 2 and f[2].startswith(("instructions", "cycles")):
            vals[f[2].split(":")[0]] = int(f[0]) if f[0].isdigit() else None
    return vals if any(v is not None for v in vals.values()) else None


def perf_profile(cmd, env, binary, base):
    data = base + ".perf.data"
    run(cmd, env, ["perf", "record", "-q", "-e", "cpu-clock", "-c", str(PERIOD_NS), "-o", data, "--"])
    text = subprocess.run(["perf", "script", "-i", data, "-F", "ip,sym,symoff,dso", "--no-demangle"],
                          check=True, capture_output=True, text=True).stdout
    with gzip.open(base + ".perf-script.txt.gz", "wt") as f:
        f.write(text)
    os.remove(data)
    return parse.perf_areas(base + ".perf-script.txt.gz", [binary], PERIOD_NS)


def callgrind(cmd, env, binary, base, threads):
    out = base + ".callgrind.out"
    run(cmd, env, ["valgrind", "--tool=callgrind", f"--callgrind-out-file={out}", "--dump-instr=no",
                   *(["--fair-sched=yes"] if threads > 1 else [])])
    s = parse.callgrind_areas(out, [binary])
    with open(out, "rb") as f, gzip.open(out + ".gz", "wb") as g:
        shutil.copyfileobj(f, g)
    os.remove(out)
    return s


def blocked(cmd, env, base):
    """Calls and wall time (summed over threads) in the waiting system calls."""
    out = base + ".strace.txt"
    run(cmd, env, ["strace", "-f", "-c", "-w", "-o", out,
                   "-e", "trace=futex,sched_yield,nanosleep,clock_nanosleep,poll,epoll_wait"])
    rows = {}
    with open(out) as f:
        for line in f:
            p = line.split()
            if len(p) >= 5 and p[0][0].isdigit() and p[-1] not in ("total",):
                rows[p[-1]] = {"seconds": float(p[1]), "calls": int(p[3])}
    return rows


def main():
    ap = argparse.ArgumentParser()
    for name in ("--clip", "--preset", "--modes", "--x264", "--out", "--threads"):
        ap.add_argument(name, required=True)
    ap.add_argument("--cg-frames", type=int, required=True)
    ap.add_argument("--reps", type=int, required=True)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    for name, binary in (("avocet-bench-driver", DRIVER), ("x264", a.x264)):
        with open(os.path.join(a.out, f"{name}.nm.txt"), "w") as f:
            f.write(subprocess.run(["nm", "-n", "--defined-only", binary], check=True, capture_output=True,
                                   text=True).stdout)
    caps = re.search(r"using cpu capabilities: (.*)", run(*command("x264", a, "aq", 23.0, 1, 2)).stderr)
    for mode in a.modes.split(","):
        for encoder in ("avocet", "x264"):
            binary = a.x264 if encoder == "x264" else DRIVER
            crf, kbps, tried = matched_crf(encoder, a, mode)
            print(f"{encoder} {a.preset} {mode}: crf {crf:.3f}, {kbps:.1f} kbit/s", flush=True)
            for threads in (int(t) for t in a.threads.split(",")):
                base = os.path.join(a.out, f"{a.clip}-{a.preset}-{mode}-{encoder}-{threads}t")
                cmd, env = command(encoder, a, mode, crf, threads, FRAMES)
                cell = {"schema": "profile-1", "clip": a.clip, "preset": a.preset, "mode": mode,
                        "encoder": encoder, "threads": threads, "crf": crf, "kbps": kbps,
                        "target_kbps": target(a.clip), "crf_tried": tried, "frames": FRAMES,
                        "cores": os.cpu_count(), "x264_cpu": caps.group(1) if caps else None,
                        "timing": timed(cmd, env, a.reps, base + ".time"),
                        "counters": counters(cmd, env) if threads == 1 else None,
                        "perf": perf_profile(cmd, env, binary, base),
                        "blocked": blocked(cmd, env, base) if threads > 1 else None}
                os.remove(base + ".time")
                cg_cmd, _ = command(encoder, a, mode, crf, threads, a.cg_frames)
                cell["callgrind"] = callgrind(cg_cmd, env, binary, base, threads)
                cell["callgrind"]["frames"] = a.cg_frames
                with open(base + ".json", "w") as f:
                    json.dump(cell, f, indent=1)
                t = cell["timing"]
                print(f"  {threads}t wall {t['wall_s']:.2f}s cpu {t['cpu_s']:.2f}s, "
                      f"{cell['callgrind']['total'] / 1e9:.2f} G Ir in {a.cg_frames} frames", flush=True)
                for name, s in (("perf", cell["perf"]), ("callgrind", cell["callgrind"])):
                    print(f"  {name}:")
                    parse.print_summary(s)


if __name__ == "__main__":
    main()
