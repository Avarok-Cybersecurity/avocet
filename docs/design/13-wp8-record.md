# 13. WP8 record: High profile 8x8 and lossless

WP8 (06-plan §6.2) delivers, for CAVLC and (since the rebase onto WP3, 13.7) CABAC:

- the 8x8 integer transform (8.5.13) with flat 8x8 quantisation and scaling (8.5.9,
  normAdjust8x8; Flat_8x8 only);
- Intra_8x8 with reference sample filtering (8.3.2) and its mode prediction (8.3.2.1);
- transform_size_8x8_flag, and 8x8 blocks coded as four interleaved 4x4 lists, each with
  its own TotalCoeff for nC;
- the High SPS/PPS fields, profile_idc 100 with the 8x8 transform and 244 at QP 0;
- lossless coding: qpprime_y_zero_transform_bypass_flag 1, transform bypass (8.5.15)
  with the horizontal/vertical residual DPCM for Intra_NxN, Intra_16x16 and chroma, 4:2:0.
  QP 0 and CRF < 1 now encode instead of being refused.

The CABAC 8x8 path (transform_size_8x8_flag, the Intra_8x8 mode flags and the residual
blocks of ctxBlockCat 5) was added after the rebase onto WP3 (13.7).

## 13.1 Running the checks

As 7.1 and 11.1. Three tables were added to `crates/avocet-core/data` by
`scripts/extract-tables.py`: the 8x8 zig-zag (Table 8-14) and normAdjust8x8 (8-318),
extracted in `scripts/tables_core.py`, and CABAC's 8x8 significance-map ctxIdxInc (Table
9-43), extracted in `scripts/tables_cabac_8x8.py`. `extract-tables.py --check` reports 42
tables match.

## 13.2 Results

Run on 2026-12-23 with `AVOCET_MEDIA_DIR` set, `--test-threads 4` and `CARGO_BUILD_JOBS=4`,
on main after WP2 and WP6 (`3d7f55c`). The workspace passes 305 tests with 1 ignored
(`--exclude avocet-wasm`: on that main the wasm crate does not build on its own, 13.7). fmt, clippy `-D warnings`, the file-length
check and `--locked` are clean.

| Suite | Tests | What it shows |
|---|---|---|
| core `dct8` | 7 | The 1-D butterflies equal 8-358..8-381; the 2-D inverse equals the equations; the forward transform equals its matrix, which is 8x the inverse's basis; `roundtrip_bounded` (quantise, scale, inverse at every QP: error within 2 per quantiser step); flat blocks are exact; the zig-zag follows Table 8-14 |
| core `quant` (+3) | 8 | LevelScale8x8 equals 16·normAdjust8x8 by the 8-317 class rule; MF8 inverts the scale within 0.5 %; quant8x8 respects the level limit |
| core `intra8` | 3 | Every Intra_8x8 mode against the standard's equations on filtered samples (proptest over edges and availability); the "shall be used only when" conditions; mode prediction reads blocks n = 1 (left) and n = 2 (above) of an Intra_4x4 neighbour |
| core `bypass` | 3 | 8.5.15 accumulation equals the equations; differencing inverts it; a ramp differences to its step |
| core `settings`, `settings_layers`, `presets` (changed) | — | CRF < 1 and QP 0 resolve to CQP 0 and validate; `--8x8dct`, `--partitions` without i8x8, `--no-8x8dct` and the Baseline/Main caps; the preset columns are monotone, ultrafast keeps the 8x8 transform off |
| harness `conformance::high_matrix_sample` | 48 cells | All 48 decode byte for byte to the reconstruction in FFmpeg and OpenH264, and their headers parse cleanly |
| harness `conformance::lossless_source_exact` | 16 cells | The four clips at full size (two frames each, with and without the 8x8 transform) and 12 synthetic cells: the reconstruction and FFmpeg's decode both equal the source. OpenH264's refusal is a tripwire (13.4) |
| harness `quirk::auto_profile`, `quirk::lossless_signalling` | 2 | 66 with constraint flags 1,1 by default; 100 with all flags 0, chroma_format_idc 1, bit depths 0, no scaling matrices and the PPS extension under `--8x8dct`; the Main cap returns to 66. For QP 0, CRF 0.5 and QP 0 + `--8x8dct`: 244, qpprime 1, pic_init_qp_minus26 −26, and the PPS extension only with the 8x8 transform |
| harness `high::intra8x8_is_chosen` | 1 | On a 720p clip the stream changes when Intra_8x8 is allowed, at QP 26 and at QP 0, under CAVLC and CABAC; at QP 26 it is smaller (CAVLC 119 002 against 119 840 bytes, CABAC 111 031 against 111 945) |
| core `cabac_8x8` | 6 | transform_size_8x8_flag on 399 + the neighbours' flags; Intra_8x8 mode flags on 68/69; coded_block_flag beside an 8x8 macroblock from its cbp; Table 9-43 spot values; 64-level blocks round-trip through a decoder written from 7.3.5.3.3 (proptest, QP 0..51, levels to ±32767) |
| harness `conformance_cabac::high_matrix_sample_cabac` | 48 cells | The High sample under CABAC: byte for byte in FFmpeg and OpenH264, headers clean |
| harness `conformance_cabac::lossless_source_exact_cabac` | 16 cells | The lossless cells under CABAC: reconstruction and FFmpeg's decode equal the source; OpenH264 still refuses 244 |
| CLI `rate`, `tools`, `compat/x264-api` `ext` (changed) | — | CRF 0.9/0/−12 and QP 0 encode with "profile High 4:4:4 Predictive"; `--8x8dct` encodes with "profile High"; `--preset medium` is High (100), with `--no-8x8dct` Main (77); `lossless()` builds, and with a Main profile cap it fails like `qp(0)` |

