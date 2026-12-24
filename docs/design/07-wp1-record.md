# 7. WP1 record: the backbone

WP1 (06-plan §6.2) delivers I-frame-only Constrained Baseline streams, coded with CAVLC, that
FFmpeg and OpenH264 both decode to avocet's own reconstruction byte for byte. This chapter
records how that was shown, the negative controls behind each check, and where the
implementation departs from chapters 2 and 4.

## 7.1 Running the checks

```
python3 scripts/check-file-length.py                      # every code/data file <= 250 lines
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
AVOCET_MEDIA_DIR=~/avarok/avocet-media cargo test --workspace --locked -- --test-threads 4
python3 scripts/extract-tables.py --check <h264-202606.txt> crates/avocet-core/data
```

| Variable | Effect |
|---|---|
| `AVOCET_FFMPEG` | FFmpeg binary to run; otherwise `ffmpeg` on `PATH` |
| `AVOCET_SKIP_FFMPEG=1` | Run without FFmpeg (OpenH264 only). Without it a missing FFmpeg **fails** the tests |
| `AVOCET_MEDIA_DIR` | Directory with spec 07's four y4m clips |
| `AVOCET_ALLOW_NO_MEDIA=1` | Run only the synthetic cells when the clips are absent. Without it a missing or unset media directory **fails** the tests |

The flags accept exactly `1`; any other value fails, so a typo cannot silently turn a check
off. CI (`.github/workflows/ci.yml`, ubuntu-latest and macos-latest) installs FFmpeg and sets
`AVOCET_ALLOW_NO_MEDIA=1`: the clips are not in the repository.

## 7.2 Results

- 52 tests: 40 in `avocet-core/tests` (unit and property tests, 4.2 names), 12 in
  `avocet-harness/tests` (conformance and input handling).
- `conformance::matrix_sample`: 120 I-only CAVLC cells, 2 IDR frames each. Cells 0–47 cover
  every combination of size (16x16, 176x144, 18x34, 1280x720, 1918x1078, 1920x1080) x
  deblocking (off, 0:0, −6:−6, 6:6) x slices (1, 4); QP runs through every value 1..51;
  content rotates over the four clips (centre windows) and noise, gradient and checkerboard
  patterns; every fifth cell has Intra_4x4 off. **All 120 pass in both decoders** and parse
  cleanly with `trace_headers` (FFmpeg 9.1 on macOS; 36 s for the conformance binary). Without
  the media, 90 synthetic cells run.
- `sample_covers_every_axis_value` fails if an edit to the sample drops an axis value.
- TDD: the test commits (`7619951`, `ef54dce`) were checked out on their own against an empty
  crate: every test binary failed to compile on the missing modules.

## 7.3 Negative controls

Each mutation was applied by a script, the check run, and the file restored by rewriting its
saved bytes (a fresh write, so cargo rebuilds); `git diff --exit-code` confirmed each restore,
and the full suite passed again afterwards. Controls that live in the tests themselves run on
every `cargo test`: `nal::detector_sees_an_unprotected_start_code`,
`conformance::bit_exact_check_detects_one_flipped_bit`, `golomb::te_rejects_out_of_range`.

