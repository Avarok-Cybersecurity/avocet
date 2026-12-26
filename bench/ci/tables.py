"""Per-suite markdown tables for bench/ci/report.py (one runner, one mode)."""

import os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import timing  # noqa: E402
import quality as q  # noqa: E402


def floor_text(kbps):
    return f"cannot reach the target: floor {kbps:.0f} kbit/s at CRF 51"


def ratio_text(v, star):
    """A cell's ratio and band, or its floor (a loss)."""
    if "floor" in v:
        return f"loss: floor {v['floor']:.0f} kbit/s at CRF 51"
    return f"{v['mark']}{v['ratio']:.2f}x{star} [{v['lo']:.2f}-{v['hi']:.2f}]"


def floor_note(sweep):
    """Every avocet cell whose rate at CRF 51 is above the target, with its bytes by NAL type."""
    rows = [f"{p['clip']} {p['preset']}: {p['floor_kbps']:.0f} kbit/s against {p['target_kbps']} ("
            + ", ".join(f"{k} {v}" for k, v in p["nal_bytes"].items()) + ")"
            for p in sweep if p.get("kind") == "floor"]
    if not rows:
        return []
    return ["Cannot reach the target bitrate (a loss in every context; bytes at CRF 51 by NAL type): "
            + "; ".join(rows) + "\n"]


def env_line(lines):
    e = next((l["env"] for l in lines if "env" in l), None)
    if not e:
        return "(no environment recorded)"
    keys = ("cpu", "cores", "os", "rustc", "x264", "ffmpeg", "node", "chromium", "ffmpeg_wasm", "avocet_git")
    return "; ".join(f"{k}: {e[k]}" for k in keys if k in e)


def contexts(times):
    """The timed contexts of a suite: (runtime, threads) pairs in a stable order."""
    seen = []
    for t in times:
        k = (t["runtime"], t["threads"])
        if k not in seen:
            seen.append(k)
    return seen


def fmt(m, v):
    return f"{v:.2f}" if m != "ssim" else f"{v:.4f}"


def suite_table(name, label, mode, sweep, times, problems, cells):
    """The hull table of one suite; fills cells[(clip, preset, label, runtime, threads)]."""
    metrics = c.MODES[mode]["metrics"]
    if not times:
        return [f"### {name}\n", "not run\n"]
    rows = [f"### {name}\n", "| clip | context | avocet preset | kbit/s | " + " | ".join(metrics) +
            " | avocet fps | x264 fps at equal quality | binds | x264 rate drift (max over its curve) | ratio | band | "
            "bar | ratio, self-reported fps (old) | peak MiB avocet / x264 (same preset) |",
            "|---|---|---|---:|" + "---:|" * len(metrics) + "---:|---:|---|---:|---:|---|---|---:|---:|"]
    last = {(t["encoder"], t["clip"], t["preset"], t["runtime"], t["threads"]): t for t in times}
    for clip in c.TARGETS:
        target = c.TARGETS[clip]
        for runtime, threads in contexts(times):
            xs, drift = [], 0.0
            for preset in c.X264_PRESETS:
                t = last.get(("x264", clip, preset, runtime, threads))
                if t is None:
                    break
                xq, d = q.x264_quality(sweep, clip, preset, target, t)
                xs.append((xq, t))
                drift = d if abs(d) > abs(drift) else drift
            if len(xs) < len(c.X264_PRESETS):
                continue
            # Native cells carry both clocks: the same external wall clock for both encoders (the
            # result) and each encoder's own figure (the old method). wasm cells have one clock.
            clock = "wall_fps" if all("wall_fps" in t for _, t in xs) else "fps"
            runs_key = "wall_fps_runs" if clock == "wall_fps" else "fps_runs"
            curve = [(xq, t[clock]) for xq, t in xs]
            for preset in c.AVOCET_PRESETS:
                a = last.get(("avocet", clip, preset, runtime, threads))
                fl = timing.floor_of(sweep, "avocet", clip, preset)
                if a is None and fl:
                    cells[(clip, preset, label, runtime, threads)] = {
                        "floor": fl["floor_kbps"], "ratio": 0.0, "mark": "", "lo": 0.0, "hi": 0.0, "ok": False,
                        "cores": xs[0][1].get("cores"), "old": "—", "amb": None, "xmb": None}
                    rows.append(f"| {clip} | {runtime} t{threads} | {preset} | {floor_text(fl['floor_kbps'])} | " +
                                " | ".join("—" for _ in metrics) + " | — | — | — | — | loss | — | no | — | — |")
                    continue
                if a is None:
                    continue
                if not a.get("same_stream_as_sweep") or not a.get("same_stream_every_round", True):
                    problems.append(f"{name} {clip} avocet {preset} {runtime} t{threads}: stream differs")
                aq = q.at_target(q.latest_three(sweep, "avocet", clip, preset), target)
                speed, mark, binding = q.hull(aq, curve, metrics)
                afps = a.get(clock, a["fps"])
                ratio = afps / speed
                lo, hi = q.band(afps, a.get(runs_key, []), aq, curve, [t.get(runs_key, []) for _, t in xs], metrics)
                old = "same clock"
                if clock == "wall_fps":
                    old_speed, old_mark, _ = q.hull(aq, [(xq, t["fps"]) for xq, t in xs], metrics)
                    old = f"{old_mark}{a['fps'] / old_speed:.2f}x"
                ok = q.passes(ratio, mark)
                ctx = f"{runtime} t{threads}"
                if isinstance(threads, int) and threads > a.get("cores", threads):
                    ctx += f" (oversubscribed: {a['cores']} vCPU)"
                xmb = next((t.get("peak_mb") for _, t in xs if t["preset"] == preset), None)
                cells[(clip, preset, label, runtime, threads)] = {
                    "afps": afps, "xfps": speed, "ratio": ratio, "mark": mark, "lo": lo, "hi": hi, "ok": ok,
                    "cores": a.get("cores"), "old": old, "amb": a.get("peak_mb"), "xmb": xmb}
                mem = "—" if a.get("peak_mb") is None else f"{a['peak_mb']:.0f} / {xmb:.0f}"
                rows.append(f"| {clip} | {ctx} | {preset} | {rate(sweep, 'avocet', clip, preset)[1]} | " +
                            " | ".join(fmt(m, aq[m]) for m in metrics) +
                            f" | {afps:.1f} | {mark}{speed:.1f} | {binding} | {drift * 100:+.1f} % | "
                            f"{mark}{ratio:.2f}x | {lo:.2f}-{hi:.2f} | {'yes' if ok else 'no'} | {old} | {mem} |")
    return rows + [""]


