#!/usr/bin/env bash
# The identity gate (bench/wp9-identity.sh) of a change: the base's driver with the portable
# kernels is the reference, and the head's driver runs every cell at 1, 2, 4, 8 and 16 threads,
# with the portable kernels and with each table named. bench/ci/identity-compare.sh judges the
# streams: every preset gives the base's stream, except the presets in $DECLARED (proven by
# bench/ci/declared-changes.sh), which must give one stream per cell and change.
# Usage: [DECLARED="<presets>"] bench/ci/identity.sh <base driver> <head driver> <clips dir> <table>...
# (<clips dir> holds <clip>.y4m; tables are AVOCET_SIMD values, e.g. off avx2 sse4.1).
set -euo pipefail
base=$1 head=$2
export AVOCET_MEDIA_DIR=$3 WP9_THREADS="1 2 4 8 16"
shift 3
here=$(dirname "$0")
out=$(mktemp -d)
AVOCET_SIMD=off WP9_DRIVER=$base sh "$here/../wp9-identity.sh" > "$out/base.txt"
echo "reference: base, AVOCET_SIMD=off, $(wc -l < "$out/base.txt") streams"
for t in "$@"; do
  AVOCET_SIMD=$t WP9_DRIVER=$head sh "$here/../wp9-identity.sh" > "$out/head-$t.txt"
done
echo "declared stream changes: ${DECLARED:-none}"
heads=()
for t in "$@"; do heads+=("$out/head-$t.txt"); done
"$here/identity-compare.sh" "${DECLARED:-}" "$out/base.txt" "${heads[@]}"
