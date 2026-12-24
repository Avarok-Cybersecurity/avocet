"""Annex A's CPB factors for extract-tables.py: A.3.1 items i and j for Baseline, Constrained
Baseline and Main, and Table A-2 for the rest. Table A-1 is in tables_core.py."""

import re

from tables_common import die, find_text

def factor_in(line, kind):
    m = re.search(rf"BitRate\[ SchedSelIdx \] <= (\d+) \* MaxBR", line)
    if not m:
        die(f"A.3.1 {kind} HRD bit-rate limit does not parse: {line!r}")
    return m.group(1)

def cpb_factors(lines):
    a = find_text(lines, "For the VCL HRD parameters, BitRate[ SchedSelIdx ] <= 1000", 0)
    nal = find_text(lines, "For the NAL HRD parameters, BitRate[ SchedSelIdx ] <=", a)
    rows = [["baseline_main", factor_in(lines[a], "VCL"), factor_in(lines[nal], "NAL")]]
    t = find_text(lines, "Table A-2 – Specification of cpbBrVclFactor", nal)
    b = find_text(lines, "A.3.3.1 Level limits of the Baseline", t)
    pair = re.compile(r"\s(\d) (\d{3})\s{2,}(\d) (\d{3})\s*$")
    found = [m for m in map(pair.search, lines[t:b]) if m]
    groups = ["high", "high10", "high422", "high444"]
    if len(found) != len(groups):
        die(f"Table A-2 expected {len(groups)} factor rows, found {len(found)}")
    rows += [[g, m.group(1) + m.group(2), m.group(3) + m.group(4)] for g, m in zip(groups, found)]
    return "A.3.1 i), j) and Table A-2", a, b, "profiles cpb_br_vcl_factor cpb_br_nal_factor", rows

TABLES = {"cpb_factors": cpb_factors}
