"""python3 -m unittest discover -s bench/ci -p 'test_*.py'"""

import contextlib, io, json, os, sys, tempfile, unittest
from types import SimpleNamespace

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate as g  # noqa: E402
from clips import headline  # noqa: E402


def rows(scale, drop=None):
    """Gate lines where after spends `scale` times x264's bits at equal quality, minus `drop`."""
    out = []
    for mode in g.JUDGED_MODES:
        for clip in headline("standard"):
            for preset in ("ultrafast", "superfast"):
                for encoder, s in (("x264", 1.0), ("avocet-after", scale)):
                    for crf in g.CRFS:
                        k = (mode, clip, preset, encoder, crf)
                        if k != drop:
                            out.append({"kind": "gate", "mode": mode, "clip": clip, "preset": preset, "encoder": encoder,
                                        "crf": crf, "kbps": s * 4000 * 2 ** (-crf / 6), "vmaf": 120 - 2 * crf,
                                        "xpsnr_y": 55 - crf / 2, "psnr_y": 52 - crf / 2})
    return out


def verdict(lines, presets):
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "x.jsonl"), "w") as f:
            f.writelines(json.dumps(r) + "\n" for r in lines)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            try:
                g.verdict(SimpleNamespace(dir=d, presets=presets, kind="trade", timing=None))
                return True, out.getvalue()
            except SystemExit as e:
                return e.code in (None, 0), out.getvalue()


class Gate(unittest.TestCase):
    def test_fewer_bits_passes(self):
        ok, text = verdict(rows(0.9), "ultrafast superfast")
        self.assertTrue(ok)
        self.assertIn(f"Gate: pass ({3 * len(headline('standard')) * 2} of", text)

    def test_more_bits_in_one_preset_fails(self):
        lines = [dict(r, kbps=r["kbps"] * 1.2) if (r["encoder"], r["preset"]) == ("avocet-after", "superfast") else r
                 for r in rows(0.9)]
        self.assertTrue(verdict(lines, "ultrafast")[0])
        self.assertFalse(verdict(lines, "superfast")[0])

    def test_a_missing_point_fails(self):
        ok, text = verdict(rows(0.9, drop=("psnr", headline("standard")[0], "ultrafast", "x264", 26.0)), "ultrafast")
        self.assertFalse(ok)
        self.assertIn("missing", text)

    def test_the_three_fast_presets_may_be_declared(self):
        self.assertEqual(g.presets("ultrafast superfast veryfast"), ["ultrafast", "superfast", "veryfast"])

    def test_presets_outside_the_allowed_or_none_fail(self):
        for bad in ("faster", "ultrafast faster", ""):
            with self.assertRaises(SystemExit) as e:
                g.presets(bad)
            self.assertNotIn(e.exception.code, (None, 0))


if __name__ == "__main__":
    unittest.main()
