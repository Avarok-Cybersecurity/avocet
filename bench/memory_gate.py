#!/usr/bin/env python3
"""The memory gate of 23a.4: peak resident set of the CLI, FourPeople 720p, ultrafast.

  AVOCET_MEDIA_DIR=<dir> bench/memory_gate.py <cli> --frames 120 --threads 1 --limit-mb 32 --runs 5

Runs the CLI (`crates/avocet-cli`, release) --runs times and reads its peak resident set
from `/usr/bin/time` (`-l` on macOS, bytes; `-v` on Linux, kilobytes). Fails if the median is
above --limit-mb (MB = 10^6 bytes); macOS's figure moves by a few MB from run to run. The y4m read buffer is the CLI's and is included, as in 23a.4.
Nothing is timed. The stream goes to a temporary file and is deleted.
"""

import argparse, os, platform, re, statistics, subprocess, sys, tempfile

# The gate's cell (23a.4).
CLIP, PRESET = "fourpeople_720p60_300f", "ultrafast"


def peak_rss_bytes(cmd):
    if platform.system() == "Darwin":
        err = subprocess.run(["/usr/bin/time", "-l", *cmd], check=True, capture_output=True, text=True).stderr
        m = re.search(r"^\s*(\d+)\s+maximum resident set size", err, re.M)
        scale = 1
    else:
        err = subprocess.run(["/usr/bin/time", "-v", *cmd], check=True, capture_output=True, text=True).stderr
        m = re.search(r"Maximum resident set size \(kbytes\): (\d+)", err)
        scale = 1024
    if not m:
        raise SystemExit(f"no peak resident set in:\n{err}")
    return int(m.group(1)) * scale


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cli")
    ap.add_argument("--frames", type=int, required=True)
    ap.add_argument("--threads", required=True)
    ap.add_argument("--limit-mb", type=float, required=True)
    ap.add_argument("--runs", type=int, required=True)
    a = ap.parse_args()
    media = os.environ.get("AVOCET_MEDIA_DIR") or sys.exit("AVOCET_MEDIA_DIR is not set")
    with tempfile.TemporaryDirectory() as tmp:
        cmd = [a.cli, "--preset", PRESET, "--threads", a.threads, "--frames", str(a.frames), "--quiet",
               "-o", os.path.join(tmp, "s.264"), os.path.join(media, CLIP + ".y4m")]
        runs = sorted(peak_rss_bytes(cmd) / 1e6 for _ in range(a.runs))
    mb = statistics.median(runs)
    verdict = "ok" if mb <= a.limit_mb else "FAIL"
    print(f"{CLIP} {PRESET} {a.frames} frames, {a.threads} thread(s): peak RSS median {mb:.1f} MB "
          f"(runs {', '.join(f'{r:.1f}' for r in runs)}; gate {a.limit_mb} MB) {verdict}")
    sys.exit(0 if verdict == "ok" else 1)


if __name__ == "__main__":
    main()
