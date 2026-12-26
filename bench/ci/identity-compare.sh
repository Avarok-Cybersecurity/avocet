#!/usr/bin/env bash
# The identity rules over stream digests (lines "clip preset qp t=N digest", from
# bench/wp9-identity.sh). Usage: identity-compare.sh "<changed presets>" <base.txt> <head-TABLE.txt>...
# - A preset not in <changed presets> must give the base's stream in every cell, with every table.
# - A preset in it must give one stream per cell (clip, qp) at every thread count and with every
#   table, and that stream must differ from the base's in at least one cell: a declared change
#   that changes nothing is a stale declaration.
set -euo pipefail
presets=$1 base=$2
changed=" $presets "
shift 2
fail=0
for f in "$@"; do
  t=$(basename "$f" .txt); t=${t#head-}
  bad=$(awk -v changed="$changed" 'NR == FNR { if (index(changed, " " $2 " ") == 0) want[$1 " " $2 " " $3 " " $4] = $5; next }
    ($1 " " $2 " " $3 " " $4) in want { k = $1 " " $2 " " $3 " " $4; seen[k] = 1; if (want[k] != $5) print "  " k }
    END { for (k in want) if (!(k in seen)) print "  " k " (missing)" }' "$base" "$f" | sort -u)
  if [ -n "$bad" ]; then
    echo "::error::AVOCET_SIMD=$t: streams differ from the base in these cells (clip preset qp threads):"
    echo "$bad"
    fail=1
  else
    echo "AVOCET_SIMD=$t: every undeclared preset gives the base's stream"
  fi
done
for p in $presets; do
  split=$(awk -v p="$p" '$2 == p { k = $1 " " $2 " " $3; if (k in d && d[k] != $5) bad[k] = 1; d[k] = $5 } END { for (k in bad) print "  " k }' "$@" | sort -u)
  if [ -n "$split" ]; then
    echo "::error::$p (declared): the head is not self-identical across threads and tables in these cells (clip preset qp):"
    echo "$split"
    fail=1
    continue
  fi
  moved=$(awk -v p="$p" 'NR == FNR { if ($2 == p) b[$1 " " $3 " " $4] = $5; next } $2 == p && ($1 " " $3 " " $4) in b && b[$1 " " $3 " " $4] != $5 { n++ } END { print n + 0 }' "$base" "$@")
  if [ "$moved" = 0 ]; then
    echo "::error::$p is declared as changed, but every one of its streams equals the base's"
    fail=1
  else
    echo "$p (declared): self-identical across threads and tables; $moved cell results differ from the base"
  fi
done
exit $fail
