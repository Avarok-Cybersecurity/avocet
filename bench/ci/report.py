#!/usr/bin/env python3
"""Markdown tables from the CI suites' JSONL (docs/design/22-ci-bench.md).

  bench/ci/report.py <results dir> [--runner R ...]

Reads ci-<suite>-<mode>-<group>-<runner>.jsonl (or .jsonl.gz, as stored in bench/results) in the directory (a downloaded artifact set works as well
as the workflow's own). Prints the baseline table across runners first, then per runner and mode
the hull-1t, hull-wasm and mt tables (bench/ci/tables.py), the driver overhead, wasm-mt, and a
per-clip verdict. The bar: avocet faster than x264 at equal quality in BOTH like-for-like modes,
aq (VMAF, XPSNR-Y) and psnr (PSNR-Y); the default mode is a reference and never counts alone.
Exits 1 if an integrity check failed: an avocet stream that differs from its sweep's, a
reconstruction FFmpeg does not decode to, or a cell whose stream changed between rounds.
"""

import argparse, glob, os, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402
import tables as t  # noqa: E402

SUITES = ("hull-1t", "hull-wasm-node", "hull-wasm-chromium", "mt", "wasm-mt", "driver")
JUDGED = ("aq", "psnr")
BASELINE_COLS = [("mt", "native", 1), ("mt", "native", 4), ("mt", "native", 16), ("mt", "native", "auto"),
                 ("hull-wasm", "node", 1), ("hull-wasm", "chromium", 1)]


def runners_in(results):
    pattern = re.compile(rf"^ci-({'|'.join(SUITES)})-({'|'.join(c.MODES)})-({'|'.join(c.GROUPS)})-(.+)\.jsonl(\.gz)?$")
    return sorted({m.group(4) for f in glob.glob(os.path.join(results, "ci-*.jsonl*"))
                   if (m := pattern.match(os.path.basename(f)))})


def cell_text(cells, mode, key):
    v = cells.get(mode, {}).get(key)
    if v is None:
        return None
    star = "*" if isinstance(key[4], int) and v["cores"] and key[4] > v["cores"] else ""
    return t.ratio_text(v, star)


def won(cells, key):
    return all(cells.get(m, {}).get(key, {}).get("ok") for m in JUDGED)


def baseline_table(by_runner, held):
    clips = [k for k in c.TARGETS if c.held_out(k) == held]
    title = ("Held-out clips (never used for tuning, PGO or any decision; same columns)" if held else
             "Baseline: avocet against x264 at equal quality")
    out = [f"## {title}\n",
           "Hull-matched, same runner, same job, interleaved, median of rounds; both native encoders timed by one "
           "external wall clock with the input in RAM. Each cell: aq ratio (both AQ on, judged on VMAF and "
           "XPSNR-Y) / psnr ratio (x264 --tune psnr, avocet AQ off, judged on PSNR-Y) / default ratio (each "
           "preset's defaults, reference only), each with its uncertainty band [low-high]. WON: faster in both aq "
           "and psnr. Native columns: both encoders at the same thread count (auto: each encoder's own choice, a "
           "reference). wasm is single-threaded, in every mode the wasm package offers (packages without AQ and "
           "tune options run the default mode only); multi-thread wasm is not available. * marks a thread count "
           "above the runner's vCPUs (16 on ubuntu-24.04's 4, 4 and 16 on macos-15's 3).\n",
           "| clip | preset | runner | native t1 | native t4 | native t16 | native auto (ref) | wasm Node | wasm Chromium |",
           "|---|---|---|---|---|---|---|---|---|"]
    for clip in clips:
        for preset in c.AVOCET_PRESETS:
            for runner, cells in by_runner.items():
                row = []
                for suite, runtime, threads in BASELINE_COLS:
                    key = (clip, preset, suite, runtime, threads)
                    parts = [f"{m} {cell_text(cells, m, key)}" for m in ("aq", "psnr", "default")
                             if cell_text(cells, m, key)]
                    row.append(("**WON** " if won(cells, key) else "") + " / ".join(parts) if parts else "—")
                if any(r != "—" for r in row):
                    out.append(f"| {clip} | {preset} | {runner} | " + " | ".join(row) + " |")
    return out + [""]


