"""Extractors for the core tables: CAVLC (9.2), QPC, deblocking, levels, scans and scaling
(4x4, and the High profiles' 8x8)."""

import re

from tables_common import BITS, COLS, check_presence, code_block, code_cells, die, find_text, int_lines

def coeff_token(lines):
    a = find_text(lines, "Table 9-5 – coeff_token mapping", 0)
    b = find_text(lines, "Parsing process for level information", a)
    row = re.compile(r"^\s*([0-3])\s+(\d{1,2})\s{2,}(.*)$")
    rows = []
    for line in lines[a:b]:
        m = row.match(line)
        if m:
            cells = code_cells(m.group(3), 6)
            if cells is None:
                die(f"coeff_token row does not parse: {line!r}")
            rows.append([m.group(1), m.group(2)] + cells)
    keys = [(int(r[0]), int(r[1])) for r in rows]
    want = [(t1, tc) for tc in range(17) for t1 in range(4) if t1 <= tc]
    if sorted(keys, key=lambda k: (k[1], k[0])) != want or len(keys) != 62:
        die(f"coeff_token keys wrong: {len(keys)} rows")
    head = "trailing_ones total_coeff nc_0_2 nc_2_4 nc_4_8 nc_8_up nc_minus1 nc_minus2"
    return "Table 9-5", a, b, head, rows
def total_zeros_4x4(lines):
    a = find_text(lines, "Table 9-7 – total_zeros tables", 0)
    m = find_text(lines, "Table 9-8 – total_zeros tables", a)
    b = find_text(lines, "Table 9-9 – total_zeros tables", m)
    first = code_block(lines, a, m, 7, 15)
    second = code_block(lines, m, b, 8, 8)
    second += [[str(k)] + ["-"] * 8 for k in range(9, 16)]
    rows = check_presence([f + s[1:] for f, s in zip(first, second)], 16)
    head = "total_zeros " + " ".join(f"tz{n}" for n in range(1, 16))
    return "Tables 9-7 and 9-8", a, b, head, rows

def total_zeros_chroma_dc_420(lines):
    t = find_text(lines, "Table 9-9 – total_zeros tables", 0)
    a = find_text(lines, "(a) Chroma DC 2x2 block", t)
    b = find_text(lines, "(b) Chroma DC 2x4 block", a)
    rows = check_presence(code_block(lines, a, b, 3, 3), 4)
    return "Table 9-9 (a)", a, b, "total_zeros tz1 tz2 tz3", rows

def run_before(lines):
    a = find_text(lines, "Table 9-10 – Tables for run_before", 0)
    b = find_text(lines, "Combining level and run information", a)
    row = re.compile(r"^\s*(\d{1,2})\s{2,}(.*)$")
    rows = []
    for line in lines[a:b]:
        m = row.match(line)
        cells = m and [c.replace(" ", "") for c in COLS.split(m.group(2).strip())]
        if not cells or not all(c == "-" or BITS.match(c) for c in cells):
            continue
        run = int(m.group(1))
        if len(cells) == 6 and run > 1:
            cells = ["-"] + cells  # the text drops the zerosLeft = 1 dash of one row
        if len(cells) != 7:
            die(f"run_before row does not parse: {line!r}")
        for col, cell in enumerate(cells):
            limit = col + 1 if col < 6 else 14
            if (cell != "-") != (run <= limit):
                die(f"run_before entry presence wrong at run {run}, column {col + 1}")
        rows.append([m.group(1)] + cells)
    if [int(r[0]) for r in rows] != list(range(15)):
        die("run_before keys wrong")
    return "Table 9-10", a, b, "run_before zl1 zl2 zl3 zl4 zl5 zl6 zl_gt6", rows

def cbp_mapping(lines):
    a = find_text(lines, "Table 9-4 – Assignment of codeNum", 0)
    b = find_text(lines, "(b) ChromaArrayType is equal to 0 or 3", a)
    row = re.compile(r"^\s*(\d{1,2})\s+(\d{1,2})\s+(\d{1,2})\s*$")
    rows = [list(m.groups()) for m in map(row.match, lines[a:b]) if m]
    if [int(r[0]) for r in rows] != list(range(48)):
        die("cbp keys wrong")
    for col in (1, 2):
        if sorted(int(r[col]) for r in rows) != list(range(48)):
            die("cbp column is not a permutation of 0..47")
    return "Table 9-4 (a)", a, b, "code_num intra_4x4_8x8 inter", rows

def chroma_qp(lines):
    a = find_text(lines, "Table 8-15 – Specification of QPC", 0)
    b = a + 12
    body = [ln for ln in lines[a + 1:b] if ln.strip()]
    # two-digit numbers are split over two text lines: "qPI <30 3 3 ..." over "0 1 ...",
    # "QP = qP 2 3 ..." over "C I 9 0 ..."
    tens, units, qtens, qunits = (body[0].split()[2:], body[1].split(),
                                  body[2].split()[3:], body[3].split()[2:])
    if not (len(tens) == len(units) == len(qtens) == len(qunits) == 22):
        die("Table 8-15 digit rows do not have 22 entries")
    qpi = [int(t + u) for t, u in zip(tens, units)]
    qpc = [int(t + u) for t, u in zip(qtens, qunits)]
    if qpi != list(range(30, 52)):
        die("Table 8-15 qPI header wrong")
    rows = [[str(q), str(q)] for q in range(30)] + [[str(i), str(c)] for i, c in zip(qpi, qpc)]
    return "Table 8-15", a, b, "qpi qpc", rows
