#!/usr/bin/env python3
"""Negative controls of batch 2 (record 24; method of 07 §7.3, as st2-controls.py): apply one
exact-string mutation, run the named test, expect it to fail, restore the file with a fresh
write from `git show HEAD:<path>`, and confirm `git diff --exit-code` on it.

Kinds: "core" runs an avocet-core test; "x86" the same on x86_64 (natively there, through
the x86_64-apple-darwin target elsewhere: SSE4.1 kernels); "harness" an avocet-harness test
(with the clips of spec 07 when AVOCET_MEDIA_DIR names them); "compat" the x264-api tests;
"wasm" an avocet-wasm test; "node" builds the package and runs one of its Node test files
(the CLI they compare with must be built, as `npm test` does).
A test name may carry a filter after a space.

  bench/controls/batch-st-controls.py [id ...]
"""

import os, platform, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
N = "crates/avocet-simd/src/neon/"
X = "crates/avocet-simd/src/x86/"
D = "crates/avocet-core/src/deblock/"
K = "simd_kernels deblock"
CONTROLS = [
    # NEON kernels against the portable ones.
    ("N1", N + "deblock.rs", "let tc = vsubq_u8(vsubq_u8(t0, ap), aq);", "let tc = vsubq_u8(t0, ap);", "core", K),
    ("N2", N + "deblock.rs", "vrshrn_n_u16::<2>(vaddw_u8(tp, p2)),", "vrshrn_n_u16::<3>(vaddw_u8(tp, p2)),", "core", K),
    ("N3", N + "deblock.rs", "vaddq_u8(l.tc0, vdupq_n_u8(1))", "l.tc0", "core", K),
    ("N4", N + "deblock.rs", "np0 = vbslq_u8(on, avg(p1, p0, q1), np0);", "np0 = vbslq_u8(on, avg(p1, p0, q0), np0);", "core", K),
    ("N5", N + "edges.rs", "        b.put_d(k + 8, vget_high_u8(*row));\n", "", "core", K),
    ("N6", N + "edges.rs", "        r.put4(k, at(32 + 4 * k));", "        r.put4(k, at(4 * k));", "core", K),
    ("N7", N + "deblock.rs", "    if chroma { (k % 8) / 2 } else { k / 4 }", "    if chroma { k / 4 } else { k / 4 }", "core", K),
    ("N8", N + "deblock.rs", "        nq0 = vbslq_u8(on, vbslq_u8(sq, s[5], s[4]), nq0);", "        nq0 = vbslq_u8(on, vbslq_u8(sq, s[5], s[3]), nq0);", "core", K),
    # SSE4.1 kernels against the portable ones.
    ("X1", X + "dbk.rs", "let tc = _mm_sub_epi8(_mm_sub_epi8(t0, ap), aq);", "let tc = _mm_sub_epi8(t0, ap);", "x86", K),
    ("X2", X + "dbk.rs", "round(both(|h| add(tp[h], p2[h])), 2),", "round(both(|h| add(tp[h], p2[h])), 3),", "x86", K),
    ("X3", X + "dbk.rs", "_mm_add_epi8(l.tc0, _mm_set1_epi8(1))", "l.tc0", "x86", K),
    ("X4", X + "dbk.rs", "and(_mm_xor_si128(a, avg), _mm_set1_epi8(1))", "_mm_setzero_si128()", "x86", K),
    ("X5", X + "dbk_io.rs", "            _mm_unpacklo_epi32(b1, b3),\n            _mm_unpackhi_epi32(b1, b3),", "            _mm_unpackhi_epi32(b1, b3),\n            _mm_unpacklo_epi32(b1, b3),", "x86", K),
    ("X6", X + "dbk_io.rs", "[0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15]", "[0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 15, 11]", "x86", K),
    ("X7", X + "dbk_io.rs", "        r.put(k, 8, _mm_srli_si128::<8>(*row));", "        r.put(k, 8, *row);", "x86", K),
    # The batched bS against strength::bs per segment.
    ("B1", D + "batch.rs", "nb.map_or(0, |n| (n.mb.coded >> 3) & 0x1111)", "nb.map_or(0, |n| (n.mb.coded >> 3) & 0x0111)", "core", "deblock_batch"),
    ("B2", D + "batch.rs", "let far = (p.1 - q.1).abs() >= 4 || (p.2 - q.2).abs() >= 4;", "let far = (p.1 - q.1).abs() > 4 || (p.2 - q.2).abs() >= 4;", "core", "deblock_batch"),
    ("B3", D + "batch.rs", "        Some(n) if n.mb.intra => out[0] = [4; 4],\n", "", "core", "deblock_batch"),
    ("B4", D + "batch.rs", "(true, Some(n)) if !n.mb.intra => key(n, n.mb.motion[j]),", "(true, Some(n)) if !n.mb.intra => key(cur, n.mb.motion[j]),", "core", "deblock_batch"),
    # Thresholds::edge: kernel parameters, and the skip only of edges that cannot change (beta 1
    # never occurs in Table 8-16, so a beta <= 1 skip would be no control).
    ("E1", D + "filter.rs", "if bs == [0; 4] || self.alpha == 0", "if bs[0] == 0 || self.alpha == 0", "core", "deblock_edge"),
    ("E2", D + "filter.rs", "TC0[self.index_a][usize::from(b) - 1]", "TC0[self.index_a][usize::from(b) / 2]", "core", "deblock_edge"),
    # The macroblock exit: only when all 32 bS are 0 (the decoders' output is the judge).
    ("E3", D + "row.rs", "    if bs == [[[0; 4]; 4]; 2] {", "    if bs[1] == [[0; 4]; 4] {", "harness", "conformance_p"),
    # Unread pictures: deblocked exactly when asked for. (deblocks() also checks the flag, but
    # only to skip a walk that filters() already makes a no-op, so no stream can show it.)
    ("U1", "crates/avocet-core/src/encoder/job.rs", "let deblock = if self.filtered { self.deblock } else { Deblock::Off };", "let deblock = self.deblock;", "core", "deblock_unread"),
    ("U2", "crates/avocet-core/src/encoder/context.rs", "filtered: task.becomes.is_some() || self.recon == Recon::Every,", "filtered: task.becomes.is_some(),", "harness", "deblock_unread"),
    ("U3", "crates/avocet-core/src/encoder/context.rs", "filtered: task.becomes.is_some() || self.recon == Recon::Every,", "filtered: self.recon == Recon::Every,", "harness", "deblock_unread"),
    ("U4", "crates/avocet/src/encoder.rs", "let reconstruction = s.reconstruction || s.psnr || s.ssim;", "let reconstruction = s.reconstruction;", "harness", "deblock_unread"),
    ("U5", "crates/avocet/src/encoder/reconstruction.rs", "        if !self.reconstruction {\n            return Err(ReconstructionNotRequested);\n        }\n", "", "harness", "deblock_unread"),
    # The wasm package's tunings (24.6).
    ("W1", "crates/avocet-wasm/src/options.rs", "Settings::new(self.preset, self.tuning.tune, self.fps, self.annexb)", "Settings::new(self.preset, TuneSet::NONE, self.fps, self.annexb)", "wasm", "tuning"),
    ("W2", "crates/avocet-wasm/src/options.rs", "        (s.aq_mode, s.aq_strength) = (self.tuning.aq_mode, self.tuning.aq_strength);\n", "        s.aq_strength = self.tuning.aq_strength;\n", "wasm", "tuning"),
    ("W3", "crates/avocet-wasm/src/options.rs", "    match ignored.first() {", "    match None::<&&str> {", "wasm", "tuning"),
    ("W4", "crates/avocet-wasm/js/errors.js", "    tune,\n    aqMode,\n", "    undefined,\n    aqMode,\n", "node", "parity-simd128"),
    ("W5", "crates/avocet-wasm/test/support/cli.mjs", "  if (aqMode !== undefined) args.push(\"--aq-mode\", String(aqMode));\n", "", "node", "parity-simd128"),
    # The psy tunes' AQ (24.5).
    ("T1", "crates/avocet-core/src/params/resolve_rate.rs", "        TuneAq::Off => on = false,\n", "        TuneAq::Off => {}\n", "core", "tune_aq"),
    ("T2", "crates/avocet-core/src/params/resolve_rate.rs", "    on = s.aq_mode.map_or(on, |m| m != 0);\n", "", "core", "tune_aq"),
    ("T3", "crates/avocet-core/src/params/tunes.rs", "        aq: TuneAq::Off,\n", "        aq: TuneAq::Keep,\n", "harness", "cli cli_psy_tunes_set_aq"),
    ("T4", "crates/avocet-core/src/params/tunes.rs", "        aq: TuneAq::On,\n", "        aq: TuneAq::Keep,\n", "harness", "cli cli_psy_tunes_set_aq"),
]


