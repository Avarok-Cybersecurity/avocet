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

(filled at that step)

## 24.4 Gates and controls

(filled)
