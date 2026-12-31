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
- `Settings::weighted_pred`: explicit weighted prediction of P slices on or off over the preset
  row (still off under the Baseline profile and `--tune fastdecode`); the bench driver's
  `--weightp <n>`.
- `avocet`: a drop-in replacement for the `x264` crate 0.5.0 API (`x264 = { package = "avocet",
  version = "0.1" }`), plus additive `avocet::ext` items.
- `avocet-cli`: an `avocet` binary accepting the commonly used subset of the x264 0.165 command
  line, with y4m and raw input and Annex B output.
- `@avarok/avocet`: a WebAssembly package for browsers and Node.js.
- `avocet-simd`: NEON (aarch64) and SSE4.1/AVX2 (x86_64) kernels for SAD, SATD, the 8x8
  residual transform and quantisation, motion compensation and 4x4 reconstruction, chosen at
  run time in tiers: AVX2 as the x86_64 base, AVX-512 (x86-64-v4) where present and SSE4.1 as
  the fallback; NEON, and NEON with dot product where present
  (`AVOCET_SIMD=off|force|neon|neon-dot|sse4.1|avx2|avx512`); output is identical with every
  choice.
  It is the only crate with `unsafe` code.
- Conformance tests: streams decode bit-exactly to avocet's own reconstruction in FFmpeg's and
  OpenH264's decoders.
- wasm package: optional `tune`, `aqMode` and `aqStrength` options, checked as the CLI checks
  `--tune`, `--aq-mode` and `--aq-strength` (a second psy tune is an error, code
  `unknown-tune` for an unknown name); omitted, the stream is unchanged.

### Fixed

- Streams that need level 6, 6.1 or 6.2 (for example 2160p60 at `slower`, whose eight references
  exceed level 5.2) made the encoder panic; they encode now.

### Changed

- `medium` (the default) and every slower preset look 40 to 60 frames ahead and give macroblocks
  lower QPs for what later pictures copy from them. Their streams change: at one CRF the quality
  stays near x264's, higher where the picture stands still. Frames come back that much later and
  the encoder holds as many source pictures; `--rc-lookahead <n>` sets how many, and
  `--no-mbtree`, `--bframes 0` or `--tune zerolatency` turn it off. These presets also use a
  pbratio of 1.3 instead of 1.6. Bits at equal quality fall by about 12 % (VMAF) and 5 % (XPSNR)
  on the mean of nine clips. They rise by XPSNR on `old_town_cross` (2 to 5 %) and `blue_sky`
  (2 % at `medium` and `slow`), and on `sintel` by VMAF NEG and PSNR (3 to 4 %).
  `Params::lookahead`, `Settings::lookahead`.
- `medium` and every slower preset no longer skip a macroblock just because its residual
  quantises to nothing: unless its error is worth 20 bits or less, it is compared with the best
  motion in the nearest reference (up to `slow` refined below whole samples only where it is no
  worse than the skip). They code up to three B pictures instead of one, several only
  where prediction leaves little. `medium` and `slow` search motion over the diamond instead of
  the hexagon. `slower`, `veryslow` and `placebo` move the chosen vectors by a quarter sample where
  rate and distortion favour it. Their streams change. `RateDistortion::still_bits`,
  `RateDistortion::still_refined`, `RateDistortion::vectors`.
- With several threads, `medium` and every slower preset read the frames for planning (scrolls,
  half-resolution pictures, adaptive quantisation, the choice of B pictures) on the workers
  instead of the calling thread, and up to twice as many pictures as threads are in flight
  instead of 1.5 times. Streams unchanged. `Context::reading`, `Reading`, `Estimates`,
  `CoreEncoder::admit_read`.
- `medium` and every slower preset decide by rate and distortion where they code CABAC: a macroblock's
  promising candidates are coded whole and compared by squared error and counted bits, and
  a trellis chooses the transform levels. `medium` codes the candidate that looks cheapest, `slow`
  and `slower` more of them; `medium` searches 2 references, `slow` 5, and
  both refine vectors over four neighbours instead of eight. Their streams change. `Params::rd`.