def run(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, **kw)


def test(kind, name):
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    target, filt = (name.split(" ", 1) + [""])[:2]
    extra = []
    if kind == "x86" and platform.machine() not in ("x86_64", "AMD64"):
        extra = ["--target", "x86_64-apple-darwin"]
        env["CARGO_TARGET_DIR"] = os.path.join(ROOT, "target", "x86")
    if kind == "wasm":
        cmd = ["cargo", "test", "-q", "-p", "avocet-wasm", "--test", target, "--"]
    elif kind == "node":
        wasm = os.path.join(ROOT, "crates", "avocet-wasm")
        built = subprocess.run(["npm", "run", "build"], cwd=wasm, capture_output=True, text=True, env=env)
        if built.returncode != 0:
            return built
        return subprocess.run(["node", "--test", f"test/node/{target}.test.mjs"], cwd=wasm, capture_output=True, text=True, env=env)
    elif kind == "compat":
        cmd = ["cargo", "test", "-q", "-p", "x264-api-compat", "--test", "api", "--", filt or target]
    else:
        crate = "avocet-harness" if kind == "harness" else "avocet-core"
        cmd = ["cargo", "test", "-q", *extra, "-p", crate, "--test", target, "--", *([filt] if filt else [])]
    return run(cmd + ["--test-threads", "4"], env=env)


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
