#!/usr/bin/env python3
"""Encoder statistics at equal bitrate, run by .github/workflows/encstats.yml (bench/ci/encstats.py).

  BENCH_MODE=<aq|psnr> BENCH_CLIPS=<dir> bench/ci/encstats_run.py --clips <id,...> --presets <p,...>
                                                                   --out <jsonl> --md <markdown>

For each clip and preset, x264 and avocet are each brought to the clip's target bitrate (the
hull's CRF search, one thread, this job's mode) and encoded once more at that CRF. Both streams
are read by FFmpeg's decoder (frame list, macroblock type and QP map); x264's stream also by its
own report and options string. The decoder's view of x264's stream must agree with x264's report
(picture counts, P skip, B skip and B direct shares within TOL points), or the run fails: the
check that the map is read correctly, on every stream it is used for.
"""

import argparse, json, os, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import encstats as e  # noqa: E402

TOL = 0.15  # percentage points: the report rounds to 0.1
ENCODERS = ("x264", "avocet")


def decoded(stream, mb_w, mb_h):
    """(frames [(type, bytes)] in display order, macroblock maps) by one ffprobe pass, one thread."""
    p = subprocess.run(["ffprobe", "-hide_banner", "-loglevel", "info", "-threads", "1", "-debug", "mb_type+qp",
                        "-show_frames", "-show_entries", "frame=pict_type,pkt_size", "-of", "json", stream],
                       check=True, capture_output=True, text=True)
    frames = [(f["pict_type"], int(f["pkt_size"])) for f in json.loads(p.stdout)["frames"]]
    return frames, e.mb_maps(p.stderr.splitlines(), mb_w, mb_h)


def cell(clip, preset, encoder, tmp):
    path = c.clip_path(clip)
    w, h, fps = c.y4m_info(path)
    stream = os.path.join(tmp, f"{encoder}.264")
    crf, tried = c.search(encoder, path, preset, c.TARGETS[clip], stream, fps)
    if crf is None:
        sys.exit(f"{clip} {preset} {encoder}: no CRF within 2 % of {c.TARGETS[clip]} kbit/s: {tried}")
    line = {"kind": "encstats", "mode": c.mode(), "clip": clip, "preset": preset, "encoder": encoder, "crf": crf}
    if encoder == "x264":
        p = subprocess.run(c.x264_cmd(path, preset, crf, 1, stream), check=True, capture_output=True, text=True)
        line["report"] = e.report(p.stderr)
        with open(stream, "rb") as f:
            line["options"] = e.options(f.read())
    else:
        c.encode(encoder, path, preset, crf, 1, stream)
    line["kbps"] = c.kbps_of(os.path.getsize(stream), c.FRAMES, fps)
    frames, pics = decoded(stream, (w + 15) // 16, (h + 15) // 16)
    line["b_runs"] = e.b_runs([t for t, _ in frames])
    line["decoded"] = e.summary(frames, pics)
    if encoder == "x264":
        bad = e.disagreements(line["decoded"], line["report"], TOL)
        if bad:
            sys.exit(f"{clip} {preset}: the decoder's map disagrees with x264's report: {'; '.join(bad)}")
    return line


def table(clip, preset, lines):
    """One markdown table of a clip and preset, the two encoders side by side."""
    by = {l["encoder"]: l for l in lines}
    rows = [("CRF, kbit/s", lambda l: f"{l['crf']:.2f}, {l['kbps']:.0f}"),
            ("B runs (length: count)", lambda l: " ".join(f"{k}:{v}" for k, v in l["b_runs"].items()))]
    for t in ("I", "P", "B"):
        rows += [(f"{t}: pictures, bytes share, mean QP", lambda l, t=t: _type(l, t)),
                 (f"{t}: macroblocks %", lambda l, t=t: _kinds(l, t, "kinds")),
                 (f"{t}: inter partitions %", lambda l, t=t: _kinds(l, t, "partitions"))]
    out = [f"### {clip} {preset} ({c.mode()})\n", "| | x264 | avocet |", "|---|---|---|"]
    out += [f"| {name} | {f(by['x264'])} | {f(by['avocet'])} |" for name, f in rows]
    rep = by["x264"]["report"]
    out += ["", f"x264 8x8 transform: {rep.get('transform8x8')}; weighted P: {rep.get('weighted_p')}; "
                f"consecutive B: {rep.get('consecutive_b')}", f"x264 options: `{by['x264']['options']}`", ""]
    return "\n".join(out)


def _type(l, t):
    d = l["decoded"].get(t)
    return "none" if d is None else f"{d['pictures']}, {d['byte_share']:.1f} %, {d['qp']:.2f}"


def _kinds(l, t, key):
    d = l["decoded"].get(t)
    return "" if d is None else " ".join(f"{k} {v:.1f}" for k, v in d[key].items())


def main():
    p = argparse.ArgumentParser()
    for n in ("--clips", "--presets", "--out", "--md"):
        p.add_argument(n, required=True)
    a = p.parse_args()
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out, open(a.md, "a") as md:
        for clip in a.clips.split(","):
            for preset in a.presets.split(","):
                lines = [cell(clip, preset, enc, tmp) for enc in ENCODERS]
                for l in lines:
                    out.write(json.dumps(l) + "\n")
                md.write(table(clip, preset, lines) + "\n")
                print(f"{clip} {preset}: " + ", ".join(f"{l['encoder']} crf {l['crf']:.2f}" for l in lines), flush=True)


if __name__ == "__main__":
    main()
