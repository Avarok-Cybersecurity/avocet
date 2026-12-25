# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `avocet-core`: a `no_std` + `alloc` H.264/AVC encoder core with no `unsafe` code and no I/O:
  I and P frames (P16x16 to P8x8, P_Skip, up to 16 reference frames), CAVLC and CABAC, intra
  4x4 and 16x16 prediction, deblocking and slices. No B-frames: every frame is returned by the
  call that encoded it.
- Rate control: CQP, CRF, ABR and VBV; keyframe interval, minimum keyframe interval and scene
  cuts; automatic profile and level selection.
- Inputs: 4:2:0 8-bit (I420, YV12, NV12, NV21) natively; packed RGB, BGR and BGRA converted to
  4:2:0 BT.709.
- `avocet`: a drop-in replacement for the `x264` crate 0.5.0 API (`x264 = { package = "avocet",
  version = "0.1" }`), plus additive `avocet::ext` items.
- `avocet-cli`: an `avocet` binary accepting the commonly used subset of the x264 0.165 command
  line, with y4m and raw input and Annex B output.
- `@avarok/avocet`: a WebAssembly package for browsers and Node.js.
- `avocet-simd`: NEON (aarch64) and SSE4.1/AVX2 (x86_64) kernels for SAD, SATD, the 8x8
  residual transform and quantisation, motion compensation and 4x4 reconstruction, chosen at
  run time (`AVOCET_SIMD=off|force|neon|sse4.1|avx2`); output is identical with every choice.
  It is the only crate with `unsafe` code.
- Conformance tests: streams decode bit-exactly to avocet's own reconstruction in FFmpeg's and
  OpenH264's decoders.
- wasm package: optional `tune`, `aqMode` and `aqStrength` options, checked as the CLI checks
  `--tune`, `--aq-mode` and `--aq-strength` (a second psy tune is an error, code
  `unknown-tune` for an unknown name); omitted, the stream is unchanged.

### Changed

- Pictures no other picture predicts from (B pictures; every picture at keyint 1) are deblocked
  only when the reconstruction is read: `ext` `Setup::reconstruction(true)`, PSNR or SSIM, or
  the CLI's `--dump-yuv`. The stream is unchanged. `Encoder::reconstruction()` and
  `Flush::reconstruction()` now return `Result<Frame, ReconstructionNotRequested>`.
- The release profile uses fat LTO and one codegen unit (streams unchanged); the `avocet`
  crate documentation shows the same settings for projects that depend on it.
- The psy tunes set adaptive quantisation as x264 does (spec 03 §4): `psnr` turns it off,
  `ssim` on, and `animation`, `grain` and `stillimage` set its strength (0.6, 0.5, 1.2);
  explicit `--aq-mode` and `--aq-strength` still win. Streams without a psy tune are unchanged.
- Deblocking: NEON and SSE4.1 edge kernels (luma and chroma, every bS) and the boundary
  strengths of a macroblock computed together; output unchanged.
- Motion search: the integer search starts from the best of its candidates (the predicted
  vector, the skip or direct vector, zero, and the left, top, top-right and top-left
  neighbours' vectors) wherever it lies within the stream's limits, and descends within the
  range around that start instead of around the predicted vector; the range is 32 samples in
  every preset (was 16, 24 at veryslow and placebo). Large motion that the predicted vector
  lags behind is now found: lower bitrate at equal quality, most on handheld and 2160p
  footage, at no more instructions per macroblock. Streams change.

[Unreleased]: https://github.com/Avarok-Cybersecurity/avocet/commits/main

