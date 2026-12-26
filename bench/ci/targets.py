#!/usr/bin/env python3
"""The target-bitrate rule of docs/bench/clips.md: x264 --preset veryfast --crf 23 --threads 1 on a
clip's 120-frame cut, on the pinned x264 (Ubuntu 24.04's package, recorded in bench/ci/clips.json).

  bench/ci/targets.py measure <clips dir> [--clips a,b] [--write]   print (or pin) rule_kbps
  bench/ci/targets.py check --clips a,b                             CI: re-measure, compare, record

check needs bench/ci/common.py's environment and writes kind "rule_target" lines to the hull-1t
file; it fails if a measured rate differs from the pinned one by more than 0.1 %.
"""

import argparse, json, os, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from clips import CLIPS, FRAMES, PATH, cut_name  # noqa: E402
from wp9 import y4m_info  # noqa: E402
from wp9r3_hull import kbps_of  # noqa: E402

RULE = ["--preset", "veryfast", "--crf", "23", "--threads", "1"]


def measure(path):
    with tempfile.TemporaryDirectory() as tmp:
        out = os.path.join(tmp, "rule.264")
        subprocess.run(["x264", *RULE, "--frames", str(FRAMES), "-o", out, path], check=True, capture_output=True)
        return round(kbps_of(os.path.getsize(out), FRAMES, y4m_info(path)[2]), 1)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("command", choices=["measure", "check"])
    p.add_argument("dir", nargs="?")
    p.add_argument("--clips")
    p.add_argument("--write", action="store_true")
    a = p.parse_args()
    if a.command == "measure":
        picked = a.clips.split(",") if a.clips else list(CLIPS)
        got = {k: measure(os.path.join(a.dir, cut_name(k))) for k in picked}
        print(json.dumps(got, indent=1))
        if a.write:
            with open(PATH) as f:
                data = json.load(f)
            for c in data["clips"]:
                c["rule_kbps"] = got.get(c["id"], c["rule_kbps"])
            with open(PATH, "w") as f:
                json.dump(data, f, indent=1, ensure_ascii=False)
                f.write("\n")
        return
    import common as c
    bad = []
    for clip in c.selected(a):
        got, pinned = measure(c.clip_path(clip)), CLIPS[clip]["rule_kbps"]
        c.emit("hull-1t", {"kind": "rule_target", "clip": clip, "rule": RULE, "kbps": got, "pinned_kbps": pinned})
        if pinned is None or abs(got / pinned - 1) > 0.001:
            bad.append(f"{clip}: {got} kbit/s, pinned {pinned}")
    if bad:
        sys.exit("rule target differs from bench/ci/clips.json:\n" + "\n".join(bad))


if __name__ == "__main__":
    main()
