"""What two encoders did with the same clip, read black-box: x264's own end-of-encode report (its
stderr), its options string (the SEI it writes), and for both streams what FFmpeg's decoder says
(ffprobe's frame list, and its per-macroblock type and QP map from `-debug mb_type+qp`). Pure:
every function takes text or bytes and returns data. bench/ci/encstats_run.py does the I/O.
"""

import re

# ffprobe's macroblock map: one character per macroblock type (FFmpeg's debug print).
MB_KINDS = {"i": "intra NxN", "I": "intra 16x16", "A": "intra NxN", "P": "PCM", "S": "P skip",
            "d": "B skip", "D": "B direct", ">": "L0", "<": "L1", "X": "bi"}
INTRA = ("i", "I", "A", "P")
# Its partition character: 16x16 (and intra) is a space.
PARTS = {" ": "16x16", "+": "8x8", "-": "16x8", "|": "8x16", "?": "other"}
# The line ffprobe prints before it reads the frames it shows.
READING = "Processing read interval"

_FRAME = re.compile(r"frame ([IPB]):(\d+)\s+Avg QP:\s*([\d.]+)\s+size:\s*(\d+)")
_GROUP = re.compile(r"([A-Za-z0-9.]+):\s*((?:[\d.]+%\s*)+)")
_NUM = re.compile(r"([\d.]+)%")


def report(text):
    """x264's end-of-encode report: frames by type (count, average QP, average size in bytes), the
    run lengths of consecutive B pictures, the macroblock shares of each picture type by the
    report's own labels, the 8x8 transform shares and weighted P pictures. Percent values as given."""
    lines = [l.split("x264 [info]: ", 1)[1] for l in text.splitlines() if "x264 [info]: " in l]
    out = {"frames": {}, "mb": {}}
    for l in lines:
        m = _FRAME.match(l)
        if m:
            out["frames"][m[1]] = {"count": int(m[2]), "qp": float(m[3]), "size": int(m[4])}
        elif l.startswith("consecutive B-frames:"):
            out["consecutive_b"] = [float(v) for v in _NUM.findall(l)]
        elif l.startswith("mb "):
            out["mb"][l[3]] = {k: [float(v) for v in _NUM.findall(vs)] for k, vs in _GROUP.findall(l[4:])}
        elif l.startswith("8x8 transform"):
            out["transform8x8"] = {k: float(v) for k, v in re.findall(r"(intra|inter):\s*([\d.]+)%", l)}
        elif l.startswith("Weighted P-Frames"):
            out["weighted_p"] = {k: float(v) for k, v in re.findall(r"(Y|UV):\s*([\d.]+)%", l)}
    if not out["frames"]:
        raise ValueError("no x264 frame lines in the report")
    return out


def options(data):
    """The options string x264 writes into its user data SEI, or None (no such SEI)."""
    m = re.search(rb"options: ([ -~]+)", data)
    return m[1].decode() if m else None


def b_runs(types):
    """{run length: how many runs} of consecutive B pictures, display order; 0 counts anchors
    followed directly by another anchor."""
    runs, n = {}, 0
    for t in types:
        if t == "B":
            n += 1
        else:
            runs[n] = runs.get(n, 0) + 1
            n = 0
    if n:
        runs[n] = runs.get(n, 0) + 1
    runs[0] = runs.get(0, 0) - 1  # the first anchor follows nothing
    return {k: v for k, v in sorted(runs.items()) if v > 0}


