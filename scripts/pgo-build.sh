#!/usr/bin/env bash
# Builds a binary of this repository with profile-guided optimisation: an instrumented build, the
# training encodes, and the build that uses their profile. The streams are the plain build's.
#
#   scripts/pgo-build.sh <Cargo.toml of the binary's package> <binary> <target dir> <training command>
#
# The training command runs once per SIMD tier of this machine (`auto`: its best), with the
# instrumented binary's path in PGO_BIN and the tier in AVOCET_SIMD: a tier that never trains
# would be laid out as code that never runs. It must cover every preset the binary is meant to
# be fast at. Do not train on the clips a benchmark judges the binary by. Prints the binary's
# path.
set -euo pipefail
[ $# = 4 ] || { sed -n '2,13p' "$0" >&2; exit 2; }
manifest=$1 bin=$2 target=$3 train=$4

host=$(rustc -vV | sed -n 's/^host: //p')
profdata="$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata"
[ -x "$profdata" ] || { echo "no llvm-profdata: rustup component add llvm-tools" >&2; exit 1; }
case $host in
  x86_64-*) tiers="auto avx2 sse4.1 off" ;;
  aarch64-*) tiers="auto neon off" ;;
  *) tiers="off" ;;
esac

raw=$target/pgo-raw
merged=$target/pgo.profdata
[ ! -e "$raw" ] || { echo "$raw exists: use a fresh target dir" >&2; exit 1; }
mkdir -p "$raw"
raw=$(cd "$raw" && pwd)
merged=$(cd "$target" && pwd)/pgo.profdata

# `--target` keeps the flags away from build scripts and proc macros.
build() { # <kind> <flag>
  RUSTFLAGS="$2" cargo build --release --locked --manifest-path "$manifest" --bin "$bin" \
    --target "$host" --target-dir "$target/$1" >&2
}
build instrumented "-Cprofile-generate=$raw"
for tier in $tiers; do
  PGO_BIN="$target/instrumented/$host/release/$bin" AVOCET_SIMD=$tier bash -euc "$train" >&2
done
"$profdata" merge -o "$merged" "$raw"
build optimised "-Cprofile-use=$merged"
echo "$target/optimised/$host/release/$bin"