def runner_report(runner, problems, cells):
    out = [f"## {runner}\n"]
    for mode in c.MODES:
        sweep = c.read("hull-1t", runner, mode, "all")
        if not sweep:
            continue
        cells[mode] = {}
        for p in sweep:
            if p.get("bitexact_ffmpeg") is False:
                problems.append(f"{runner} {mode} sweep {p['clip']} avocet {p['preset']}: reconstruction != decode")
        out.append(f"### mode {mode}: judged on {', '.join(c.MODES[mode]['metrics'])}\n")
        for suite, files, title in (("hull-1t", ["hull-1t"], "one thread, native"),
                                    ("hull-wasm", ["hull-wasm-node", "hull-wasm-chromium"], "one thread, wasm"),
                                    ("mt", ["mt"], "native threads (same setting for both encoders)")):
            lines = [l for f in files for l in c.read(f, runner, mode, "all")]
            times = [x for x in lines if x.get("kind") == "time"]
            if suite == "hull-wasm" and not times:
                continue
            rows = t.suite_table(f"{suite} ({mode}): {title}", suite, mode, sweep, times, problems, cells[mode])
            envs = [f"{f}: {t.env_line(c.read(f, runner, mode, 'all'))}\n" for f in files
                    if c.read(f, runner, mode, "all")]
            out += rows[:1] + envs + rows[1:]
            if suite == "hull-1t":
                out += t.x264_table(mode, sweep, times)
                out += t.bracket_note(sweep) + t.floor_note(sweep)
            if suite == "mt":
                out += t.thread_cap_table(times)
    drv = [l for l in c.read("driver", runner, "default", "all") if l.get("kind") == "overhead"]
    if drv:
        out += ["### Bench driver: time outside the encode loop (whole-clip driver vs streaming)\n",
                "| driver | clip | overhead (median s) | streams identical |", "|---|---|---:|---|"]
        out += [f"| {l['driver']} | {l['clip']} | {l['overhead_s']:.3f} | {l['identical']} |" for l in drv] + [""]
    na = [l for l in c.read("wasm-mt", runner, "default", "all") if l.get("kind") == "unavailable"]
    out += ["### wasm-mt\n", (na[-1]["reason"] if na else "not run") + "\n"]
    out += ["### Verdict per clip (won = faster than x264 at equal quality in both aq and psnr, same preset)\n",
            "| clip | held out | context | won | best preset | aq ratio | psnr ratio |", "|---|---|---|---|---|---:|---:|"]
    keys = sorted({k for m in JUDGED for k in cells.get(m, {})}, key=str)
    for clip in c.TARGETS:
        for ctx in sorted({k[2:] for k in keys if k[0] == clip}, key=str):
            cands = [(clip, p, *ctx) for p in c.AVOCET_PRESETS if all((clip, p, *ctx) in cells.get(m, {})
                                                                         for m in JUDGED)]
            if not cands:
                continue
            best = max(cands, key=lambda k: min(cells[m][k]["ratio"] for m in JUDGED))
            out.append(f"| {clip} | {'yes' if c.held_out(clip) else 'no'} | {ctx[0]} {ctx[1]} t{ctx[2]} | {'yes' if won(cells, best) else 'no'} | {best[1]} | "
                       f"{cell_text(cells, 'aq', best)} | {cell_text(cells, 'psnr', best)} |")
    return out + [""]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("results")
    p.add_argument("--runner", action="append")
    a = p.parse_args()
    os.environ["BENCH_RESULTS"] = a.results
    problems, by_runner, body = [], {}, []
    for runner in a.runner or runners_in(a.results):
        by_runner[runner] = {}
        body += runner_report(runner, problems, by_runner[runner])
    held = baseline_table(by_runner, True)
    print("\n".join(baseline_table(by_runner, False) + held[:1] + held[2:] + body))
    if problems:
        print("### Integrity failures\n\n" + "\n".join(f"- {p}" for p in problems))
        sys.exit(1)


if __name__ == "__main__":
    main()
