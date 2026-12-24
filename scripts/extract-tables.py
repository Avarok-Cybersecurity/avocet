#!/usr/bin/env python3
"""Extract avocet's coding tables from the text of Rec. ITU-T H.264 (V16, 06/2026).

Usage:
    extract-tables.py STANDARD_TXT OUT_DIR           write every table as OUT_DIR/<name>.tsv
    extract-tables.py --check STANDARD_TXT OUT_DIR   re-extract and fail if any file differs

STANDARD_TXT is the `pdftotext -layout` text of the standard. Each TSV names its table and
source lines, then a header comment, then rows; '-' means no entry. Shapes are checked first.
"""


import sys
from pathlib import Path

import tables_annex_a
import tables_cabac
import tables_cabac_8x8
import tables_core
from tables_common import die

TABLES = {f.__name__: f for f in tables_core.TABLES} | tables_cabac.TABLES | tables_cabac_8x8.TABLES | tables_annex_a.TABLES

def render(name, fn, lines):
    title, a, b, head, rows = fn(lines)
    out = [f"# {name}: {title}, Rec. ITU-T H.264 (V16) (06/2026)",
           f"# source: h264-202606.txt lines {a + 1}-{b}, extracted by scripts/extract-tables.py",
           f"# {head.replace(' ', chr(9))}"] + ["\t".join(r) for r in rows]
    return "\n".join(out) + "\n"

def main(argv):
    check = argv[:1] == ["--check"]
    args = argv[1:] if check else argv
    if len(args) != 2:
        die(__doc__.strip().splitlines()[2])
    lines = Path(args[0]).read_text(encoding="utf-8").split("\n")  # same numbering as sed -n
    out_dir = Path(args[1])
    stale = []
    for name, fn in TABLES.items():
        text = render(name, fn, lines)
        path = out_dir / f"{name}.tsv"
        if check and (not path.exists() or path.read_text(encoding="utf-8") != text):
            stale.append(path.name)
        elif not check:
            path.write_text(text, encoding="utf-8")
    if stale:
        die(f"differs from the standard: {', '.join(stale)}")
    print(f"extract-tables: {len(TABLES)} tables {'match' if check else 'written'}")

if __name__ == "__main__":
    main(sys.argv[1:])
