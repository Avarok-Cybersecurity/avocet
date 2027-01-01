"""Every kernel source file names an area of areas.py: one that no rule knows falls through to
"frame I/O and plumbing" and silently inflates it."""

import pathlib
import unittest

import areas

CRATES = pathlib.Path(__file__).resolve().parents[2] / "crates"
# Loads, tables, dispatch, crate roots and the runner of plain Rust compiled for AVX2
# (`Isa::run`, whose work is the caller's): not the work of one area.
SHARED = {"lib.rs", "mod.rs", "table.rs", "load.rs", "isa.rs", "detect.rs", "wide.rs"}

# Files that fell through to "frame I/O and plumbing" before they were mapped.
NEWLY_MAPPED = (
    ("avocet-simd/src/x86/avx2_half.rs", "MC/interpolation"),
    ("avocet-simd/src/neon/half.rs", "MC/interpolation"),
    ("avocet-core/src/kernels/halve.rs", "lookahead/rate control"),
    ("avocet-simd/src/halve_rows.rs", "lookahead/rate control"),
    ("avocet-simd/src/x86/halve.rs", "lookahead/rate control"),
    ("avocet-simd/src/neon/halve.rs", "lookahead/rate control"),
    ("avocet-core/src/input/summary.rs", "lookahead/rate control"),
    ("avocet-simd/src/x86/sums.rs", "lookahead/rate control"),
    ("avocet-simd/src/dct8.rs", "transform/quant"),
    ("avocet-simd/src/dct8/lanes.rs", "transform/quant"),
    ("avocet-simd/src/x86/dct8.rs", "transform/quant"),
    ("avocet-core/src/analysis/inter8.rs", "transform/quant"),
    ("avocet-simd/src/x86/hadamard8.rs", "transform/quant"),
    ("avocet-simd/src/neon/hadamard8.rs", "transform/quant"),
)


def kernel_files():
    for root in ("avocet-simd/src", "avocet-core/src/kernels"):
        yield from (p for p in sorted((CRATES / root).rglob("*.rs")) if p.name not in SHARED)


def area_of(path):
    return areas.classify([("", str(path))])


class Areas(unittest.TestCase):
    def test_every_kernel_file_has_an_area(self):
        files = list(kernel_files())
        self.assertGreater(len(files), 15)
        stray = [str(p.relative_to(CRATES)) for p in files
                 if area_of(p) in ("frame I/O and plumbing", "unclassified")]
        self.assertEqual(stray, [])

    def test_each_newly_mapped_file(self):
        for path, area in NEWLY_MAPPED:
            with self.subTest(path=path):
                self.assertTrue((CRATES / path).is_file(), path)
                self.assertEqual(area_of(CRATES / path), area)

    def test_library_code_inlined_into_a_kernel_goes_by_the_function(self):
        core = "/rustc/x/library/core/src/iter/range.rs"
        for function, area in (
            ("avocet_simd::x86::halve::halve_avx2", "lookahead/rate control"),
            ("avocet_simd::x86::avx2_idct8::recon_body", "transform/quant"),
            ("avocet_simd::x86::sad_avg::wide_avx2", "SATD/SAD"),
            ("avocet_simd::x86::sums::mb_sums", "lookahead/rate control"),
            ("avocet_simd::x86::lowres::intra_body", "lookahead/rate control"),
            ("avocet_core::input::summary::mb_sums", "lookahead/rate control"),
            ("avocet_simd::x86::avx2_half::half_row", "MC/interpolation"),
            ("avocet_simd::x86::dct8::quant_avx2", "transform/quant"),
            ("avocet_simd::dct8::quant", "transform/quant"),
            ("avocet_simd::x86::hadamard8::body_avx2", "transform/quant"),
        ):
            self.assertEqual(areas.classify([(function, core)]), area, function)


if __name__ == "__main__":
    unittest.main()
