#!/usr/bin/env python3
"""Suite hull-wasm: the hull-1t sweep's matched cells in Node or Chromium, single-threaded:
avocet's wasm package (simd128) against ffmpeg.wasm's libx264 (@ffmpeg/core, one thread).

  bench/ci/wasm.py <node|chromium> --rounds 5 --clips a,b   (lines: ci-hull-wasm-<runtime>-<runner>.jsonl)

Per clip, `rounds` rounds visit the seven cells in turn, avocet and x264 alternating. A cell is
one process or page (bench/wasm/cell.mjs): one discarded warm-up encode, then one timed encode;
the figure is the median over the rounds. Needs the hull-1t sweep of this runner in the results
directory, FFMPEG_CORE_DIR (@ffmpeg/core's dist/umd) and, for Chromium, Playwright's browser.

Streams: avocet-wasm's must equal the native sweep's byte for byte. ffmpeg.wasm's libx264 is
not the runner's x264 CLI, so where its stream differs from the CLI's, it is scored itself
(one libvmaf pass) and the report moves that point to the target bitrate along the CLI sweep's
local slope (bench/ci/quality.py).
"""

import argparse, json, os, statistics, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bracket  # noqa: E402
import common as c  # noqa: E402
import timing  # noqa: E402

SUITE = "hull-wasm-{runtime}"  # one file per runtime: the runtimes run in separate jobs
CELL = c.CELL


def run_cell(runtime, encoder, path, preset, crf, out):
    m = c.MODES[c.mode()]
    args = (["--", preset, f"crf{crf:.3f}", "250", *m["wasm_avocet"]] if encoder == "avocet" else
            ["--", "-i", "@IN", "-c:v", "libx264", "-preset", preset, *m["wasm_x264"], "-crf", f"{crf:.3f}",
             "-threads", "1", "-f", "h264", "@OUT"])
    out_json = subprocess.run(["node", CELL, runtime, encoder, path, str(c.FRAMES), "1", *args, "--out", out],
                              check=True, capture_output=True, text=True).stdout
    return json.loads(out_json)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("runtime", choices=["node", "chromium"])
    a = c.args_with_clips(p).parse_args()
    c.need("FFMPEG_CORE_DIR")
    if c.mode() not in c.wasm_modes():
        sys.exit(f"this tree's wasm harness cannot run the {c.mode()} mode: it has no AQ or tune option")
    sweep = c.read("hull-1t")
    with tempfile.TemporaryDirectory() as tmp:
        out = os.path.join(tmp, "w.264")
        for clip in c.selected(a, wasm=True):
            path = c.clip_path(clip)
            _, _, clip_fps = c.y4m_info(path)
            cells = c.interleaved_cells()
            target = c.TARGETS[clip]
            ref = {cell: c.timing_points(sweep, cell[0], clip, cell[1]) for cell in cells}
            fps = {cell: [] for cell in cells}
            loads = {cell: [] for cell in cells}
            first, weights = {}, {}
            for _ in range(c.rounds(a)):
                for cell in cells:
                    loads[cell].append(c.load1())
                    done, runs = [], []
                    for i, p in enumerate(ref[cell]):
                        file = f"{out}.{i}"
                        r = run_cell(a.runtime, cell[0], path, cell[1], p["crf"], file)
                        runs.append([c.FRAMES / s for s in r["wall_s_runs"]])
                        done.append(((), c.sha256(file), r["bytes"], file))
                    rates = [c.kbps_of(d[2], c.FRAMES, clip_fps) for d in done]
                    for figures in zip(*runs):
                        (f,), weights[cell] = bracket.at_target([(x,) for x in figures], rates, target)
                        fps[cell].append(f)
                    if cell not in first:
                        first[cell] = timing.record(cell[0], done, ref[cell], clip_fps, target, path, tmp)
                        first[cell]["runtime_name"] = r["runtime"]
                    first[cell]["same_every_round"] &= timing.same(first[cell], done)
            for (encoder, preset), runs in fps.items():
                f = first[(encoder, preset)]
                pts = ref[(encoder, preset)]
                line = c.emit(SUITE.format(runtime=a.runtime), {
                    "kind": "time", "cell": f"{encoder}-{a.runtime}", "encoder": encoder, "runtime": a.runtime,
                    "runtime_name": f["runtime_name"], "threads": 1, "clip": clip, "frames": c.FRAMES,
                    "preset": preset, "crf": pts[0]["crf"], "fps_runs": [round(x, 3) for x in runs],
                    "fps": statistics.median(runs), "bytes": f["bytes"], "sha256": f["sha256"], "kbps": f["kbps"],
                    **bracket.fields(pts, weights[(encoder, preset)]),
                    **({"stream_kbps": f["stream_kbps"]} if "stream_kbps" in f else {}),
                    "same_stream_as_sweep": f["same_as_sweep"],
                    "same_stream_every_round": f["same_every_round"], **({"quality": f["quality"]} if
                                                                          "quality" in f else {}),
                    "load1": loads[(encoder, preset)], "load1_after": c.load1()})
                print(f"{encoder:6} {a.runtime:8} {clip[:12]:12} {preset:9} {line['fps']:8.2f} fps  same as CLI "
                      f"{line['same_stream_as_sweep']}", flush=True)


if __name__ == "__main__":
    main()
