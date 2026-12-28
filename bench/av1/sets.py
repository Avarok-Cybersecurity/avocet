"""What the AV1 study encodes: encoders, the variants of each set, and the job list (JSON, for the workflow)."""

import json, sys

CRFS = {"svt": [24, 32, 40, 48, 56], "aom": [24, 32, 40, 48, 56], "rav1e": [70, 100, 130, 160, 190],
        "x264": [18, 22, 26, 30, 34]}
PINNED = {"svt": [32, 48], "aom": [32, 48], "rav1e": [100, 160], "x264": [22, 30]}
CURVE_CLIPS = ["pedestrian_area_1080p25_300f", "sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f",
               "parkrun_720p50_300f", "wikipedia_1080p30", "johnny_720p60", "screen_share_720p30"]
TOOL_CLIPS = ["sintel_trailer_1080p24_f480_300f", "fourpeople_720p60_300f", "wikipedia_1080p30"]
X86, ARM = "ubuntu-24.04", "ubuntu-24.04-arm"


def cell(name, encoder, speed, **options):
    return {"name": name, "encoder": encoder, "speed": speed, "options": options}


CURVE = {k: cell(k, *v) for k, v in {
    **{f"svt-p{p}": ("svt", p) for p in (2, 4, 6, 8, 10, 12)},
    "aom-cpu3": ("aom", 3), "rav1e-s5": ("rav1e", 5), "x264-medium": ("x264", "medium")}.items()}

# One SVT-AV1 tool changed at a time, against the same preset unchanged.
SVT_TOOLS = {
    "no-temporal-filter": {"enable-tf": 0, "enable-kf-tf": 0}, "no-cdef": {"enable-cdef": 0},
    "no-restoration": {"enable-restoration": 0}, "no-deblocking": {"enable-dlf": 0},
    "no-motion-field-mv": {"enable-mfmv": 0}, "pyramid-4-layers": {"hierarchical-levels": 3},
    "pyramid-3-layers": {"hierarchical-levels": 2}, "no-dependency-aq": {"aq-mode": 0},
    "no-screen-tools": {"scm": 0, "enable-intrabc": 0}, "no-intrabc": {"enable-intrabc": 0},
    "max-transform-32": {"max-tx-size": 32}, "low-delay": {"pred-struct": 1}, "quant-matrices": {"enable-qm": 1},
    "variance-boost": {"enable-variance-boost": 1}, "tune-vq": {"tune": 0}, "tune-vmaf": {"tune": 5},
    "fast-decode-2": {"fast-decode": 2}, "ten-bit": {"pix_fmt": "yuv420p10le"}}

# The same for libaom, whose options reach the block-level tools.
AOM_TOOLS = {
    "no-rect-partitions": {"enable-rect-partitions": 0, "enable-ab-partitions": 0, "enable-1to4-partitions": 0},
    "no-ab-1to4-partitions": {"enable-ab-partitions": 0, "enable-1to4-partitions": 0},
    "superblock-64": {"sb-size": 64}, "no-tx64": {"enable-tx64": 0}, "no-rect-tx": {"enable-rect-tx": 0},
    "dct-only": {"use-inter-dct-only": 1, "use-intra-dct-only": 1}, "no-flip-identity-tx": {"enable-flip-idtx": 0},
    "no-obmc": {"enable-obmc": 0}, "no-warp-global": {"enable-warped-motion": 0, "enable-global-motion": 0},
    "no-fancy-compound": {"enable-masked-comp": 0, "enable-interintra-comp": 0, "enable-dist-wtd-comp": 0},
    "three-references": {"max-reference-frames": 3}, "no-motion-field-mv": {"enable-ref-frame-mvs": 0},
    "no-palette-intrabc": {"enable-palette": 0, "enable-intrabc": 0}, "no-cfl": {"enable-cfl-intra": 0},
    "no-smooth-paeth-filter-intra": {"enable-smooth-intra": 0, "enable-paeth-intra": 0, "enable-filter-intra": 0},
    "no-cdef": {"enable-cdef": 0}, "no-restoration": {"enable-restoration": 0},
    "no-trellis": {"disable-trellis-quant": 1}, "no-dependency-aq": {"enable-tpl-model": 0, "deltaq-mode": 0},
    "no-temporal-filter": {"enable-keyframe-filtering": 0, "arnr-strength": 0}, "pyramid-1-level": {"gf-max-pyr-height": 1},
    "no-dual-filter": {"enable-dual-filter": 0}}

