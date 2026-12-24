#!/usr/bin/env python3
"""WP9 round 4 negative controls (method of 07 §7.3, as bench/controls/wp9r3-controls.py):
apply one exact-string mutation, run the named test, expect it to fail, restore the file with
a fresh write from `git show HEAD:<path>`, and confirm `git diff --exit-code` on it.

Kinds: "native" runs an avocet-core test; "wasm" runs it for wasm32-wasip1 with simd128
under wasmtime; "harness" runs an avocet-harness test (both decoders, needs
AVOCET_MEDIA_DIR).

  bench/controls/wp9r4-controls.py [id ...]
"""

import os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
C = "crates/avocet-core/src/"
CAV = C + "entropy/cavlc/"
CONTROLS = [
    # Step 1: CAVLC writer.
    ("B1", C + "bitstream/writer.rs", "let top = u64::from(value) >> rest;", "let top = u64::from(value) >> rest >> 1;",
     "native", "cavlc_identity"),
    ("B2", CAV + "writer.rs", "(u32::from(ct.bits) << t1) | signs", "(u32::from(ct.bits) << t1) | (signs >> 1)",
     "native", "cavlc_identity"),
    ("B3", CAV + "levels.rs", "2 * abs - 2 + u32::from(level < 0)", "2 * abs - 2 + u32::from(level > 0)",
     "native", "cavlc_identity"),
    ("B4", CAV + "coeff_token.rs", "COLUMN_OF[(nc.min(16) + 2) as usize]", "COLUMN_OF[(nc.min(16) + 1) as usize]",
     "native", "cavlc_residual"),
    # Step 2: per-macroblock summaries carried in a row ring.
    ("S1", C + "encoder/slice.rs", "b: ctx.avail.b.then(|| coded(col)),", "b: ctx.avail.b.then(|| coded(col ^ 1)),",
     "harness", "conformance_p"),
    ("S2", C + "entropy/summary.rs", "d.is_i16x16() && d.luma_dc.iter().any(|&v| v != 0)",
     "d.luma_dc.iter().any(|&v| v != 0)", "native", "summary"),
    # Step 3: deblocking row cache, nothing when every slice has it off.
    ("D1", C + "deblock/row.rs", "above: (my > 0).then(|| &row[mx]),", "above: (my > 0).then(|| &row[mx ^ 1]),",
     "native", "deblock_picture"),
    ("D2", C + "deblock/row.rs", "if slices.iter().all(|s| s.idc == 1) {", "if slices.iter().any(|s| s.idc == 1) {",
     "native", "deblock_picture"),
    # Step 4: skip work nothing reads.
    ("U1", C + "ratecontrol/controller.rs", "        !matches!(self.mode, Mode::Cqp { .. })\n",
     "        true\n", "native", "unread_costs"),
    ("U2", C + "deblock/row.rs", "        .max(nb_qp(left, addr.wrapping_sub(1)))\n", "", "native", "deblock_picture"),
    ("U3", C + "encoder/frame.rs", "if self.params.keyint != Keyint::Frames(NonZeroU32::MIN) {",
     "if self.params.keyint == Keyint::Frames(NonZeroU32::MIN) {", "harness", "conformance_p"),
    ("U4", C + "encoder/drive.rs", "let reads = self.rc.reads_costs() || self.keyframes.detects_cuts();",
     "let reads = self.rc.reads_costs();", "harness", "rc_structure"),
    # Step 5: wasm quantiser in u32 lanes, fixed-size macroblock row copies.
    ("Q1", C + "kernels/simd128.rs", "i32x4_mul(a, m)", "i32x4_mul(a, f)", "wasm", "simd128"),
    ("Q2", C + "kernels/simd128.rs", "QUANT_U32_LIMIT: u32 = 327_000", "QUANT_U32_LIMIT: u32 = 400_000",
     "wasm", "simd128"),
    ("R1", C + "encoder/job.rs", "pic.cr.row(y / 2 + r)", "pic.cb.row(y / 2 + r)", "native", "mb_rows"),
    ("R2", C + "frame/plane.rs", "let at = (y + r) * self.width + x;", "let at = (y + r / 2 * 2) * self.width + x;",
     "native", "mb_rows"),
    ("R3", C + "encoder/job.rs", "pic.y.row(y + r)[x..x + 16]", "pic.y.row(y + r / 2 * 2)[x..x + 16]",
     "native", "mb_rows"),
]


def run(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, **kw)


def test(kind, name):
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    if kind == "harness":
        cmd = ["cargo", "test", "-q", "--release", "-p", "avocet-harness", "--test", name]
    else:
        cmd = ["cargo", "test", "-q", "--release", "-p", "avocet-core", "--test", name]
    if kind == "wasm":
        env |= {"RUSTFLAGS": "-C target-feature=+simd128", "CARGO_TARGET_WASM32_WASIP1_RUNNER": "wasmtime"}
        cmd = [c for c in cmd if c != "--release"] + ["--target", "wasm32-wasip1", "--target-dir", "target/wasip1"]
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
