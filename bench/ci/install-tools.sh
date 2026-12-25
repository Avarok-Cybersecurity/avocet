#!/usr/bin/env bash
# Installs the black-box tools of the CI benchmark: x264 (the distro or Homebrew package) and
# an FFmpeg with libvmaf. Linux: Ubuntu's ffmpeg if it has libvmaf, otherwise a pinned static
# build (johnvansickle.com, FFmpeg 6.0.1, checked by SHA-256). Writes FFMPEG_SOURCE to
# $GITHUB_ENV and puts the static build on $GITHUB_PATH when used.
set -euo pipefail

STATIC_URL=https://johnvansickle.com/ffmpeg/old-releases/ffmpeg-6.0.1-amd64-static.tar.xz
STATIC_SHA256=28268bf402f1083833ea269331587f60a242848880073be8016501d864bd07a5

has_vmaf() { "$1" -hide_banner -buildconf 2>/dev/null | grep -q -- --enable-libvmaf; }

case "$(uname -s)" in
  Linux)
    sudo apt-get update -q
    sudo apt-get install -y -q --no-install-recommends x264 ffmpeg
    if has_vmaf ffmpeg; then
      echo "FFMPEG_SOURCE=apt ffmpeg $(dpkg-query -W -f='${Version}' ffmpeg)" >> "$GITHUB_ENV"
    else
      dir="$RUNNER_TEMP/ffmpeg-static"
      mkdir -p "$dir"
      curl -sS --fail --retry 5 -o "$dir/ffmpeg.tar.xz" "$STATIC_URL"
      echo "$STATIC_SHA256  $dir/ffmpeg.tar.xz" | sha256sum -c -
      tar -xJf "$dir/ffmpeg.tar.xz" -C "$dir" --strip-components 1
      has_vmaf "$dir/ffmpeg" || { echo "static ffmpeg lacks libvmaf" >&2; exit 1; }
      echo "$dir" >> "$GITHUB_PATH"
      echo "FFMPEG_SOURCE=static $STATIC_URL (apt ffmpeg lacks libvmaf)" >> "$GITHUB_ENV"
    fi
    echo "x264 package: $(dpkg-query -W -f='${Version}' x264)"
    ;;
  Darwin)
    brew install x264 ffmpeg
    has_vmaf ffmpeg || { echo "Homebrew ffmpeg lacks libvmaf" >&2; exit 1; }
    echo "FFMPEG_SOURCE=homebrew ffmpeg $(brew list --versions ffmpeg | cut -d' ' -f2); x264 $(brew list --versions x264 | cut -d' ' -f2)" >> "$GITHUB_ENV"
    ;;
  *)
    echo "unsupported runner $(uname -s)" >&2
    exit 1
    ;;
esac
