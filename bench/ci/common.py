"""Shared pieces of the GitHub-hosted benchmark suites (bench/ci/*.py, docs/design/22-ci-bench.md).

Environment (all required where used; nothing is defaulted):
  BENCH_RUNNER  the runner label (e.g. ubuntu-24.04); names the result files
  BENCH_ENV     the JSON file bench/ci/env.py wrote; merged into every line
  BENCH_CLIPS   the directory of 120-frame cuts (<clip>_<frames>.y4m, bench/ci/fetch_clips.py)
  BENCH_MODE    the encoder mode (MODES): default, aq or psnr
  BENCH_GROUP   the clip group of the job (bench/ci/clips.json); only its clips run
  WP9_DRIVER    optional: another avocet bench driver (bench/wp9.py's meaning)

Lines go to bench/results/ci-<suite>-<mode>-<group>-<runner>.jsonl (BENCH_RESULTS names another directory).
"""

import hashlib, json, os, re, statistics, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from wp9 import DRIVER, ROOT, quality, sh, y4m_info  # noqa: E402,F401
from wp9r3_hull import STEP, kbps_of  # noqa: E402,F401
from wp9r3_report import ORDER  # noqa: E402,F401

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from clips import CLIPS, FRAMES, GROUPS, held_out, in_group, target  # noqa: E402,F401

TARGETS = {k: target(k) for k in CLIPS}
AVOCET_PRESETS = ["ultrafast", "superfast", "veryfast"]
X264_PRESETS = ["ultrafast", "superfast", "veryfast", "faster"]
# Like-for-like modes (design 22.2). A clip is won only if it is won in both aq and psnr; default
# (each encoder's preset defaults) is a reference. metrics: what the hull is judged on.
# wasm_*: the same settings in bench/wasm/cell.mjs's terms (avocet) and FFmpeg's libx264 options.
MODES = {
    "default": {"x264": [], "avocet": [], "wasm_avocet": [], "wasm_x264": [], "metrics": ("psnr_y", "vmaf")},
    "aq": {"x264": ["--aq-mode", "1"], "avocet": ["--aq-mode", "1"], "wasm_avocet": ["aq-mode=1"],
           "wasm_x264": ["-aq-mode", "1"], "metrics": ("vmaf", "xpsnr_y")},
    "psnr": {"x264": ["--tune", "psnr"], "avocet": ["--aq-mode", "0"], "wasm_avocet": ["aq-mode=0"],
             "wasm_x264": ["-tune", "psnr"], "metrics": ("psnr_y",)},
}
CELL = os.path.join(ROOT, "bench/wasm/cell.mjs")


def wasm_modes():
    """The modes the wasm suites can run: all of them if this tree's wasm harness takes avocet's AQ
    option (wasm packages before it have no AQ or tune option), otherwise the default mode."""
    with open(CELL) as f:
        return list(MODES) if "aq-mode=" in f.read() else ["default"]


def need(name):
    value = os.environ.get(name)
    if not value:
        sys.exit(f"{name} is not set")
    return value


def results_dir():
    return os.environ.get("BENCH_RESULTS") or os.path.join(ROOT, "bench/results")


def mode():
    m = need("BENCH_MODE")
    if m not in MODES:
        sys.exit(f"BENCH_MODE {m} is not one of {', '.join(MODES)}")
    return m


def group():
    g = need("BENCH_GROUP")
    if g not in GROUPS:
        sys.exit(f"BENCH_GROUP {g} is not one of {', '.join(GROUPS)}")
    return g


def result_path(suite, runner=None, mode_name=None, group_name=None):
    return os.path.join(results_dir(), f"ci-{suite}-{mode_name or mode()}-{group_name or group()}-"
                                       f"{runner or need('BENCH_RUNNER')}.jsonl")


def clip_path(clip, frames=FRAMES):
    return os.path.join(need("BENCH_CLIPS"), f"{clip}_{frames}.y4m")


