#!/usr/bin/env python3
"""B-frames round negative controls (method of 07 §7.3, as bench/controls/wp9r4-controls.py):
apply one exact-string mutation, run the named test, expect it to fail, restore the file with
a fresh write from `git show HEAD:<path>`, and confirm `git diff --exit-code` on it.

Kinds: "core" runs an avocet-core test, "harness" an avocet-harness test (both decoders,
needs AVOCET_MEDIA_DIR), "cli" an avocet-cli test, "wasm" the wasm crate's session test.
An optional sixth field filters the test by name.

  bench/controls/bframes-controls.py [id ...]
"""

import os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
C = "crates/avocet-core/src/"
CONTROLS = [
    # The OpenH264 workaround: a direct macroblock moving per quadrant is never B_Skip.
    ("O1", C + "analysis/bmb.rs", "        skip: uniform(&direct),", "        skip: true,", "harness",
     "conformance_b", "b_matrix_sample"),
    # Prediction and syntax of B macroblocks.
    ("P1", C + "inter/direct.rs", "if x >= 0 && y >= 0 { x.min(y) } else { x.max(y) }",
     "if x >= 0 && y >= 0 { x.max(y) } else { x.min(y) }", "core", "bframes"),
    ("P2", C + "inter/direct.rs", "col.ref_idx == 0 && (-1..=1).contains(&col.mv.x)",
     "col.ref_idx == 0 && (-2..=2).contains(&col.mv.x)", "core", "bframes"),
    ("P3", C + "frame/dpb.rs", "            l1.swap(0, 1);\n", "", "core", "bframes"),
    ("P4", C + "entropy/cabac/writer.rs", "!matches!(n.kind, NbKind::Skip | NbKind::Direct)",
     "!matches!(n.kind, NbKind::Skip)", "harness", "conformance_b", "b_matrix_sample"),
    ("P5", C + "deblock/strength.rs", "        return pv[0].0 != qv[0].0 || far(pv[0].1, qv[0].1);",
     "        return far(pv[0].1, qv[0].1);", "core", "bframes"),
    # Signalling and order.
    ("S1", C + "syntax/sps.rs", "    span.ilog2().max(5) + 1", "    span.ilog2().max(4) + 1", "core", "bframes"),
    ("S2", C + "syntax/sps.rs", ".reordering(u32::from(params.bframes > 0))", ".reordering(0)", "harness",
     "conformance_b", "b_structure"),
    ("S3", C + "syntax/sei.rs", "        0 => String::new(),", "        0 => String::from(\" bframes=0\"),", "cli",
     "cli", "bframes"),
    ("S4", "crates/avocet/src/times.rs", "            (true, 0) => pts - 1,", "            (true, 0) => pts,",
     "harness", "conformance_b", "api_"),
    ("S5", "crates/avocet-cli/src/sink.rs", "while let Some(r) = self.reorder.waiting.remove(&self.reorder.next) {",
     "while let Some(r) = self.reorder.waiting.pop_first().map(|e| e.1) {", "cli", "cli", "bframes"),
    # Parameters and rate control.
    ("R1", C + "ratecontrol/controller.rs", "            FrameType::B => -self.pb_offset,",
     "            FrameType::B => self.pb_offset,", "core", "rc", "pbratio"),
    ("R2", C + "params/resolve.rs", "            tunes::TuneB::None => 0,", "            tunes::TuneB::None => p.bframes,",
     "core", "settings_bframes"),
    ("R3", C + "params/params.rs", "self.keyint != Keyint::Frames(NonZeroU32::MIN) && !self.lossless()",
     "self.keyint != Keyint::Frames(NonZeroU32::MIN)", "core", "settings_bframes"),
    ("R4", C + "params/profile.rs", "Entropy::Cavlc if params.bframes == 0 =>", "Entropy::Cavlc =>", "core",
     "settings_bframes"),
]

PKG = {"core": "avocet-core", "harness": "avocet-harness", "cli": "avocet-cli", "wasm": "avocet-wasm"}


def run(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, **kw)


def test(kind, name, only):
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    cmd = ["cargo", "test", "-q", "--release", "-p", PKG[kind], "--test", name]
    return run([*cmd, "--", *([only] if only else []), "--test-threads", "4"], env=env)


def main():
    want = set(sys.argv[1:])
    for cid, path, old, new, kind, name, *only in CONTROLS:
        if want and cid not in want:
            continue
        full = os.path.join(ROOT, path)
        text = open(full).read()
        if text.count(old) != 1:
            print(f"{cid} NOT APPLIED: the mutation's text occurs {text.count(old)} times in {path}")
            continue
        open(full, "w").write(text.replace(old, new))
        r = test(kind, name, only[0] if only else None)
        open(full, "w").write(run(["git", "show", f"HEAD:{path}"]).stdout)
        clean = run(["git", "diff", "--exit-code", "--", path]).returncode == 0
        out = r.stdout + r.stderr
        # A control counts only when a test fails, not when the mutation does not compile.
        failed = "test result: FAILED" in out and "error[E" not in out
        verdict = ("FAILED (control works)" if failed else
                   "BUILD ERROR (not a control)" if r.returncode != 0 else "PASSED (control does not discriminate)")
        print(f"{cid} {path} {kind}:{name}: {verdict}; restored clean={clean}", flush=True)


if __name__ == "__main__":
    main()
