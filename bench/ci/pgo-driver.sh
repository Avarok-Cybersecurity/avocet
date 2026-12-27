#!/usr/bin/env bash
# The avocet bench driver built with a profile (scripts/pgo-build.sh), and proof that its streams
# are the plain build's.
#
#   bench/ci/pgo-driver.sh <plain driver> <empty work dir>
#
# Trains on short cuts of three clips and on two fades made from them (fades use weighted
# prediction, which no other training clip does; without them that code is laid out as cold and
# sintel's trailer encodes 9 to 13 % slower at ultrafast). None is a standard clip, which the
# benchmarks judge by, or a held-out one. Prints the driver's path.
set -euo pipefail
[ $# = 2 ] || { sed -n '2,11p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
plain=$1 work=$2
[ -x "$plain" ] || { echo "no plain driver at $plain" >&2; exit 2; }
export PGO_CLIPS=$work/clips
mkdir -p "$PGO_CLIPS"
python3 - "$root/bench/ci" "$PGO_CLIPS" <<'PY'
import sys
sys.path.insert(0, sys.argv[1])
from clips import CLIPS, headline
from fetch_clips import fetch

for clip, n in (("wikipedia_1080p30", 16), ("johnny_720p60", 24), ("shaky_baseball_2160p60", 6)):
    c = CLIPS[clip]
    if c["held_out"] or clip in headline("standard"):
        sys.exit(f"{clip} judges the encoder: not for training")
    fetch(c["url"], c["width"], c["height"], c["first_frame"], n, f"{sys.argv[2]}/{clip}_{n}.y4m")
PY
ffmpeg -v error -i "$PGO_CLIPS/johnny_720p60_24.y4m" -vf fade=in:0:20 -pix_fmt yuv420p "$PGO_CLIPS/fadein_24.y4m"
ffmpeg -v error -i "$PGO_CLIPS/shaky_baseball_2160p60_6.y4m" -vf scale=1920:1080,fade=out:0:6 -pix_fmt yuv420p "$PGO_CLIPS/fadeout_6.y4m"

# shellcheck disable=SC2016 # expanded by the training shell
driver=$("$root/scripts/pgo-build.sh" "$root/bench/drivers/avocet/Cargo.toml" avocet-bench-driver "$work/build" '
  for clip in "$PGO_CLIPS"/*.y4m; do
    n=${clip%.y4m}; n=${n##*_}
    for preset in ultrafast superfast veryfast; do
      for crf in 20 30; do
        for t in 1 4; do AVOCET_THREADS=$t "$PGO_BIN" "$clip" "$n" "$preset" "crf$crf" /dev/null; done
      done
    done
  done')

compared=0
for clip in "$PGO_CLIPS"/*.y4m; do
  n=${clip%.y4m} && n=${n##*_}
  for preset in ultrafast superfast veryfast; do
    for simd in auto off; do
      for t in 1 4; do
        for build in plain driver; do
          AVOCET_SIMD=$simd AVOCET_THREADS=$t "${!build}" "$clip" "$n" "$preset" crf25 "$work/$build.264" >&2
        done
        cmp "$work/plain.264" "$work/driver.264" >&2 || { echo "streams differ: $clip $preset $simd t$t" >&2; exit 1; }
        [ -s "$work/driver.264" ] || { echo "empty stream" >&2; exit 1; }
        compared=$((compared + 1))
      done
    done
  done
done
[ "$compared" = 60 ] || { echo "$compared of 60 streams compared" >&2; exit 1; }
echo "60 streams identical to the plain build's" >&2
echo "$driver"
