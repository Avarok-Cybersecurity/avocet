# avocet — x264 compatibility specification

This folder describes the **interface and observable behaviour** of x264 (the H.264/AVC
encoder library and CLI), of the `x264` Rust crate, and of FFmpeg's `libx264` wrapper.
Avocet is an independent pure-Rust H.264 encoder (MIT OR Apache-2.0). Its implementers
build from this spec plus the ITU-T H.264 standard.

## Files

| File | Contents |
|---|---|
| [01-rust-api.md](01-rust-api.md) | Every public item of the `x264` crate 0.5.0, with signatures, ownership, panics, errors and observed behaviour. The C API concepts behind it. FFmpeg AVOptions. A COMPAT row per public item. |
| [02-cli.md](02-cli.md) | The MVP subset of the `x264` CLI: syntax, defaults, clamping, error messages, exit codes, stderr format. |
| [03-presets-tunes.md](03-presets-tunes.md) | What every preset, tune and profile sets, both as documented and as recorded in real encodes. Automatic profile choice. |
| [04-bitstream-observations.md](04-bitstream-observations.md) | NAL order, SPS/PPS/VUI/slice-header values per realtime preset, slices and threads, the SEI x264 writes, automatic level choice, lossless signalling. |
| [05-rate-control.md](05-rate-control.md) | CQP/CRF/ABR/VBV semantics. QP behaviour of the first frames. Bitrate vs CRF. Bitrate-mode accuracy, and its dependence on threading. |
| [06-performance.md](06-performance.md) | Baseline fps, bitrate, PSNR, SSIM and VMAF on this machine for 5 presets × threads auto/1 × 2 resolutions × CRF/CBR, plus lossless. |
| [07-test-material.md](07-test-material.md) | The fixed 4-clip test set (licences, SHA-256, regeneration commands). The H.264.1 conformance resources. Avocet's encoder-side bit-exactness check. |
| [08-standard-pointers.md](08-standard-pointers.md) | Which H.264 edition to use, and clause/table pointers for everything in MVP scope. |
| [SOURCES.md](SOURCES.md) | Every source consulted, and every black-box command run. |
| [data/x264-baseline.jsonl](data/x264-baseline.jsonl) | Raw measurements: 216 rows, one per encode. |

## Versions observed

| Component | Version |
|---|---|
| x264 CLI and libx264 | `x264 0.165.3222 b35605a`: core 165, build `X264_BUILD 165`, r3222, built Jun 8 2025 with clang 21. Configuration `--chroma-format=all`, bit depths 8/10. Licence GPL-2.0-or-later. Homebrew, `/opt/homebrew/bin/x264`. No lavf, ffms, GPAC or L-SMASH (so no `.mp4` output and no non-y4m container input). CPU caps used: ARMv8 NEON DotProd I8MM. |
| FFmpeg / ffprobe | `ffmpeg version 9.1` (Homebrew 9.1_1), `--enable-libx264 --enable-libvmaf --enable-gpl --enable-version3`. Not built with libopenh264. |
| `x264` crate | 0.5.0 (2022-12-04, MIT, github.com/quadrupleslap/x264). It depends on `x264-sys` 0.2.x (latest 0.2.3). |
| H.264 standard | Rec. ITU-T H.264 (V16) (06/2026). Conformance: Rec. ITU-T H.264.1 (02/2016). |
| Machine | Apple M3 Max, 16 cores (12P+4E), 64 GB, macOS 27.2 |
| Date | 2026-12-23 |

## Clean-room statement

This specification was written by a spec author who was allowed to consult only these:

- public documentation, the help output of the installed binaries (`x264 --help`,
  `--longhelp`, `--fullhelp`, `ffmpeg -h encoder=libx264`), and changelog and crate
  metadata;
- the installed public header `x264.h` and `x264_config.h`, read for names, struct fields,
  constants and their documented meaning only;
- the docs.rs rustdoc pages (signatures and doc text) of the `x264` and `x264-sys` crates;
- published standards (ITU-T H.264 and H.264.1);
- black-box behaviour: running the installed `x264`, `ffmpeg` and `ffprobe` binaries, and a
  throwaway program calling the `x264` crate's documented API, then recording inputs and
  outputs.

The spec author did **not** read any implementation source:
- no x264 `.c`, `.asm` or `.S` files, git repository, tarball or build tree;
- no implementation source of the `x264` or `x264-sys` crates;
- no source of FFmpeg's libx264 wrapper.

Nothing in these files is copied from any source code. The prose is our own. Only option
names, API identifiers, constants and quoted log or error strings, which are part of the
observable interface, appear verbatim.

Nothing here describes internal algorithms of x264 beyond what its public documentation
states. Where a behaviour is reported, it is the measured input→output relationship.
Avocet's implementers must not consult x264 sources either. Questions not answered here go
back to the spec side as new black-box experiments.

This statement is about the specification. The implementation later also drew on design
notes written from a reading of x264's source: they informed the macroblock pipeline and
threading design (`docs/design/23-mb-pipeline.md` and its parts 23a and 23b). No x264 code
was copied, and avocet's licence is unchanged (`NOTICE`).

## What could not be determined (black-box limits)

- The library-level default of `b_repeat_headers`. The CLI and the Rust crate both repeat
  SPS/PPS before every IDR, but whether the bare `x264_param_default` does so was not
  isolated. Avocet should repeat headers by default.
- Exact x264 internals (lookahead heuristics, the AQ formula, the mbtree algorithm, the
  scene-cut metric, VBV prediction). They are deliberately out of scope; avocet designs its
  own.
- Interlaced/MBAFF/PAFF, 4:2:2/4:4:4, 10-bit, `--open-gop`, `--intra-refresh`, 2-pass and
  zones were not exercised beyond their documented descriptions.
- `.mp4` output and lavf/ffms input. This build lacks them.
- OpenH264 cross-decoding. No OpenH264 binary is installed on this machine (07 §3 says how
  to add it).
- Behaviour on x86 (all numbers are AArch64/NEON).
