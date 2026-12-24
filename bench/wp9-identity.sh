#!/bin/sh
# Prints the MD5 of the stream for a fixed set of cells (WP9: optimisations that keep the
# decision logic must keep these byte-identical); crf23 runs rate control and AQ.
# Usage: [WP9_DRIVER=<driver>] bench/wp9-identity.sh > ids.txt  (qp 0 is lossless, round 3)
set -eu
D="${WP9_DRIVER:-$(dirname "$0")/drivers/avocet/target/release/avocet-bench-driver}"
M="${AVOCET_MEDIA_DIR:-$HOME/avarok/avocet-media}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
for clip in pedestrian_area_1080p25_300f fourpeople_720p60_300f; do
  for preset in ultrafast superfast veryfast; do
    for qp in 22 30 crf23 0; do
      "$D" "$M/$clip.y4m" 20 "$preset" "$qp" "$T/s.264" > /dev/null
      echo "$clip $preset $qp $(md5 -q "$T/s.264")"
    done
  done
done
