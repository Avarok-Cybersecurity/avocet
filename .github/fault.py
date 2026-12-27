"""Experiment control only: applies a deliberate fault to a file, as (old, new) pairs that
must each occur exactly once."""

import sys

path, pairs = sys.argv[1], sys.argv[2:]
assert pairs and len(pairs) % 2 == 0, "pairs of old and new text"
text = open(path).read()
for old, new in zip(pairs[::2], pairs[1::2]):
    assert text.count(old) == 1, f"{old!r} occurs {text.count(old)} times"
    text = text.replace(old, new)
open(path, "w").write(text)
