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
import common as c  # noqa: E402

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
            ref = {cell: c.matched(sweep, cell[0], clip, cell[1]) for cell in cells}
            fps = {cell: [] for cell in cells}
            loads = {cell: [] for cell in cells}
            first = {}
            for _ in range(c.rounds(a)):
                for cell in cells:
                    loads[cell].append(c.load1())
                    r = run_cell(a.runtime, cell[0], path, cell[1], ref[cell]["crf"], out)
                    fps[cell] += [c.FRAMES / s for s in r["wall_s_runs"]]
                    digest = c.sha256(out)
                    if cell not in first:
                        first[cell] = {"runtime_name": r["runtime"], "bytes": r["bytes"], "sha256": digest,
                                       "kbps": c.kbps_of(r["bytes"], c.FRAMES, clip_fps)}
                        if cell[0] == "x264" and digest != ref[cell]["sha256"]:
                            first[cell]["quality"] = c.score(out, path, tmp)
                    first[cell]["same_every_round"] = first[cell].get("same_every_round", True) and \
                        digest == first[cell]["sha256"]
            for (encoder, preset), runs in fps.items():
                f = first[(encoder, preset)]
                line = c.emit(SUITE.format(runtime=a.runtime), {
                    "kind": "time", "cell": f"{encoder}-{a.runtime}", "encoder": encoder, "runtime": a.runtime,
                    "runtime_name": f["runtime_name"], "threads": 1, "clip": clip, "frames": c.FRAMES,
                    "preset": preset, "crf": ref[(encoder, preset)]["crf"], "fps_runs": [round(x, 3) for x in runs],
                    "fps": statistics.median(runs), "bytes": f["bytes"], "sha256": f["sha256"], "kbps": f["kbps"],
                    "same_stream_as_sweep": f["sha256"] == ref[(encoder, preset)]["sha256"],
                    "same_stream_every_round": f["same_every_round"], **({"quality": f["quality"]} if
                                                                          "quality" in f else {}),
                    "load1": loads[(encoder, preset)], "load1_after": c.load1()})
                print(f"{encoder:6} {a.runtime:8} {clip[:12]:12} {preset:9} {line['fps']:8.2f} fps  same as CLI "
                      f"{line['same_stream_as_sweep']}", flush=True)


if __name__ == "__main__":
    main()
