#!/usr/bin/env python3
"""Markdown tables from the CI suites' JSONL (docs/design/22-ci-bench.md), per runner and suite.

  bench/ci/report.py <results dir> [--runner R ...]

Reads ci-<suite>-<runner>.jsonl in the directory (a downloaded artifact set works as well as
the workflow's own) and prints, per runner: hull-1t, hull-wasm (node and chromium files), mt (with the thread-scaling
table that decides avocet's automatic thread cap), wasm-mt, and a per-clip verdict against the
bar (avocet faster than x264 at equal quality). Exits 1 if an integrity check failed: an avocet
stream that differs from its sweep's, a reconstruction FFmpeg does not decode to, or a cell
whose stream changed between rounds.
"""

import argparse, glob, os, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import quality as q  # noqa: E402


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


def suite_table(name, label, sweep, times, problems, cells):
    if not times:
        return [f"### {name}\n", "not run\n"], {}
    rows = [f"### {name}\n", "| clip | context | avocet preset | kbit/s | PSNR-Y | VMAF | avocet fps | "
            "x264 fps at equal quality | binds | x264 rate drift (max over its curve) | ratio | bar | "
            "ratio, self-reported fps (old) |",
            "|---|---|---|---:|---:|---:|---:|---:|---|---:|---:|---|---:|"]
    best = {}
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
            curve = [(xq, t[clock]) for xq, t in xs]
            old = [(xq, t["fps"]) for xq, t in xs]
            for preset in c.AVOCET_PRESETS:
                a = last.get(("avocet", clip, preset, runtime, threads))
                if a is None:
                    continue
                if not a.get("same_stream_as_sweep") or not a.get("same_stream_every_round", True):
                    problems.append(f"{name} {clip} avocet {preset} {runtime} t{threads}: stream differs")
                aq = q.at_target(q.latest_three(sweep, "avocet", clip, preset), target)
                speed, mark, binding = q.hull(aq, curve)
                ratio = a.get(clock, a["fps"]) / speed
                old_speed, old_mark, _ = q.hull(aq, old)
                old_cell = f"{old_mark}{a['fps'] / old_speed:.2f}x" if clock == "wall_fps" else "same clock"
                ok = q.passes(ratio, mark)
                ctx = f"{runtime} t{threads}"
                if isinstance(threads, int) and threads > a.get("cores", threads):
                    ctx += f" (oversubscribed: {a['cores']} vCPU)"
                key = (clip, f"{label} {ctx}")
                best[key] = max(best.get(key, (0.0, "", False, "")), (ratio, mark, ok, preset),
                                key=lambda b: (b[2], b[0]))
                cells[(clip, preset, label, runtime, threads)] = (a.get(clock, a["fps"]), speed, ratio, mark,
                                                                  a.get("cores"), old_cell)
                kbps = c.matched(sweep, "avocet", clip, preset)["kbps"]
                rows.append(f"| {clip} | {ctx} | {preset} | {kbps:.0f} | {aq['psnr_y']:.2f} | {aq['vmaf']:.2f} | "
                            f"{a.get(clock, a['fps']):.1f} | {mark}{speed:.1f} | {binding} | {drift * 100:+.1f} % | "
                            f"{mark}{ratio:.2f}x | {'yes' if ok else 'no'} | {old_cell} |")
    return rows + [""], best


def x264_table(sweep, times):
    rows = ["#### x264 at the target bitrate (one-thread CLI sweep) and its native one-thread speed\n",
            "| clip | x264 preset | CRF | kbit/s | PSNR-Y | VMAF | fps |", "|---|---|---:|---:|---:|---:|---:|"]
    fps = {(t["clip"], t["preset"]): t["fps"] for t in times if t["encoder"] == "x264"}
    for clip in c.TARGETS:
        for preset in c.X264_PRESETS:
            try:
                xq = q.at_target(q.latest_three(sweep, "x264", clip, preset), c.TARGETS[clip])
            except ValueError:
                continue
            m = c.matched(sweep, "x264", clip, preset)
            f = fps.get((clip, preset))
            rows.append(f"| {clip} | {preset} | {m['crf']:.3f} | {m['kbps']:.0f} | {xq['psnr_y']:.2f} | "
                        f"{xq['vmaf']:.2f} | {'—' if f is None else f'{f:.1f}'} |")
    return rows + [""]


def thread_cap_table(times):
    av = [t for t in times if t["encoder"] == "avocet"]
    if not av:
        return []
    settings = contexts(av)
    rows = ["#### avocet thread scaling (decides the automatic thread cap)\n",
            "| clip | preset | " + " | ".join(f"t{s}" for _, s in settings) + " | fastest | auto / fastest |",
            "|---|---|" + "---:|" * len(settings) + "---|---:|"]
    for clip in c.TARGETS:
        for preset in c.AVOCET_PRESETS:
            f = {t["threads"]: t["fps"] for t in av if t["clip"] == clip and t["preset"] == preset}
            if not f:
                continue
            top = max(f, key=f.get)
            rows.append(f"| {clip} | {preset} | " + " | ".join(f"{f.get(s, 0):.1f}" for _, s in settings) +
                        f" | t{top} | {f.get('auto', 0) / f[top]:.2f} |")
    return rows + [""]


