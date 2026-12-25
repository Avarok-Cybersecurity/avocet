# 24. Batch 2 record: bitstream-identical single-thread work

Batch 2 collects work that leaves every stream byte for byte as it was, one commit per step so
that each gain stays attributable. Speed is measured in CI (chapter 22's bench workflow, per
batch); nothing here is a timing result. Design context: chapter 23 (the macroblock pipeline),
whose section 23.9 bounds what the deblocking step may touch.

## 24.1 Deblocking: SIMD edge kernels, batched bS, early exits

**What.** Four kernel slots (`avocet_simd::{DeblockLumaFn, DeblockChromaFn}`): a horizontal and
a vertical luma edge of 16 sample sets, and a horizontal and a vertical edge of both chroma
planes at once (8 sets each, Cb in lanes 0-7 and Cr in 8-15, which share thresholds). One
`EdgeFilter` carries alpha, beta, and per 4-sample segment its bS and tC0; a kernel filters
each lane by its segment's bS (0 nothing, 1-3 the normal filter of 8.7.2.3, 4 the strong
filter of 8.7.2.4), so one call serves every edge. The portable kernels (`deblock/edge.rs`)
gather the sets lane-wise into `filter_lanes_tc` and are the reference; `filter_lanes` (tested
against the equations) is now that function with tC0 looked up from Table 8-17.

- **NEON** (`neon/deblock.rs`, `neon/edges.rs`): thresholds by `vabd`/`vclt` masks, the
  normal filter in u8 lanes (saturating clips; the delta in i16), the strong filter's averages
  widened to u16 with rounding narrows. Vertical luma edges go through an 8x16 byte transpose
  and back, vertical chroma edges through `vld4q`/`vst4q` on a 64-byte copy of the 16 rows.
- **SSE4.1** (`x86/dbk.rs`, `x86/dbk_io.rs`): the same filters with `psubusb` both ways for
  absolute differences, `pavgb` less the carried bit for the truncating average, `pblendvb`
  for the lane choice; unpack transposes for vertical luma edges, a byte shuffle plus a 4x4
  group transpose for vertical chroma edges. An edge is one 128-bit register, so the AVX2
  table uses these kernels.
- **Batched bS** (`deblock/batch.rs`, `mb_bs`): the 32 bS of a macroblock at once from its
  `EdgeMb` and its neighbours': intra as constants, coded blocks as one 16-bit mask per
  direction (shifts of the coded masks), and for one-list macroblocks the 16 block pairs'
  pictures and vectors compared in one loop. Blocks of B macroblocks that are neither intra
  nor coded fall back to `strength::bs`, the per-segment reference.
- **Early exits**: a macroblock whose 32 bS are all 0 returns before any threshold or sample
  is touched (a function of the records alone, as 23.9 asks); an edge returns when its bS are
  all 0 or its alpha or beta is 0 (`Thresholds::edge`); the existing whole-macroblock exit on
  alpha 0 at the largest QP stays.
- **Interface**: `deblock_mb` and `deblock_picture` take the kernel table as a trailing
  argument; `PictureJob`'s two wrappers pass `&self.analysis.kernels` (two lines in
  `encoder/job.rs`, the one change outside `deblock/` and the kernel slots; the wrappers'
  signatures and their callers in the `avocet` crate are unchanged). 23.9 is amended to say so.

**Tests.** `simd_kernels::deblock`: every ISA's four kernels against the portable ones, 2048
cases, parameters from the tables at any index and offsets and across the whole contract
(alpha and beta 0-255, tC0 0-25), bS mixed, all 4 and all 1-3, smooth samples so that the
filters engage, random and extreme samples, strides and offsets; exact-fit windows (for Miri)
and one-byte-short windows of either plane. `deblock_batch`: `mb_bs` against `strength::bs`
per segment, 4096 cases over intra, P and B macroblocks, coded masks, lists mapping indices to
shared or distinct pictures, vectors near the limit, neighbours absent. `deblock_edge`:
`Thresholds::edge` skips only edges that cannot change and otherwise filters as
`filter_lanes`. `deblock_picture`: whole pictures with every ISA equal the portable kernels.

## 24.2 Pictures nobody reads are not deblocked

