"""Extractors for the CABAC tables (9.3): context initialisation (Tables 9-12 to 9-33), the
engine's rangeTabLPS and state transitions (Tables 9-44 and 9-45), the binarisations of
mb_type for I, P and B slices and sub_mb_type for P slices (Tables 9-36 to 9-38) and ctxIdxBlockCatOffset
(Table 9-40). Init tables come in two layouts: 9-12 to 9-17 run ctxIdx across the page (one
m row and one n row per slice type, cells sometimes split over two text lines), 9-18 to
9-33 run ctxIdx down the page in two column groups."""

import re

from tables_common import die, find_text

NUM = re.compile(r"[−-]?\d+|na")
INT = re.compile(r"^[−-]?\d+$")
SETS = ("i", "idc0", "idc1", "idc2")
INIT_HEAD = "ctx_idx i_m i_n idc0_m idc0_n idc1_m idc1_n idc2_m idc2_n"
# Misprinted ctxIdx labels: (table, printed, meant). Table 9-26 prints 641 between 540 and
# 542 in its right-hand column group; every other row there runs 528..571 in order.
ERRATA = ((26, 641, 541),)


def value(tok):
    """A cell of the text as a TSV cell: '−7' becomes '-7', 'na' becomes '-'."""
    if tok == "na":
        return "-"
    v = int(tok.replace("−", "-"))
    if not -128 <= v <= 127:
        die(f"init value {tok!r} outside -128..127")
    return str(v)


def init_region(lines, t):
    a = find_text(lines, f"Table 9-{t} – Values of variables m and n", 0)
    b = find_text(lines, f"Table 9-{t + 1} – ", a + 1)
    m = re.search(r"from (\d+) to (\d+)(?:, and (\d+) to (\d+))?", lines[a])
    ctxs = list(range(int(m.group(1)), int(m.group(2)) + 1))
    if m.group(3):
        ctxs += list(range(int(m.group(3)), int(m.group(4)) + 1))
    return a, b, ctxs


def blocks(lines, a, b):
    """Runs of consecutive non-blank lines in a..b, ending at the first page footer."""
    out, cur = [], []
    for n in range(a, b):
        if "Rec. ITU-T" in lines[n]:
            break
        if lines[n].strip():
            cur.append(n)
        elif cur:
            out.append(cur)
            cur = []
    return out + ([cur] if cur else [])


def tokens(line):
    return [(m.start(), m.end(), m.group()) for m in NUM.finditer(line)]


def block_values(lines, block, centres, left):
    """The values of one m or n row. A row printed on one line is read in order; a row whose
    cells wrap over several lines is read by column position, fragments joined top down."""
    rows = [[t for t in tokens(lines[n]) if t[0] >= left] for n in block]
    rows = [r for r in rows if r]
    if len(rows) == 1 and len(rows[0]) == len(centres):
        return [value(t[2]) for t in rows[0]]
    cols = [[] for _ in centres]
    for row in rows:
        seen = set()
        for s, e, text in row:
            col = min(range(len(centres)), key=lambda c: abs(centres[c] - (s + e) / 2))
            if col in seen:
                die(f"two cells of one line fall in column {col}: {row!r}")
            seen.add(col)
            cols[col].append(text)
    if not all(cols):
        die(f"wrapped row leaves a column empty near line {block[0] + 1}")
    return [value("".join(c)) for c in cols]


