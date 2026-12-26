"""python3 -m unittest discover -s bench/profile -p 'test_*.py'"""

import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import smt  # noqa: E402


class Smt(unittest.TestCase):
    def test_sysfs_lists(self):
        self.assertEqual(smt.cpu_list("0-1\n"), [0, 1])
        self.assertEqual(smt.cpu_list("0,2\n"), [0, 2])
        self.assertEqual(smt.cpu_list("3"), [3])

    def test_placements_follow_the_sibling_map(self):
        w = smt.placements([(0, 2), (1, 3)])
        self.assertEqual(list(w.values()), [[0], [0, 1], [0, 2], [0, 2, 1, 3]])
        self.assertIsNone(smt.placements([(0,), (1,), (2,), (3,)]))

    def test_losses(self):
        x = smt.losses(dict(zip(smt.CASES, (10.0, 10.0, 6.0, 5.0))))
        self.assertAlmostEqual(x["2 threads, same core"]["loss_pct"], 40.0)
        self.assertAlmostEqual(x["2 threads, different cores"]["loss_pct"], 0.0)
        self.assertAlmostEqual(x["4 threads"]["total"], 2.0)


if __name__ == "__main__":
    unittest.main()
