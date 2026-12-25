#!/usr/bin/env python3
"""Instructions per macroblock on the eight cells of 23a.2, the per-step gate (design 23b).

  AVOCET_MEDIA_DIR=<dir> bench/instr.py <step> <driver> --frames 120 --threads 1 --simd auto
      --runs 3 [--baseline <step>] [--max-load L] [--out bench/results/instr.jsonl]

The cells: the four clips of spec 07 at ultrafast and superfast, each at its matched avocet
CRF (bench/results/bframes-hull.jsonl), `frames` frames, one thread unless --threads. The
whole driver process is counted (user-mode instructions retired: `/usr/bin/time -l` on
macOS, `perf stat -e instructions:u` on Linux), so the y4m read of the frames is in it; it
is the same in every step. macOS's count includes some kernel work (page faults), which
moves by up to about 0.4 % between runs of one binary and only upwards, so each cell runs
--runs times and keeps the minimum. Instruction counts do not move with load, so this gate
runs on a busy machine; nothing here is timed. --max-load waits, before every run, until the
1-minute load is below L (a machine shared with other work). The driver must be the binary itself (or
exec it): macOS counts the process `time` starts, not its children, so a wrapper script
reports its own few instructions.

Each cell appends one JSON line (step, cell, instructions, per macroblock, stream MD5) to
--out. With --baseline, every cell is compared with that step's line for the same cell,
frames, threads and SIMD setting: the run fails if any cell's instructions rose by more than
1 % (23a.2), and prints the change per cell. The stream MD5 must also be the baseline's
(steps 1-16 are bitstream-identical), else the run fails.
"""

import argparse, hashlib, json, os, platform, re, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLIPS = {
    "fourpeople_720p60_300f": (1280, 720),
    "parkrun_720p50_300f": (1280, 720),
    "pedestrian_area_1080p25_300f": (1920, 1080),
    "sintel_trailer_1080p24_f480_300f": (1920, 1080),
}
PRESETS = ("ultrafast", "superfast")
LIMIT = 1.01


def matched_crf(clip, preset):
    for line in open(os.path.join(ROOT, "bench/results/bframes-hull.jsonl")):
        r = json.loads(line)
        if r["kind"] == "point" and r["encoder"] == "avocet" and r["matched"] and r["clip"] == clip and r["preset"] == preset:
            return r["crf"]
    raise SystemExit(f"no matched avocet point for {clip} {preset}")


def count(cmd, env):
    """User-mode instructions retired by `cmd`."""
    if platform.system() == "Darwin":
        err = subprocess.run(["/usr/bin/time", "-l", *cmd], check=True, capture_output=True, text=True, env=env).stderr
        m = re.search(r"^\s*(\d+)\s+instructions retired", err, re.M)
    else:
        err = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", *cmd],
                             check=True, capture_output=True, text=True, env=env).stderr
        m = re.search(r"^(\d+),[^,]*,instructions", err, re.M)
    if not m:
        raise SystemExit(f"no instruction count in:\n{err}")
    return int(m.group(1))


def wait_for_load(max_load):
    while max_load is not None and os.getloadavg()[0] >= max_load:
        time.sleep(15)


def mbs(clip):
    w, h = CLIPS[clip]
    return ((w + 15) // 16) * ((h + 15) // 16)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("step")
    ap.add_argument("driver")
    ap.add_argument("--frames", type=int, required=True)
    ap.add_argument("--threads", required=True)
    ap.add_argument("--simd", required=True, help="AVOCET_SIMD for the driver (auto, off, neon, ...)")
    ap.add_argument("--runs", type=int, required=True)
    ap.add_argument("--baseline")
    ap.add_argument("--max-load", type=float)
    ap.add_argument("--out", default=os.path.join(ROOT, "bench/results/instr.jsonl"))
    a = ap.parse_args()
    media = os.environ.get("AVOCET_MEDIA_DIR") or sys.exit("AVOCET_MEDIA_DIR is not set")
    env = dict(os.environ, AVOCET_SIMD=a.simd, AVOCET_THREADS=a.threads)
    key = lambda r: (r["clip"], r["preset"], r["frames"], r["threads"], r["simd"])
    base = {}
    if a.baseline and os.path.exists(a.out):
        for line in open(a.out):
            r = json.loads(line)
            if r["step"] == a.baseline:
                base[key(r)] = r
    failed = []
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        stream = os.path.join(tmp, "s.264")
        for clip in CLIPS:
            for preset in PRESETS:
                crf = matched_crf(clip, preset)
                cmd = [a.driver, os.path.join(media, clip + ".y4m"), str(a.frames), preset, f"crf{crf:.3f}", stream]
                runs = []
                for _ in range(a.runs):
                    wait_for_load(a.max_load)
                    runs.append(count(["nice", "-n", "15", *cmd], env))
                n = min(runs)
                md5 = hashlib.md5(open(stream, "rb").read()).hexdigest()
                r = {"schema": "instr-1", "step": a.step, "clip": clip, "preset": preset, "crf": crf,
                     "frames": a.frames, "threads": a.threads, "simd": a.simd, "instructions": n,
                     "per_mb": round(n / (mbs(clip) * a.frames), 1), "md5": md5}
                out.write(json.dumps(r) + "\n")
                note = ""
                b = base.get(key(r))
                if a.baseline and b is None:
                    failed.append(f"{clip} {preset}: no baseline line for step {a.baseline}")
                elif b is not None:
                    ratio = n / b["instructions"]
                    note = f"  {100 * (ratio - 1):+.2f} % against {a.baseline}"
                    if ratio > LIMIT:
                        failed.append(f"{clip} {preset}: instructions up {100 * (ratio - 1):.2f} %")
                    if md5 != b["md5"]:
                        failed.append(f"{clip} {preset}: stream differs from {a.baseline}")
                print(f"{clip:34} {preset:10} {r['per_mb']:>10} instructions/MB{note}", flush=True)
    for f in failed:
        print("FAIL", f, file=sys.stderr)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
