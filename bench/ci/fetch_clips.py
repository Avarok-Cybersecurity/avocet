#!/usr/bin/env python3
"""Fetches (or generates) the 120-frame cuts of the clips in bench/ci/clips.json (docs/bench/clips.md) and checks them.

  bench/ci/fetch_clips.py <out dir> [--group g] [--clips a,b] [--print-sums]

Spec 07 section 1's method: the source's y4m header line, then an HTTP range request for
exactly the frames used, each frame marker checked. A cut is the header plus `frames` frames
from the clip's first_frame; a clip without a url is written by its generator script. Cuts are named <clip>_<frames>.y4m as the hull scripts expect. Files already
present are kept if their SHA-256 matches the list; every file is verified at the end (a mismatch
is an error).
"""

import argparse, hashlib, os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from clips import CLIPS, FRAMES, cut_name  # noqa: E402


def curl(*args):
    return subprocess.run(["curl", "-s", "--fail", "--retry", "5", "--retry-all-errors", *args],
                          capture_output=True, check=True).stdout


def body(url, first, size, f, tries=6, wait_s=1):
    """Appends bytes first .. first + size of the url to the file. A retry starts again from where
    the body began: curl's own --retry keeps what a broken transfer had already written."""
    f.flush()
    start = f.tell()
    for k in range(tries):
        f.seek(start)
        f.truncate()
        done = subprocess.run(["curl", "-s", "--fail", "-r", f"{first}-{first + size - 1}", url], stdout=f)
        if done.returncode == 0:
            return
        time.sleep(wait_s * 2 ** k)
    sys.exit(f"{url}: curl failed {tries} times, the last with exit {done.returncode}")


def fetch(url, w, h, start, n, out):
    head = curl("-r", "0-1023", url)
    hdr_len = head.index(b"\n") + 1
    frame = 6 + w * h * 3 // 2
    assert head[hdr_len:hdr_len + 6] == b"FRAME\n", url
    first = hdr_len + start * frame
    part = out + ".part"
    with open(part, "wb") as f:
        f.write(head[:hdr_len])
        body(url, first, n * frame, f)
    if os.path.getsize(part) != hdr_len + n * frame:
        sys.exit(f"{out}: {os.path.getsize(part)} bytes, expected {hdr_len + n * frame}")
    with open(part, "rb") as f:
        for k in range(n):
            f.seek(hdr_len + k * frame)
            if f.read(6) != b"FRAME\n":
                sys.exit(f"{out}: no frame marker at frame {k}")
    os.replace(part, out)


def generate(script, n, out):
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    subprocess.run([sys.executable, os.path.join(root, script), out + ".part", str(n)], check=True)
    os.replace(out + ".part", out)


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out")
    p.add_argument("--clips", help="comma list of clip ids (default: every clip)")
    p.add_argument("--group", help="only the clips of this group")
    p.add_argument("--print-sums", action="store_true", help="print the sums instead of checking them")
    a = p.parse_args()
    os.makedirs(a.out, exist_ok=True)
    wanted = [k for k in (a.clips.split(",") if a.clips else CLIPS) if not a.group or CLIPS[k]["group"] == a.group]
    if not wanted:
        sys.exit(f"no clip selected (group {a.group}, clips {a.clips})")
    bad = []
    for clip in wanted:
        c = CLIPS[clip]
        expect = None if a.print_sums else c["sha256"]
        out = os.path.join(a.out, cut_name(clip))
        if not (os.path.exists(out) and expect == sha256(out)):
            if c["url"] is None:
                generate(c["generator"], FRAMES, out)
            else:
                fetch(c["url"], c["width"], c["height"], c["first_frame"], FRAMES, out)
        digest = sha256(out)
        if a.print_sums:
            print(f"{digest}  {clip}")
        elif expect != digest:
            bad.append(f"{clip}: {digest}, expected {expect}")
        else:
            print(f"ok {clip} {digest}")
    if bad:
        sys.exit("SHA-256 mismatch:\n" + "\n".join(bad))


if __name__ == "__main__":
    main()
