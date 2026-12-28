#!/usr/bin/env python3
"""Writes src/generated/tables.rs from the AV1 specification's Markdown sources.

  gen/tables.py <folder with 08.decoding.process.md, 09.parsing.process.md, 10.additional.tables.md>

The sources: https://github.com/AOMediaCodec/av1-spec. One table a line, so that a table is one fact.
"""

import json, os, re, sys

SPEC = sys.argv[1]
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "generated", "tables.rs")
TEXT = "\n".join(open(os.path.join(SPEC, f)).read() for f in
                 ("08.decoding.process.md", "09.parsing.process.md", "10.additional.tables.md"))

# Table name, element type, indices kept of the first dimension (None: the whole table).
TABLES = [("Default_Scan_4x4", "u16", None), ("Default_Scan_8x8", "u16", None), ("Default_Scan_16x16", "u16", None),
          ("Default_Scan_32x32", "u16", None), ("Coeff_Base_Ctx_Offset", "u8", 4), ("Subpel_Filters", "i16", 1),
          ("Dc_Qlookup", "u16", 1), ("Ac_Qlookup", "u16", 1), ("Default_Txb_Skip_Cdf", "u16", None),
          ("Default_Eob_Pt_16_Cdf", "u16", None), ("Default_Eob_Pt_64_Cdf", "u16", None),
          ("Default_Eob_Pt_256_Cdf", "u16", None), ("Default_Eob_Pt_1024_Cdf", "u16", None),
          ("Default_Eob_Extra_Cdf", "u16", None), ("Default_Dc_Sign_Cdf", "u16", None),
          ("Default_Coeff_Base_Eob_Cdf", "u16", None), ("Default_Coeff_Base_Cdf", "u16", None),
          ("Default_Coeff_Br_Cdf", "u16", None)]


def parse(name):
    m = re.search(rf"^ *{name}(\[[^{{]*\]) = {{", TEXT, re.M)
    if not m:
        sys.exit(f"{name}: not in the specification's text")
    depth, i = 1, m.end()
    while depth:
        depth += {"{": 1, "}": -1}.get(TEXT[i], 0)
        i += 1
    body = re.sub(r",(\s*\])", r"\1", TEXT[m.end() - 1:i].replace("{", "[").replace("}", "]"))
    body = re.sub(r"(\d+) *\* *(\d+)", lambda m: str(int(m[1]) * int(m[2])), body)
    if re.search(r"[^\d,\s\[\]-]", body):
        sys.exit(f"{name}: more than numbers in the table")
    return json.loads(body)


def shape(v):
    if not isinstance(v, list):
        return []
    inner = {tuple(shape(x)) for x in v}
    if len(inner) != 1:
        sys.exit(f"ragged table {inner}")
    return [len(v), *inner.pop()]


def main():
    lines = ["// Written by gen/tables.py from the AV1 specification; do not edit."]
    for name, ty, keep in TABLES:
        v = parse(name)
        if keep is not None:
            v = v[:keep]
        full = ty
        for n in reversed(shape(v)):
            full = f"[{full}; {n}]"
        lines.append(f"pub static {name.upper()}: {full} = {str(v).replace(' ', '')};")
    with open(OUT, "w") as f:
        f.write("\n".join(lines) + "\n")


main()
