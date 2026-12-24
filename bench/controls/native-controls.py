#!/usr/bin/env python3
"""Native SIMD negative controls (method of 07 §7.3, as bench/controls/wp9r4-controls.py):
apply one exact-string mutation, run the named test, expect it to fail, restore the file with
a fresh write from `git show HEAD:<path>`, and confirm `git diff --exit-code` on it.

Kinds: "neon" runs an avocet-core test natively on aarch64; "sse41" runs it for
x86_64-apple-darwin (on Apple silicon through Rosetta, which has SSE4.1 but not AVX2);
"avx2" runs it under Miri for x86_64-unknown-linux-gnu with SSE4.1 and AVX2 enabled (Miri
detects exactly the features the build enables); "simd" runs an avocet-simd test natively.
A test name may carry a filter after a space.

  bench/controls/native-controls.py [id ...]
"""

import os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
N = "crates/avocet-simd/src/neon/"
X = "crates/avocet-simd/src/x86/"
S = "crates/avocet-simd/src/"
K = "simd_kernels"
CONTROLS = [
    ("N1", N + "sad.rs", "        acc[r % 4] = vpadalq_u8(acc[r % 4], d);", "        acc[r % 4] = vpadalq_u8(acc[0], d);", "neon", K),
    ("N2", N + "sad.rs", "        acc[0] = vabal_u8(acc[0], a.d(h - 1), b.d(h - 1));", "", "neon", K),
    ("N3", N + "sad.rs", "acc[k] = vpadalq_u8(acc[k], vabdq_u8(va, b[k].q(r)));", "acc[k] = vpadalq_u8(acc[k], vabdq_u8(va, b[0].q(r)));", "neon", K),
    ("N4", N + "sad.rs", "acc[k] = vabal_u8(acc[k], va, b[k].d(r));", "acc[k] = vabal_u8(acc[k], va, b[k].d(r / 2));", "neon", K),
    ("N5", N + "satd.rs", "vabsq_s16(u)));\n        let m1", "vabsq_s16(t)));\n        let m1", "neon", K),
    ("N6", N + "satd.rs", "vcombine_s16(vget_high_s16(hi), z),", "vcombine_s16(vget_low_s16(hi), z),", "neon", K),
    ("N7", N + "quant.rs", "vminq_u32(vshlq_u32(vaddq_u32(vmull_u16(mag, mf), f), shift), cap)", "vshlq_u32(vaddq_u32(vmull_u16(mag, mf), f), shift)", "neon", K),
    ("N8", N + "mc.rs", "16 => (0..h).for_each(|r| d.put_q(r, vrhaddq_u8(a.q(r), b.q(r)))),", "16 => (0..h).for_each(|r| d.put_q(r, vhaddq_u8(a.q(r), b.q(r)))),", "neon", K),
    ("N9", N + "mc.rs", "        vrshrn_n_u16::<6>(v)", "        vshrn_n_u16::<6>(v)", "neon", K),
    ("N10", N + "idct.rs", "let e2 = vsubq_s32(vshrq_n_s32::<1>(d[1]), d[3]);", "let e2 = vsubq_s32(d[1], d[3]);", "neon", K),
    ("N11", N + "load.rs", "                end <= p.len(),", "                end <= p.len() + 16,", "neon", K + " bounds"),
    ("X1", X + "sse41.rs", "acc = _mm_add_epi64(acc, _mm_sad_epu8(a.x16(r), b.x16(r)));", "acc = _mm_add_epi64(acc, _mm_sad_epu8(a.x16(r), b.x16(0)));", "sse41", K),
    ("X2", X + "sse41.rs", "acc = _mm_add_epi64(acc, _mm_sad_epu8(a.x8(r), b.x8(r)));", "acc = _mm_add_epi64(acc, _mm_sad_epu8(a.x16(r), b.x16(r)));", "sse41", K),
    ("X3", X + "sse41.rs", "acc[k] = _mm_add_epi64(acc[k], _mm_sad_epu8(va, vb));", "acc[k] = _mm_add_epi64(acc[0], _mm_sad_epu8(va, vb));", "sse41", K),
    ("X4", X + "sse41.rs", "let m0 = _mm_max_epu16(_mm_abs_epi16(s), _mm_abs_epi16(u));", "let m0 = _mm_max_epu16(_mm_abs_epi16(s), _mm_abs_epi16(t));", "sse41", K),
    ("X5", X + "sse41.rs", "hsum32(pair(core::array::from_fn(|r| diff8(s.x4(r), p.x4(r)))))", "hsum32(pair(core::array::from_fn(|r| diff8(s.x4(r), p.x4(3 - r)))))", "sse41", K),
    ("X6", X + "sse41_px.rs", "let q = _mm_min_epu32(_mm_srl_epi32(_mm_add_epi32(p, f), shift), cap);", "let q = _mm_srl_epi32(_mm_add_epi32(p, f), shift);", "sse41", K + " quant"),
    ("X7", X + "sse41_px.rs", "d.put(r, w, _mm_avg_epu8(va, vb));", "d.put(r, w, _mm_max_epu8(va, vb));", "sse41", K),
    ("X8", X + "sse41_px.rs", "_mm_add_epi16(v, _mm_set1_epi16(32))", "_mm_add_epi16(v, _mm_set1_epi16(31))", "sse41", K),
    ("X9", X + "sse41_px.rs", "let e2 = _mm_sub_epi32(_mm_srai_epi32::<1>(d[1]), d[3]);", "let e2 = _mm_sub_epi32(_mm_srli_epi32::<1>(d[1]), d[3]);", "sse41", K),
    ("X10", X + "sse41_px.rs", "        let v = _mm_packs_epi32(v, v);", "        let v = _mm_packus_epi32(v, v);", "sse41", K),
    ("X11", X + "load.rs", "            end <= len,", "            end <= len + 16,", "sse41", K + " bounds"),
    ("A1", X + "avx2.rs", "acc = _mm256_add_epi64(acc, _mm256_sad_epu8(a.y16x2(r), b.y16x2(r)));", "acc = _mm256_add_epi64(acc, _mm256_sad_epu8(a.y16x2(r), b.y16x2(0)));", "avx2", K + " exact"),
    ("A2", X + "avx2.rs", "acc[k] = _mm256_add_epi64(acc[k], _mm256_sad_epu8(va, b[k].y16x2(r)));", "acc[k] = _mm256_add_epi64(acc[0], _mm256_sad_epu8(va, b[k].y16x2(r)));", "avx2", K + " exact"),
    ("A3", X + "avx2.rs", "let m0 = _mm256_max_epu16(_mm256_abs_epi16(s), _mm256_abs_epi16(u));", "let m0 = _mm256_max_epu16(_mm256_abs_epi16(s), _mm256_abs_epi16(t));", "avx2", K + " exact"),
    ("T1", X + "mod.rs", "        sad16: Some(avx2::sad16),\n", "        sad16: Some(sse41::sad8),\n", "avx2", K + " exact"),
    ("E1", S + "isa/detect.rs", "Some(\"off\") => Ok(Isa::portable()),", "Some(\"off\") => Ok(available[0]),", "simd", "select"),
    ("E2", S + "isa/detect.rs", ".find(|i| i.kind() != IsaKind::Portable)", ".find(|i| i.kind() == IsaKind::Portable)", "simd", "select"),
]


