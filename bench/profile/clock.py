"""Wall and CPU time of a profile cell's untraced runs, fine enough for short encodes.

Wall time is the monotonic clock in nanoseconds around the process; CPU time is the kernel's
user + system time of that process alone (wait4, microseconds). One repetition runs the command
back to back as often as it takes to reach `min_wall_s`, and its figures are per encode, so that
the clock's step and the scheduler's noise are small against a repetition.
"""

import math, os, statistics, subprocess, sys, tempfile, time


def once(cmd, env):
    """(wall seconds, CPU seconds) of one run of cmd; exits with its stderr if it fails."""
    with tempfile.TemporaryFile() as err:
        t0 = time.monotonic_ns()
        p = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=err)
        _, status, use = os.wait4(p.pid, 0)
        wall = (time.monotonic_ns() - t0) / 1e9
        p.returncode = os.waitstatus_to_exitcode(status)
        if p.returncode:
            err.seek(0)
            sys.exit(f"exit {p.returncode}: {' '.join(cmd)}\n{err.read().decode(errors='replace')[-3000:]}")
    return wall, use.ru_utime + use.ru_stime


def encodes_for(wall_s, min_wall_s):
    """How many runs of wall_s seconds reach min_wall_s (at least one)."""
    return max(1, math.ceil(min_wall_s / wall_s))


def timed(cmd, env, reps, min_wall_s, one=once):
    """The cell's figures per encode: each repetition's and their medians. A first run, not
    counted, warms the binary and the clip and sets the number of encodes per repetition."""
    n = encodes_for(one(cmd, env)[0], min_wall_s)
    walls, cpus = [], []
    for _ in range(reps):
        runs = [one(cmd, env) for _ in range(n)]
        walls.append(sum(w for w, _ in runs) / n)
        cpus.append(sum(c for _, c in runs) / n)
    return {"wall_s_runs": walls, "cpu_s_runs": cpus, "wall_s": statistics.median(walls),
            "cpu_s": statistics.median(cpus), "encodes_per_run": n}


def idle_pct_runs(timing, threads):
    """Per repetition, the thread time nobody used, in percent: 1 - CPU / (threads x wall)."""
    return [100 * (1 - c / (threads * w)) for w, c in zip(timing["wall_s_runs"], timing["cpu_s_runs"])]
