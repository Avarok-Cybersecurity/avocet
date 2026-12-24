"""Helpers shared by the table extractors of scripts/extract-tables.py."""

import re
import sys

BITS = re.compile(r"^[01]+$")
COLS = re.compile(r"\s{2,}")

def die(msg):
    sys.exit(f"extract-tables: {msg}")

def find_text(lines, text, start):
    """First line at or after `start` containing `text`, skipping table-of-contents lines."""
    for n in range(start, len(lines)):
        if text in lines[n] and "...." not in lines[n]:
            return n
    die(f"text not found after line {start + 1}: {text!r}")

def code_cells(rest, count):
    cells = [c.replace(" ", "") for c in COLS.split(rest.strip())]
    if len(cells) != count or not all(c == "-" or BITS.match(c) for c in cells):
        return None
    return cells


def code_block(lines, a, b, ncols, max_key):
    row = re.compile(r"^\s*(\d{1,2})\s{2,}(.*)$")
    rows = []
    for line in lines[a:b]:
        m = row.match(line)
        if m:
            cells = code_cells(m.group(2), ncols)
            if cells is not None:
                rows.append([m.group(1)] + cells)
    if [int(r[0]) for r in rows] != list(range(max_key + 1)):
        die(f"code block keys wrong near line {a + 1}: {[r[0] for r in rows]}")
    return rows

def check_presence(rows, total):
    """total_zeros entry for tzVlcIndex t exists exactly when total_zeros <= total - t."""
    for r in rows:
        for t, cell in enumerate(r[1:], start=1):
            if (cell != "-") != (int(r[0]) <= total - t):
                die(f"total_zeros presence wrong at total_zeros {r[0]}, tzVlcIndex {t}")
    return rows


def int_lines(lines, a, b, prefix, count):
    out = []
    for line in lines[a:b]:
        s = line.strip()
        if s.startswith(prefix):
            vals = s[len(prefix):].split()
            if len(vals) != count or not all(v.isdigit() for v in vals):
                die(f"row after {prefix!r} does not have {count} integers: {line!r}")
            out.append([int(v) for v in vals])
    return out

