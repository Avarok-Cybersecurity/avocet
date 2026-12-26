"""python3 -m unittest discover -s bench/profile -p 'test_*.py'"""

import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import clock  # noqa: E402
import headline  # noqa: E402

PY = sys.executable


class Clock(unittest.TestCase):
    def test_encodes_reach_the_minimum(self):
        self.assertEqual(clock.encodes_for(0.16, 2.0), 13)
        self.assertEqual(clock.encodes_for(0.5, 2.0), 4)
        self.assertEqual(clock.encodes_for(3.0, 2.0), 1)

    def test_figures_are_per_encode_and_leave_the_first_run_out(self):
        runs = iter([(0.5, 9.0), (0.4, 1.0), (0.6, 1.2), (0.5, 1.0), (0.7, 1.4)])
        t = clock.timed(["x"], {}, 2, 1.0, one=lambda cmd, env: next(runs))
        self.assertEqual(t["encodes_per_run"], 2)
        for got, want in zip(t["wall_s_runs"] + t["cpu_s_runs"], [0.5, 0.6, 1.1, 1.2]):
            self.assertAlmostEqual(got, want)

    def test_a_sleeping_process_has_wall_but_no_cpu(self):
        wall, cpu = clock.once(["sleep", "0.25"], dict(os.environ))
        self.assertGreaterEqual(wall, 0.25)
        self.assertLess(cpu, 0.1)

    def test_cpu_is_finer_than_ten_milliseconds(self):
        cpus = [clock.once([PY, "-c", "sum(range(300000))"], dict(os.environ))[1] for _ in range(5)]
        self.assertTrue(any(abs(c * 100 - round(c * 100)) > 1e-3 for c in cpus), cpus)

    def test_a_failing_command_stops_the_run(self):
        with self.assertRaises(SystemExit) as e:
            clock.once([PY, "-c", "import sys; sys.exit('broken')"], dict(os.environ))
        self.assertIn("broken", str(e.exception))

    def test_idle(self):
        t = {"wall_s_runs": [1.0, 2.0], "cpu_s_runs": [4.0, 6.0]}
        self.assertEqual(clock.idle_pct_runs(t, 4), [0.0, 25.0])

    def test_headline_reports_idle(self):
        def cell(encoder, wall, cpu, clip="fourpeople_720p60_300f"):
            return {"clip": clip, "preset": "ultrafast", "mode": "aq", "threads": 4, "encoder": encoder, "cores": 4,
                    "kbps": 1.0, "target_kbps": 1.0,
                    "timing": {"wall_s_runs": [wall], "cpu_s_runs": [cpu], "wall_s": wall, "cpu_s": cpu}}
        rows = headline.lines([cell("avocet", 2.0, 6.0), cell("x264", 1.0, 3.6)], "c0")
        self.assertEqual(rows[0]["avocet_idle_pct_runs"], [25.0])
        self.assertAlmostEqual(rows[0]["x264_idle_pct"], 10.0)
        self.assertIn("| ultrafast | 4 | 2.00x | 2.00-2.00 | 25.0 (25.0-25.0) | 10.0 (10.0-10.0) | 1 |",
                      headline.table(rows, "c0"))
        extra = [cell("avocet", 9.0, 9.0, "johnny_720p60"), cell("x264", 1.0, 1.0, "johnny_720p60")]
        both = headline.table(rows + headline.lines(extra, "c0"), "c0")
        self.assertIn("| ultrafast | 4 | 2.00x | 2.00-2.00 |", both)
        self.assertIn("| fourpeople_720p60_300f | standard | 2.00x |", both)
        self.assertIn("| johnny_720p60 | extra | 9.00x |", both)


if __name__ == "__main__":
    unittest.main()
