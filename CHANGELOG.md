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
- Conformance tests: streams decode bit-exactly to avocet's own reconstruction in FFmpeg's and
  OpenH264's decoders.

[Unreleased]: https://github.com/Avarok-Cybersecurity/avocet/commits/main