BASELINE_COLS = [("mt", "native", 1), ("mt", "native", 4), ("mt", "native", 8), ("mt", "native", "auto"),
                 ("hull-wasm", "node", 1), ("hull-wasm", "chromium", 1)]


def baseline_table(cells_by_runner):
    """One row per clip, avocet preset and runner: avocet against x264 at equal quality in each column."""
    out = ["## Baseline: avocet against x264 at equal quality (hull-matched, same runner, same job, interleaved)\n",
           "Each cell: hull ratio (avocet fps vs the x264 fps at avocet's quality), both encoders timed by the same "
           "external wall clock with the input in RAM; \"old\" is the ratio from each encoder's own figure (x264's "
           "self-reported fps against avocet's encode-loop fps), kept for comparison with earlier chapters. "
           "Native columns come from the mt "
           "suite (both encoders at the same thread count; auto is each encoder's own choice, a reference); wasm is "
           "single-threaded (multi-thread wasm: not available). A thread count above the runner's vCPUs "
           "oversubscribes it: 8 threads on ubuntu-24.04 (4 vCPU) and 4 or 8 on macos-15 (3 vCPU) are marked *.\n",
           "| clip | preset | runner | native t1 | native t4 | native t8 | native auto (ref) | wasm Node | wasm Chromium |",
           "|---|---|---|---:|---:|---:|---:|---:|---:|"]
    for clip in c.TARGETS:
        for preset in c.AVOCET_PRESETS:
            for runner, cells in cells_by_runner.items():
                row = []
                for suite, runtime, threads in BASELINE_COLS:
                    v = cells.get((clip, preset, suite, runtime, threads))
                    if v is None:
                        row.append("—")
                        continue
                    afps, xfps, ratio, mark, cores, old = v
                    star = "*" if isinstance(threads, int) and cores and threads > cores else ""
                    was = f"; old {old}" if old != "same clock" else ""
                    row.append(f"{mark}{ratio:.2f}x{star} ({afps:.0f} vs {xfps:.0f}{was})")
                if any(r != "—" for r in row):
                    out.append(f"| {clip} | {preset} | {runner} | " + " | ".join(row) + " |")
    return out + [""]


def runner_report(runner, problems, cells):
    sweep = c.read("hull-1t", runner)
    for p in sweep:
        if p.get("bitexact_ffmpeg") is False:
            problems.append(f"{runner} sweep {p['clip']} avocet {p['preset']}: reconstruction != FFmpeg decode")
    out = [f"## {runner}\n"]
    verdict = {}
    for suite, files, title in (("hull-1t", ["hull-1t"], "one thread, native"),
                                ("hull-wasm", ["hull-wasm-node", "hull-wasm-chromium"], "one thread, Node and Chromium"),
                                ("mt", ["mt"], "native threads (same setting for both encoders)")):
        lines = [l for f in files for l in c.read(f, runner)]
        times = [t for t in lines if t.get("kind") == "time"]
        rows, best = suite_table(f"{suite}: {title}", suite, sweep, times, problems, cells)
        envs = [f"{f}: {env_line(c.read(f, runner))}\n" for f in files if c.read(f, runner)]
        out += rows[:1] + envs + rows[1:]
        if suite == "hull-1t":
            out += x264_table(sweep, times)
        if suite == "mt":
            out += thread_cap_table(times)
        verdict.update(best)
    drv = [l for l in c.read("driver", runner) if l.get("kind") == "overhead"]
    if drv:
        out += ["### Bench driver: time outside the encode loop (whole-clip driver vs streaming)\n",
                "| driver | clip | overhead (median s) | streams identical |", "|---|---|---:|---|"]
        out += [f"| {l['driver']} | {l['clip']} | {l['overhead_s']:.3f} | {l['identical']} |" for l in drv] + [""]
    na = [l for l in c.read("wasm-mt", runner) if l.get("kind") == "unavailable"]
    out += ["### wasm-mt\n", (na[-1]["reason"] if na else "not run") + "\n"]
    out += ["### Verdict per clip (best avocet preset; the bar: faster than x264 at equal quality)\n",
            "| clip | context | best ratio | preset | bar |", "|---|---|---:|---|---|"]
    for (clip, ctx), (ratio, mark, ok, preset) in sorted(verdict.items()):
        out.append(f"| {clip} | {ctx} | {mark}{ratio:.2f}x | {preset} | {'yes' if ok else 'no'} |")
    return out + [""]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("results")
    p.add_argument("--runner", action="append")
    a = p.parse_args()
    os.environ["BENCH_RESULTS"] = a.results
    found = sorted({re.sub(r"^ci-(hull-1t|hull-wasm-node|hull-wasm-chromium|mt|wasm-mt|driver)-", "", os.path.basename(f)[:-6])
                    for f in glob.glob(os.path.join(a.results, "ci-*.jsonl"))})
    problems, cells, body = [], {}, []
    for runner in a.runner or found:
        cells[runner] = {}
        body += runner_report(runner, problems, cells[runner])
    print("\n".join(baseline_table(cells) + body))
    if problems:
        print("### Integrity failures\n\n" + "\n".join(f"- {p}" for p in problems))
        sys.exit(1)


if __name__ == "__main__":
    main()
