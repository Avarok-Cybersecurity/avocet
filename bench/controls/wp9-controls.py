#!/usr/bin/env python3
"""WP9 negative controls (method of 07 §7.3): apply one exact-string mutation, run the named
test, expect it to fail, restore the file with a fresh write from `git show HEAD:<path>`,
and confirm `git diff --exit-code` on it. Prints one line per control.

  bench/controls/wp9-controls.py [id ...]
"""

import os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORE = "crates/avocet-core/src/"
CONTROLS = [
    ("P1", CORE + "intra/pred4x4.rs", "VERTICAL_LEFT if y % 2 == 0 => Tap::Avg2(top(x + (y >> 1))),",
     "VERTICAL_LEFT if y % 2 == 0 => Tap::Avg2(top(x + (y >> 1) + 1)),", "intra"),
    ("P2", CORE + "intra/pred4x4.rs", "l[LINE - 1] = e.top[7];", "l[LINE - 1] = e.top[6];", "intra"),
    ("S1", CORE + "kernels/satd.rs", "butterfly(&butterfly(&d, 1), 2)", "butterfly(&butterfly(&d, 1), 1)", "satd"),
    ("S2", CORE + "kernels/satd.rs", "sum[k] = s01.unsigned_abs().max(s23.unsigned_abs())",
     "sum[k] = s01.unsigned_abs().min(s23.unsigned_abs())", "satd"),
    ("S3", CORE + "kernels/satd.rs", "sum[g] += s01.unsigned_abs().max(s23.unsigned_abs())",
     "sum[g] += s01.unsigned_abs().min(s23.unsigned_abs())", "satd"),
    ("S4", CORE + "kernels/satd.rs", "row[8..].copy_from_slice(&p[low..low + 8]);",
     "row[8..].copy_from_slice(&p[top..top + 8]);", "satd"),
    ("A1", CORE + "kernels/sad.rs", "row += u16::from(ra[k].abs_diff(rb[k]));",
     "row += u16::from(ra[k].abs_diff(rb[k])) & 0xfe;", "sad"),
    ("R1", CORE + "params/presets.rs", "RcKnobs { aq: Aq::Off, ..RC }", "RC", "presets"),
    ("R2", CORE + "params/presets.rs", "            Deblock::Off\n", "            DEBLOCK_0_0\n", "presets"),
    ("R4", CORE + "params/presets.rs", "(2, Cross)", "(2, Square)", "presets"),
    ("F1", CORE + "inter/refine.rs", "const CROSS: [(i16, i16); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];",
     "const CROSS: [(i16, i16); 4] = [(0, -1), (-1, 0), (1, 0), (1, 1)];", "refine"),
    ("F2", CORE + "inter/refine.rs", "SubpelRing::Cross => &CROSS,", "SubpelRing::Cross => &SQUARE,", "refine"),
    ("R3", CORE + "params/resolve.rs", "(Some(Deblock::On { .. }), Deblock::Off) | (None, _) => p.deblock,",
     "(None, _) => p.deblock,", "settings_layers"),
    ("Q1", CORE + "transform/quant.rs", "u64::from(mf[pos]) + f) >> qbits", "u64::from(mf[pos]) + f + 1) >> qbits",
     "quant"),
    ("D1", CORE + "deblock/filter.rs", "let s_p1 = if sp { (p2 + p1 + p0 + q0 + 2) >> 2 }",
     "let s_p1 = if sp { (p2 + p1 + p0 + q0 + 1) >> 2 }", "deblock"),
    ("D2", CORE + "deblock/filter.rs", "let tc = tc0[k] + if chroma { 1 } else { ap + aq };",
     "let tc = tc0[k] + if chroma { 1 } else { ap };", "deblock"),
    ("D3", CORE + "deblock/strength.rs", "d.luma_total_coeff(block_at(i % 4, i / 4))",
     "d.luma_total_coeff(block_at(i / 4, i % 4))", "deblock"),
    ("I1", CORE + "inter/interp.rs", "(u16::from(ra[k]) + u16::from(rb[k]) + 1) >> 1",
     "(u16::from(ra[k]) + u16::from(rb[k])) >> 1", "interp"),
    ("C1", CORE + "inter/chroma_mc.rs", "((v + 32) >> 6) as u8", "((v + 31) >> 6) as u8", "interp"),
]


def run(cmd):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)


def main():
    want = set(sys.argv[1:])
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    for cid, path, old, new, test in CONTROLS:
        if want and cid not in want:
            continue
        full = os.path.join(ROOT, path)
        text = open(full).read()
        if text.count(old) != 1:
            print(f"{cid} NOT APPLIED: the mutation's text occurs {text.count(old)} times in {path}")
            continue
        open(full, "w").write(text.replace(old, new))
        r = subprocess.run(["cargo", "test", "-q", "-p", "avocet-core", "--test", test, "--", "--test-threads", "4"],
                           cwd=ROOT, capture_output=True, text=True, env=env)
        original = run(["git", "show", f"HEAD:{path}"]).stdout
        open(full, "w").write(original)
        clean = run(["git", "diff", "--exit-code", "--", path]).returncode == 0
        failed = r.returncode != 0
        print(f"{cid} {path} test={test}: {'FAILED (control works)' if failed else 'PASSED (control does not discriminate)'}; restored clean={clean}")


if __name__ == "__main__":
    main()
