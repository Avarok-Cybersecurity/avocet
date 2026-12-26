#!/usr/bin/env bash
# Installs the black-box tools of the CI benchmark: x264 (the distro or Homebrew package) and
# an FFmpeg with both libvmaf and the xpsnr filter. Linux: a pinned static build (BtbN
# FFmpeg-Builds, a month-end autobuild that the project keeps, FFmpeg n9.1, checked by SHA-256);
# Ubuntu's own ffmpeg has no libvmaf. macOS: Homebrew's ffmpeg. Writes FFMPEG_SOURCE to
# $GITHUB_ENV and puts the static build on $GITHUB_PATH.
set -euo pipefail

STATIC_URL=https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-linux64-gpl-9.1.tar.xz
STATIC_SHA256=1baa4ab43583a6c9882e7c7e61ed3bf16f8f09254c9a4265d616c30fe1fdf173

# Both quality filters must be there: libvmaf (VMAF, PSNR, SSIM) and xpsnr (XPSNR).
has_filters() {
  local list
  list=$("$1" -hide_banner -filters 2>/dev/null)
  grep -qw libvmaf <<<"$list" && grep -qw xpsnr <<<"$list"
}

case "$(uname -s)" in
  Linux)
    sudo apt-get update -q
    sudo apt-get install -y -q --no-install-recommends x264 time  # time: GNU time, peak memory
    dir="$RUNNER_TEMP/ffmpeg-static"
    mkdir -p "$dir"
    curl -sSL --fail --retry 5 -o "$dir/ffmpeg.tar.xz" "$STATIC_URL"
    echo "$STATIC_SHA256  $dir/ffmpeg.tar.xz" | sha256sum -c -
    tar -xJf "$dir/ffmpeg.tar.xz" -C "$dir" --strip-components 2 --wildcards '*/bin/*'
    has_filters "$dir/ffmpeg" || { echo "static ffmpeg lacks libvmaf or xpsnr" >&2; exit 1; }
    echo "$dir" >> "$GITHUB_PATH"
    echo "FFMPEG_SOURCE=static $STATIC_URL; x264 package $(dpkg-query -W -f='${Version}' x264)" >> "$GITHUB_ENV"
    ;;
  Darwin)
    brew install x264 ffmpeg
    has_filters ffmpeg || { echo "Homebrew ffmpeg lacks libvmaf or xpsnr" >&2; exit 1; }
    echo "FFMPEG_SOURCE=homebrew ffmpeg $(brew list --versions ffmpeg | cut -d' ' -f2); x264 $(brew list --versions x264 | cut -d' ' -f2)" >> "$GITHUB_ENV"
    ;;
  *)
    echo "unsupported runner $(uname -s)" >&2
    exit 1
    ;;
esac
