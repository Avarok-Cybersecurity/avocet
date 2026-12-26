"""The whole report, run as profile.yml runs it, on two minimal cells."""

import json, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from areas import AREAS  # noqa: E402

CLOSURE = "avocet_simd::x86::k::body::{closure#1}"


def cell(encoder):
    source = {"total": 100, "areas": {a: 1 for a in AREAS}, "simd_closures": {CLOSURE: 4} if encoder == "avocet" else {},
              "top": [{"area": AREAS[0], "function": f"{encoder}_function", "file": "f", "cost": 9}]}
    return {"schema": "profile-1", "encoder": encoder, "clip": "fourpeople_720p60_300f", "preset": "ultrafast", "mode": "aq",
            "threads": 1, "cores": 4, "crf": 26.0, "kbps": 1000.0, "frames": 10, "timing": {"cpu_s": 0.9, "wall_s": 1.0},
            "perf": source, "callgrind": {**source, "frames": 5}}


class Report(unittest.TestCase):
    def test_every_section_is_written(self):
        with tempfile.TemporaryDirectory() as d:
            for encoder in ("avocet", "x264"):
                with open(os.path.join(d, encoder + ".json"), "w") as f:
                    json.dump(cell(encoder), f)
            run = subprocess.run([sys.executable, os.path.join(HERE, "report.py"), d], capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        for text in ("## ultrafast, 1 thread", "## Cells (control: this heading does not exist)", f"| ultrafast | `{CLOSURE}` |",
                     "## Top functions, avocet, callgrind", "`x264_function`"):
            self.assertIn(text, run.stdout)


if __name__ == "__main__":
    unittest.main()
