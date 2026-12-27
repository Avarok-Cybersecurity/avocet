"""Reading a delivered H.264 file and lining its frames up with the source's (bench/youtube/compare.py)."""

import json, os, re, subprocess, sys
from fractions import Fraction

SMALL = (160, 90)
SHIFT = 12  # frames looked at in each direction


def out(cmd):
    return subprocess.run(cmd, check=True, capture_output=True).stdout


def facts(path):
    """What the file says of its video stream: size, rate, profile, picture types, GOP and bitrate."""
    info = json.loads(out(["ffprobe", "-v", "error", "-select_streams", "v:0", "-of", "json", "-show_entries",
                           "stream=codec_name,profile,level,width,height,avg_frame_rate,pix_fmt:"
                           "packet=size:frame=key_frame,pict_type", "-show_packets", "-show_frames", path]))
    s = info["streams"][0]
    if s["codec_name"] != "h264":
        sys.exit(f"{path}: the video is {s['codec_name']}, not H.264")
    both = info.get("packets_and_frames") or [*info.get("packets", []), *info.get("frames", [])]
    sizes = [int(x["size"]) for x in both if "size" in x]
    frames = [x for x in both if "pict_type" in x]
    fps = Fraction(s["avg_frame_rate"])
    return {"profile": s["profile"], "level": s["level"] / 10, "width": s["width"], "height": s["height"],
            "pix_fmt": s["pix_fmt"], "fps": float(fps), "frames": len(frames), **gop([bool(f["key_frame"]) for f in frames]),
            "types": {t: sum(f["pict_type"] == t for f in frames) for t in "IPB"},
            "kbps": sum(sizes) * 8 * float(fps) / len(frames) / 1000}


def gop(keys):
    """The distances between key frames, the last one's tail left out unless it is the only one."""
    at = [i for i, k in enumerate(keys) if k]
    gaps = [b - a for a, b in zip(at, at[1:])] or [len(keys)]
    return {"key_frames": len(at), "gop_min": min(gaps), "gop_max": max(gaps)}


def to_y4m(path, y4m):
    out(["ffmpeg", "-v", "error", "-y", "-i", path, "-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", "yuv420p",
         "-strict", "-1", y4m])


def thumbs(path):
    """Every frame's luma at SMALL, as bytes."""
    raw = out(["ffmpeg", "-v", "error", "-i", path, "-fps_mode", "passthrough", "-vf",
               f"scale={SMALL[0]}:{SMALL[1]}:flags=area,format=gray", "-f", "rawvideo", "-"])
    n = SMALL[0] * SMALL[1]
    return [raw[i:i + n] for i in range(0, len(raw), n)]


def error(a, b):
    return sum((x - y) ** 2 for x, y in zip(a, b))


def align(src, got, step=8):
    """(first source frame, first delivered frame, frames) of the overlap. Every `step`-th frame is
    checked against the source around the shift; a frame that fits another place better was dropped
    or repeated, and the files cannot be compared frame by frame."""
    def total(shift):
        pairs = [(i + shift, i) for i in range(0, len(got), step) if 0 <= i + shift < len(src)]
        return sum(error(src[s], got[g]) for s, g in pairs) / len(pairs) if pairs else float("inf")

    shift = min(range(-SHIFT, SHIFT + 1), key=lambda k: (total(k), abs(k)))
    first_src, first_got = max(shift, 0), max(-shift, 0)
    n = min(len(src) - first_src, len(got) - first_got)
    for i in range(0, n, step):
        g, here = got[first_got + i], first_src + i
        best = error(src[here], g)
        for k in (here - 2, here - 1, here + 1, here + 2):
            if 0 <= k < len(src) and error(src[k], g) < 0.8 * best:
                raise ValueError(f"delivered frame {first_got + i} shows source frame {k}, not {here}: dropped or repeated frames")
    return first_src, first_got, n


def cut(src, first, n, dst):
    """Frames first .. first + n of a 4:2:0 y4m file."""
    with open(src, "rb") as f, open(dst, "wb") as o:
        head = f.readline()
        w, h = (int(re.search(rb" %s(\d+)" % k, head).group(1)) for k in (b"W", b"H"))
        size = w * h + 2 * ((w + 1) // 2) * ((h + 1) // 2)
        o.write(head)
        for i in range(first + n):
            mark, body = f.readline(), f.read(size)
            if not mark.startswith(b"FRAME") or len(body) != size:
                raise ValueError(f"{os.path.basename(src)}: frame {i} is not whole")
            if i >= first:
                o.write(b"FRAME\n" + body)
