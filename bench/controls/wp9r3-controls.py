#!/usr/bin/env python3
"""WP9 round 3 negative controls (method of 07 §7.3, as bench/controls/wp9-controls.py): apply
one exact-string mutation, run the named test, expect it to fail, restore the file with a
fresh write from `git show HEAD:<path>`, and confirm `git diff --exit-code` on it.

"wasm" controls run the test for wasm32-wasip1 with simd128 under wasmtime (the simd128
kernels exist only there); "native" ones as usual. G1 rebuilds the npm package and expects
the kernels-are-vector gate to fail.

  bench/controls/wp9r3-controls.py [id ...]
"""

import os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORE = "crates/avocet-core/src/"
K = CORE + "kernels/simd128.rs"
CONTROLS = [
    ("W1", K, "v128_or(u8x16_sub_sat(a, b), u8x16_sub_sat(b, a))", "u8x16_sub_sat(a, b)", "wasm", "simd128"),
    ("W2", K, "i32x4_dot_i16x8(v, ALT)", "i32x4_dot_i16x8(v, ONES)", "wasm", "simd128"),
    ("W3", K, "i16x8_add(s02, s_sw), i16x8_sub(s02, s_sw)", "i16x8_add(s02, s_sw), i16x8_add(s02, s_sw)",
     "wasm", "simd128"),
    ("W4", K, "absdiff(load16(a, r * sa), load16(b, r * sb))", "absdiff(load16(a, r * sa), load16(b, r * sa))",
     "wasm", "simd128"),
    ("W5", K, "i16x8_shuffle::<1, 0, 3, 2, 5, 4, 7, 6>(a, a)", "i16x8_shuffle::<2, 3, 0, 1, 6, 7, 4, 5>(a, a)",
     "wasm", "simd128"),
    ("W6", K, "let r: &[u8; 8] = p[at..at + 8]", "let r: &[u8; 8] = p[at + 1..at + 9]", "wasm", "simd128"),
    ("N1", CORE + "inter/search.rs", "back = Some((centre.x - best.0.x, centre.y - best.0.y));",
     "back = Some((best.0.x - centre.x, best.0.y - centre.y));", "native", "descent"),
    ("L1", CORE + "params/presets.rs", "lossless_intra4x4: !matches!(preset, Preset::Ultrafast),",
     "lossless_intra4x4: true,", "native", "presets"),
    ("L2", CORE + "params/resolve.rs",
     "    p.lossless_intra4x4 = s.partitions.map_or(p.lossless_intra4x4, |parts| parts.i4x4);\n", "",
     "native", "settings_inter"),
    ("G1", CORE + "kernels/sad.rs", "if W == 16 && h <= 16 {", "if W == 32 && h <= 16 {", "gate", None),
]


def run(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, **kw)


def test(kind, name):
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    if kind == "gate":
        return run(["node", "crates/avocet-wasm/scripts/build.mjs"], env=env)
    cmd = ["cargo", "test", "-q", "-p", "avocet-core", "--test", name]
    if kind == "wasm":
        env |= {"RUSTFLAGS": "-C target-feature=+simd128", "CARGO_TARGET_WASM32_WASIP1_RUNNER": "wasmtime"}
        cmd += ["--target", "wasm32-wasip1", "--target-dir", "target/wasip1"]
    return run([*cmd, "--", "--test-threads", "4"], env=env)


def main():
    want = set(sys.argv[1:])
    for cid, path, old, new, kind, name in CONTROLS:
        if want and cid not in want:
            continue
        full = os.path.join(ROOT, path)
        text = open(full).read()
        if text.count(old) != 1:
            print(f"{cid} NOT APPLIED: the mutation's text occurs {text.count(old)} times in {path}")
            continue
        open(full, "w").write(text.replace(old, new))
        r = test(kind, name)
        open(full, "w").write(run(["git", "show", f"HEAD:{path}"]).stdout)
        clean = run(["git", "diff", "--exit-code", "--", path]).returncode == 0
        verdict = "FAILED (control works)" if r.returncode != 0 else "PASSED (control does not discriminate)"
        print(f"{cid} {path} {kind}:{name}: {verdict}; restored clean={clean}", flush=True)


if __name__ == "__main__":
    main()