- `faster` and every slower preset find fast motion: the look-ahead that chooses B pictures
  searches from pictures halved up to three times, as far as 128 samples a frame, and its
  vectors are candidates of the motion search. B pictures are rarer where prediction leaves
  most of the picture. Their streams change.
- `faster` and every slower preset choose between the 4x4 and the 8x8 transform in inter
  macroblocks too, as `superfast` does; their streams change. At `medium` the bits at equal PSNR
  fall by 1.4 % on the mean of seven clips.
- `faster` and every slower preset (so the default, `medium`) code a B picture where the content
  favours it: on half-resolution pictures the encoder estimates whether a frame costs less as
  a B picture. Scrolled pictures stay P. Their streams change, and frames come back late, as
  from `veryfast` and faster: `--bframes 0` or `--tune zerolatency` returns each at once. At
  `medium` the bits at equal PSNR fall by 7.5 % on the mean of seven clips. `Params::adapt_b`;
  `--bframes` sets the most between two anchors.
- `faster` and every slower preset take fewer instructions (`medium` about a quarter less, `slow`
  and `slower` 9 to 37 %): the levels of a block are chosen among the coefficients that may have one,
  SATD stops where a vector can no longer win, a macroblock is split into halves only where
  quarters nearly pay, and a further reference is refined only where its whole-sample match is
  near the best. Their streams change; bits at equal quality stay within about 0.3 % on the mean.
- `faster` and every slower preset recognise a picture that scrolled vertically: the distance is
  read off the rows that repeat exactly and becomes a candidate of the motion search, and a
  scroll is no scene cut. Their streams change where pictures scroll. At `medium`, the
  bits at equal PSNR fall by 73 % on `wikipedia_1080p30` and by 18 % on the generated screen
  share; camera clips keep their streams. `Params::scroll`.
- `ultrafast` codes CABAC instead of CAVLC and no longer tries Intra 4x4 in P and B pictures;
  its streams change. x264's ultrafast codes CAVLC. The profile stays Main, except where B
  pictures are turned off by hand (`--bframes 0`, keyint 1): those streams were Constrained
  Baseline and are Main now. `--no-cabac`, `--profile baseline`,
  `--tune fastdecode` and `--tune zerolatency` give CAVLC and the same streams as before.
  Bits at equal quality fall by about 10 to 12 %. Encoding at the same bitrate is 5 to 9 %
  slower on the mean, and FFmpeg's software decoder needs about 1.6
  times the CPU time for the new streams (`docs/bench/decode-cost.md`).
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
- References leave the encoder's store before each picture of a batch, not after the batch:
  ultrafast keeps two reference pictures' storage instead of three (one fewer full and
  half-sample set, about 4.7 MB at 720p). Streams unchanged. `CoreEncoder::reference_pictures`
  reports the storage held.
- `avocet`: feature `trace` (Unix): `Encoder::row_trace` and `Flush::row_trace` report the
  thread-CPU time of each macroblock row's analysis and entropy coding, and of each picture's
  deblocking, half-sample planes and lookahead, on one thread. Streams unchanged.
- Bench: `bench/instr.py` (instructions per macroblock per cell, the per-step gate) and
  `bench/memory_gate.py` (peak resident set of the CLI); the bench driver reads only the
  frames it encodes and writes the row trace with `--features trace`.
- Pools: source frames are converted into recycled storage (`SourceFrame::convert_into`,
  `CoreEncoder::source_storage`/`recycle_source`), half-sample planes are computed in 16-row
  bands with kept intermediate rows instead of a 2.1 MB plane per reference at 720p, and
  every reference is built in spare or zeroed padded storage (`RefPicture::blank`); the
  frame-thread driver builds its storage on its workers. Streams unchanged.
