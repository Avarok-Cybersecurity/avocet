"""python3 -m unittest discover -s bench/profile -p 'test_*.py'"""

import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import closures  # noqa: E402

ROW = "avocet_simd::x86::k::body::{closure#1}"


def cell(threads, ns_share, ir):
    found = {ROW: 1} if ir else {}
    return {"encoder": "avocet", "clip": "fourpeople_720p60_300f", "preset": "ultrafast", "threads": threads, "frames": 10,
            "timing": {"cpu_s": 3600 * 10 * 1000 / 1e9},
            "perf": {"total": 100, "simd_closures": {k: ns_share for k in found}},
            "callgrind": {"frames": 5, "simd_closures": {k: ir * 3600 * 5 for k in found}}}


class Closures(unittest.TestCase):
    def test_only_closures_of_avocet_simd_count(self):
        got = closures.of([(ROW, 2), (ROW, 3), ("avocet_simd::x86::k::{{closure}}", 7), ("avocet_simd::x86::k::body", 11),
                           ("avocet_core::transform::quant::{closure#0}", 13)])
        self.assertEqual(got, {ROW: 5, "avocet_simd::x86::k::{{closure}}": 7})

    def test_a_crate_hash_does_not_split_a_symbol(self):
        self.assertEqual(closures.of([(ROW, 2), (ROW.replace("avocet_simd", "avocet_simd[114f56a60d143422]"), 3)]), {ROW: 5})

    def test_intra_search_symbols(self):
        keep = ["avocet_core::intra::pred4x4::predict", "avocet_core::analysis::luma4::search",
                "avocet_core::analysis::luma8::trial", "<avocet_core::kernels::table::Kernels>::distortion4x4",
                "avocet_simd[114f56a60d143422]::x86::sse41::satd4x4"]
        got = closures.intra([(s, 1) for s in keep] + [("avocet_core::analysis::pmb::analyse_p_mb", 1), ("x264_pixel_satd_4x4", 1)])
        self.assertEqual(sorted(got), sorted(s.replace("[114f56a60d143422]", "") for s in keep))

    def test_table_is_per_macroblock_averaged_over_one_thread_cells(self):
        text = closures.table([cell(1, 4, 60), cell(1, 0, 0), cell(4, 50, 900)])
        self.assertIn(f"| ultrafast | `{ROW}` | 20.0 | 30.0 |", text)

    def test_no_closure_says_so(self):
        self.assertIn("None in 1 one-thread cells", closures.table([cell(1, 0, 0)]))


if __name__ == "__main__":
    unittest.main()
