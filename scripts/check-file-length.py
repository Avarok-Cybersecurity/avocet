#!/usr/bin/env python3
"""Fails when a code or data file of the repository is longer than 250 lines.

Usage: check-file-length.py [--max N]

Files are those git tracks plus untracked files that are not ignored, so a new file is
checked before it is committed. Covered: Rust, Python, JavaScript, TOML, YAML, shell and
the extracted TSV tables. Not covered: prose under docs/ (specifications, not code),
Cargo.lock (generated), licences and binary assets.
"""

import subprocess
import sys

LIMIT = 250
SUFFIXES = (".rs", ".py", ".mjs", ".js", ".toml", ".yml", ".yaml", ".sh", ".tsv")
EXCLUDED = ("Cargo.lock",)


def files():
    out = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        check=True,
        capture_output=True,
    ).stdout
    return sorted(p for p in out.decode().split("\0") if p and p.endswith(SUFFIXES) and p not in EXCLUDED)


def main(argv):
    limit = LIMIT
    if argv[1:2] == ["--max"]:
        limit = int(argv[2])
    elif len(argv) > 1:
        sys.exit(__doc__)
    checked, long = 0, []
    for path in files():
        try:
            with open(path, "rb") as f:
                n = sum(1 for _ in f)
        except FileNotFoundError:
            continue  # deleted in the working tree but still in the index
        checked += 1
        if n > limit:
            long.append((n, path))
    for n, path in long:
        print(f"{path}: {n} lines (limit {limit})")
    if checked == 0:
        sys.exit("no files matched: run from inside the repository")
    print(f"{checked} files checked, {len(long)} over {limit} lines")
    return 1 if long else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
