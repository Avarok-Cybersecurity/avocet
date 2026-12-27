"""Unit tests: the readers of x264's report, its options string and ffprobe's macroblock map
(bench/ci/encstats.py), on canned text.

  python3 -m unittest discover -s bench/ci -p 'test_*.py'
"""

import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import encstats as e  # noqa: E402

# x264's report as it prints it (superfast, 12 frames of a test pattern).
REPORT = """\
x264 [info]: profile High, level 1.1, 4:2:0, 8-bit
x264 [info]: frame I:1     Avg QP:27.00  size:  3039
x264 [info]: frame P:6     Avg QP:28.83  size:   872
x264 [info]: frame B:5     Avg QP:31.60  size:   392
x264 [info]: consecutive B-frames: 33.3% 33.3%  0.0% 33.3%
x264 [info]: mb I  I16..4: 50.0%  7.1% 42.9%
x264 [info]: mb P  I16..4:  3.6%  2.6%  2.6%  P16..4: 40.1%  0.0%  0.0%  0.0%  0.0%    skip:51.2%
x264 [info]: mb B  I16..4:  0.0%  0.0%  0.0%  B16..8: 30.7%  0.0%  0.0%  direct: 8.1%  skip:61.2%  L0:43.4% L1:52.7% BI: 3.9%
x264 [info]: 8x8 transform intra:14.8% inter:11.5%
x264 [info]: Weighted P-Frames: Y:0.0% UV:0.0%
x264 [info]: kb/s:170.48
"""

# ffprobe -debug mb_type+qp for three 2x2-macroblock pictures, in its layout: a frame line, the
# column labels, then per row its label and five characters per macroblock (QP, type,
# partition, interlace mark). The picture before the read-interval line is the probing decode.
P = "[h264 @ 0x7785060380] "
PROBED = [P + "New frame, type: I", P + "    0         ", P + "  0 27i  27I  ", P + " 16 27I  27I  "]
MAP = PROBED + ["Processing read interval id:0 start:N/A end:N/A", P + "New frame, type: I", P + "    0         ", P + "  0 27i  27I  ", P + " 16 27I  27I  ",
       "[h264 @ 0x1] unrelated line", P + "New frame, type: P", P + "    0         ",
       P + "  0 30>  30S  ", P + " 16 30S   8>+ ",
       P + "New frame, type: B", P + "    0         ", P + "  0 33d  33D  ", P + " 16 33<  33X  "]


class Report(unittest.TestCase):
    def test_frames_and_shares(self):
        r = e.report(REPORT)
        self.assertEqual(r["frames"]["P"], {"count": 6, "qp": 28.83, "size": 872})
        self.assertEqual(r["mb"]["P"]["skip"], [51.2])
        self.assertEqual(r["mb"]["B"]["direct"], [8.1])
        self.assertEqual(r["mb"]["P"]["P16..4"], [40.1, 0.0, 0.0, 0.0, 0.0])
        self.assertEqual(r["consecutive_b"], [33.3, 33.3, 0.0, 33.3])
        self.assertEqual(r["transform8x8"], {"intra": 14.8, "inter": 11.5})

    def test_no_frame_lines_is_an_error(self):
        with self.assertRaises(ValueError):
            e.report("x264 [info]: kb/s:170.48\n")


class Options(unittest.TestCase):
    def test_found_in_the_sei_bytes(self):
        data = b"\x00\x00\x01\x06\x05x264 - core 165 - options: cabac=1 ref=1 bframes=3\x00\x80"
        self.assertEqual(e.options(data), "cabac=1 ref=1 bframes=3")

    def test_absent(self):
        self.assertIsNone(e.options(b"\x00\x00\x01\x65\x88\x84"))


class Runs(unittest.TestCase):
    def test_b_runs_in_display_order(self):
        self.assertEqual(e.b_runs("IBPBBBPPB"), {0: 1, 1: 2, 3: 1})


class Map(unittest.TestCase):
    def test_types_qps_and_partitions(self):
        pics = e.mb_maps(MAP, 2, 2)
        self.assertEqual([t for t, _ in pics], ["I", "P", "B"])
        self.assertEqual(pics[1][1], [(30, ">", " "), (30, "S", " "), (30, "S", " "), (8, ">", "+")])

    def test_summary(self):
        s = e.summary([("I", 100), ("B", 20), ("P", 80)], e.mb_maps(MAP, 2, 2))
        self.assertEqual(s["P"]["kinds"], {"L0": 50.0, "P skip": 50.0})
        self.assertEqual(s["P"]["partitions"], {"16x16": 50.0, "8x8": 50.0})
        self.assertEqual(s["P"]["qp"], 24.5)
        self.assertEqual(s["B"]["kinds"], {"B direct": 25.0, "B skip": 25.0, "L1": 25.0, "bi": 25.0})
        self.assertEqual(s["I"]["byte_share"], 50.0)

    def test_without_the_read_interval_line_is_an_error(self):
        with self.assertRaises(ValueError):
            e.mb_maps([l for l in MAP if not l.startswith("Processing")], 2, 2)

    def test_a_short_row_is_an_error(self):
        with self.assertRaises(ValueError):
            e.mb_maps(MAP, 3, 2)

    def test_a_missing_row_is_an_error(self):
        with self.assertRaises(ValueError):
            e.mb_maps(MAP, 2, 3)

    def test_an_unknown_type_is_an_error(self):
        with self.assertRaises(ValueError):
            e.mb_maps([l.replace("30S", "30#") for l in MAP], 2, 2)


class Agreement(unittest.TestCase):
    def summary_as_reported(self):
        frames = [("I", 3039)] + [("P", 872)] * 6 + [("B", 392)] * 5
        pics = [("I", [])] + [("P", [])] * 6 + [("B", [])] * 5
        s = e.summary(frames, pics)
        s["P"]["kinds"] = {"P skip": 51.19}
        s["B"]["kinds"] = {"B skip": 61.19, "B direct": 8.10}
        return s

    def test_agrees(self):
        self.assertEqual(e.disagreements(self.summary_as_reported(), e.report(REPORT), 0.15), [])

    def test_negative_control_a_skip_share_apart_is_found(self):
        s = self.summary_as_reported()
        s["P"]["kinds"]["P skip"] = 49.0
        self.assertEqual(len(e.disagreements(s, e.report(REPORT), 0.15)), 1)

    def test_negative_control_a_missing_picture_is_found(self):
        s = self.summary_as_reported()
        s["B"]["pictures"] = 4
        self.assertTrue(any("B pictures" in d for d in e.disagreements(s, e.report(REPORT), 0.15)))


if __name__ == "__main__":
    unittest.main()
