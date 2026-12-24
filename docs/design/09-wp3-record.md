# 9. WP3 record: CABAC

WP3 (06-plan §6.2) adds the second entropy coder: CABAC (9.3), for I slices, in Main
profile. Every macroblock type WP1 produces (I_16x16, I_NxN with Intra_4x4, chroma DC/AC) is
coded by CABAC, the streams decode bit-exactly in FFmpeg and OpenH264, and
`entropy/mb_layer.rs` is unchanged: both coders sit behind `EntropyWriter`. The P-slice
syntax exists as pure binarisation and ctxIdxInc functions, ready for WP2's writer.

## 9.1 Running the checks

The commands of 7.1 are unchanged; `extract-tables.py --check` now re-extracts 39 tables
(WP1's 11 and WP3's 28). `avocet-harness --cabac` encodes with the superfast row's entropy
setting (CABAC, cabac_init_idc 0).

## 9.2 Results

- 244 tests in the workspace after the rebase onto WP5 (WP1 + WP5: 220), 1 ignored
  (`fade_runs_and_decodes`, which still needs WP2 and WP4). 24 are new here. New in `avocet-core/tests`: `cabac` (3), `cabac_contexts` (1),
  `cabac_elements` (7), `cabac_residual` (4), `cabac_slice` (2), `nal::cabac_zero_words_end_in_three_bytes`,
  `presets::cabac_selects_main_profile`. New in `avocet-harness/tests`: `conformance_cabac` (5).
- `cabac::init_tables_match_standard`: 30 rows of Tables 9-12..9-33 copied by hand (all four
  sets: I, cabac_init_idc 0, 1, 2), the presence of every (ctxIdx, set) entry (I has none for
  11..59 and 276; 276 has none anywhere), the whole of Tables 9-44 and 9-45 against the test
  decoder's own copy, and anchors of Tables 9-36..9-38 and 9-40.
- `cabac::engine_matches_decoder`: proptest, 3000 cases of random decision/bypass/terminate
  sequences (up to 400 operations on 6 contexts in random states) after 0..23 slice-header bits; a test-only decoder (`tests/common/cabac_decoder.rs`,
  written from 9.3.1.2 and 9.3.3.2, with its own Tables 9-44/9-45) decodes every bin, the
  final context states agree, and the data ends on the rbsp_stop_one_bit followed only by
  zero bits. `engine_matches_decoder_on_long_runs` covers a 10 000-bin run (5000 MPS decisions from
  state 62, mixed decisions, bypass bins) and an empty slice.
- `cabac_residual::residual_blocks_roundtrip`: 1500 random blocks of every ctxBlockCat
  (0..4) through `residual_block_cabac` and a parser written from 7.3.5.3.3 and 9.3.3.1.3.
- `conformance_cabac::matrix_sample_cabac`: the 120 cells of 7.2's sample (every size x
  deblocking x slices 1/4 combination, QP 1..51, the four clips and the patterns, Intra_4x4
  off in every fifth cell), coded with CABAC. **All 120 pass in both decoders** and parse
  cleanly with `trace_headers` (profile_idc 77). 73 s on the 16-core Mac.
- `conformance_cabac::cabac_zero_words_decode`: 176x144 noise at QP 1 needs
  cabac_zero_words (9.3.4.6); every picture ends in 0x000003 and both decoders match.
  Noise at 1920x1080, QP 3 (a matrix cell) gets 931 314 of them.
- `conformance_cabac::cabac_saves_bits_on_i_frames`: the four clips, centre 1280x720
  window, 3 IDR frames, QP 22/27/32/37. CABAC and CAVLC streams reconstruct identically
  (same decisions), both decode bit-exactly, and CABAC must save more than 3 %:

| Clip | QP 22 | QP 27 | QP 32 | QP 37 |
|---|---|---|---|---|
| fourpeople_720p60 | 5.0 % | 6.6 % | 9.5 % | 13.6 % |
| parkrun_720p50 | 4.5 % | 4.7 % | 5.2 % | 6.8 % |
| pedestrian_area_1080p25 | 7.3 % | 10.7 % | 16.4 % | 23.3 % |
| sintel_trailer_1080p24 | 3.9 % | 5.2 % | 9.0 % | 16.0 % |

  Whole-stream bytes (headers and SEI included, so the slice-data saving is slightly
  larger). The saving is pure entropy coding: decisions are made with CAVLC's level limit
  and without CABAC rate estimates, so it is a lower bound on what CABAC-aware decisions
  (WP6/WP7) will give. It is small at low QP, where bypass-coded suffixes and signs dominate.

## 9.3 Negative controls

