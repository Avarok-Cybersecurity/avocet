#!/usr/bin/env python3
"""What a busy sibling hardware thread costs on this runner: per-thread throughput of the same
one-thread program run alone, twice on different cores, twice on one core, and on two whole cores.

  bench/profile/smt.py run --clip <id> --preset <p> --modes aq,psnr --x264 <x264> --loop <smt_loop> --out <json>
  bench/profile/smt.py report <dir>

Programs: smt_loop.c (SIMD SAD and transform work over 1.8 MB), avocet's bench driver and x264 on
the clip at CRF 23, one encoder thread each. Every copy is pinned to one CPU and repeats its
program until every copy has finished at least two and WINDOW_S has passed; only runs finished by
then count, so all copies are busy throughout. Sibling map: sysfs topology/thread_siblings_list.
"""

import argparse, glob, json, os, re, statistics, subprocess, sys, threading, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

WINDOW_S = 2.0
ROUNDS = 5
LOOP_PICTURES = "400"
CASES = ("1 thread", "2 threads, different cores", "2 threads, same core", "4 threads")


def cpu_list(text):
    """The CPUs of a sysfs list such as "0-1" or "0,2"."""
    out = []
    for part in text.strip().split(","):
        lo, _, hi = part.partition("-")
        out += range(int(lo), int(hi or lo) + 1)
    return out


def cores():
    """The CPUs of each core, from sysfs."""
    lists = set()
    for p in glob.glob("/sys/devices/system/cpu/cpu[0-9]*/topology/thread_siblings_list"):
        with open(p) as f:
            lists.add(tuple(cpu_list(f.read())))
    return sorted(lists)


def placements(core_map):
    """{case: CPUs}, or None unless there are two cores of two hardware threads."""
    pairs = [c for c in core_map if len(c) == 2]
    if len(pairs) < 2:
        return None
    (a, b), (c, d) = pairs[:2]
    return dict(zip(CASES, ([a], [a, c], [a, b], [a, b, c, d])))


def rates(cpus, command):
    """Runs per second of each copy; command(i) is copy i's argv."""
    done, stop, t0 = [[] for _ in cpus], threading.Event(), time.monotonic()

    def copy(i, cpu):
        while not stop.is_set():
            r = subprocess.run(["taskset", "-c", str(cpu), *command(i)], capture_output=True, check=False)
            if r.returncode:
                failed.append(r.stderr.decode(errors="replace")[-2000:])
                stop.set()
            elif not stop.is_set():
                done[i].append(time.monotonic() - t0)
                if time.monotonic() - t0 >= WINDOW_S and all(len(d) >= 2 for d in done):
                    stop.set()
    failed = []
    threads = [threading.Thread(target=copy, args=x) for x in enumerate(cpus)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    if failed:
        sys.exit(f"a pinned run failed:\n{failed[0]}")
    return [len(d) / d[-1] for d in done]


def losses(per_thread):
    """Percent of one thread's throughput lost per thread in each case, and all copies' sum over one's."""
    alone = per_thread[CASES[0]]
    return {k: {"loss_pct": 100 * (1 - v / alone), "total": n * v / alone}
            for (k, v), n in zip(per_thread.items(), (1, 2, 2, 4))}


def run(a):
    from run import STREAM, command
    core_map = cores()
    where = placements(core_map)
    line = {"schema": "smt-1", "clip": a.clip, "preset": a.preset, "cores": core_map, "programs": {}}
    with open("/proc/cpuinfo") as f:
        line["cpu"] = re.search(r"model name\s*: (.*)", f.read()).group(1)
    if where:
        mode = a.modes.split(",")[0]
        frames = 120
        programs = {"SIMD loop": ([a.loop, LOOP_PICTURES], dict(os.environ)),
                    "avocet": command("avocet", a, mode, 23.0, 1, frames), "x264": command("x264", a, mode, 23.0, 1, frames)}
        for name, (cmd, env) in programs.items():
            argv = lambda i: ["env", f"AVOCET_THREADS={env.get('AVOCET_THREADS', '1')}",
                              *(f"{x}.{i}" if x == STREAM else x for x in cmd)]
            seen = {k: [] for k in CASES}
            for _ in range(ROUNDS):
                for case, cpus in where.items():
                    seen[case].append(statistics.fmean(rates(cpus, argv)))
            med = {k: statistics.median(v) for k, v in seen.items()}
            line["programs"][name] = {"per_thread_runs": seen, "per_thread": med, **{"cases": losses(med)}}
            print(name, {k: f"{v['loss_pct']:.1f} %" for k, v in line["programs"][name]["cases"].items()}, flush=True)
    with open(a.out, "w") as f:
        json.dump(line, f, indent=1)


def report(a):
    lines = []
    for p in sorted(glob.glob(os.path.join(a.dir, "**", "*.json"), recursive=True)):
        with open(p) as f:
            d = json.load(f)
        if d.get("schema") == "smt-1":
            lines.append(d)
    if not lines:
        sys.exit(f"no smt lines under {a.dir}")
    print("## What a busy sibling hardware thread costs (this run's machines)\n")
    print("Per-thread throughput lost against one thread alone; the last column is four threads' total over one thread's.\n")
    print("| CPU | clip, preset | program | different cores | same core | 4 threads | 4 threads, total |")
    print("|---|---|---|---:|---:|---:|---:|")
    for d in lines:
        for name, p in d["programs"].items():
            x = p["cases"]
            print(f"| {d['cpu']} | {d['clip']}, {d['preset']} | {name} | " +
                  " | ".join(f"{x[k]['loss_pct']:.1f} %" for k in CASES[1:]) + f" | {x[CASES[3]]['total']:.2f}x |")
        if not d["programs"]:
            print(f"| {d['cpu']} | {d['clip']}, {d['preset']} | no two cores with two hardware threads: {d['cores']} | — | — | — | — |")
    print()


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    for name in ("--clip", "--preset", "--modes", "--x264", "--loop", "--out"):
        r.add_argument(name, required=True)
    sub.add_parser("report").add_argument("dir")
    a = p.parse_args()
    (run if a.cmd == "run" else report)(a)


if __name__ == "__main__":
    main()