Matrix cells added: High (sizes × deblocking × slices × QP 1..51 × the luma tool sets under
the 8x8 transform flag) and lossless (the four clips and synthetic content, with and
without the 8x8 transform), each under CAVLC and under CABAC.

### 13.2.1 Lossless speed

`pedestrian_area_1080p25_300f.y4m`, 120 frames, release build, `--threads 1 --keyint 1
--qp 0`, measured back to back with x264 on the same machine (load average 9-11, so
both figures are a little low):

| Encoder | fps | Mbit/s |
|---|---|---|
| avocet `--preset ultrafast` (Intra_16x16 + Intra_4x4) | 16.6 | 239.1 |
| avocet `--preset ultrafast --partitions none` (Intra_16x16 only) | 31.0 | 242.4 |
| avocet `--preset ultrafast --8x8dct` (all three) | 12.2 | 239.3 |
| x264 `--preset ultrafast --keyint 1` | 48.3 | 242.3 |
| x264 `--preset ultrafast` (default keyint, for 06-plan's 47.7 fps figure) | 43.2 | 239.0 |
| avocet `--preset superfast` (CABAC, all three intra types) | 5.0 | 211.5 |
| x264 `--preset superfast --keyint 1` | 14.0 | 211.6 |

x264's ultrafast searches Intra_16x16 only, and intra-only it lands at avocet's
Intra_16x16-only size. avocet's ultrafast row keeps Intra_4x4 (WP1), which costs about
half the speed for 1.3 % fewer bits. On the Intra_16x16-only path avocet is at 64 % of
x264's speed. A profile of that path puts most of the remaining time in CAVLC writing, with
the residual itself (prediction, difference, absolute sum) next. Under CABAC (superfast,
measured after the rebase at load 6-8) avocet matches x264's size at 36 % of its speed. The
CABAC lossless path has not been profiled.

Changes made for this speed, each behaviour-neutral (every stream above is unchanged):
the CAVLC residual writer no longer allocates; the bit writer flushes four bytes at a time
and level_prefix, its one and level_suffix go in one write; intra prediction reads its
edges as one line (`intra::Line`), so the directional modes index without branching on
the corner; deblocking returns at once when alpha is 0 (QP 0) or bS is 0. A table-driven
four-tap gather for the directional modes was tried. It was not faster (12.1 fps,
against 14.2 for the version before it under similar load), so it was dropped.

## 13.3 Negative controls

Each control changed one thing in place, ran the named tests, wrote the original bytes
back with a fresh write and confirmed `git diff --exit-code` on the file. The script is
not committed (it is a loop over the table below). All 18 made their tests fail and were
restored. One, N18, was **green** at first: nothing checked that mode decision ever
chooses Intra_8x8. `high::intra8x8_is_chosen` was added in `2adf426`, and N18 then went
red.

| # | Mutation | Tests that went red |
|---|---|---|
| N1 | Intra_8x8 DC rounding +8 → +9 | `intra8::modes_vs_spec_vectors`, `high_matrix_sample` (FFmpeg and OpenH264 differ from the reconstruction) |
| N2 | p′[15, −1] unfiltered | `modes_vs_spec_vectors`, `high_matrix_sample` |
| N3 | block 1's top-right read from macroblock B instead of C | `high_matrix_sample` |
| N4 | inverse 8x8 final rounding 32 → 31 | `dct8::inverse_matches_equations`, `high_matrix_sample` |
| N5 | MF8 numerator 2^34 → 2^33 | `quant::multipliers_8x8_invert_the_scale`; `dct8::flat_block_is_exact`, `roundtrip_bounded` |
| N6 | LevelScale8x8 = 17·normAdjust8x8 | `flat_block_is_exact`, `roundtrip_bounded`, `high_matrix_sample` |
| N7 | 8x8 levels not interleaved (four consecutive runs of 16) | `high_matrix_sample` |
| N8 | luma edges 4 and 12 filtered in 8x8 macroblocks | `high_matrix_sample` |
| N9 | lossless luma DPCM direction swapped | `lossless_source_exact` |
| N10 | lossless chroma vertical DPCM dropped | `lossless_source_exact` |
| N11 | qpprime_y_zero_transform_bypass_flag written 0 | `lossless_source_exact`, `quirk::lossless_signalling` |
| N12 | QP 0 signalled as High (100) | `lossless_signalling` |
| N13 | Intra_8x8 mode prediction reads 4x4 block n = 3 on the left | `intra8::mode_prediction_reads_the_right_neighbour_blocks`, `high_matrix_sample` |
| N14 | `bypass::difference` direction inverted | `bypass::difference_inverts_accumulate`, `difference_of_a_ramp_is_its_step` |
| N15 | transform_8x8_mode_flag written 0 | `high_matrix_sample`, `quirk::auto_profile` |
| N16 | OpenH264 tripwire fed a QP 26 stream | `lossless_source_exact` (the tripwire discriminates) |
| N17 | ultrafast's 8x8 transform turned on | `presets::table_total_and_monotone` |
| N18 | Intra_8x8 never chosen | at first none; after `2adf426`, `high::intra8x8_is_chosen` |

## 13.4 Deviations and findings

- **OpenH264 does not decode High 4:4:4 Predictive.** Through the `openh264` crate (0.9,
  OpenH264 2.x) every access unit of a 244 stream fails with `Error { native: 16 }`,
  dsNoParamSets: it drops the SPS. This was observed on 176x144 noise, with and without
  the 8x8 transform. As the brief allows, lossless cells are checked with FFmpeg and
  source-exactness. `common::high::openh264_refuses` is a tripwire: if a release starts
  decoding these streams, `lossless_source_exact` fails and the cells should add OpenH264.
- **CABAC with the 8x8 transform is High.** `--preset medium` and every CABAC row from
  superfast on now give profile 100 (they carry x264's 8x8 transform). WP3's Main (77) is
  what CABAC gives with `--no-8x8dct` or a Main profile cap.
- **Presets**: `transform8x8` is on in every row except ultrafast, as in x264. `intra8x8`
  is on in every row and takes effect only with the 8x8 transform. ultrafast keeps
  Intra_4x4 (WP1's row), unlike x264's ultrafast (13.2.1).
- **Profile** follows the tools, not the decisions: the 8x8 transform flag gives High even
  if no macroblock chooses Intra_8x8, and QP 0 gives High 4:4:4 Predictive with or without
  it. Lossless with `--8x8dct` writes the PPS extension. x264's lossless ultrafast stream
  has none, because its ultrafast has no 8x8 transform.
- **Level limit by profile**: Constrained Baseline keeps CAVLC's level_prefix ≤ 15 (|level|
  ≤ 2063). The High family codes up to ±(2^15 − 1) (`bypass::COEFF_MAX`), with prefixes
  past 15 (9.2.2.1).
- **Lossless mode decision** uses the sum of absolute coded values (after DPCM) plus the
  mode bits. No transform, quantiser or reconstruction pass runs, and the reconstruction
  is the source. On natural content it picks Intra_8x8 where it costs 0.06 % more
  under CAVLC (`intra8x8_is_chosen`, QP 0: 1 136 684 against 1 136 036 bytes). Under
  CABAC the same choice saves 0.06 % (997 510 against 998 110). A bit-count proxy would
  fix this, at some speed. It was left for a tuning pass.
- **I8x8 against I4x4 and I16x16** is decided by SATD plus λ·mode bits, as for Intra_4x4.
  At QP 26 on 720p this saves 0.7 % of the stream. There is no RD.
- `quirk::lossless_signalling` asserts that every PPS FFmpeg traces carries
  transform_8x8_mode_flag 1, not a count. FFmpeg's trace of a two-frame stream lists the
  flag three times.

## 13.5 Seams: what the integrator wires

**WP2 (P-frames)**: done (13.7): inter macroblocks code transform_size_8x8_flag 0, and
lossless P macroblocks code their residual as is. Inter macroblocks never use the 8x8
transform yet; an inter 8x8 decision would need the 8x8 transform in `inter_code` and the
8x8-block rule for bS 2 (8.7.2.1).

**CABAC**: done (13.7). CABAC lossless runs and is source-exact (`lossless_source_exact_cabac`).
Field coding (the field columns of Table 9-43, ctxIdxOffsets 436/451) is not used: every
picture is a frame.

**Other packages**

- WP4 (rate control): CRF < 1 is CQP 0 (lossless). A QP that falls to 0 under rate control
  becomes lossless only if the SPS has the bypass flag, and today the flag follows
  `Params::lossless()`. Rate control must not reach QP 0 otherwise.
- Speed (13.2.1): the remaining lossless time is in CAVLC writing and the residual, with
  Intra_4x4 search doubling the time when it is on.

## 13.6 Shared files touched

All additive except where noted.

- `entropy/writer.rs`: `EntropyWriter::transform_8x8_flag` (new method);
  `IntraPredSyntax::luma8x8` (new field); `BlockCat::Luma8x8` (64 levels; CAVLC splits it
  into its interleaved lists); `NbMb::transform_8x8` (new field); `MbType::I4x4` doc.
- `entropy/cabac/` (WP3's): `ctxinc::transform_size_8x8_flag`, the 8x8-neighbour rule in
  `ctxinc::coded_block_flag`, ctxBlockCat 5 in `residual.rs` (no coded_block_flag, Table
  9-43, offsets 402/417/426), `tables::SIG_LAST_8X8`, `elements::transform_size_8x8_flag`
  and the 8x8 mode flags in `elements::intra_pred`.
- WP3's tests: `cabac_elements.rs` and `common/bins.rs` gained the new struct fields only.
- WP2's: `entropy/nb.rs` (`NbMb::transform_8x8`, I8x8 as I_NxN and intra);
  `analysis/inter_code.rs` (`code` takes `&AnalysisParams` and defers to `lossless::inter`
  under bypass); `analysis/pmb.rs` (passes it); `deblock/row.rs` (the 8x8 edge skip in
  WP2's per-edge loop).
- `entropy/mb_layer.rs`: `write` takes a `MbLayerCfg { transform_8x8_mode }` (signature
  change: every caller passes the PPS flag; `encoder/slice.rs` is the only one).
- `analysis/decision.rs`: `LumaMode::I8x8 { modes: [u8; 4] }`; `MbDecision::transform_8x8()`,
  `luma8x8(b8)`. `luma` holds the interleaved lists for 8x8 macroblocks.
- `analysis/decide.rs`: `AnalysisParams` gains `intra8x8` and `transform_bypass`.
- `analysis/neighbours.rs`: `Neighbours::top` is 24 samples (8 from C), not 20.
- `params`: `Params::transform8x8`, `intra8x8`, `lossless()`; `PresetRow::transform8x8`,
  `intra8x8`; `Profile::High`, `High444Predictive`, `has_high_sps_fields()`,
  `limits_level_prefix()` (Constrained Baseline and Main); `validate` drops the QP 0
  refusal (`CABAC_8X8` existed between the rebase and 13.7 and is gone);
  `resolve` maps `dct8x8` and `partitions.i8x8` and drops the WP8 refusal.
- `syntax/sps.rs`, `syntax/pps.rs`: `SeqParams::transform_bypass`,
  `PicParams::transform_8x8_mode`.
- Internals changed for speed, behaviour unchanged: `bitstream/writer.rs`,
  `entropy/cavlc/{writer,levels}.rs`, `intra/{mod,pred4x4}.rs`, `deblock/row.rs`.
- `analysis/block.rs`: `residual` and `construct` are generic over the block size.
  `analysis/chroma.rs`: `edges` is public in the module tree. `analysis/cost.rs`:
  `I8X8_MB_BITS`.
- `scripts/tables_core.py` gained the two 8x8 extractors; `scripts/tables_cabac_8x8.py` is
  new and registered in `scripts/extract-tables.py`. `.gitignore` ignores `__pycache__/`.

## 13.7 After the rebase: CABAC with the 8x8 transform

WP8 was rebased onto main after WP3 (`git rebase --onto origin/main ea53940 wp8`).
Conflicts were resolved keeping every test of both sides. `Profile::for_params` now reads:
lossless gives 244, the 8x8 transform 100, CABAC 77, otherwise 66. Until the CABAC path
below landed, `validate::CABAC_8X8` refused CABAC with the 8x8 transform, so three of WP3's
tests that use CABAC presets set the 8x8 transform off for that one commit. The next test
commit restored them.

The CABAC writer now codes:

- transform_size_8x8_flag on ctxIdx 399 + condTermFlagA + condTermFlagB, each set by a
  neighbour with the flag (9.3.3.1.1.10);
- prev_intra8x8_pred_mode_flag and rem_intra8x8_pred_mode on ctxIdx 68 and 69, the 4x4
  contexts (Table 9-34);
- each 8x8 block whose cbp bit is set as one 64-level residual_block_cabac of ctxBlockCat
  5. In 4:2:0 it has no coded_block_flag (7.3.5.3.3; it is inferred 1, 7.4.5.3.3).
  significant_coeff_flag and last_significant_coeff_flag take ctxIdxInc from Table 9-43
  (frame columns) on offsets 402 and 417, and coeff_abs_level_minus1 uses offset 426 with
  9-23/9-24;
- coded_block_flag of a 4x4 block whose neighbour block lies in an 8x8 macroblock: transBlockN
  is that macroblock's 8x8 block, so condTermFlagN is its cbp bit (9.3.3.1.1.9). The block
  counts that CAVLC and the 4x4 rule use do not apply there, because an interleaved list
  can be empty while its 8x8 block is coded.

WP8 was then rebased again, onto WP2 (P-frames) and WP6. Two seams closed there:

- With transform_8x8_mode_flag set, an inter macroblock with luma residual codes
  transform_size_8x8_flag (7.3.5: every partition avocet uses is 8x8 or larger). avocet
  writes 0.
- Lossless P pictures: under transform bypass an inter macroblock's levels are its
  motion-compensated residual, without 8.5.15 differencing (`lossless::inter`). Before this
  fix `lossless_source_exact` failed on the first P frame of a clip (one sample off by 1).

WP2's `NbMb` moved to `entropy/nb.rs`, which now carries `transform_8x8`. On that main
`avocet-wasm` does not compile: `session.rs` matches `FrameKind` without WP2's `P`. That
file is outside WP8 and was left alone, so the workspace runs use `--exclude avocet-wasm`.
`quirk.rs` reached 252 lines with both packages' tests, and one statement was folded.

`mb_layer` passes an 8x8 block to the writer as `BlockCat::Luma8x8` with its 64 levels
(`MbDecision::luma8x8`); CAVLC splits it into its four interleaved lists and codes them as
before, so the CAVLC streams are unchanged.

### 13.7.1 Negative controls (CABAC 8x8)

Run as in 13.3, after the rebase onto WP2. All 13 went red and were restored.

| # | Mutation | Tests that went red |
|---|---|---|
| X1 | transform_size_8x8_flag ctxIdxInc forced 0 | `cabac_8x8::transform_size_flag_counts_8x8_neighbours`, `high_matrix_sample_cabac` |
| X2 | Intra_8x8 mode flags not coded under CABAC | `intra8x8_modes_use_the_4x4_contexts`, `high_matrix_sample_cabac` |
| X3 | last_significant_coeff_flag reads the significance column of Table 9-43 | `blocks_8x8_roundtrip`, `last_position_and_full_8x8_blocks_roundtrip`, `high_matrix_sample_cabac` |
| X4 | last offset 417 → 418 | the same three |
| X5 | coeff_abs_level_minus1 offset 426 → 427 | the same three, and `lossless_source_exact_cabac` |
| X6 | coded_block_flag beside an 8x8 macroblock from block counts | `coded_block_flag_beside_an_8x8_macroblock_reads_its_cbp`, `high_matrix_sample_cabac` |
| X7 | coded_block_flag coded for 8x8 blocks | the two round trips, `high_matrix_sample_cabac` |
| X8 | `SIG_LAST_8X8` columns swapped in the parser | `table_9_43_spot_values` |
| X9 | `NbMb::transform_8x8` always false | `high_matrix_sample_cabac` |
| X10 | CAVLC's split of `Luma8x8` puts the lists in reverse order | `conformance::high_matrix_sample` |
| X12 | inter macroblocks omit transform_size_8x8_flag | `conformance::high_matrix_sample`, `high_matrix_sample_cabac` |
| X13 | lossless inter macroblocks take the quantised path | `lossless_source_exact`, `lossless_source_exact_cabac` |
| X11 | one entry of `cabac_sig_last_8x8.tsv` changed (34: 11 → 12) | `table_9_43_spot_values`; `extract-tables.py --check` ("differs from the standard") |
