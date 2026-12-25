"""Unit tests: the CRF search and the bracket rule (bench/ci/bracket.py), on canned rate curves.

  python3 -m unittest discover -s bench/ci -p 'test_*.py'
"""

import math, os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import bracket as b  # noqa: E402
from wp9r3_hull import search  # noqa: E402

TARGET = 33103.0


def jumping(crf):
    """Non-monotone near the jump, like x264 veryfast --tune psnr on parkrun: smooth on each side
    of CRF 20.6995, 34156 just below it and 31697 at it, with a dip back up just past it."""
    if crf < 20.6995:
        return 34156.0 * 2 ** ((20.6995 - crf) / 6)
    if crf < 20.70:
        return 31697.0
    return 34148.0 if crf < 20.7 + 1e-3 else 31697.0 * 2 ** ((20.70 - crf) / 6)


def smooth(crf):
    return 33103.0 * 2 ** ((21.0 - crf) / 6)


def floor(crf):
    """No rate at or below the target exists: the cell cannot be bracketed."""
    return 40000.0 + 1000.0 * max(0.0, 26.0 - crf)


class Search(unittest.TestCase):
    def test_smooth_curve_matches_within_two_percent(self):
        crf, tried = search(smooth, TARGET)
        self.assertIsNotNone(crf)
        self.assertLessEqual(abs(smooth(crf) / TARGET - 1), 0.02)

    def test_jump_finds_no_crf_but_a_bracket(self):
        crf, tried = search(jumping, TARGET)
        self.assertIsNone(crf)
        (cb, kb), (ca, ka) = b.bracket(tried, TARGET)
        self.assertLess(kb, TARGET)
        self.assertGreater(ka, TARGET)
        self.assertAlmostEqual(kb, 31697.0)
        self.assertGreater(ka, 34000.0)

    def test_negative_control_no_bracket_fails_the_cell(self):
        crf, tried = search(floor, TARGET)
        self.assertIsNone(crf)
        self.assertIsNone(b.bracket(tried, TARGET))


class Interpolation(unittest.TestCase):
    rates = (31697.0, 34156.0)

    def test_lands_exactly_on_target(self):
        w = b.weight(*self.rates, TARGET)
        self.assertTrue(0 < w < 1)
        rate, = b.at_target([(self.rates[0],), (self.rates[1],)], self.rates, TARGET)[0]
        # rate itself is not log-interpolated; the log-rate position must reproduce the target
        self.assertAlmostEqual(math.exp(math.log(self.rates[0]) + w * math.log(self.rates[1] / self.rates[0])),
                               TARGET, places=6)
        self.assertTrue(self.rates[0] < rate < self.rates[1])

    def test_fps_and_quality_move_together_peak_takes_max(self):
        (fps, wall, mb), w = b.at_target([(40.0, 38.0, 120.0), (36.0, 34.0, 110.0)], self.rates, TARGET, peak=(2,))
        self.assertAlmostEqual(fps, 40.0 - 4.0 * w)
        self.assertAlmostEqual(wall, 38.0 - 4.0 * w)
        self.assertEqual(mb, 120.0)
        q = b.quality_at([{"psnr_y": 33.6, "vmaf": 99.0}, {"psnr_y": 34.1, "vmaf": 99.5, "ssim": 1}],
                         self.rates, TARGET)
        self.assertEqual(set(q), {"psnr_y", "vmaf"})
        self.assertAlmostEqual(q["psnr_y"], 33.6 + 0.5 * w)

    def test_one_point_passes_through(self):
        self.assertEqual(b.at_target([(1.0, 2.0)], (33000.0,), TARGET), ((1.0, 2.0), None))

    def test_negative_control_order_matters(self):
        """Swapping the rates moves the point to the other side: a weight that ignored them would pass
        test_lands_exactly_on_target only by accident."""
        w, w_swapped = b.weight(*self.rates, TARGET), b.weight(*reversed(self.rates), TARGET)
        self.assertAlmostEqual(w + w_swapped, 1.0)
        self.assertNotAlmostEqual(w, w_swapped)


if __name__ == "__main__":
    unittest.main()