def x264_table(mode, sweep, times):
    metrics = c.MODES[mode]["metrics"]
    rows = ["#### x264 at the target bitrate (one-thread CLI sweep) and its native one-thread speed\n",
            "| clip | x264 preset | CRF | kbit/s | " + " | ".join(metrics) + " | fps (wall) |",
            "|---|---|---:|---:|" + "---:|" * len(metrics) + "---:|"]
    fps = {(t["clip"], t["preset"]): t.get("wall_fps", t["fps"]) for t in times if t["encoder"] == "x264"}
    for clip in c.TARGETS:
        for preset in c.X264_PRESETS:
            try:
                xq = q.at_target(q.latest_three(sweep, "x264", clip, preset), c.TARGETS[clip])
            except ValueError:
                continue
            crf, kbps = rate(sweep, "x264", clip, preset)
            f = fps.get((clip, preset))
            rows.append(f"| {clip} | {preset} | {crf} | {kbps} | " +
                        " | ".join(fmt(k, xq[k]) for k in metrics) + f" | {'—' if f is None else f'{f:.1f}'} |")
    return rows + [""]


def thread_cap_table(times):
    av = [t for t in times if t["encoder"] == "avocet"]
    if not av:
        return []
    settings = contexts(av)
    rows = ["#### avocet thread scaling, wall-clock fps (decides the automatic thread cap)\n",
            "| clip | preset | " + " | ".join(f"t{s}" for _, s in settings) + " | fastest | auto / fastest |",
            "|---|---|" + "---:|" * len(settings) + "---|---:|"]
    for clip in c.TARGETS:
        for preset in c.AVOCET_PRESETS:
            f = {t["threads"]: t.get("wall_fps", t["fps"]) for t in av if t["clip"] == clip and t["preset"] == preset}
            if not f:
                continue
            top = max(f, key=f.get)
            rows.append(f"| {clip} | {preset} | " + " | ".join(f"{f.get(s, 0):.1f}" for _, s in settings) +
                        f" | t{top} | {f.get('auto', 0) / f[top]:.2f} |")
    return rows + [""]


def rate(sweep, encoder, clip, preset):
    """A cell's CRF and kbit/s as timed: the matched point's, or both bracketing CRFs and the target."""
    pts = timing.timing_points(sweep, encoder, clip, preset)
    if len(pts) == 1:
        return f"{pts[0]['crf']:.3f}", f"{pts[0]['kbps']:.0f}"
    return " / ".join(f"{p['crf']:.3f}" for p in pts), f"{pts[0]['target_kbps']:.0f} b"


def bracket_note(sweep):
    """Every cell timed at a target inside a rate jump (bench/ci/bracket.py), with both points."""
    cells = {}
    for p in sweep:
        if p.get("kind") == "point" and p.get("bracket"):
            cells.setdefault((p["encoder"], p["clip"], p["preset"]), {})[p["bracket"]] = p
    rows = [f"{e} {clip} {preset}: CRF {b['below']['crf']:.4f} at {b['below']['kbps']:.0f} and CRF "
            f"{b['above']['crf']:.4f} at {b['above']['kbps']:.0f} kbit/s around {b['below']['target_kbps']}"
            for (e, clip, preset), b in cells.items()]
    return ["b: no CRF within 2 % of the target bitrate; fps, quality and every timed figure are interpolated "
            "in log rate to the target between the two CRFs whose rates bracket it: " + ("; ".join(rows) or "none")
            + "\n"]
