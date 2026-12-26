#!/usr/bin/env bash
# The identity gate (bench/wp9-identity.sh) of a change: the base's driver with the portable
# kernels is the reference, and the head's driver must give the same stream in every cell, at
# 1, 2, 4, 8 and 16 threads, with the portable kernels and with each table named.
# Usage: bench/ci/identity.sh <base driver> <head driver> <clips dir> <table>...
# (<clips dir> holds <clip>.y4m; tables are AVOCET_SIMD values, e.g. off avx2 sse4.1).
set -euo pipefail
base=$1 head=$2
export AVOCET_MEDIA_DIR=$3 WP9_THREADS="1 2 4 8 16"
shift 3
here=$(dirname "$0")
out=$(mktemp -d)
AVOCET_SIMD=off WP9_DRIVER=$base sh "$here/../wp9-identity.sh" > "$out/base.txt"
echo "reference: base, AVOCET_SIMD=off, $(wc -l < "$out/base.txt") streams"
fail=0
for t in "$@"; do
  AVOCET_SIMD=$t WP9_DRIVER=$head sh "$here/../wp9-identity.sh" > "$out/head-$t.txt"
  if cmp -s "$out/base.txt" "$out/head-$t.txt"; then
    echo "head, AVOCET_SIMD=$t: every stream equals the reference"
  else
    echo "::error::head, AVOCET_SIMD=$t: streams differ from the reference in these cells (clip preset qp threads):"
    diff "$out/base.txt" "$out/head-$t.txt" | sed -n 's/^> \(.*\) [0-9a-f]*$/  \1/p' | sort -u
    fail=1
  fi
done
exit $fail
