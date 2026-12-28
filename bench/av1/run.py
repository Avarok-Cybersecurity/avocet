#!/usr/bin/env python3
"""One job of the AV1 study: encodes a clip with a set's variants, times them and scores the files.

  bench/av1/run.py --clip <id> --set <name> --part all|mt|1t --clips-dir <dir> --out <file.jsonl>

Two timings: `mt` with the encoder's own threads on every core, `1t` with one thread asked for and the
process pinned to one core; each the median of up to three rounds. Runners differ, so every job also
times one fixed encode (SVT-AV1 preset 8, CRF 40, same clip) before, between and after; the report
divides by it.
"""

import argparse, json, os, re, resource, subprocess, sys, tempfile, time

sys.path[:0] = [os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ci"), os.path.dirname(os.path.abspath(__file__))]
import sets  # noqa: E402
from clips import CLIPS, FRAMES, cut_name  # noqa: E402

ANCHOR = {**sets.cell("anchor", "svt", 8), "crf": 40}
KEYINT = 240  # longer than the cut: one key frame, where YouTube puts one every 5 seconds


def command(c, crf, clip, stream, threads):
    """The FFmpeg commands (one per pass) of a variant; threads 0 is the encoder's own choice."""
    o = dict(c["options"])
    head = ["ffmpeg", "-v", "error", "-y", "-i", clip, "-pix_fmt", o.pop("pix_fmt", "yuv420p"), "-g", str(KEYINT)]
    joined = ":".join(f"{k}={v}" for k, v in o.items())
    tail = ["-f", "ivf", stream]
    if c["encoder"] == "svt":
        params = ":".join(x for x in (f"lp={threads}" if threads else "", joined) if x)
        return [head + ["-c:v", "libsvtav1", "-preset", str(c["speed"]), "-crf", str(crf)] + (["-svtav1-params", params] if params else []) + tail]
    if c["encoder"] == "aom":
        # Two passes, constant quality, as libaom's documentation recommends for files.
        n = threads or os.cpu_count()
        base = head + ["-c:v", "libaom-av1", "-cpu-used", str(c["speed"]), "-crf", str(crf), "-b:v", "0", "-row-mt", "1",
                       "-lag-in-frames", "35", "-threads", str(n), "-passlogfile", stream + ".log"] + (["-aom-params", joined] if joined else [])
        return [base + ["-pass", "1", "-f", "null", "-"], base + ["-pass", "2"] + tail]
    if c["encoder"] == "rav1e":
        # rav1e's threads come from tiles; four tiles where every core is used.
        return [head + ["-c:v", "librav1e", "-speed", str(c["speed"]), "-qp", str(crf)] + (["-tiles", "1", "-rav1e-params", "threads=1"] if threads else ["-tiles", str(os.cpu_count())]) + tail]
    if c["encoder"] == "x264":
        return [head + ["-c:v", "libx264", "-preset", c["speed"], "-crf", str(crf), "-threads", str(threads), "-f", "h264", stream]]
    raise SystemExit(f"unknown encoder {c['encoder']}")


def timed(cmds, pinned):
    before, start = resource.getrusage(resource.RUSAGE_CHILDREN), time.monotonic()
    for cmd in cmds:
        subprocess.run((["taskset", "-c", "1"] if pinned else []) + cmd, check=True, stdout=subprocess.DEVNULL)
    wall, after = time.monotonic() - start, resource.getrusage(resource.RUSAGE_CHILDREN)
    return {"wall_s": wall, "cpu_s": after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime}


def score(stream, clip, tmp):
    """VMAF, VMAF NEG, PSNR and XPSNR of the decoded stream against the clip."""
    log, xlog = os.path.join(tmp, "vmaf.json"), os.path.join(tmp, "xpsnr.log")
    graph = ("[0:v]setpts=PTS-STARTPTS,format={f},split[a][b];[1:v]setpts=PTS-STARTPTS,format={f},split[c][d];"
             "[a][c]libvmaf=model='version=vmaf_v0.6.1|version=vmaf_v0.6.1neg\\:name=neg':feature=name=psnr:"
             "n_threads={n}:log_fmt=json:log_path={log}[x];[b][d]xpsnr=stats_file={xlog}[y]")
    depth = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=pix_fmt", "-of", "csv=p=0", stream],
                           check=True, capture_output=True, text=True).stdout.strip().strip(",")
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", stream, "-i", clip, "-filter_complex",
                    graph.format(f=depth, n=os.cpu_count(), log=log, xlog=xlog), "-map", "[x]", "-f", "null", "-", "-map", "[y]", "-f", "null", "-"], check=True)
    with open(log) as f:
        data = json.load(f)
    if len(data["frames"]) != FRAMES:
        sys.exit(f"{stream}: {len(data['frames'])} frames scored, expected {FRAMES}")
    pooled = data["pooled_metrics"]
    with open(xlog) as f:
        last = f.read().strip().splitlines()[-1]
    x = {p: float(re.search(rf"\b{p}: *([\d.]+)", last).group(1)) for p in "yuv"}
    return {"vmaf": pooled["vmaf"]["mean"], "neg": pooled["neg"]["mean"], "psnr_y": pooled["psnr_y"]["mean"],
            **{f"xpsnr_{p}": v for p, v in x.items()}}


