"""Extractor for CABAC's 8x8 table: Table 9-43, the ctxIdxInc of significant_coeff_flag
(frame and field coded macroblocks) and last_significant_coeff_flag by levelListIdx for
ctxBlockCat 5, 9 and 13. The table runs over two pages, two column groups per page."""

import re

from tables_common import die, find_text

ROW = re.compile(r"^\s*(\d{1,2})\s+(\d{1,2})\s+(\d{1,2})\s+(\d{1,2})(?:\s+(\d{1,2})\s+(\d{1,2})\s+(\d{1,2})\s+(\d{1,2}))?\s*$")

def sig_last_8x8(lines):
    t = find_text(lines, "ctxBlockCat = = 5, 9, or 13, Table 9-43 contains the specification", 0)
    a = find_text(lines, "Table 9-43 – Mapping of scanning position to ctxIdxInc", t)
    b = find_text(lines, "Let numDecodAbsLevelEq1 denote", a)
    rows = {}
    for line in lines[a:b]:
        m = ROW.match(line)
        if not m:
            continue
        groups = [m.groups()[:4]] + ([m.groups()[4:]] if m.group(5) else [])
        for g in groups:
            if g[0] in rows:
                die(f"Table 9-43 levelListIdx {g[0]} appears twice")
            rows[g[0]] = list(g)
    if sorted(int(k) for k in rows) != list(range(63)):
        die(f"Table 9-43 levelListIdx not 0..62: {sorted(int(k) for k in rows)}")
    out = [rows[str(k)] for k in range(63)]
    return "Table 9-43", a, b, "level_list_idx sig_frame sig_field last", out

TABLES = {"cabac_sig_last_8x8": sig_last_8x8}