- Neighbours come from a context row (one 48-byte entry per macroblock column, sentinels for
  absent neighbours) and a left struct instead of the decision records (design 23b.3 step 4):
  `Neighbours`, `MotionNb` and `SyntaxCtx` read a `Window`; `PictureJob::analyse` takes one
  and the `gather` functions are gone. `ModeNb` is the entry's mode value and `PartNb::Inter`
  carries min(|mvd|, 255). Streams unchanged.
- Record of these three steps (gates, negative controls, instructions per macroblock, peak
  resident set): `docs/design/25-batch-a-record.md`. One-thread 720p peak RSS 44.4 → 32.2 MB.
- `NOTICE`, `docs/DESIGN.md` (D11), `CONTRIBUTING.md`, `docs/spec/README.md` and the pull
  request template state that design notes written from a reading of x264's source informed
  parts of the implementation (the macroblock pipeline and threading design); no x264 code was
  copied, and the licence is unchanged.
- Residual: a macroblock's luma, and its chroma, is transformed and quantised by one 16-bit
  kernel call (`quant_luma`, `quant_chroma`: portable, NEON, SSE4.1 and AVX2) that returns
  which blocks have levels (design 23b.3 step 5); the inter residual, Intra_16x16, chroma and
  the skip test visit only those. Streams unchanged.
- Macroblocks are coded in place (design 23b.3 step 6): each is analysed into one `MbState`
  the driver owns (16-bit levels, and a `LevelMap` naming those that are not zero), and its
  syntax is written from it at once; `MbDecision`, `MbOutcome`, `LevelCounts` and the decision
  record of every macroblock are gone. The map drives the residual coders, which read no zero
  level. The loop filter, the statistics and later B pictures read a compact `MbRecord`;
  threaded drivers hand entropy coding a row's syntax in recycled buffers (`RowSyntax`,
  `RowCoder`). Emulation prevention is one pass over the finished slice. Streams unchanged.
- CABAC engine (design 23b.3 step 7): each syntax element's bins are coded with the engine's
  state in local variables, bytes leave 32 bits at a time, a context's state indexes one row
  with its LPS ranges and both successors, Exp-Golomb suffixes and signs are coded as groups
  of bypass bins, and the significance map visits the levels of the `LevelMap`. The one-thread
  memory gate is 32 MB. `CtxState` is packed (`CtxState::new`, `p_state_idx()`, `val_mps()`),
  and `Engine::bypass` takes a group. Streams unchanged.
- Motion search: the integer search starts from the best of its candidates (the predicted
  vector, the skip or direct vector, zero, and the left, top, top-right and top-left
  neighbours' vectors) wherever it lies within the stream's limits, and descends within the
  range around that start instead of around the predicted vector; the range is 32 samples in
  every preset (was 16, 24 at veryslow and placebo). Large motion that the predicted vector
  lags behind is now found: lower bitrate at equal quality, most on handheld and 2160p
  footage, at no more instructions per macroblock. Streams change.
- CRF: from CRF 45 up, frame QPs are lifted towards 51 by a share that grows linearly to all
  of the distance at CRF 51, so CRF 51 codes P and B frames at QP 51 whatever their
  complexity, as x264 does (it gave P frames about QP 48 before), and lower bitrates are
  reachable. Streams at CRF 45 and below are unchanged.
- Chroma of inter macroblocks: a component whose residual energy is below 12/16 of the luma
  lambda squared codes nothing, both when deciding a skip and when coding the residual
  (`inter_code::chroma_limit`). It matters at high QP, where chroma levels cost more bits
  than they return: slightly lower bitrate at equal quality (luma and chroma) and fewer
  instructions per macroblock, since chroma under the limit in both components is not
  transformed. Streams change at high QP.

[Unreleased]: https://github.com/Avarok-Cybersecurity/avocet/commits/main

