# Security Policy

## Supported versions

| Version | Supported |
|---|---|
| default branch (`main`) | yes |
| 0.1.x | yes |
| anything else | no |

Security fixes ship in a patch release of the latest 0.1.x version.

## Reporting a vulnerability

Please report privately, not in a public issue: open a private security advisory at
<https://github.com/Avarok-Cybersecurity/avocet/security/advisories/new>.

Include the avocet version or commit, the Rust version (or the npm package version for
`@avarok/avocet`), the parameters in use, and a minimal program or input file that shows the
problem. Expect an acknowledgement within a few days. Fixes are developed privately and
disclosed with the patched release, crediting the reporter unless you prefer otherwise.

## Threat model

avocet is an encoder: it takes raw frames and parameters and produces an H.264 bitstream. It
parses no untrusted bitstreams. `avocet-core` performs no I/O and contains no `unsafe` code
(`#![forbid(unsafe_code)]`, checked in CI). The native SIMD kernels in `avocet-simd` are the
only `unsafe` code (NEON, SSE4.1 and AVX2 intrinsics); their loads and stores are checked
against the slices they read and write, and a memory-safety bug there is in scope.

**Untrusted input** is everything a caller passes in: frame dimensions, strides, plane sizes,
colourspaces, timestamps and every encoder parameter (presets, rate-control values, VUI fields,
command-line options), in any combination, including values outside documented ranges.

**In scope:**

- undefined behaviour or memory unsafety of any kind, through any API, including the
  `*_unchecked` entry points (avocet validates where the `x264` crate does not);
- a panic other than the ones the API documents (for example `Image::new` with invalid planes,
  `Data::unit` out of range, `Encoder::encode` on a size or format mismatch);
- a hang, or unbounded memory growth, on any finite input;
- the CLI's input parsing: the y4m header and frame parser, raw-input sizing and argument
  parsing. This is avocet's parsing surface for untrusted files and is fuzzed (`fuzz/`);
- the WebAssembly package (`@avarok/avocet`) trapping on input the JavaScript API accepts.

**Out of scope:**

- the quality or bitrate of the output, and decoder-side behaviour of other software;
- resource use that is proportional to the requested work (very large frames, very many frames);
- behaviour that matches the `x264` crate 0.5.0 or the x264 CLI and is documented in
  `docs/COMPAT.md`;
- patent questions (see `NOTICE`).
