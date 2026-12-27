"""python3 -m unittest discover -s bench/ci -p 'test_*.py'"""

import contextlib, io, json, os, sys, tempfile, unittest
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate as g  # noqa: E402
import gate_improvement as gi  # noqa: E402
from clips import headline  # noqa: E402

CLIPS = headline("standard")
PRESET = "superfast"


def rows(bits):
    """Gate lines where after spends bits(metric's mode, clip) times before's bits, both behind x264."""
    out = []
    for mode in g.JUDGED_MODES:
        for clip in CLIPS:
            for encoder, s in (("x264", 1.0), ("avocet", 1.2), ("avocet-after", 1.2 * bits(mode, clip))):
                for crf in g.CRFS:
                    out.append({"kind": "gate", "mode": mode, "clip": clip, "preset": PRESET, "encoder": encoder, "crf": crf,
                                "kbps": s * 4000 * 2 ** (-crf / 6), "vmaf": 120 - 2 * crf, "xpsnr_y": 55 - crf / 2, "psnr_y": 52 - crf / 2})
    return out


def ratios(change):
    """The timing cells (gate_improvement.speed) where after's ratio is change(mode, clip, threads) times before's."""
    return [(m, k, t, 0.5, 0.5 * change(m, k, t)) for m in g.JUDGED_MODES for k in CLIPS for t in gi.THREADS]


def verdict(lines, timing, presets=PRESET, kind="improvement"):
    out = io.StringIO()
    with tempfile.TemporaryDirectory() as d, contextlib.redirect_stdout(out), \
            mock.patch.object(gi, "speed", return_value=timing):  # its input is hours of encodes; see Timing
        with open(os.path.join(d, "x.jsonl"), "w") as f:
            f.writelines(json.dumps(r) + "\n" for r in lines)
        try:
            g.verdict(SimpleNamespace(dir=d, presets=presets, kind=kind, timing=d))
            return True, out.getvalue()
        except SystemExit as e:
            return e.code in (None, 0), out.getvalue()


SAME = ratios(lambda *_: 1.0)
BETTER = rows(lambda *_: 0.97)


class Improvement(unittest.TestCase):
    def fails(self, lines, timing, *reasons):
        ok, text = verdict(lines, timing)
        self.assertFalse(ok)
        last = [x for x in text.splitlines() if x.startswith(f"{PRESET}: ")][0]
        self.assertEqual(len(reasons), last.count(";") + 1, last)
        for r in reasons:
            self.assertIn(r, last)

    def test_better_everywhere_at_the_same_speed_passes_though_behind_x264(self):
        ok, text = verdict(BETTER, SAME)
        self.assertTrue(ok, text)
        self.assertFalse(verdict(BETTER, SAME, kind="trade")[0])

    def test_no_change_is_no_improvement(self):
        self.fails(rows(lambda *_: 1.0), SAME, "vmaf: the mean", "psnr_y: the mean")

    def test_both_metrics_must_improve(self):
        self.fails(rows(lambda m, _: 0.95 if m == "aq" else 1.001), SAME, "psnr_y: the mean")

    def test_a_better_mean_with_one_clip_worse_beyond_the_noise_fails(self):
        def one(worse):
            return rows(lambda _, k: 1 + worse / 100 if k == CLIPS[0] else 0.90)
        self.assertTrue(verdict(one(gi.WORST - 0.05), SAME)[0])
        self.fails(one(gi.WORST + 0.05), SAME, f"vmaf: {CLIPS[0]}", f"psnr_y: {CLIPS[0]}")

    def test_speed_may_fall_by_the_noise_and_no_more(self):
        self.assertTrue(verdict(BETTER, ratios(lambda *_: 1 - (gi.SLOWER - 0.05) / 100))[0])
        self.fails(BETTER, ratios(lambda *_: 1 - (gi.SLOWER + 0.05) / 100), "speed at equal quality against x264 falls by")

    def test_speed_is_judged_on_the_mean(self):
        self.assertTrue(verdict(BETTER, ratios(lambda _, k, __: 0.95 if k == CLIPS[0] else 1.05))[0])

    def test_a_missing_cell_fails(self):
        gone = [r for r in BETTER if (r["mode"], r["clip"], r["encoder"], r["crf"]) != ("psnr", CLIPS[0], "avocet", 26.0)]
        self.fails(gone, SAME, "psnr_y: a cell is missing")
        self.fails(BETTER, [(*r[:4], None) if i == 0 else r for i, r in enumerate(SAME)], "speed at equal quality: a cell is missing")
        self.fails(BETTER, [], "speed at equal quality: a cell is missing")

    def test_a_preset_the_run_did_not_measure_or_may_not_change_fails(self):
        self.assertFalse(verdict(BETTER, SAME, presets="superfast ultrafast")[0])
        self.assertFalse(verdict(BETTER, SAME, presets="veryfast")[0])

    def test_it_needs_the_timing(self):
        with self.assertRaises(SystemExit) as e:
            g.improvement(BETTER, [PRESET], None)
        self.assertNotIn(e.exception.code, (None, 0))


class Timing(unittest.TestCase):
    def test_a_run_without_timing_gives_missing_cells(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ):
            got = gi.speed(d, g.JUDGED_MODES, CLIPS, PRESET)
        self.assertEqual(len(got), len(g.JUDGED_MODES) * len(CLIPS) * len(gi.THREADS))
        self.assertTrue(all(b is None and a is None for *_, b, a in got))


if __name__ == "__main__":
    unittest.main()