Each was applied by editing the file, running the command, and restored with
`git checkout -- <file>` (a fresh write), followed by `git diff --exit-code`, which was clean
every time. The runner is not committed (it is a scratch script); the table is its output.

| # | Break | Command | Observed |
|---|---|---|---|
| N1 | LPS path takes transIdxMPS (`engine.rs`) | `cargo test --test cabac engine_matches_decoder` | both engine tests FAIL |
| N2 | PutBit writes outstanding bits equal to, not opposite of, the bit | same | both FAIL |
| N3 | firstBitFlag ignored (first bit written) | same | both FAIL |
| N4 | bypass adds range for a 0 | same | both FAIL |
| N5 | EncodeFlush drops the `| 1` (stop bit) | same | both FAIL |
| N6 | ctxIdx 72, I set: n 69 → 68 in `cabac_init_9_18.tsv` | `--test cabac init_tables_match_standard`; `extract-tables.py --check` | FAIL; exit 1 |
| N7 | Equation 9-5 `>> 4` → `>> 3` | `--test cabac_contexts` | FAIL |
| N8 | coeff_abs_level_minus1 bin 0 inc `min(4)` → `min(3)` | `--test cabac_residual`; `matrix_sample_cabac` | roundtrip FAIL; matrix FAIL |
| N9 | coded_block_flag: unavailable neighbour counts 0 | `--test cabac_elements`; `matrix_sample_cabac` | FAIL; FAIL |
| N10 | cbp luma inc `a + 2b` → `2a + b` | `--test cabac_elements`; `cabac_zero_words_decode`; `matrix_sample_cabac` | FAIL; **passes** (noise codes every 8x8); FAIL |
| N11 | I mb_type bin 2 ctxIdxInc 3 → 4 | `--test cabac_elements`; `cabac_zero_words_decode` | FAIL; FAIL |
| N12 | mb_qp_delta ctx ignores the previous macroblock | `--test cabac_slice` | FAIL |
| N13 | cabac_alignment_one_bit written as 0 | `--test cabac_slice`; `cabac_trace_headers_clean` | FAIL; FAIL |
| N14 | no 0x03 after an RBSP ending in 0x00 (`nal.rs`) | `--test nal`; `cabac_zero_words_decode` | FAIL; FAIL |
| N15 | RawMbBits + 64 (`stuffing.rs`) | `--test cabac_residual cabac_zero_word_count` | FAIL |
| N16 | CABAC selects Constrained Baseline | `--test presets`; `cabac_trace_headers_clean` | FAIL; FAIL |
| N17 | mvd ctxIdxInc `sum > 32` → `>= 32` | `--test cabac_elements` | **passed** at first; FAIL after 5a577e6 |
| N18 | Table 9-45, state 20: transIdxLPS and MPS swapped in the TSV | `--test cabac` | **passed** at first (decoder shared the table); FAIL after 5a577e6 (both tests) |
| N19 | Table 9-44 [31][2]: 41 → 42 in the TSV | `--test cabac` | FAIL (both tests) |

N17 and N18 found two holes, closed in 5a577e6: the test decoder now carries its own copy of
Tables 9-44/9-45, and the mvd thresholds are tested on the boundary. Before that, N18 was
caught only by `extract-tables.py --check` and the conformance matrix.

The OpenH264 size limit (9.4, item 8) was found by its failure: before
`fit_openh264`, `matrix_sample_cabac` failed on the 1920x1080 noise cell with
`dsOutOfMemory`; one byte over 7 077 886 still fails, as a bisection on that stream showed.

## 9.4 Deviations from the design

1. **No generated `init_*.rs` files** (02 §module map, 04 row "CABAC init"). The init values
   are TSVs in `data/`, one per standard table (`cabac_init_9_12.tsv` .. `_9_33.tsv`), parsed
   by `const fn` into `INIT: [[Option<(i8, i8)>; 4]; 1024]` (column 0: I, 1..3:
   cabac_init_idc 0..2), as WP1 did for its tables (7.4 item 1). One file per standard table
   keeps every file under 250 lines and each traceable to its source lines; the parse
   asserts that every ctxIdx except 276 appears exactly once.
2. **Table 9-26 misprints ctxIdx 641 for 541.** `tables_cabac.py` lists the erratum, applies
   it, dies if the misprint is ever corrected, and names it in the TSV's title.
3. **Tables 9-12 and 9-17 have no per-slice-type columns**; the script copies their (m, n)
   into all four sets, as 9.3.1.1 specifies.
4. **`extract-tables.py` was split** (it reached 250 lines): `tables_common.py` and
   `tables_core.py` hold WP1's code unchanged; `tables_cabac.py` is new.
