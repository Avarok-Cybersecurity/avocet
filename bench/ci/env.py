#!/usr/bin/env python3
"""Records the runner and tool versions that every CI benchmark line carries.

  bench/ci/env.py record <out.json>       (FFMPEG_SOURCE, FFMPEG_CORE_DIR and BENCH_BUILD
                                           describe what the workflow installed and built)
  bench/ci/env.py unavailable <suite> <reason>   (one line saying a suite cannot run here)
"""

import json, os, platform, subprocess, sys, tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

CHROMIUM = ("const { chromium } = require('@playwright/test');"
            "chromium.launch().then(async (b) => { console.log(b.version()); await b.close(); });")


def out(cmd, cwd=None):
    try:
        return subprocess.run(cmd, check=True, capture_output=True, text=True, cwd=cwd).stdout.strip()
    except (OSError, subprocess.CalledProcessError) as e:
        return f"unavailable ({e.__class__.__name__})"


def cpu():
    if sys.platform == "darwin":
        return out(["sysctl", "-n", "machdep.cpu.brand_string"])
    with open("/proc/cpuinfo") as f:
        return next(l.split(":", 1)[1].strip() for l in f if l.startswith("model name"))


def isa():
    if platform.machine() in ("arm64", "aarch64"):
        return "neon (aarch64 baseline)"
    with open("/proc/cpuinfo") as f:
        flags = next(l for l in f if l.startswith("flags")).split()
    return ",".join(x for x in ("sse4_1", "avx2", "avx512f") if x in flags)


def ffmpeg_wasm():
    core = os.environ.get("FFMPEG_CORE_DIR")
    if not core:
        return "not installed"
    with open(os.path.join(core, "..", "..", "package.json")) as f:
        return "@ffmpeg/core " + json.load(f)["version"]


def avocet_profile():
    """The driver's release profile as built (cargo's defaults named where the profile is silent)."""
    with open(os.path.join(c.ROOT, "bench/drivers/avocet/Cargo.toml"), "rb") as f:
        prof = tomllib.load(f)["profile"]["release"]
    return {"opt-level": prof.get("opt-level", "3 (cargo release default)"), "lto": prof.get("lto"),
            "codegen-units": prof.get("codegen-units"), "panic": prof.get("panic")}


def target_features():
    cfg = out(["rustc", "--print", "cfg"])
    return ",".join(l.split('"')[1] for l in cfg.splitlines() if l.startswith("target_feature="))


def record(path):
    wasm_pkg = os.path.join(c.ROOT, "crates/avocet-wasm")
    with open(os.path.join(wasm_pkg, "package.json")) as f:
        playwright = json.load(f)["devDependencies"]["@playwright/test"]
    ffmpeg_cfg = out(["ffmpeg", "-hide_banner", "-buildconf"])
    env = {
        "cpu": cpu(), "cores": os.cpu_count(), "isa": isa(), "os": platform.platform(),
        "runner_image": f"{os.environ.get('ImageOS', '?')} {os.environ.get('ImageVersion', '?')}",
        "rustc": out(["rustc", "--version"]),
        "avocet_build": c.need("BENCH_BUILD"),
        "avocet_profile": avocet_profile(),
        "avocet_target_features": target_features(),
        "input": c.need("BENCH_INPUT"),
        "timing": "both encoders: one external wall clock per process (start to exit), input in RAM; "
                  "also each encoder's own figure (x264 self-reported, avocet encode loop)",
        "avocet_git": out(["git", "-C", c.ROOT, "rev-parse", "HEAD"]),
        "x264": out(["x264", "--version"]).splitlines()[0],
        "x264_build": " ".join(out(["x264", "--version"]).splitlines()[1:]),
        "ffmpeg": out(["ffmpeg", "-hide_banner", "-version"]).splitlines()[0],
        "ffmpeg_source": c.need("FFMPEG_SOURCE"),
        "ffmpeg_has_libvmaf": "--enable-libvmaf" in ffmpeg_cfg,
        "ffmpeg_configure": " ".join(l.strip() for l in ffmpeg_cfg.splitlines() if l.strip().startswith("--")),
        "x264_mode_options": {m: v["x264"] for m, v in c.MODES.items()},
        "avocet_mode_options": {m: v["avocet"] for m, v in c.MODES.items()},
        "node": out(["node", "--version"]),
        "playwright": playwright,
        "chromium": out(["node", "-e", CHROMIUM], cwd=wasm_pkg),
        "ffmpeg_wasm": ffmpeg_wasm(),
        "run": f"{os.environ.get('GITHUB_SERVER_URL', '')}/{os.environ.get('GITHUB_REPOSITORY', '')}"
               f"/actions/runs/{os.environ.get('GITHUB_RUN_ID', '')}",
    }
    if not env["ffmpeg_has_libvmaf"]:
        sys.exit("ffmpeg has no libvmaf; the quality sweep cannot run")
    with open(path, "w") as f:
        json.dump(env, f, indent=1)
    print(json.dumps(env, indent=1))


def main():
    if sys.argv[1:2] == ["record"] and len(sys.argv) == 3:
        record(sys.argv[2])
    elif sys.argv[1:2] == ["unavailable"] and len(sys.argv) == 4:  # BENCH_MODE names the mode
        c.emit(sys.argv[2], {"kind": "unavailable", "reason": sys.argv[3]})
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
