#!/bin/sh
# Prints the MD5 of the stream for a fixed set of cells, two camera clips and a generated
# scrolling screen (WP9: optimisations that keep the decision logic must keep these
# byte-identical); crf23 runs rate control and AQ.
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
# cells <name> <y4m>: every preset and rate of one clip.
cells() {
  for preset in ultrafast superfast veryfast; do
    for qp in 22 30 crf23 0; do
      if [ -z "${WP9_THREADS:-}" ]; then
        "$D" "$2" 20 "$preset" "$qp" "$T/s.264" > /dev/null
        echo "$1 $preset $qp $(digest "$T/s.264")"
      else
        for t in $WP9_THREADS; do
          AVOCET_THREADS="$t" "$D" "$2" 20 "$preset" "$qp" "$T/s.264" > /dev/null
          echo "$1 $preset $qp t=$t $(digest "$T/s.264")"
        done
      fi
    done
  done
}
for clip in pedestrian_area_1080p25_300f fourpeople_720p60_300f; do
  cells "$clip" "$M/$clip.y4m"
done
# A picture that scrolls, so that a change to how scrolls are coded shows in the gate: the
# generated screen share (its text scrolls through all twenty frames), made here, not fetched.
python3 "$(dirname "$0")/ci/gen_screen.py" "$T/screen.y4m" 20
cells screen_share_generated "$T/screen.y4m"