5. **CABAC uses CAVLC's coefficient limit** (`MAX_LEVEL` 2063) in analysis, so decisions are
   identical across coders and the 9.2 saving measures entropy coding only. CABAC itself
   has no such limit; WP6/WP7 may lift it when they add CABAC rate estimates.
6. **cabac_init_idc lives in `Entropy::Cabac { init_idc }`** (new `CabacInitIdc`, no default);
   every CABAC preset row uses 0 (COMPAT Q34). I slices do not code it.
7. **Main profile signals constraint_set1_flag** (A.2.2: the stream obeys Main), with
   profile_idc 77.
8. **OpenH264 accepts at most 7 077 886 bytes per access unit.** The harness gives it the
   access unit without as many trailing cabac_zero_words as needed (0x000003 words that carry
   no data; the slice data is unchanged) and prints how many it held back; FFmpeg always
   gets the full stream. Only the 1920x1080 QP 3 noise cell needs this.
9. **The SEI options text gains `cabac=0|1`** (`syntax/sei.rs`).
10. **cabac_zero_words are appended after the last slice of the picture** (9.3.4.6 allows any
    slice); the count uses the whole picture's bins and NAL bytes.
11. **WP5's CABAC refusals are gone.** `resolve` maps `--cabac` / `Setup::cabac(true)` to
    `presets::CABAC` (now public), the one definition the CABAC preset rows use, so no second
    cabac_init_idc default exists. WP5's tests that asserted "CABAC is not supported yet"
    now assert the opposite: `--cabac` and `--preset medium --keyint 1 --qp 26` encode with
    profile_idc 77 (`cli::cabac_flag`, `cli::preset_parse`), `ext::tool_setters_reach_the_stream`
    reads entropy_coding_mode_flag 1 and profile_idc 77 from `trace_headers`, and
    `settings_layers::tunes_apply_on_the_preset` checks medium (+ zerolatency) resolves to
    CABAC, `--no-cabac` to CAVLC and ultrafast + `--cabac` to CABAC. `cli::exit_255_cases`
    and `cli::log_level` used `--cabac` only as an example of an unsupported option; they now
    use VBV (`--vbv-maxrate 100 --vbv-bufsize 100`, WP4).

## 9.5 Seams for the next work packages

- **WP2 (P-frames)**: `entropy/cabac/inter.rs` has mb_skip_flag, P mb_type (inter and the
  intra prefix plus I suffix at ctxIdxOffset 17), sub_mb_type, ref_idx and mvd, each with
  its ctxIdxInc from a `PartNb` neighbour (`Unavailable | Skip | Intra | Inter { ref_idx,
  mvd }`), unit-tested but not called. To wire them:
  - pass `InitSet::Inter(cabac_init_idc)` from `encoder/slice.rs` for P slices (it passes
    `InitSet::I` today) and code cabac_init_idc in the slice header when
    entropy_coding_mode_flag is 1 and the slice is not I;
  - `Cabac::mb_type` already uses the P-slice form for intra MBs when the set is Inter;
  - add `NbKind::{Skip, Inter}` to `entropy::NbMb`. `ctxinc::mb_type_i`'s condTerm and
    `coded_block_flag`'s neighbour rules then need the inter cases of 9.3.3.1.1.1 and
    9.3.3.1.1.9: a skipped neighbour counts 0 for cbf and cbp; an unavailable neighbour
    counts 0 for an **inter** current macroblock (1 only for intra);
  - a skipped macroblock writes mb_skip_flag and end_of_slice_flag but no mb_qp_delta, so
    `Cabac::end_mb` must clear `prev_qp_delta_nonzero` for it (9.3.3.1.1.5: "mb_type is
    P_Skip");
  - `Contexts::state_mut` panics on a context with no initial value for the set, so using
    an inter context in an I slice fails fast.
- **WP4 (rate control)**: `slice::write` returns `CodedSlice { rbsp, bins }`; the bin count
  is what 9.3.4.6 needs, and is available for rate estimates.
- **WP6/WP7 (RDO)**: `binarize::BinSink` takes (ctx, bin) pairs; a cost-only sink over
  `Contexts` gives CABAC rate estimates with the production binarisation.
- **WP8 (High, 8x8)**: ctxBlockCat 5 (and 6..13 for 4:4:4) need their ctxIdxOffsets from
  Table 9-34 and the init values, already extracted for every ctxIdx up to 1023; `BLOCK_CAT_OFFSET`
  already holds all 14 columns of Table 9-40, and `ctxinc::significance`
  needs the 8x8 ctxIdxInc mapping (Table 9-43). `abs_level` already handles cat 3's
  `4 - (cat == 3)` rule; 4:2:2 chroma DC (8 coefficients) is the first case where it bites.
