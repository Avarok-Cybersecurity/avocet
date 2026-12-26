#!/usr/bin/env bash
# Builds the x264 command-line encoder with symbols and line tables, its assembly enabled (nasm),
# from a VideoLAN source archive pinned by commit and SHA-256.
#   bench/profile/build-x264.sh <build dir>     (the binary is <build dir>/x264)
# The directory name should contain "x264-src": bench/profile/areas.py recognises x264's debug
# paths by it.
set -euo pipefail

COMMIT=b35605ace3ddf7c1a5d67a2eb553f034aef41d55  # branch "stable", 2025-06-08
URL="https://code.videolan.org/videolan/x264/-/archive/$COMMIT/x264-$COMMIT.tar.bz2"
SHA256=6eeb82934e69fd51e043bd8c5b0d152839638d1ce7aa4eea65a3fedcf83ff224

dir="$1"
mkdir -p "$dir"
curl -sSL --fail --retry 5 -o "$dir.tar.bz2" "$URL"
echo "$SHA256  $dir.tar.bz2" | sha256sum -c -
tar -xjf "$dir.tar.bz2" -C "$dir" --strip-components 1
cd "$dir"
./configure --bit-depth=8 --disable-opencl --disable-lavf --disable-swscale --disable-ffms \
  --disable-gpac --disable-lsmash --extra-cflags=-g --extra-asflags=-g
# The compiler's messages quote source lines; they are not shown.
make -j"$(nproc)" x264 >/dev/null 2>&1 || { echo "x264 build failed (messages suppressed)" >&2; exit 1; }
./x264 --version
