"""python3 -m unittest discover -s bench/ci -p 'test_*.py'"""

import os, sys, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import clips  # noqa: E402


class Clips(unittest.TestCase):
    def test_the_page_is_printed_from_the_list(self):
        with open(os.path.join(HERE, "..", "..", "docs", "bench", "clips.md"), encoding="utf-8") as f:
            page = f.read()
        for table in clips.markdown().split("\n\n"):
            self.assertIn(table, page)

    def test_every_clip_has_exactly_one_origin(self):
        for k, c in clips.CLIPS.items():
            self.assertNotEqual(c["url"] is None, c.get("generator") is None, k)

    def test_no_held_out_clip_is_in_the_headline(self):
        picked = clips.headline("standard") + clips.headline("extra")
        self.assertEqual(len(clips.headline("standard")), 3)
        self.assertEqual([k for k in picked if clips.held_out(k)], [])


if __name__ == "__main__":
    unittest.main()
