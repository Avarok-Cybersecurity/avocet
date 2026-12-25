# Contributing to avocet

Thanks for helping. Bug reports with a reproducing clip or program, decoder-mismatch reports,
benchmark results from other machines, and fixes are all welcome.

## Ground rules

- **Clean room.** avocet is an independent implementation. Do not copy, paraphrase or consult
  the source code of x264, FFmpeg's encoders or decoders (libavcodec, including its libx264
  wrapper), or any other GPL- or LGPL-licensed codec when writing code here. Inputs are
  `docs/spec/`, `docs/design/`, the ITU-T H.264 standard (V16, 06/2026) and permissively
  licensed projects' documentation. Design notes written from a reading of x264's source
  informed parts of the implementation (the macroblock pipeline and threading design,
  `docs/design/23*`); no x264 code was copied, and the licence is unchanged (`NOTICE`).
  Running the x264 and ffmpeg binaries as black boxes is fine. If you have read any of that
  source recently, say so in the PR and limit yourself to tests and documentation.
- **No `unsafe` in `avocet-core`.** It has `#![forbid(unsafe_code)]`; CI checks it. The only
  `unsafe` code is in `avocet-simd`'s `neon` and `x86` modules (DESIGN D13): every block has a
  `// SAFETY:` note, and every kernel a differential test against its portable form. The other
  crates follow the rules in `docs/design/02-architecture.md`.
- **Files stay at or under 250 lines.** Split along a real seam; the line guard enforces it.
- **Tests first, with negative controls.** A bug fix starts with a failing test. A new check is
  shown to fail once (break the code, watch the test go red, restore) and the PR says how.
- **Compatibility.** Behaviour follows `docs/spec/` and `docs/COMPAT.md`. A deliberate
  difference from the `x264` crate 0.5.0 or the x264 CLI needs a row in `docs/COMPAT.md` and a
  named test.
- **Reproducible output.** The bitstream depends only on parameters and input, never on thread
  count or timing.

## Before you open a pull request

```sh
export CARGO_BUILD_JOBS=4
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo doc --workspace --no-deps --all-features
bash scripts/guards.sh   # the line guard and the other repository checks
```

Conformance tests decode avocet's streams with FFmpeg's decoder (the `ffmpeg` binary must be on
`PATH`) and with OpenH264 through the `openh264` crate. Benchmarks (`bench/`) are optional for
most changes; if you claim a speed-up, include the JSON lines from `bench/` for before and after,
run on the same idle machine, with bitrate and quality beside the speed.

## Licence

avocet is licensed under either of MIT or Apache-2.0 at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in avocet by you, as defined in
the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or
conditions.

Contributing code does not grant, and avocet's licence does not convey, any licence to
third-party patents on the H.264 standard; see `NOTICE`.
