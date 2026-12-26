#!/bin/sh
# Prints the MD5 of the stream for a fixed set of cells (WP9: optimisations that keep the
# decision logic must keep these byte-identical); crf23 runs rate control and AQ.
# Usage: [WP9_DRIVER=<driver>] [WP9_THREADS="1 2 4 8 16"] bench/wp9-identity.sh > ids.txt
# (qp 0 is lossless, round 3). WP9_THREADS runs every cell at each thread count
# (AVOCET_THREADS, design 23b.3's identity gate) and tags its lines with t=<n>; unset, the
# driver's one thread and the original lines.
set -eu
D="${WP9_DRIVER:-$(dirname "$0")/drivers/avocet/target/release/avocet-bench-driver}"
M="${AVOCET_MEDIA_DIR:-$HOME/avarok/avocet-media}"
T="$(mktemp -d)"
# BSD md5 on macOS, md5sum elsewhere.
if command -v md5 > /dev/null; then digest() { md5 -q "$1"; }; else digest() { md5sum "$1" | cut -d' ' -f1; }; fi
trap 'rm -rf "$T"' EXIT
for clip in pedestrian_area_1080p25_300f fourpeople_720p60_300f; do
  for preset in ultrafast superfast veryfast; do
    for qp in 22 30 crf23 0; do
      if [ -z "${WP9_THREADS:-}" ]; then
        "$D" "$M/$clip.y4m" 20 "$preset" "$qp" "$T/s.264" > /dev/null
        echo "$clip $preset $qp $(digest "$T/s.264")"
      else
        for t in $WP9_THREADS; do
          AVOCET_THREADS="$t" "$D" "$M/$clip.y4m" 20 "$preset" "$qp" "$T/s.264" > /dev/null
          echo "$clip $preset $qp t=$t $(digest "$T/s.264")"
        done
      fi
    done
  done
done