def load1():
    return round(os.getloadavg()[0], 2)


def emit(suite, line):
    with open(need("BENCH_ENV")) as f:
        env = json.load(f)
    line = {"schema": "ci-bench-2", "suite": suite, "mode": mode(), "group": group(), "runner": need("BENCH_RUNNER"),
            **line, "env": env}
    os.makedirs(results_dir(), exist_ok=True)
    with open(result_path(suite), "a") as f:
        f.write(json.dumps(line) + "\n")
    return line


def read(suite, runner=None, mode_name=None, group_name=None):
    """The suite's lines: of one group, or (group_name "all") of every group's file."""
    out = []
    for g in (GROUPS if group_name == "all" else [group_name]):
        path = result_path(suite, runner, mode_name, g)
        if os.path.exists(path):
            with open(path) as f:
                out += [json.loads(l) for l in f if l.strip()]
    return out


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


# Peak memory of the encoder process the clock times: /usr/bin/time's maximum resident set size
# (GNU time -v on Linux, in KiB; BSD time -l on macOS, in bytes), written to stderr after the
# encoder's own output. The same wrapper around both encoders, so its cost is the same for both.
PEAK = {"Linux": (["-v"], r"Maximum resident set size \(kbytes\): (\d+)", 1024),
        "Darwin": (["-l"], r"(\d+)\s+maximum resident set size", 1)}


def peak_mb(stderr):
    _, pattern, unit = PEAK[os.uname().sysname]
    m = re.search(pattern, stderr)
    if not m:
        sys.exit("/usr/bin/time reported no maximum resident set size")
    return int(m.group(1)) * unit / (1 << 20)


def timed(cmd, frames, env=None):
    """Runs one encoder process under /usr/bin/time; (its output, fps by the same external wall clock
    for every encoder: process start to exit, the input already in memory (design 22.2), peak MiB)."""
    flags, _, _ = PEAK[os.uname().sysname]
    t0 = time.perf_counter()
    p = subprocess.run(["/usr/bin/time", *flags, *cmd], check=True, capture_output=True, text=True, env=env)
    return p, frames / (time.perf_counter() - t0), peak_mb(p.stderr)


def x264(path, preset, crf, threads, stream, frames=FRAMES):
    """(x264's self-reported fps, its y4m read included; wall-clock fps; peak MiB); threads: int or "auto"."""
    p, wall, mb = timed(["x264", "--preset", preset, *MODES[mode()]["x264"], "--threads", str(threads),
                     "--crf", f"{crf:.3f}", "--frames", str(frames), "-o", stream, path], frames)
    return float(re.search(r"encoded \d+ frames, ([\d.]+) fps", p.stderr).group(1)), wall, mb


def avocet(path, preset, crf, threads, stream, *extra, frames=FRAMES):
    """(the bench driver's fps, its encode loop only; wall-clock fps; peak MiB)."""
    env = dict(os.environ, AVOCET_THREADS=str(threads))
    p, wall, mb = timed([DRIVER, path, str(frames), preset, f"crf{crf:.3f}", stream, *MODES[mode()]["avocet"], *extra],
                    frames, env)
    return json.loads(p.stdout)["fps"], wall, mb


def speeds(runs):
    """A cell's figures from its runs of (self-reported fps, wall-clock fps, peak MiB)."""
    own, wall, mb = [r[0] for r in runs], [r[1] for r in runs], [r[2] for r in runs]
    return {"fps_runs": own, "fps": statistics.median(own), "wall_fps_runs": [round(w, 3) for w in wall],
            "wall_fps": statistics.median(wall), "peak_mb_runs": [round(m, 1) for m in mb], "peak_mb": max(mb)}


def encode(encoder, *args, **kw):
    return (x264 if encoder == "x264" else avocet)(*args, **kw)