| Check | Mutation | Command | Observed |
|---|---|---|---|
| Bit-exact decode, FFmpeg | `deblock/filter.rs`: α′ + 1 | `cargo test -p avocet-harness --test conformance matrix_sample` | `ffmpeg, Cell { size: (1920, 1080), qp: 51, … pedestrian_area … }: frame 0 plane Y sample (1645, 29) is 137 but …` |
| Bit-exact decode, OpenH264 | same, with `AVOCET_SKIP_FFMPEG=1` | same | `openh264, Cell { size: (1920, 1080), qp: 51, … }: frame 0 plane Y sample (1645, 29) is 137 …` |
| Bit-exact decode | `conformance` flips one reconstruction bit | in-test | `bit_exact_check_detects_one_flipped_bit` passes only because the comparison panics |
| trace_headers clean | `syntax/sps.rs`: `log2_max_frame_num_minus4` written as 1 | `… --test conformance trace_headers_clean` | `trace_headers reported: [h264 @ …] top block unavailable for requested intra mode -1` |
| Table test | `data/coeff_token.tsv`: T1 0 TC 0 code `1` → `0` | `cargo test -p avocet-core --test cavlc` | `tables_match_standard` and `every_column_is_prefix_free` FAILED |
| Table extraction | same edit | `extract-tables.py --check …` | exit 1, `differs from the standard: coeff_token.tsv` |
| Emulation prevention | `bitstream/nal.rs`: insertion disabled | `--test nal` | `epb_vectors`, `epb_never_emits_start_code` FAILED |
| Exp-Golomb | `bitstream/golomb.rs`: se(v) sign mapping swapped | `--test golomb` | `se_mapping_matches_table_9_3`, `ue_se_te_roundtrip` FAILED |
| 4x4 transform | `transform/dct4.rs`: `e2` without `>> 1` | `--test dct4` | `inverse_matches_equations`, `roundtrip_bounded` FAILED |
| Luma DC transform | `transform/hadamard.rs`: one sign of H flipped | `--test hadamard` | `inverse_luma_dc_is_8_320`, `dc_roundtrip` FAILED |
| Quant tables | `data/norm_adjust4x4.tsv`: v(0, 2) 13 → 14 | `--test quant` | `tables_match_formula`, `multipliers_invert_the_scale` FAILED |
| Intra prediction | `intra/pred4x4.rs`: Horizontal_Up zHU = 5 with `2 *` for `3 *` | `--test intra` | `modes_vs_spec_vectors` FAILED |
| Deblock bS | `deblock/strength.rs`: MB edge bS 3 | `--test deblock bs_rules` | `assertion left == right failed` |
| Deblock filter | `deblock/filter.rs`: chroma tC = tC0 | `--test deblock filter_vs_equations` | `left: [16, 16, 16, 15, 5, 4, 4, 4]` vs the equations |
| Level choice | `params/level.rs`: frame-dimension limit dropped | `--test level` | `frame_dimension_limit_applies`: `left: 10` (expected 11) |
| Presets | `params/presets.rs`: superfast and veryfast swapped | `--test presets` | `one row per preset, in order` |
| CAVLC levels | `entropy/cavlc/levels.rs`: escape base without + 15 | `--test cavlc_residual` | all three round trips FAILED |
| cbp me(v) | `entropy/cavlc/cbp.rs`: inter column | `matrix_sample`, `AVOCET_SKIP_FFMPEG=1` | `OpenH264 rejected an access unit` |
| File length | a 251-line file under `crates/` | `check-file-length.py` | exit 1, `long_control.rs: 251 lines (limit 250)` |
| FFmpeg required | `AVOCET_FFMPEG=/nonexistent/ffmpeg` | `… trace_headers_clean` | `ffmpeg (/nonexistent/ffmpeg) does not run (…NotFound…)` |
| Media required | `AVOCET_MEDIA_DIR` unset | `… matrix_sample` | `AVOCET_MEDIA_DIR is not set (set AVOCET_ALLOW_NO_MEDIA=1 …)` |
| Flag values | `AVOCET_SKIP_FFMPEG=yes` | `… trace_headers_clean` | `AVOCET_SKIP_FFMPEG="yes": set it to 1 or leave it unset` |

The proptest failure files these runs wrote were deleted; none is committed.

## 7.4 Deviations from the design

1. **Tables live in `crates/avocet-core/data/`, not `tests/data/`.** Production code includes
   them (`include_bytes!`) and parses them with `const fn`s, so the TSV extracted from the
   standard is the only copy of each table (SSOT); a test-only location would force a second.
2. **`extract-tables.py --check` is not in CI**: the standard's text is not redistributable,
   so the check runs where the text is (7.1). The committed TSVs carry their source lines.
3. **Negative controls are applied by hand and recorded (7.3)**, not by feature flags and a
   `controls` CI job (4.5): a flag that perturbs the α table would be test-only code in a
   production path. Controls that need no production hook run in the tests.
4. **Slice counts above the macroblock rows are refused** (`ConfigError::TooManySlices`);
   slices are whole rows (spec 04). The sample therefore uses 1 slice at 16x16 and 3 at
   18x34 where the axis says 4.