def deblock_alpha_beta(lines):
    a = find_text(lines, "Table 8-16 – Derivation of offset dependent threshold", 0)
    b = find_text(lines, "Filtering process for edges with bS less than 4", a)
    # the text keeps alpha and beta as the private-use glyphs U+F061 and U+F062
    alpha = sum(int_lines(lines, a, b, "′", 26), [])
    beta = sum(int_lines(lines, a, b, "′", 26), [])
    if len(alpha) != 52 or len(beta) != 52:
        die("Table 8-16 expected two parts each of alpha and beta")
    rows = [[str(i), str(alpha[i]), str(beta[i])] for i in range(52)]
    return "Table 8-16", a, b, "index alpha_prime beta_prime", rows

def deblock_tc0(lines):
    a = find_text(lines, "Table 8-17 – Value of variable t", 0)
    b = find_text(lines, "The threshold variables ap and aq", a)
    got = [int_lines(lines, a, b, f"bS = {s}", 26) for s in (1, 2, 3)]
    if any(len(g) != 2 for g in got):
        die("Table 8-17 expected two parts per bS")
    full = [g[0] + g[1] for g in got]
    rows = [[str(i)] + [str(full[s][i]) for s in range(3)] for i in range(52)]
    return "Table 8-17", a, b, "index bs1 bs2 bs3", rows

def levels(lines):
    a = find_text(lines, "Table A-1 – Level limits", 0)
    b = find_text(lines, "Levels with non-integer level numbers", a)
    row = re.compile(r"^\s*(1b|\d(?:\.\d)?)\s{2,}(.*)$")
    rows = []
    for line in lines[a:b]:
        m = row.match(line)
        if m:
            cells = [c.replace(" ", "") for c in COLS.split(m.group(2).strip())]
            if len(cells) != 8 or not all(c == "-" or c.isdigit() for c in cells):
                die(f"Table A-1 row does not parse: {line!r}")
            rows.append([m.group(1)] + cells)
    if [r[0] for r in rows] != "1 1b 1.1 1.2 1.3 2 2.1 2.2 3 3.1 3.2 4 4.1 4.2 5 5.1 5.2 6 6.1 6.2".split():
        die("Table A-1 level rows wrong")
    head = "level max_mbps max_fs max_dpb_mbs max_br max_cpb max_vmvr min_cr max_mvs_per_2mb"
    return "Table A-1", a, b, head, rows

def zigzag4x4(lines):
    a = find_text(lines, "Table 8-13 – Specification of mapping of idx", 0)
    b = a + 6
    for line in lines[a:b]:
        s = line.split()
        if s and s[0] == "zig-zag":
            cells = s[1:]
            if len(cells) != 16 or not all(re.match(r"^c[0-3][0-3]$", c) for c in cells):
                die("Table 8-13 zig-zag row does not parse")
            rows = [[str(n), c[1], c[2]] for n, c in enumerate(cells)]
            if sorted(c[1:] for c in cells) != [f"{i}{j}" for i in range(4) for j in range(4)]:
                die("Table 8-13 zig-zag is not a permutation")
            return "Table 8-13 (zig-zag)", a, b, "idx i j", rows
    die("Table 8-13 zig-zag row missing")

def norm_adjust4x4(lines):
    a = find_text(lines, "LevelScale4x4( m, i, j ) = weightScale4x4", 0)
    b = find_text(lines, "(8-315)", a) + 6
    row = re.compile(r"^\s*(\d{2})\s+(\d{2})\s+(\d{2})\s*$")
    plain = [re.sub("[\ue000-\uf8ff]", " ", ln) for ln in lines[a:b]]  # bracket glyphs
    rows = [[str(m), *g.groups()] for m, g in enumerate(r for r in map(row.match, plain) if r)]
    if len(rows) != 6:
        die("normAdjust4x4 v matrix expected 6 rows")
    return "Equation 8-315 (v)", a, b, "m v0 v1 v2", rows

# The 8x8 tables of the High profiles (WP8).
def zigzag8x8(lines):
    a = find_text(lines, "Table 8-14 – Specification of mapping of idx to cij for 8x8", 0)
    b = find_text(lines, "Derivation process for chroma quantization parameters", a)
    cells = []
    for line in lines[a:b]:
        s = line.split()
        if s and s[0] == "zig-zag":
            cells += s[1:]
    if len(cells) != 64 or not all(re.match(r"^c[0-7][0-7]$", c) for c in cells):
        die("Table 8-14 zig-zag rows do not parse")
    if sorted(c[1:] for c in cells) != [f"{i}{j}" for i in range(8) for j in range(8)]:
        die("Table 8-14 zig-zag is not a permutation")
    rows = [[str(n), c[1], c[2]] for n, c in enumerate(cells)]
    return "Table 8-14 (zig-zag)", a, b, "idx i j", rows

def norm_adjust8x8(lines):
    a = find_text(lines, "LevelScale8x8( m, i, j ) = weightScale8x8", 0)
    b = find_text(lines, "(8-318)", a) + 6
    row = re.compile(r"^\s*" + r"\s+".join([r"(\d{2})"] * 6) + r"\s*$")
    plain = [re.sub("[-]", " ", ln).replace("v=", "  ") for ln in lines[a:b]]
    plain = [re.sub(r"\.\s+\(8-318\)", "", ln) for ln in plain]
    rows = [[str(m), *g.groups()] for m, g in enumerate(r for r in map(row.match, plain) if r)]
    if len(rows) != 6:
        die(f"normAdjust8x8 v matrix expected 6 rows, found {len(rows)}")
    return "Equation 8-318 (v)", a, b, "m v0 v1 v2 v3 v4 v5", rows

TABLES = (coeff_token, total_zeros_4x4, total_zeros_chroma_dc_420, run_before, cbp_mapping, chroma_qp,
          deblock_alpha_beta, deblock_tc0, levels, zigzag4x4, norm_adjust4x4,
          zigzag8x8, norm_adjust8x8)
