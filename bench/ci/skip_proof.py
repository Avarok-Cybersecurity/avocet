#!/usr/bin/env python3
"""How many of avocet's skip macroblocks the zero-quantisation bound proves (a one-off measurement).

  bench/ci/skip_proof.py run --clips a,b --out <jsonl>     this job's BENCH_MODE, one thread
  bench/ci/skip_proof.py report <dir>

run: per clip and preset (ultrafast, superfast), the CRF within 2 % of the clip's target bitrate
(the hull's search), then one encode at it whose driver prints the counters of crates/avocet-core
src/exp.rs: P and B macroblocks, skips, and skips whose every 4x4 luma block (and chroma AC
block and 2x2 chroma DC) is proven to quantise to zero for the skip prediction.
"""

import argparse, glob, json, os, re, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

PRESETS = ["ultrafast", "superfast"]


def run(a):
    with tempfile.TemporaryDirectory() as tmp, open(a.out, "a") as out:
        s = os.path.join(tmp, "s.264")
        for clip in a.clips.split(","):
            path = c.clip_path(clip)
            _, _, fps = c.y4m_info(path)
            for preset in PRESETS:
                crf, tried = c.search("avocet", path, preset, c.TARGETS[clip], s, fps)
                if crf is None:
                    sys.exit(f"{clip} {preset}: no CRF within 2 % of the target; tried {tried}")
                p = subprocess.run([c.DRIVER, path, str(c.FRAMES), preset, f"crf{crf:.3f}", s,
                                    *c.MODES[c.mode()]["avocet"]], capture_output=True, text=True, check=True)
                m = re.search(r"skipproof (\d+) (\d+) (\d+) (\d+) bound4_qp28 (\d+) chroma_dc_qp28 (\d+)", p.stderr)
                mbs, skips, luma, both, b28, dc28 = (int(x) for x in m.groups())
                line = {"clip": clip, "preset": preset, "mode": c.mode(), "crf": crf,
                        "kbps": c.kbps_of(os.path.getsize(s), c.FRAMES, fps), "pb_mbs": mbs, "skips": skips,
                        "proven_luma": luma, "proven_both": both, "bound4_qp28": b28, "chroma_dc_bound_qp28": dc28}
                out.write(json.dumps(line) + "\n")
                print(json.dumps(line), flush=True)


PREDICTED = {"fourpeople_720p60_300f": "< 25 %", "sintel_trailer_1080p24_f480_300f": "> 60 %",
             "pedestrian_area_1080p25_300f": "< 15 %"}


def report(a):
    rows = []
    for p in glob.glob(os.path.join(a.dir, "**", "*.jsonl"), recursive=True):
        with open(p) as f:
            rows += [json.loads(x) for x in f]
    if not rows:
        sys.exit("no results")
    print("## Skip macroblocks proven zero by the quantisation bound (avocet, one thread)\n")
    print(f"Bound at QP 28: a 4x4 luma block is proven zero when its absolute residuals sum to at most "
          f"{rows[0]['bound4_qp28']}; chroma DC when the 8x8 sum is at most {rows[0]['chroma_dc_bound_qp28']}. "
          "Each macroblock at its own QP. CRF: the one within 2 % of the clip's target bitrate.\n")
    print("| clip | preset | mode | CRF | skip, % of P/B MBs | proven luma, % of skips | proven luma + chroma, "
          "% of skips | predicted proven |")
    print("|---|---|---|---:|---:|---:|---:|---|")
    order = {k: i for i, k in enumerate(c.CLIPS)}
    for r in sorted(rows, key=lambda r: (order[r["clip"]], r["preset"], r["mode"])):
        pct = lambda n, d: f"{100 * n / d:.1f} %" if d else "—"
        print(f"| {r['clip']} | {r['preset']} | {r['mode']} | {r['crf']:.2f} | {pct(r['skips'], r['pb_mbs'])} | "
              f"{pct(r['proven_luma'], r['skips'])} | {pct(r['proven_both'], r['skips'])} | "
              f"{PREDICTED.get(r['clip'], '—')} |")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--clips", required=True)
    r.add_argument("--out", required=True)
    s = sub.add_parser("report")
    s.add_argument("dir")
    a = p.parse_args()
    (run if a.cmd == "run" else report)(a)


if __name__ == "__main__":
    main()
