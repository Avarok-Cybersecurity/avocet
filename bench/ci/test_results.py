"""Unit tests: result files are read the same plain or gzipped (bench/ci/common.py read_file), and
the report finds runners from either (bench/ci/report.py runners_in).

  python3 -m unittest discover -s bench/ci -p 'test_*.py'
"""

import gzip, json, os, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import common as c  # noqa: E402
import report  # noqa: E402

LINES = [{"kind": "time", "clip": "a", "fps": 1.5}, {"kind": "point", "clip": "b", "kbps": 900.0}]
TEXT = "".join(json.dumps(l) + "\n" for l in LINES) + "\n"


class ReadFile(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.dir.name, "ci-mt-aq-spec07-ubuntu-24.04.jsonl")

    def tearDown(self):
        self.dir.cleanup()

    def test_plain_and_gzip_read_the_same(self):
        with open(self.path, "w") as f:
            f.write(TEXT)
        plain = c.read_file(self.path)
        os.remove(self.path)
        with gzip.open(self.path + ".gz", "wt") as f:
            f.write(TEXT)
        self.assertEqual(c.read_file(self.path), plain)
        self.assertEqual(plain, LINES)

    def test_the_report_finds_a_runner_from_a_gzip_file(self):
        with gzip.open(self.path + ".gz", "wt") as f:
            f.write(TEXT)
        self.assertEqual(report.runners_in(self.dir.name), ["ubuntu-24.04"])

    def test_negative_control_no_file_no_lines(self):
        self.assertEqual(c.read_file(self.path), [])
        self.assertEqual(report.runners_in(self.dir.name), [])

    def test_negative_control_both_copies_is_an_error(self):
        with open(self.path, "w") as f:
            f.write(TEXT)
        with gzip.open(self.path + ".gz", "wt") as f:
            f.write(TEXT)
        with self.assertRaises(SystemExit):
            c.read_file(self.path)

    def test_negative_control_a_damaged_gzip_fails_loudly(self):
        with open(self.path + ".gz", "wb") as f:
            f.write(b"not gzip")
        with self.assertRaises(OSError):
            c.read_file(self.path)


if __name__ == "__main__":
    unittest.main()