def horizontal(lines, a, b, ctxs):
    want = [str(c) for c in ctxs]
    head = next((n for n in range(a, b) if [t[2] for t in tokens(lines[n])] == want), None)
    if head is None:
        die(f"no ctxIdx header line after line {a + 1}")
    toks = tokens(lines[head])
    centres = [(s + e) / 2 for s, e, _ in toks]
    left = toks[0][0] - 4
    sets = {}
    current = "all"
    for block in blocks(lines, head + 1, b):
        text = " ".join(lines[n] for n in block)
        labels = [t[2] for n in block for t in tokens(lines[n]) if t[0] < left]
        if "I slices" in text:
            current = "i"
        elif labels:
            if len(labels) != 1 or labels[0] not in "012":
                die(f"unexpected label {labels!r} near line {block[0] + 1}")
            current = "idc" + labels[0]
        mn = re.findall(r"(?<!\w)([mn])(?!\w)", text)
        if len(mn) != 1:
            die(f"block near line {block[0] + 1} is not one m or n row")
        key = (current, mn[0])
        if key in sets:
            die(f"duplicate {key} near line {block[0] + 1}")
        sets[key] = block_values(lines, block, centres, left)
    names = sorted({s for s, _ in sets})
    if names != ["all"] and not set(names) <= set(SETS):
        die(f"slice-type labels wrong after line {a + 1}: {names}")
    if any((s, x) not in sets for s in names for x in "mn"):
        die(f"m or n row missing after line {a + 1}")
    rows = []
    for i, ctx in enumerate(ctxs):
        row = [str(ctx)]
        for s in SETS:
            src = "all" if names == ["all"] else s
            row += [sets[(src, "m")][i], sets[(src, "n")][i]] if src in names else ["-", "-"]
        rows.append(row)
    return rows


def vertical(lines, a, b, ctxs, t):
    fixes = {printed: meant for table, printed, meant in ERRATA if table == t}
    found = {}
    for line in lines[a:b]:
        toks = line.split()
        if len(toks) not in (9, 18) or not all(INT.match(t) for t in toks):
            continue
        for g in range(0, len(toks), 9):
            ctx = int(toks[g])
            ctx = fixes.pop(ctx, ctx)
            if ctx not in ctxs or ctx in found:
                die(f"ctxIdx {ctx} unexpected or repeated: {line!r}")
            found[ctx] = [str(ctx)] + [value(t) for t in toks[g + 1:g + 9]]
    if fixes:
        die(f"erratum no longer applies in Table 9-{t}: {fixes}")
    if sorted(found) != sorted(ctxs):
        die(f"ctxIdx rows after line {a + 1} are not {ctxs[0]}..{ctxs[-1]}")
    return [found[c] for c in ctxs]


def init_table(t):
    def extract(lines):
        a, b, ctxs = init_region(lines, t)
        rows = horizontal(lines, a, b, ctxs) if t <= 17 else vertical(lines, a, b, ctxs, t)
        notes = "".join(f" (ctxIdx {p} printed for {m})" for table, p, m in ERRATA if table == t)
        return f"Table 9-{t}{notes}", a, b, INIT_HEAD, rows
    return extract


def range_lps(lines):
    a = find_text(lines, "Table 9-44 – Specification of rangeTabLPS", 0)
    b = find_text(lines, "Table 9-45 – State transition table", a)
    found = {}
    for line in lines[a:b]:
        toks = line.split()
        if len(toks) in (5, 10) and all(t.isdigit() for t in toks):
            for g in range(0, len(toks), 5):
                found[int(toks[g])] = toks[g:g + 5]
    if sorted(found) != list(range(64)):
        die("Table 9-44 pStateIdx rows are not 0..63")
    return "Table 9-44", a, b, "p_state_idx q0 q1 q2 q3", [found[s] for s in range(64)]


def transitions(lines):
    a = find_text(lines, "Table 9-45 – State transition table", 0)
    b = find_text(lines, "Renormalization process in the arithmetic decoding engine", a)
    got = {"pStateIdx": [], "transIdxLPS": [], "transIdxMPS": []}
    for line in lines[a:b]:
        toks = line.split()
        if toks and toks[0] in got:
            if len(toks) != 17 or not all(t.isdigit() for t in toks[1:]):
                die(f"Table 9-45 row does not have 16 integers: {line!r}")
            got[toks[0]] += toks[1:]
    if got["pStateIdx"] != [str(s) for s in range(64)] or len(got["transIdxMPS"]) != 64:
        die("Table 9-45 rows wrong")
    rows = [[str(s), got["transIdxLPS"][s], got["transIdxMPS"][s]] for s in range(64)]
    return "Table 9-45", a, b, "p_state_idx trans_lps trans_mps", rows


