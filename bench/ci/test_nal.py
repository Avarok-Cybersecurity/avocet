"""Unit tests: bytes by NAL unit type (bench/ci/nal.py) on a canned stream.

  python3 -m unittest discover -s bench/ci -p 'test_*.py'
"""

import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from nal import split  # noqa: E402

SPS = b"\x00\x00\x00\x01\x67" + b"\x11" * 5      # 4-byte start code: 10 bytes
PPS = b"\x00\x00\x01\x68" + b"\x22" * 2          # 3-byte start code: 6 bytes
IDR = b"\x00\x00\x00\x01\x65" + b"\x33" * 95     # 100 bytes
P = b"\x00\x00\x01\x41" + b"\x44" * 36           # nal_ref_idc 2, type 1: 40 bytes


class Split(unittest.TestCase):
    def test_every_byte_goes_to_its_unit(self):
        data = SPS + PPS + IDR + P + P
        self.assertEqual(split(data), {"SPS": 10, "PPS": 6, "IDR slices": 100, "non-IDR slices": 80})
        self.assertEqual(sum(split(data).values()), len(data))

    def test_negative_control_no_start_code_no_units(self):
        self.assertEqual(split(b"\x67\x11\x22\x65\x33"), {})


if __name__ == "__main__":
    unittest.main()