def run(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, **kw)


def test(kind, name):
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    target, filt = (name.split(" ", 1) + [""])[:2]
    if kind == "simd":
        cmd = ["cargo", "test", "-q", "-p", "avocet-simd", "--features", "std", "--test", target]
    elif kind == "avx2":
        env |= {"RUSTFLAGS": "-C target-feature=+sse4.1,+avx2", "MIRIFLAGS": "-Zmiri-disable-isolation",
                "PROPTEST_CASES": "4", "CARGO_TARGET_DIR": "target/miri"}
        cmd = ["cargo", "+nightly", "miri", "test", "-q", "-p", "avocet-core", "--test", target,
               "--target", "x86_64-unknown-linux-gnu"]
    else:
        cmd = ["cargo", "test", "-q", "-p", "avocet-core", "--test", target]
        if kind == "sse41":
            cmd += ["--target", "x86_64-apple-darwin"]
    return run([*cmd, "--", *([filt] if filt else []), "--test-threads", "4"], env=env)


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
        if "error[E" in r.stderr or "could not compile" in r.stderr:
            verdict = "DID NOT COMPILE (no evidence)"
        elif r.returncode != 0:
            verdict = "FAILED (control works)"
        else:
            verdict = "PASSED (control does not discriminate)"
        print(f"{cid} {path} {kind}:{name}: {verdict}; restored clean={clean}", flush=True)


if __name__ == "__main__":
    main()