def mb_maps(lines, mb_w, mb_h):
    """[(picture type, [(QP, type char, partition char)] in raster order)] from ffprobe's
    `-debug mb_type+qp` lines. Each picture must have exactly mb_h rows of mb_w macroblocks.
    ffprobe decodes the first pictures once more while probing the stream, under the same decoder
    tag, before it says it reads the interval (READING): only the lines after that are read."""
    starts = [i for i, l in enumerate(lines) if l.startswith(READING)]
    if not starts:
        raise ValueError(f"no {READING!r} line in ffprobe's output")
    pics, cur, header = [], None, False
    for line in lines[starts[-1] + 1:]:
        body = line.split("] ", 1)[1] if "] " in line else line
        if body.startswith("New frame, type: "):
            if cur is not None:
                pics.append(_whole(cur, mb_w, mb_h))
            cur, header = (body[len("New frame, type: ")].strip(), []), True
            continue
        if cur is None:
            continue
        if header:  # the column labels follow the frame line
            header = False
            continue
        m = re.match(r"\s*(\d+) (.*)$", body)
        if not m:
            continue
        rest = m[2]
        if len(rest) < 5 * mb_w:
            raise ValueError(f"a row of {len(rest) // 5} macroblocks, not {mb_w}: {line!r}")
        row = []
        for i in range(mb_w):
            t = rest[5 * i:5 * i + 5]
            if not t[:2].strip().isdigit() or t[2] not in MB_KINDS or t[3] not in PARTS:
                raise ValueError(f"not a macroblock: {t!r} in {line!r}")
            row.append((int(t[:2]), t[2], t[3]))
        cur[1].extend(row)
    if cur is not None:
        pics.append(_whole(cur, mb_w, mb_h))
    if not pics:
        raise ValueError("no macroblock map in the decoder's output")
    return pics


def _whole(pic, mb_w, mb_h):
    if len(pic[1]) != mb_w * mb_h:
        raise ValueError(f"a {pic[0]} picture of {len(pic[1])} macroblocks, not {mb_w * mb_h}")
    return pic


def summary(frames, pics):
    """Per picture type: pictures, bytes (total and share), mean QP over its macroblocks, and the
    shares of macroblock kinds and of inter partitions, in percent. frames: [(type, bytes)] from
    ffprobe's frame list; pics: mb_maps' result."""
    total = sum(b for _, b in frames)
    out = {}
    for t in sorted({t for t, _ in frames}):
        sizes = [b for ft, b in frames if ft == t]
        mbs = [mb for pt, m in pics if pt == t for mb in m]
        kinds, parts = {}, {}
        for _, k, p in mbs:
            kinds[MB_KINDS[k]] = kinds.get(MB_KINDS[k], 0) + 1
            if k not in INTRA and k not in ("S", "d"):
                parts[PARTS[p]] = parts.get(PARTS[p], 0) + 1
        n = max(len(mbs), 1)
        inter = max(sum(parts.values()), 1)
        out[t] = {"pictures": len(sizes), "bytes": sum(sizes), "byte_share": 100 * sum(sizes) / total,
                  "mb_pictures": sum(1 for pt, _ in pics if pt == t),
                  "qp": sum(q for q, _, _ in mbs) / n if mbs else None,
                  "kinds": {k: 100 * v / n for k, v in sorted(kinds.items())},
                  "partitions": {k: 100 * v / inter for k, v in sorted(parts.items())}}
    return out


def disagreements(s, rep, tol):
    """Where the decoder's view of an x264 stream and x264's own report differ: picture counts by
    type, and the P skip, B skip and B direct shares (more than `tol` percentage points apart).
    An empty list means the map is read the way x264 counts."""
    bad = []
    for t, f in rep["frames"].items():
        got = s.get(t, {}).get("pictures", 0)
        if got != f["count"]:
            bad.append(f"{t} pictures: report {f['count']}, decoder {got}")
        if s.get(t, {}).get("mb_pictures", 0) != f["count"]:
            bad.append(f"{t} pictures in the map: report {f['count']}, decoder {s.get(t, {}).get('mb_pictures', 0)}")
    pairs = [("P", "skip", "P skip"), ("B", "skip", "B skip"), ("B", "direct", "B direct")]
    for t, label, kind in pairs:
        if t in rep["mb"] and label in rep["mb"][t]:
            want = rep["mb"][t][label][0]
            got = s.get(t, {}).get("kinds", {}).get(kind, 0.0)
            if abs(want - got) > tol:
                bad.append(f"{t} {label}: report {want:.1f} %, decoder {got:.1f} %")
    return bad