def search(encoder, path, preset, target, stream, clip_fps):
    """bench/wp9r3_hull.py's CRF search, one thread, in this job's mode: (CRF or None, tried)."""
    from wp9r3_hull import search as wp9r3_search

    def rate_of(crf):
        encode(encoder, path, preset, crf, 1, stream)
        return kbps_of(os.path.getsize(stream), FRAMES, clip_fps)
    return wp9r3_search(rate_of, target)


def score(stream, clip, tmp):
    """PSNR-Y, VMAF and SSIM (bench/wp9.py's libvmaf pass) and XPSNR-Y (FFmpeg's xpsnr filter)."""
    log = os.path.join(tmp, "xpsnr.log")
    sh(["ffmpeg", "-v", "error", "-y", "-i", stream, "-i", clip, "-lavfi",
        f"[0:v]setpts=PTS-STARTPTS[d];[1:v]trim=end_frame={FRAMES},setpts=PTS-STARTPTS[r];"
        f"[d][r]xpsnr=stats_file={log}", "-f", "null", "-"])
    with open(log) as f:
        last = f.read().strip().splitlines()[-1]
    return {**quality(stream, clip, FRAMES, tmp), "xpsnr_y": float(re.search(r"y: *([\d.]+)", last).group(1))}


def warm_up(path, ref, stream):
    """One discarded encode per encoder before a clip's rounds, so neither pays for a cold binary
    or a cold clip in its first timed cell. ref: {(encoder, preset): timing points}."""
    for encoder in ("avocet", "x264"):
        preset = next(p for e, p in ref if e == encoder)
        encode(encoder, path, preset, ref[(encoder, preset)][0]["crf"], 1, stream)


def timing_points(sweep, encoder, clip, preset):
    """The latest sweep's points a cell is timed at, by rate: its matched point (the CRF within 2 %
    of the target), or the two whose rates bracket the target (bench/ci/bracket.py)."""
    pts = [p for p in sweep if p.get("kind") == "point" and p["encoder"] == encoder and p["clip"] == clip
           and p["preset"] == preset and (p["matched"] or p.get("bracket"))]
    if not pts:
        sys.exit(f"no sweep point for {encoder} {clip} {preset}")
    if pts[-1]["matched"]:
        return [pts[-1]]
    pair = sorted(pts[-2:], key=lambda p: p["kbps"])
    if [p.get("bracket") for p in pair] != ["below", "above"]:
        sys.exit(f"sweep for {encoder} {clip} {preset}: an unpaired bracket point")
    return pair


def encode_points(encoder, path, preset, points, threads, stream):
    """One encode at each timing point's CRF, each to its own file: [(figures, sha256, bytes, file)]."""
    out = []
    for i, p in enumerate(points):
        file = f"{stream}.{i}"
        figures = encode(encoder, path, preset, p["crf"], threads, file)
        out.append((figures, sha256(file), os.path.getsize(file), file))
    return out


def presets_of(encoder):
    return AVOCET_PRESETS if encoder == "avocet" else X264_PRESETS


def interleaved_cells():
    """avocet and x264 alternating, fastest presets first: one round visits each cell once."""
    cells = []
    for i, preset in enumerate(X264_PRESETS):
        if i < len(AVOCET_PRESETS):
            cells.append(("avocet", preset))
        cells.append(("x264", preset))
    return cells


def args_with_clips(parser):
    parser.add_argument("--clips", required=True, help="comma list; only those in BENCH_GROUP run")
    parser.add_argument("--rounds", type=int, help="required by every timing command")
    return parser


def selected(a, wasm=False):
    """The --clips of this job's group (and, for the wasm suites, those the wasm suites run)."""
    picked = [k for k in a.clips.split(",") if k in in_group(group()) and (not wasm or CLIPS[k]["wasm"])]
    if not picked:
        sys.exit(f"no clip of {a.clips} is in group {group()}" + (" and run in wasm" if wasm else ""))
    return picked


def rounds(a):
    if not a.rounds or a.rounds < 1:
        sys.exit("--rounds N (N >= 1) is required")
    return a.rounds