5. **Clips are windowed in the test** (centre crop of the y4m frames, 2 frames per cell), not
   cut with `ffmpeg -vf crop` and recorded by SHA-256; the clips are read from
   `AVOCET_MEDIA_DIR`, never copied, and nothing is written outside a temporary directory.
6. **More files than 02's module map names**: `analysis/{block,luma4,luma16,chroma,decision}.rs`
   (the per-path coding steps, to keep files under 250 lines), `transform/scale.rs` (the
   decoder-side scaling, separate from the encoder's `quant.rs`), `params/{geometry,profile}.rs`,
   `deblock/{tables,strength,filter,row}.rs`, `encoder/slice.rs`, and a private `tsv.rs`.
7. **`EntropyWriter` has only the intra methods**, and **`FrameKind` only `Idr`**; WP2 adds
   the inter ones. **Presets**: every row is filled, but only the ultrafast row (CAVLC) can
   be built until WP3; the others fail with `Unsupported("CABAC")`.
8. **`rustfmt.toml`** sets `max_width = 120`.
9. The 4x4 roundtrip bound is 2 quantiser steps (measured: 1 step fails at QP 36, 1.5 holds).

## 7.5 Seams for the next work packages

- **WP2 (P-frames)**: `encoder/core.rs` loops `analysis::analyse_mb(nb, src, ap) -> MbOutcome`
  per macroblock in slice order, then `encoder/slice.rs::write` codes each slice with
  `entropy::mb_layer::write(decision, syntax_ctx, writer, qp_delta, last)`. Add inter variants
  to `analysis::MbDecision`/`LumaMode`, to `entropy::MbType` and the trait, a `FrameKind::P`,
  `frame/dpb.rs` for the reference, and the motion/coefficient rules in `deblock/strength.rs`
  (`deblock_picture` takes the decisions already). `SliceHeader` writes only IDR fields; frame_num
  is `u(log2_max_frame_num)` from `SeqParams`, which fixes `max_num_ref_frames = 1` today.
- **WP3 (CABAC)**: implement `entropy::EntropyWriter` (`mb_type`, `intra_pred`, `cbp`,
  `qp_delta`, `residual(ctx, BlockCat, blk, coeffs)`, `end_mb(last_in_slice)`, `finish`).
  `SyntaxCtx::gather` already carries the neighbour data CABAC contexts need for intra MBs
  (modes, per-block TotalCoeff); add coded_block_flag/cbp neighbours there. `mb_layer.rs`
  must stay coder-agnostic. Remove the CABAC refusal in `params/validate.rs`; `pps.rs` already
  writes `entropy_coding_mode_flag` from `Params::entropy`.
- **WP4 (rate control)**: QP enters as `MbCtx::qp` per macroblock and `SliceHeader::qp`;
  `slice::write` already codes `mb_qp_delta` against QPY,PRED and asserts it is zero when the
  syntax omits it. `params::level::select(geo, fps, dpb_frames)` is the frame-size/rate part of
  A.3; bit-rate limits (MaxBR/MaxCPB, parsed in `Level`) are not applied yet.
- **WP5 (API, CLI)**: `CoreEncoder::new(Params) -> Result<_, ConfigError>`, `headers`,
  `encode_frame(&SourceFrame, FrameKind) -> EncodedFrame { nals: NalBuffer }`,
  `reconstruction()`; input via `input::SourceFrame::from_i420(&Geometry, [PlaneRef; 3])`
  (any stride, padded internally). `Params::from_preset` is the only constructor (no
  `Default`). `avocet-harness` shows the y4m and option handling to replace.
- **WP8 (High, lossless)**: QP 0 is refused in `validate.rs` (`Unsupported("lossless (qp 0)")`);
  `Profile` has one variant. The 4x4 path lives in `analysis/block.rs` and `transform/*`; the
  CAVLC level limit is `entropy::cavlc::MAX_LEVEL` (2063, level_prefix ≤ 15), passed to the
  quantiser as `AnalysisParams::max_level` — High profiles may raise it.
