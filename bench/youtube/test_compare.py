"""Frame alignment, GOP reading and equal-quality rates of bench/youtube."""

import os, random, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import compare  # noqa: E402
import media  # noqa: E402
import serve  # noqa: E402


def clip(n, seed=1):
    r = random.Random(seed)
    return [bytes(r.randrange(256) for _ in range(60)) for _ in range(n)]


def noisy(frame):
    return bytes(min(255, x + i % 3) for i, x in enumerate(frame))


class Align(unittest.TestCase):
    def test_a_file_that_starts_late_or_early(self):
        src = clip(60)
        self.assertEqual(media.align(src, [noisy(f) for f in src[3:50]]), (3, 0, 47))
        self.assertEqual(media.align(src, [noisy(f) for f in clip(2, 9) + src]), (0, 2, 60))

    def test_a_static_clip_is_not_shifted(self):
        self.assertEqual(media.align(clip(1) * 40, clip(1) * 40), (0, 0, 40))

    def test_a_dropped_frame_is_an_error(self):
        src = clip(60)
        with self.assertRaisesRegex(ValueError, "dropped or repeated"):
            media.align(src, src[:30] + src[31:])


class Cut(unittest.TestCase):
    def test_keeps_the_named_frames(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = os.path.join(d, "a.y4m"), os.path.join(d, "b.y4m")
            head = b"YUV4MPEG2 W4 H2 F25:1 C420\n"
            with open(a, "wb") as f:
                f.write(head + b"".join(b"FRAME\n" + bytes([k]) * 12 for k in range(5)))
            media.cut(a, 1, 2, b)
            with open(b, "rb") as f:
                self.assertEqual(f.read(), head + b"FRAME\n" + bytes([1]) * 12 + b"FRAME\n" + bytes([2]) * 12)
            with self.assertRaisesRegex(ValueError, "frame 5"):
                media.cut(a, 4, 2, b)


class Reading(unittest.TestCase):
    def test_gop(self):
        keys = [i in (0, 50, 110) for i in range(130)]
        self.assertEqual(media.gop(keys), {"key_frames": 3, "gop_min": 50, "gop_max": 60})
        self.assertEqual(media.gop([True] + [False] * 9), {"key_frames": 1, "gop_min": 10, "gop_max": 10})

    def test_rate_at_equal_quality(self):
        pts = [{"vmaf": 90, "kbps": 4000}, {"vmaf": 80, "kbps": 1000}]
        self.assertAlmostEqual(compare.rate_at(pts, "vmaf", 85), 2000)
        self.assertIsNone(compare.rate_at(pts, "vmaf", 95))

    def test_closest_crf(self):
        self.assertAlmostEqual(compare.closest(lambda crf: 8000 * 2 ** (-crf / 6), 1000), 18, delta=1 / 16)


class Serve(unittest.TestCase):
    def test_only_the_page_and_results_are_served(self):
        self.assertTrue(serve.file_for("/?v=x&clip=y", "/r").endswith("player.html"))
        self.assertEqual(serve.file_for("/results/tractor_720p.json", "/r"), "/r/tractor_720p.json")
        for url in ("/results/../serve.py", "/results/a/b.json", "/results/%2e%2e%2fx.json", "/compare.py"):
            self.assertIsNone(serve.file_for(url, "/r"), url)


if __name__ == "__main__":
    unittest.main()