# First versions of an encoder of ours, played by libaom with everything else off: V1 the smallest,
# each next one with one more group of tools back on.
_V1_OFF = {"enable-ab-partitions": 0, "enable-1to4-partitions": 0, "enable-obmc": 0, "enable-warped-motion": 0,
           "enable-global-motion": 0, "enable-masked-comp": 0, "enable-interintra-comp": 0, "enable-dist-wtd-comp": 0,
           "enable-ref-frame-mvs": 0, "enable-palette": 0, "enable-intrabc": 0, "enable-filter-intra": 0,
           "enable-restoration": 0, "enable-dual-filter": 0, "enable-flip-idtx": 0, "enable-keyframe-filtering": 0,
           "arnr-strength": 0, "enable-tpl-model": 0, "deltaq-mode": 0, "sb-size": 64, "max-reference-frames": 3,
           "enable-tx64": 0, "enable-rect-tx": 0, "enable-cdef": 0, "disable-trellis-quant": 1, "enable-cfl-intra": 0}
_STEPS = [("v1", []), ("v2-filters-cfl", ["enable-cdef", "enable-cfl-intra"]),
          ("v3-lookahead", ["enable-tpl-model", "deltaq-mode", "enable-keyframe-filtering", "arnr-strength"]),
          ("v4-transforms-trellis", ["enable-tx64", "enable-rect-tx", "enable-flip-idtx", "disable-trellis-quant"]),
          ("v5-screen", ["enable-palette", "enable-intrabc"]),
          ("v6-references", ["max-reference-frames", "enable-ref-frame-mvs", "enable-masked-comp",
                             "enable-interintra-comp", "enable-dist-wtd-comp"])]


def ladder():
    off, out = dict(_V1_OFF), {}
    for name, back in _STEPS:
        for key in back:
            del off[key]
        out[name] = dict(off)
    return out


SETS = {f"curve-{k}": [c] for k, c in CURVE.items()}
SETS["curve-fast"] = [CURVE[k] for k in ("svt-p6", "svt-p8", "svt-p10", "svt-p12", "x264-medium")]
SETS["curve-arm"] = [CURVE[k] for k in ("svt-p4", "svt-p6", "svt-p8", "svt-p10", "svt-p12")]


def grouped(kind, encoder, speed, tools, size):
    names = list(tools)
    for i in range(0, len(names), size):
        SETS[f"{kind}-{i // size + 1}"] = [cell(f"{kind}-base", encoder, speed)] + [
            cell(f"{kind}:{n}", encoder, speed, **tools[n]) for n in names[i:i + size]]


grouped("svttool", "svt", 4, SVT_TOOLS, 3)
grouped("aomtool", "aom", 3, AOM_TOOLS, 2)
grouped("ladder", "aom", 3, ladder(), 2)


def jobs(kind):
    """The matrix: clip, set, part (all: all cores and pinned; mt; 1t) and runner."""
    def job(clip, name, part="all", runner=X86):
        return {"clip": clip, "set": name, "part": part, "runner": runner}

    if kind == "smoke":
        return [job("fourpeople_720p60_300f", s) for s in ("curve-svt-p4", "curve-aom-cpu3", "curve-rav1e-s5", "aomtool-1", "svttool-1")]
    if kind == "curve":
        slow = [f"curve-{k}" for k in ("svt-p2", "aom-cpu3", "rav1e-s5")]
        return [job(c, s, p) for c in CURVE_CLIPS for s in slow for p in ("mt", "1t")] + [
            job(c, s) for c in CURVE_CLIPS for s in ("curve-svt-p4", "curve-fast")] + [
            job(c, "curve-arm", "1t", ARM) for c in CURVE_CLIPS[:3]]
    if kind == "tools":
        return [job(c, s) for c in TOOL_CLIPS for s in SETS if s.startswith(("svttool", "aomtool", "ladder"))]
    raise SystemExit(f"unknown kind {kind}")


if __name__ == "__main__":
    print(json.dumps(jobs(sys.argv[1])))
