#!/usr/bin/env python3
"""Fetches the 120-frame cuts of spec 07's four clips from media.xiph.org and checks them.

  bench/ci/fetch_clips.py <out dir> [--frames 120]

Spec 07 section 1's method: the source's y4m header line, then an HTTP range request for
exactly the frames used, each frame marker checked. A cut is the header plus the first
`frames` frames of the spec's 300-frame file, named <clip>_<frames>.y4m as the hull scripts
expect. Files already present are kept if their SHA-256 matches bench/ci/clips.sha256; every
file is verified against that list at the end (a mismatch is an error).
"""

import argparse, hashlib, os, subprocess, sys

BASE = "https://media.xiph.org/video/derf/y4m"
# clip id (spec 07 file stem): (source file, width, height, first source frame)
CLIPS = {
    "pedestrian_area_1080p25_300f": ("pedestrian_area_1080p25.y4m", 1920, 1080, 0),
    "sintel_trailer_1080p24_f480_300f": ("sintel_trailer_2k_1080p24.y4m", 1920, 1080, 480),
    "fourpeople_720p60_300f": ("FourPeople_1280x720_60.y4m", 1280, 720, 0),
    "parkrun_720p50_300f": ("720p50_parkrun_ter.y4m", 1280, 720, 4),
}
SUMS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "clips.sha256")


def curl(*args):
    return subprocess.run(["curl", "-s", "--fail", "--retry", "5", "--retry-all-errors", *args],
                          capture_output=True, check=True).stdout


def fetch(url, w, h, start, n, out):
    head = curl("-r", "0-1023", url)
    hdr_len = head.index(b"\n") + 1
    frame = 6 + w * h * 3 // 2
    assert head[hdr_len:hdr_len + 6] == b"FRAME\n", url
    first = hdr_len + start * frame
    part = out + ".part"
    with open(part, "wb") as f:
        f.write(head[:hdr_len])
        f.flush()
        subprocess.run(["curl", "-s", "--fail", "--retry", "5", "--retry-all-errors",
                        "-r", f"{first}-{first + n * frame - 1}", url], stdout=f, check=True)
    if os.path.getsize(part) != hdr_len + n * frame:
        sys.exit(f"{out}: {os.path.getsize(part)} bytes, expected {hdr_len + n * frame}")
    with open(part, "rb") as f:
        for k in range(n):
            f.seek(hdr_len + k * frame)
            if f.read(6) != b"FRAME\n":
                sys.exit(f"{out}: no frame marker at frame {k}")
    os.replace(part, out)


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def expected():
    with open(SUMS) as f:
        return {name: digest for digest, name in (line.split() for line in f if line.strip())}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out")
    p.add_argument("--frames", type=int, default=120)
    p.add_argument("--print-sums", action="store_true", help="print the sums instead of checking them")
    a = p.parse_args()
    os.makedirs(a.out, exist_ok=True)
    sums = {} if a.print_sums else expected()
    bad = []
    for clip, (src, w, h, start) in CLIPS.items():
        name = f"{clip}_{a.frames}.y4m"
        out = os.path.join(a.out, name)
        if not (os.path.exists(out) and sums.get(name) == sha256(out)):
            fetch(f"{BASE}/{src}", w, h, start, a.frames, out)
        digest = sha256(out)
        if a.print_sums:
            print(f"{digest}  {name}")
        elif sums.get(name) != digest:
            bad.append(f"{name}: {digest}, expected {sums.get(name)}")
        else:
            print(f"ok {name} {digest}")
    if bad:
        sys.exit("SHA-256 mismatch:\n" + "\n".join(bad))


if __name__ == "__main__":
    main()