A picture that no later picture predicts from (a B picture, or any picture at keyint 1) is read
by nothing in the encoder once coded, so its deblocking cannot change the stream. It is now
deblocked only when the caller reads reconstructions: `Recon::{Every, References}` is an
explicit argument of `CoreEncoder::new`, and the switch is one place, `PictureJob::filters()`
(with `deblocks()`), through which every schedule deblocks (sequential, the in-picture pool,
frame threads). The `avocet` crate asks for `Every` when `ext` `Setup::reconstruction(true)`,
PSNR or SSIM is set; the CLI sets it for `--dump-yuv`, the bench driver when it writes a reconstruction file. `Encoder::reconstruction()` (an avocet
addition, not part of the x264 crate's API) returns `Err(ReconstructionNotRequested)` without
the request. COMPAT Q43. The wasm package reads no reconstruction and codes with `References`.

**Tests.** `deblock_unread` (core): under both choices the same bytes per frame and the same
reconstruction of every reference picture, and at least one unreferenced picture left
unfiltered (B pictures at superfast, veryfast and medium; keyint 1). `deblock_unread`
(harness): through the `avocet` crate at 1-16 threads, frame threads and the VBV pool, B
pictures and keyint 1: the stream without the request equals the stream with it, the requested
reconstruction is what FFmpeg and OpenH264 output, and without the request
`reconstruction()` is an error; PSNR or SSIM alone read the filtered reconstruction.

## 24.3 LTO in the release profile

The workspace `release` profile had no LTO and 16 codegen units, while the bench driver (its own
workspace) builds with fat LTO and one unit, so the published CLI ran slower than the figures
measured for it. The research measured 4-7 % fewer cycles with fat LTO in its cells; the gain
is measured in CI. `release` now sets `lto = "fat"` and `codegen-units = 1`; `wasm` inherits
them and keeps only `panic = "abort"` (it set the same two before, so the module is byte for
byte the same). The `avocet` crate documentation shows the settings, since Cargo applies the
dependent's profile.

| `avocet-cli` release, aarch64 | LTO off, 16 units | thin, 16 units | fat, 1 unit |
|---|---|---|---|
| binary | 1,855,472 B | 1,600,112 B | 1,282,864 B |
| clean build, 4 jobs, load 34-46 | 8 s | 15 s | 17 s |

Build times are rough (a loaded machine); fat costs the release workflow seconds, not minutes.
Streams of the CLI built off and fat are identical (ultrafast, veryfast and medium, CRF 23).

## 24.4 Gates and controls (steps 24.1-24.3)

Run on aarch64 (macOS); x86_64 through the x86_64-apple-darwin target, which runs SSE4.1 but
not AVX2 there (CI's x86_64 runners cover AVX2).

| gate | result |
|---|---|
| workspace suite, `AVOCET_SIMD=force` (NEON) | 464 passed, 0 failed, 3 ignored |
| workspace suite, `AVOCET_SIMD=off` | 465 passed, 0 failed, 3 ignored |
| workspace suite, x86_64, `AVOCET_SIMD=sse4.1` | 463 passed; `fade_runs_and_decodes` builds its program for the host (aarch64), where an SSE4.1 request is refused, as it should be; it passes without the variable |
| Miri (`simd_kernels` exact-fit and bounds tests), portable and `+sse4.1,+avx2` | 5 passed each, among them both deblocking tests |
| identity: `bench/wp9-identity.sh`, 24 cells, against 2dc1f54 | identical with NEON and with SIMD off |
| decoders | FFmpeg and OpenH264 bit-exact in the harness (conformance, thread invariance, `deblock_unread`) |
| clippy `-D warnings` | native and x86_64 all targets; wasm32 libraries with and without `simd128` |
| rustfmt, `scripts/check-file-length.py` | clean; no file over 250 lines |

Negative controls (`bench/controls/batch-st-controls.py`, method of 07 7.3; each mutation
failed its test and the file was restored clean from `HEAD`):

- N1-N8 (NEON) and X1-X7 (SSE4.1): the luma tC (ap, aq), the strong filter's rounding, the
  chroma tC + 1, the weak p0 formula, the strong q0 choice, a dropped high half of a
  transposed row, the vertical chroma store, the chroma segment index, the 32-bit unpack
  order, the byte shuffle, the truncating average's carry: all caught by
  `simd_kernels::deblock`.
- B1-B4: the left neighbour's coded mask, the 4-quarter-sample vector limit, an intra
  neighbour's bS 4, the neighbour's own pictures: caught by `deblock_batch`.
- E1-E3: an edge skipped on its first segment's bS, a wrong tC0 column (`deblock_edge`), a
  macroblock exit that looks at one direction only (both decoders, `conformance_p`).
  A first E1 (`beta <= 1` for `beta == 0`) passed: Table 8-16 never gives beta 1, so that
  mutation changes nothing and was replaced.
- U1-U5: `filters()` ignoring the flag (core `deblock_unread`), the flag ignoring `Recon::Every`
  or ignoring references, PSNR/SSIM not requesting the reconstruction, `reconstruction()` not
  refusing (harness `deblock_unread`). `deblocks()` also tests the flag, but only to skip a
  walk `filters()` already makes a no-op, so no stream can show a mutation of it; a first U5
  ran against the compat suite, whose setup requests the reconstruction anyway, and passed, so
  the harness test now reads PSNR and SSIM runs without the request.

Shared files outside `deblock/` and the kernel slots: `encoder/job.rs` (two lines passing the
kernel table, step 1; the `filtered` flag, step 2), `encoder/context.rs`, `encoder/core.rs`,
`params/settings.rs` (step 2), the `avocet` crate's encoder and `ext` (step 2), the CLI and the
bench driver (request the reconstruction they write), and the workspace `Cargo.toml` (step 3).

## 24.5 The psy tunes' adaptive quantisation

The tune table carried deblocking offsets, CAVLC and B-picture changes but no AQ, although
COMPAT R42 said it did: `--tune psnr` coded exactly as no tune. It came to light while
exposing tunes in the wasm package (24.6), whose benchmark needs psnr's AQ off. The table now
has an `aq` column from spec 03 §4: psnr off, ssim on (aq-mode 2, coded as variance AQ as
`--aq-mode 2` is), animation 0.6, grain 0.5 and stillimage 1.2 wherever AQ is on. The layering
is the row, then the tune, then explicit `aq_mode` and `aq_strength`, so a strength alone never
turns AQ on and `--aq-mode` beats the tune. Streams without a psy tune do not change (the
identity cells use none).

`tune_aq` (core) pins every tune on medium and ultrafast and the explicit overrides; it
failed before the change; `cli_psy_tunes_set_aq` (harness) runs the command line: `--tune psnr` is
byte for byte `--aq-mode 0` and not superfast's own stream, `--tune ssim` changes ultrafast's,
and every stream decodes in both decoders. (`--aq-strength 0` is not the same stream as
`--aq-mode 0` in avocet; spec 03 documents psnr as aq-mode 0, which is what is coded.) Controls T3
and T4 (psnr's and ssim's column read as `Keep`) fail that test. Control T1 (psnr's `Off` read as `Keep`) and T2 (the explicit
mode applied before the tune) in `bench/controls/batch-st-controls.py`.

## 24.6 The wasm package's tunings

`createEncoder` takes x264's tunings as optional options under its names: `tune` (the
`--tune` value, one name or several joined as x264 joins them), `aqMode` and `aqStrength`.
Omitted (or `undefined`) they keep the preset's values, so every existing caller's stream is
unchanged; design 1.4's "every option is required" is amended for these three, which x264
itself treats as optional on top of a preset. One tune parser serves the CLI and the package
(`params::parse_tunes`); ranges are the core's (`resolve`), so both bindings refuse the same
values with the same codes. The package has no warnings, so a second psy tune, which x264 and
the CLI ignore with a warning, is an `invalid-option` error, and an unknown name is the new
code `unknown-tune`. `aqMode` 2 and 3 are accepted and coded as 1, as for `--aq-mode`.
`bench/wasm/cell.mjs` passes `tune=`, `aq-mode=` and `aq-strength=` through, for the
benchmark's two wasm modes (AQ on; `--tune psnr`, AQ off).

**Tests.** `tuning` (Rust): tuned sessions equal the Rust API with the same settings on
ultrafast, veryfast and medium, each tuning that changes the parameters changes the stream,
tune psnr equals aq-mode 0, and the checks and codes. Node: eight parity cases with tunings
byte-identical to the CLI given `--tune`, `--aq-mode` and `--aq-strength` (both builds, and in
Chromium and WebKit through the same cases), the error codes, and omitted or `undefined`
tunings giving the preset's stream. The `.d.ts` was compiled under `tsc --strict` against a
use with valid and invalid tunings. The bench cell's `tune=psnr` stream equals the CLI's
`--tune psnr` and its own `aq-mode=0`.

Controls W1-W5 in `bench/controls/batch-st-controls.py`: the tune or the AQ mode not reaching
the settings, a second psy tune accepted (Rust `tuning`), the JavaScript dropping `tune`, and
the oracle's `--aq-mode` dropped (Node parity).