def bitrate(stream, fps, encoder):
    payload = os.path.getsize(stream) - (0 if encoder == "x264" else 32 + 12 * FRAMES)
    return payload * 8 * fps / FRAMES / 1000


def main():
    p = argparse.ArgumentParser()
    for name in ("clip", "set", "part", "clips-dir", "out"):
        p.add_argument(f"--{name}", required=True)
    a = p.parse_args()
    clip = os.path.join(a.clips_dir, cut_name(a.clip))
    with open(clip, "rb") as f:
        num, den = map(int, re.search(rb" F(\d+):(\d+)", f.readline()).groups())
    with open("/proc/cpuinfo") as f:
        cpu = next((l.split(":", 1)[1].strip() for l in f if l.startswith("model name")), os.uname().machine)
    where = {"clip": a.clip, "set": a.set, "part": a.part, "cpu": cpu, "cores": os.cpu_count(), "frames": FRAMES}
    parts = {"all": ("mt", "1t"), "mt": ("mt",), "1t": ("1t",)}[a.part]

    with tempfile.TemporaryDirectory() as tmp, open(a.out, "w") as out:
        stream = os.path.join(tmp, "s.bin")

        def emit(**row):
            out.write(json.dumps({**where, **row}) + "\n")
            out.flush()
            print({k: round(v, 3) if isinstance(v, float) else v for k, v in row.items() if k != "options"}, flush=True)

        def one(c, crf, mode, scored):
            rounds = []
            while not rounds or (len(rounds) < 3 and sum(r["wall_s"] for r in rounds) < 40):
                rounds.append(timed(command(c, crf, clip, stream, 1 if mode == "1t" else 0), mode == "1t"))
            t = {**sorted(rounds, key=lambda r: r["wall_s"])[(len(rounds) - 1) // 2], "rounds": len(rounds)}
            emit(kind="point", name=c["name"], encoder=c["encoder"], speed=c["speed"], options=c["options"], crf=crf, mode=mode, **t,
                 bytes=os.path.getsize(stream), kbps=bitrate(stream, num / den, c["encoder"]), **(score(stream, clip, tmp) if scored else {}))

        def anchor():
            for mode in parts:
                one(ANCHOR, ANCHOR["crf"], mode, False)

        anchor()
        for c in sets.SETS[a.set]:
            curve = sets.CRFS[c["encoder"]][:]
            pinned = sets.PINNED[c["encoder"]]
            if not a.set.startswith("curve"):
                curve, pinned = curve[1:], [40]
            for mode in parts:
                for crf in curve if mode == "mt" else pinned:
                    one(c, crf, mode, mode == "mt")
            anchor()


if __name__ == "__main__":
    main()
