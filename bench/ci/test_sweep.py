"""Unit tests: sweep definitions and their comparisons (bench/ci/sweep.py), on canned rows.

  python3 -m unittest discover -s bench/ci -p 'test_*.py'
"""

import argparse, glob, json, os, sys, tempfile, types, unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sweep as s  # noqa: E402

DEF = {"preset": "superfast", "clips": ["a", "b"], "notes": "n",
       "configs": [{"name": "x", "encoder": "x264"}, {"name": "v", "encoder": "avocet"},
                   {"name": "x1", "encoder": "x264", "against": "x", "extra": ["--bframes", "1"]},
                   {"name": "v2", "encoder": "avocet", "against": "v", "clips": ["b"]}],
       "pairs": [["x", "v"], ["x1", "v"]]}


def rows(mode, clip, name, scale):
    """Five points on one curve, rates multiplied by `scale`: BD-rate (scale - 1) x 100 against 1."""
    return [{"mode": mode, "clip": clip, "config": name, "crf": crf, "kbps": scale * 1000 * 2 ** (-i / 2),
             "psnr_y": 45.0 - 2 * i, "wall_fps": 10.0 / scale} for i, crf in enumerate(s.CRFS)]


class Load(unittest.TestCase):
    def test_a_good_definition(self):
        self.assertEqual(s.load(json.dumps(DEF))["preset"], "superfast")

    def test_every_sweep_in_the_tree_loads(self):
        files = glob.glob(os.path.join(os.path.dirname(os.path.abspath(__file__)), "sweeps", "*.json"))
        self.assertTrue(files)
        for f in files:
            with open(f) as fh:
                s.load(fh.read())

    def bad(self, change):
        d = json.loads(json.dumps(DEF))
        change(d)
        with self.assertRaises(ValueError):
            s.load(json.dumps(d))

    def test_repeated_name(self):
        self.bad(lambda d: d["configs"].append({"name": "x", "encoder": "x264"}))

    def test_unknown_encoder(self):
        self.bad(lambda d: d["configs"][0].update(encoder="ffmpeg"))

    def test_unknown_comparison(self):
        self.bad(lambda d: d["configs"][2].update(against="nothing"))

    def test_unknown_comparison_in_a_list(self):
        self.bad(lambda d: d["configs"][3].update(against=["v", "nothing"]))

    def test_clip_outside_the_sweep(self):
        self.bad(lambda d: d["configs"][3].update(clips=["c"]))

    def test_pair_in_the_wrong_order(self):
        self.bad(lambda d: d["pairs"].append(["v", "x"]))

    def test_missing_notes(self):
        self.bad(lambda d: d.pop("notes"))


class Cells(unittest.TestCase):
    def test_comparisons_and_their_values(self):
        d = s.load(json.dumps(DEF))
        got = rows("psnr", "a", "x", 1.0) + rows("psnr", "a", "v", 1.1) + rows("psnr", "a", "x1", 1.05)
        cells = {(clip, label): bd for _, clip, _, label, bd, _ in s.cells(d, got, {"psnr": ("psnr_y",)})}
        self.assertAlmostEqual(cells[("a", "x1 vs x")], 5.0, places=6)
        self.assertAlmostEqual(cells[("a", "v vs x")], 10.0, places=6)
        self.assertAlmostEqual(cells[("a", "v vs x1")], 100 * (1.1 / 1.05 - 1), places=6)
        self.assertNotIn(("a", "v2 vs v"), cells)  # v2 runs on clip b only
        self.assertIsNone(cells[("b", "v vs x")])  # no points for clip b

    def test_negative_control_a_missing_crf_is_missing(self):
        d = s.load(json.dumps(DEF))
        got = rows("psnr", "a", "x", 1.0) + rows("psnr", "a", "v", 1.1)[1:]
        cells = {(clip, label): bd for _, clip, _, label, bd, _ in s.cells(d, got, {"psnr": ("psnr_y",)})}
        self.assertIsNone(cells[("a", "v vs x")])

    def test_a_list_of_references(self):
        d = json.loads(json.dumps(DEF))
        d["configs"][3]["against"] = ["v", "x1"]
        d = s.load(json.dumps(d))
        got = rows("psnr", "b", "v", 1.0) + rows("psnr", "b", "x1", 1.1) + rows("psnr", "b", "v2", 1.21)
        cells = {label: bd for _, clip, _, label, bd, _ in s.cells(d, got, {"psnr": ("psnr_y",)}) if clip == "b"}
        self.assertAlmostEqual(cells["v2 vs v"], 21.0, places=6)
        self.assertAlmostEqual(cells["v2 vs x1"], 10.0, places=6)

    def test_speed_against_the_reference(self):
        d = s.load(json.dumps(DEF))
        got = rows("psnr", "a", "x", 1.0) + rows("psnr", "a", "v", 1.25)
        sp = {label: v for _, clip, _, label, _, v in s.cells(d, got, {"psnr": ("psnr_y",)}) if clip == "a"}
        self.assertAlmostEqual(sp["v vs x"], -20.0, places=6)

    def test_negative_control_a_point_without_time_has_no_speed(self):
        d = s.load(json.dumps(DEF))
        got = rows("psnr", "a", "x", 1.0) + rows("psnr", "a", "v", 1.1)
        del got[-1]["wall_fps"]
        sp = {label: v for _, clip, _, label, _, v in s.cells(d, got, {"psnr": ("psnr_y",)}) if clip == "a"}
        self.assertIsNone(sp["v vs x"])

    def test_of_clip(self):
        d = s.load(json.dumps(DEF))
        self.assertEqual([c["name"] for c in s.of_clip(d, "a")], ["x", "v", "x1"])
        self.assertEqual([c["name"] for c in s.of_clip(d, "b")], ["x", "v", "x1", "v2"])


class Run(unittest.TestCase):
    def test_bitrate_comes_from_the_clip_rate_not_the_encoder_speed(self):
        """`run` with the encoder and scorer replaced (they need x264, FFmpeg and the clip)."""
        def encode(encoder, path, preset, crf, threads, stream, *extra):
            with open(stream, "wb") as f:
                f.write(bytes(1000))
            return 777.0, 333.0, 1.0
        fake = types.SimpleNamespace(
            FRAMES=120, clip_path=lambda clip: clip, y4m_info=lambda path: (16, 16, 25.0), encode=encode,
            mode=lambda: "psnr", sha256=lambda p: "0", score=lambda *a: {"psnr_y": 40.0},
            kbps_of=lambda size, frames, fps: size * 8 * fps / frames / 1000)
        with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(sys.modules, {"common": fake}):
            sweep, out = os.path.join(tmp, "d.json"), os.path.join(tmp, "o.jsonl")
            with open(sweep, "w") as f:
                json.dump(DEF, f)
            s.run(argparse.Namespace(sweep=sweep, clip="a", out=out))
            with open(out) as f:
                got = [json.loads(l) for l in f]
        self.assertEqual(len(got), 3 * len(s.CRFS))
        for r in got:
            self.assertAlmostEqual(r["kbps"], 1000 * 8 * 25.0 / 120 / 1000)
            self.assertEqual((r["fps"], r["wall_fps"]), (777.0, 333.0))


if __name__ == "__main__":
    unittest.main()
