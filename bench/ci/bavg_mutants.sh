#!/usr/bin/env bash
# Each mutation of the B prediction must fail its test: a test failure, not a build failure.
set -uo pipefail
F=crates/avocet-core/src/analysis/bpred.rs
B=crates/avocet-core/src/analysis/bmb.rs
unit="-p avocet-core --test bpred"
conf="-p avocet-harness --test conformance_b"
bad=0
try() { # name file test old new
  python3 - "$2" "$4" "$5" <<'P' || { echo "NOT APPLIED $1"; bad=1; return; }
import sys
p, a, b = sys.argv[1:]
s = open(p).read()
assert a in s, a
open(p, "w").write(s.replace(a, b, 1))
P
  # shellcheck disable=SC2086
  cargo test --locked $3 > m.log 2>&1
  if grep -q "test result: FAILED" m.log; then echo "caught   $1: $(grep -m1 "^test .*FAILED" m.log)"; else echo "SURVIVED OR UNBUILT $1"; tail -20 m.log; bad=1; fi
  git checkout -q -- "$2"; touch "$2"
}
for t in "$unit" "$conf"; do
  # shellcheck disable=SC2086
  cargo test --locked $t > m.log 2>&1 || { echo "BASELINE RED: $t"; tail -30 m.log; exit 1; }
  echo "unmutated, green: $t: $(grep "test result" m.log)"
done
try "luma averages list 0 with itself" $F "$unit" "s0, stride0, s1, stride1" "s0, stride0, s0, stride0"
try "luma strides swapped" $F "$unit" "s0, stride0, s1, stride1" "s0, stride1, s1, stride0"
try "Cr from Cb" $F "$unit" "p.map(|p| &p.cr)" "p.map(|p| &p.cb)"
try "quadrant column ignored" $F "$unit" "n * py + px, motion" "n * py, motion"
try "one vector for all quadrants" $F "$unit" "m.iter().all(|b| b == &m[0])" "m.iter().all(|b| b.l0 == m[0].l0)"
try "list 1 alone read as list 0's vector" $F "$unit" "[None, Some(p)] => predict_luma(p, a, m.l1.mv" "[None, Some(p)] => predict_luma(p, a, m.l0.mv"
try "winning average not kept" $B "$conf" "out.recon.y = bi_luma" "()"
try "winning one-list luma not predicted" $B "$conf" "Some(_) => bpred::luma(lists, x0, y0, &motion, &mut out.recon.y, &ap.kernels)" "Some(_) => {}"
exit $bad
