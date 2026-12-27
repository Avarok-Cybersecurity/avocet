#!/usr/bin/env python3
"""Fetches the source clips of clips.json and makes the files to upload (bench/youtube/README.md).

  bench/youtube/prepare.py <out dir> [--clips a,b]

For each clip and each of 1080p and 720p: <clip>_<height>p.y4m, the source a comparison is measured
against, and <clip>_<height>p.mp4, the same frames in lossless H.264, to upload. The 720p source is
scaled from the 1080p one here, so that both sides of a 720p comparison start from the same frames.
The mp4 is decoded again and must give the source's frames.
"""

import argparse, hashlib, json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "ci"))
from fetch_clips import fetch  # noqa: E402

FFMPEG = ["ffmpeg", "-v", "error", "-y"]
# Names the colours; the output options for them would convert the samples instead.
BT709 = "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709"


def clips():
    with open(os.path.join(HERE, "clips.json")) as f:
        return {c["id"]: c for c in json.load(f)["clips"]}


def frames_md5(path):
    """MD5 of the file's decoded 4:2:0 frames."""
    p = subprocess.Popen([*FFMPEG, "-i", path, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"],
                         stdout=subprocess.PIPE)
    h = hashlib.md5()
    for block in iter(lambda: p.stdout.read(1 << 20), b""):
        h.update(block)
    if p.wait():
        sys.exit(f"{path}: FFmpeg cannot decode it")
    return h.hexdigest()


def prepare(clip, out):
    full, small = (os.path.join(out, f"{clip['id']}_{h}p.y4m") for h in (1080, 720))
    if not os.path.exists(full):
        fetch(clip["url"], clip["width"], clip["height"], clip.get("first_frame", 0), clip["frames"], full)
    subprocess.run([*FFMPEG, "-i", full, "-vf", "scale=1280:720:flags=lanczos", "-pix_fmt", "yuv420p", small], check=True)
    for y4m in (full, small):
        mp4 = y4m[:-4] + ".mp4"
        subprocess.run([*FFMPEG, "-i", y4m, "-vf", BT709, "-c:v", "libx264", "-preset", "medium", "-qp", "0",
                        "-pix_fmt", "yuv420p", "-movflags", "+faststart", mp4], check=True)
        if frames_md5(y4m) != frames_md5(mp4):
            sys.exit(f"{mp4}: does not decode to the source's frames")
        print(f"{mp4}: {os.path.getsize(mp4) / 1e6:.1f} MB, {clip['frames']} frames, lossless", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out")
    p.add_argument("--clips", default=",".join(clips()))
    a = p.parse_args()
    os.makedirs(a.out, exist_ok=True)
    for name in a.clips.split(","):
        prepare(clips()[name], a.out)


if __name__ == "__main__":
    main()
