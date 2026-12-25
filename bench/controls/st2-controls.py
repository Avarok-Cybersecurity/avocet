#!/usr/bin/env python3
"""Negative controls of the second single-thread speed round (method of 07 §7.3, as
bench/controls/native-controls.py): apply one exact-string mutation, run the named test,
expect it to fail, restore the file with a fresh write from `git show HEAD:<path>`, and
confirm `git diff --exit-code` on it.

Kinds: "core" runs an avocet-core test; "harness" runs an avocet-harness test (with the
clips of spec 07 when AVOCET_MEDIA_DIR names them). A test name may carry a filter after a
space.

  bench/controls/st2-controls.py [id ...]
"""

import os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
A = "crates/avocet-core/src/analysis/"
C = "crates/avocet-core/src/entropy/cabac/engine.rs"
CONTROLS = [
    # Intra searches stop once they cannot be chosen; the limits must be exact.
    ("I1", A + "luma4.rs", "        if out.cost >= limit {", "        if out.cost + 1 >= limit {", "core", "intra_bound"),
    ("I2", A + "luma8.rs", "        if out.cost >= limit {", "        if out.cost > limit {", "core", "intra_bound"),
    ("I3", A + "decide.rs", "    bound.saturating_add(u32::from(ties)).saturating_sub(mb_bits)", "    bound.saturating_sub(mb_bits)", "core", "intra_bound"),
    # The byte-oriented CABAC engine against the bit-serial 9.3.4 reference.
    ("C1", C, "        if byte > 0xff {\n            self.carry();\n        }\n", "", "core", "cabac_engine"),
    ("C2", C, "            if v >> total != 0 {\n                self.carry();\n            }\n", "", "core", "cabac_engine"),
    ("C3", C, "        ctx.val_mps ^= is_lps & (state == 0);", "        ctx.val_mps ^= is_lps;", "core", "cabac_engine"),
    # The lookahead's search reads the half-resolution plane in place.
    ("L1", "crates/avocet-core/src/ratecontrol/lowres.rs", "k.sad8(src, B, &prev.px[at..], prev.w, B)", "k.sad8(src, B, &prev.px[at..], B, B)", "core", "lowres_search"),
    ("L2", "crates/avocet-core/src/ratecontrol/lowres.rs", "if candidates[..i].contains(&mv) {", "if candidates[..=i].contains(&mv) {", "core", "lowres_search"),
    ("L3", "crates/avocet-core/src/ratecontrol/lowres.rs", "|| Some(mv) == from {", "|| (from.is_some() && Some(mv) != from) {", "core", "lowres_search"),
    # Blocks without a level skip the scan.
    ("Z1", A + "inter_code.rs", "    if *levels == [0; 16] {", "    if levels[0] == 0 {", "core", "inter_nothing"),
    ("Z2", A + "inter_code.rs", ".filter(|b| **b != [0; 16])", ".filter(|b| b[1] != 0)", "core", "inter_nothing chroma_noise"),
    # A skipped macroblock's summary.
    ("S1", "crates/avocet-core/src/entropy/summary.rs", "        chroma_dc_coded: [false; 2],\n    };", "        chroma_dc_coded: [true, false],\n    };", "core", "summary"),
    # Arrays filled in place.
    ("G1", "crates/avocet-core/src/intra/mod.rs", "            *v = f(x as i32, y as i32);", "            *v = f(y as i32, x as i32);", "core", "intra8"),
    ("G2", "crates/avocet-core/src/intra/pred16x16.rs", "    grid(16, |x, y| plane_sample(a, b, c, x - 7, y - 7))", "    grid(16, |x, y| plane_sample(a, b, c, y - 7, x - 7))", "core", "intra16"),
    ("G3", "crates/avocet-core/src/transform/quant.rs", "    for ((o, &w), &mf) in out.iter_mut().zip(w).zip(&MF8[m]) {", "    for ((o, &w), &mf) in out.iter_mut().zip(w).zip(MF8[m].iter().rev()) {", "core", "dct8"),
    ("G4", "crates/avocet-core/src/transform/scale.rs", "            (c * level_scale8(m, pos) + (1 << (5 - e))) >> (6 - e)", "            (c * level_scale8(m, pos)) >> (6 - e)", "core", "scale8"),
    # Explicit weighted prediction.
    ("W1", "crates/avocet-core/src/inter/weight.rs", "    let round = (1 << log_wd) >> 1;", "    let round = 0;", "core", "weighted"),
    ("W2", A + "pmb.rs", "        if p.ref_idx[idx] == 0 {", "        if p.ref_idx[idx] == 1 {", "harness", "conformance_weighted"),
    ("W3", "crates/avocet-core/src/syntax/slice_header.rs", "                    self.weights.write(w, usize::from(num_ref_idx_active));\n", "", "harness", "conformance_weighted"),
    ("W4", A + "weights.rs", "    16 * weighted < 15 * plain", "    true", "core", "weighted unchanged"),
    ("W5", "crates/avocet-core/src/params/resolve.rs", "ProfileCap::Baseline) || s.tune.fastdecode {", "ProfileCap::Baseline) {", "core", "weighted_params"),
    ("W6", "crates/avocet-core/src/params/profile.rs", "        && Profile::for_params(params) != Profile::ConstrainedBaseline\n", "", "core", "weighted_params"),
    ("W7", "crates/avocet-core/src/params/profile.rs", "        && params.keyint != Keyint::Frames(NonZeroU32::MIN)\n", "", "core", "weighted_params"),
    # With frame threads a weighted picture's search copy waits for the whole reference.
    ("F1", "crates/avocet/src/frames/code.rs", "        l0[0].wait_complete();\n", "", "harness", "frame_threads_weighted"),
    ("F2", "crates/avocet/src/frames/code.rs", "&[], &[], weighted.as_ref());", "&[], &[], None);", "harness", "frame_threads_weighted"),
]


def run(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, **kw)


def test(kind, name):
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    target, filt = (name.split(" ", 1) + [""])[:2]
    crate = "avocet-harness" if kind == "harness" else "avocet-core"
    return run(["cargo", "test", "-q", "-p", crate, "--test", target, "--", *([filt] if filt else []),
                "--test-threads", "4"], env=env)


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
        # Seeds a broken build failed on are no regressions of the real one.
        for seeds in run(["git", "ls-files", "-o", "--", "*.proptest-regressions"]).stdout.split():
            os.remove(os.path.join(ROOT, seeds))
        if "error[E" in r.stderr or "could not compile" in r.stderr:
            verdict = "DID NOT COMPILE (no evidence)"
        elif r.returncode != 0:
            verdict = "FAILED (control works)"
        else:
            verdict = "PASSED (control does not discriminate)"
        print(f"{cid} {path} {kind}:{name}: {verdict}; restored clean={clean}", flush=True)


if __name__ == "__main__":
    main()