def bin_rows(lines, a, b, prefix, count):
    row = re.compile(r"^\s*(?:P, SP slice\s+)?(\d+)(?: to \d+)? \((" + prefix + r"\w*|Intra, prefix only)\)\s+(.*)$")
    rows = []
    for line in lines[a:b]:
        m = row.match(line)
        if m:
            cells = m.group(3).split()
            if cells == ["na"]:
                rows.append([m.group(1), "-"])
            elif cells and all(c in "01" for c in cells):
                rows.append([m.group(1), "".join(cells)])
            else:
                die(f"bin string does not parse: {line!r}")
    if [int(r[0]) for r in rows] != list(range(count)):
        die(f"binarisation rows wrong near line {a + 1}: {[r[0] for r in rows]}")
    return rows


def mb_type_i(lines):
    a = find_text(lines, "Table 9-36 – Binarization for macroblock types in I slices", 0)
    b = find_text(lines, "binIdx", a)
    return "Table 9-36", a, b, "mb_type bins", bin_rows(lines, a, b, "I_", 26)


def mb_type_p(lines):
    a = find_text(lines, "Table 9-37 – Binarization for macroblock types in P, SP, and B", 0)
    b = find_text(lines, "(B_Direct_16x16)", a)
    title = "Table 9-37 (P and SP slices; row 5 is the prefix of every intra type 5..30)"
    return title, a, b, "mb_type bins", bin_rows(lines, a, b, "P_", 6)


def mb_type_b(lines):
    t = find_text(lines, "Table 9-37 – Binarization for macroblock types in P, SP, and B", 0)
    a = find_text(lines, "(B_Direct_16x16)", t)
    b = find_text(lines, "binIdx", a)
    title = "Table 9-37 (B slices; row 23 is the prefix of every intra type 23..48)"
    return title, a, b, "mb_type bins", bin_rows(lines, a, b, "B_", 24)


def sub_mb_type_p(lines):
    a = find_text(lines, "Table 9-38 – Binarization for sub-macroblock types in P, SP", 0)
    b = find_text(lines, "(B_Direct_8x8)", a)
    return "Table 9-38 (P, SP)", a, b, "sub_mb_type bins", bin_rows(lines, a, b, "P_", 4)


def block_cat_offset(lines):
    t = find_text(lines, "Table 9-40 shows the values of ctxIdxBlockCatOffset", 0)
    a = find_text(lines, "Table 9-40 – Assignment of ctxIdxBlockCatOffset", t)
    b = find_text(lines, "Assignment process of ctxIdxInc using neighbouring", a)
    names = ("coded_block_flag", "significant_coeff_flag", "last_significant_coeff_flag", "coeff_abs_level_minus1")
    cols = []
    for name in names:
        line = next((ln for ln in lines[a:b] if ln.split()[:1] == [name]), None)
        vals = line.split()[1:] if line else []
        if len(vals) != 14 or not all(v.isdigit() for v in vals):
            die(f"Table 9-40 row {name} does not have 14 integers")
        cols.append(vals)
    rows = [[str(cat)] + [c[cat] for c in cols] for cat in range(14)]
    return "Table 9-40", a, b, "ctx_block_cat coded_block_flag significant last abs_level", rows


TABLES = {f"cabac_init_9_{t}": init_table(t) for t in range(12, 34)} | {
    "cabac_range_lps": range_lps,
    "cabac_transitions": transitions,
    "cabac_mb_type_i": mb_type_i,
    "cabac_mb_type_p": mb_type_p,
    "cabac_mb_type_b": mb_type_b,
    "cabac_sub_mb_type_p": sub_mb_type_p,
    "cabac_block_cat_offset": block_cat_offset,
}
