# 8. WP2 record: P-frames

WP2 (06-plan §6.2) adds P pictures to the CAVLC Constrained Baseline encoder:
- a sliding-window reference buffer of 1..16 frames;
- quarter-sample motion estimation and compensation;
- P_Skip, P16x16, P16x8, P8x16 and P8x8 (sub-type P_L0_8x8 only);
- inter residual coding and inter deblocking strengths.

IDR + P streams decode in FFmpeg and OpenH264 to avocet's own reconstruction, byte for byte.
This chapter records:
- how that was shown;
- the negative controls behind each check;
- where the implementation departs from chapters 2–4.

## 8.1 Running the checks

The commands and environment variables are those of 7.1. The I + P cells are in
`crates/avocet-harness/tests/conformance_p.rs`. The release harness has five new options, each
overriding one field of the ultrafast row:
- `--keyint N|infinite`
- `--refs N`
- `--partitions on|off`
- `--merange N`
- `--subpel 0..3`

## 8.2 Results

**Test counts.**
- New core tests (each oracle is written from the clauses, independent of the encoder):
  - `interp::halfpel_vs_direct_6tap` checks luma prediction against 8.4.2.2.1 evaluated per sample. The coordinates are clamped as in 8-239/8-240. It covers 6 000 blocks of sizes 16x16 to 4x4, a fifth of them with vectors up to 300 samples outside the picture.
  - `interp::chroma_vs_equation_8_270` does the same for chroma.
  - `mvpred::vs_clause_8_4_1_3` compares over 20 000 predictions. Its oracle (`tests/motion_oracle`) works on luma locations through 6.4.11.7, 6.4.12 and 6.4.13.4. The pictures are random mixes of intra, P_Skip and partitioned macroblocks, cut into random slices.
  - `mvpred::directional_rules_are_exercised` guards the generator.
  - `skip::vs_clause_8_4_1_1` covers 8 000 macroblocks, more than 1 000 of them with a non-zero skip vector.
  - `dpb` covers 8-27, list0 order across the frame_num wrap, and the sliding window (three tests).
  - `deblock::bs_inter_rules` covers 8.7.2.1.
  - `satd` checks the kernel against H·D·H/2 (two tests).
  - `presets` gained monotonicity checks for refs, search method, range, sub-pel level, partitions and early skip, plus validation of the new fields.
- `conformance_p` has seven tests. The whole workspace suite passes: `cargo test --workspace --locked -- --test-threads 4`. `fmt --check`, `clippy -D warnings` and the 250-line check are clean.

**Short matrix.** `p_matrix_sample` has 36 cells of 10 frames each:
- every pairing of six sizes (16x16, 18x34, 176x144, 352x288, 1280x720, 1918x1078) with four deblocking settings (off, 0:0, −6:−6, 6:6);
- refs 1, 2 and 4, each with partitions both on and off;
- slices 1 and 4;
- keyint 4, 30, infinite and 1;
- QP from 1 to 51 in steps of 29 mod 51;
- clips, gradient, noise and checkerboard content.

All 36 cells pass in both decoders and `trace_headers`. `p_sample_covers_every_axis_value` fails if an edit drops one of these axis values.

**300-frame runs.** `p_long_*` encodes 300 frames of each of the four clips, in a centre window of 320x176 (720p clips) or 384x216 (1080p clips). Each window is run in three cells:

| refs | slices | partitions | QP | deblocking | keyint |
|---|---|---|---|---|---|
| 1 | 1 | off | 24 | 0:0 | 250 (preset) |
| 4 | 4 | on | 33 | off | 60 |
| 2 | 1 | on | 42 | 6:6 | infinite: one IDR, frame_num wraps 18 times |

All 12 cells pass in both decoders.

**Full 720p.** `p_full_720p` encodes 60 frames of fourpeople at the full 1280x720, with refs 2, partitions on, QP 27 and keyint 30. It passes in both decoders.

**Run time.** `conformance_p` runs in 35–45 s (debug build with opt-level 3, 4 threads).

**Extra checks with the release harness and FFmpeg.** Done during development and not part of the test suite. All decode to the reconstruction:
- 30 frames of 720p parkrun at refs 4 with partitions;
- the same at QP 22, refs 2, 4 slices, deblocking off and keyint 7;
- 120 frames of 1080p pedestrian_area at two settings (the speed figure below).

**TDD.** The test commit `1ba66ff` was checked out on its own. Every new test binary failed to compile: `avocet_core::inter`, `kernels`, `LumaMode::PSkip` and the new `ConfigError` variants were missing.

**Speed and quality.** These figures are informational, not a gate. Setup: release build, one thread, 120 frames of `pedestrian_area_1080p25_300f.y4m`, CQP. The wall time includes reading the y4m and writing the reconstruction. PSNR-Y is from `ffmpeg -lavfi psnr` against the source frames.

| Row | QP | Rate | fps | PSNR-Y |
|---|---|---|---|---|
| ultrafast (refs 1, diamond 16, sub-pel 2, no partitions) | 28 | 4 933 kbit/s | 19.1 (6.29 s) | 39.15 dB |
| refs 3, partitions on, sub-pel 3 (≈ medium's search) | 28 | 4 774 kbit/s | 6.3 (19.06 s) | 39.17 dB |

On the ultrafast run:
- 56% of macroblocks end as early skips, 14% as intra and 30% as coded inter.
- Disabling the intra check costs 43% more bits for −0.5 dB.
- Widening merange to 64 saves 2.4% of the bits.

Profile, ultrafast row:

| Share | Where |
|---|---|
| 20% | SATD (sub-pel refinement and intra mode decision) |
| 12% | intra 4x4 prediction (the intra check in P) |
| 10% | inter residual coding |
| 10% | deblocking |
| 6% | luma MC |
| 3% | building the half-pel planes |

## 8.3 Negative controls

The method is 7.3's, run by a script:
1. Apply one exact-string mutation.
2. Run the named test.
3. Rewrite the file from `git show HEAD:<path>`. This is a fresh write, so cargo rebuilds.
4. Require `git diff --exit-code`.

Every restore below was clean. The full suite passed afterwards. "Matrix" is `cargo test -p avocet-harness --test conformance_p p_matrix_sample`. "Long" is `… p_long_fourpeople`.

| # | Check | Mutation | Test | Observed |
|---|---|---|---|---|
| N1 | Quarter-sample MC | `inter/interp.rs` QPEL `[2][1]` second tap `(3,0,0)` → `(3,1,0)` | `--test interp halfpel` | `halfpel_vs_direct_6tap` FAILED at the sample assert |
| N2 | j rounding | `interp.rs` `+ 512` → `+ 511` | same | FAILED |
| N3 | Chroma MC | `inter/chroma_mc.rs` `+ 32` → `+ 31` | `--test interp chroma` | `chroma_vs_equation_8_270` FAILED |
| N4 | C → D substitution | `inter/mvpred.rs` drop `.or_else(… x - 1, y - 1)` | `--test mvpred vs_clause` | FAILED |
| N5 | 8.4.1.3.1 B, C ← A | `mvpred.rs` drop `(b, c) = (a, a)` | same | FAILED |
| N6 | Directional 16x8 | `mvpred.rs` lower 16x8 uses B, not A | same | FAILED |
| N7 | Median | `median` → `max` | same | FAILED |
| N8 | P_Skip zero rule | `inter/skip.rs` drop the B condition | `--test skip` | `vs_clause_8_4_1_1` FAILED |
| N9 | P_Skip availability | `skip.rs` treat a missing A as intra | same | FAILED |
| N10 | Neighbour gather, C block | `analysis/neighbours.rs` C at block (0,3) → (1,3) | `--test mvpred vs_clause` | **still passes**: an equivalent mutant. Without sub-8x8 partitions, blocks (0,3) and (1,3) always share a partition |
| N10b | same | C at block (0,3) → (2,3) | same | FAILED |
| N10c | Neighbour gather, A column | A's column 3 → 1 | same | FAILED |
| N11 | list0 order | `frame/dpb.rs` sort by FrameNum, not FrameNumWrap | `--test dpb` | `list0_descends…` and `sliding_window…` FAILED |
| N12 | Sliding window | `dpb.rs` evict the smallest FrameNum | `--test dpb` | `sliding_window_drops_the_smallest_frame_num_wrap` FAILED |
| N13 | bS, reference pictures | `deblock/strength.rs` compare ref_idx, not pictures | `--test deblock bs_inter` | FAILED ("same picture through another index") |
| N14 | bS, mv threshold | `>= 4` → `> 4` | same | FAILED |
| N15 | bS, coefficients | ignore q's coefficients | same | FAILED |
| N16 | SATD kernel | `t0.max(t1)` → `t0.min(t1)` | `--test satd` | proptest FAILED |
| N17 | Preset monotonicity | slow refs 5 → 9 (above slower's 8) | `--test presets` | `table_total_and_monotone` FAILED |
| N18 | refs validation | accept refs 0 | same | `validation_refuses_what_wp1_cannot_code` FAILED |
| N19 | merange validation | accept merange 3 | same | FAILED |
| N20 | Bit-exact, ref_idx te(v) | `entropy/cavlc/writer.rs` te → ue | Matrix | decode mismatch (FAILED at decoders.rs:85) |
| N21 | Bit-exact, mvd | mvd x written negated | Matrix | reconstruction mismatch (decoders.rs:151) |
| N22 | Bit-exact, mb_skip_run | trailing run of 1 not flushed | Matrix | FAILED |
| N23 | Bit-exact, inter cbp | intra column of Table 9-4 for inter MBs | Matrix | FAILED |
| N24 | Bit-exact, inter deblocking | bS mv threshold 4 → 8 in the encoder | Matrix | reconstruction mismatch |
| N25 | frame_num wrap | wrap at MaxFrameNum − 1 | Long | FAILED (decoder output differs) |
| N26 | Sliding window in a stream | N12's mutation | Long | FAILED. `Dpb::insert`'s distinct-frame_num assert fires before any decoder runs |
| N27 | list0 order in a stream | N11's mutation | Long | reconstruction mismatch (decoders.rs:151) |

The I-only controls of 7.3 still apply to `conformance.rs`, which now sets keyint 1 explicitly.

## 8.4 Deviations from the design

1. **The inter analysis is split into three files instead of being added to `analysis/decide.rs`** (06-plan lists `decide.rs (inter)`), to keep each file within 250 lines:
   - `analysis/pmb.rs`: the P macroblock decision;
   - `analysis/motion.rs`: the per-partition search;
   - `analysis/inter_code.rs`: inter residual coding with coefficient-cost decimation.

   `decide.rs` is unchanged. Two further new files:
   - `encoder/frame.rs` holds the per-frame loop;
   - `inter/mod.rs` holds the shared types (`Mv`, `BlockMotion`, `Partition`, `Area`, `MvLimits`).
2. **The early skip (03-speed M3) differs from the design.** The design tests "the 4x4 DC-only residual would quantise to zero". The code works in two steps:
   - It first gates on SAD(skip prediction) < 16 × the smallest |DC| that survives quantisation at that QP.
   - It then codes the residual in full. The macroblock becomes P_Skip only if nothing survives.

   This is exact, never a guess. It does cost a full residual coding on gated macroblocks.

   The same bound also gates the intra check in P. Intra is tried only when the best inter cost exceeds it (a heuristic). Intra in P is screened by I16x16 SATD + λ·(I16x16 bits + 4). Then the full intra decision (I4x4 included) runs.
3. **The half-pel planes are built for the whole picture after deblocking, not in row bands** (02 §2.6). Row bands are WP7's pipelining.

   Padding is 32 luma and 16 chroma samples, edge-replicated. A block's integer position is clamped per axis to `[-pad, len + pad - n - 1]`. Every vector the syntax allows is then exact, because beyond the border every sample read is the replicated edge. The search window itself is the border window intersected with the level's MaxVmvR (Table A-1) and the ±merange window around the predicted vector.
4. **Sub-pel levels are avocet's own.** 0 means integer only; 1 half-pel; 2 half then quarter; 3 four alternating rounds. Nothing maps x264's `--subme` 0–11 yet (COMPAT C41 belongs to WP5).

   Preset rows:

   | Preset | Entropy | refs | Search | sub-pel | Partitions | Early skip |
   |---|---|---|---|---|---|---|
   | ultrafast | CAVLC | 1 | diamond 16 | 2 | off | on |
   | superfast | CABAC | 1 | diamond 16 | 2 | off | on |
   | veryfast | | 1 | hexagon 16 | 2 | on | |
   | faster, fast | | 2 | | 3 | | |
   | medium | | 3 | | | | |
   | slow | | 5 | | | | |
   | slower | | 8 | | | | |
   | veryslow | | 16 | hexagon 24 | | | |
   | placebo | | | | | | off |

   A blank cell repeats the row above it. Chapter 3's measurements should retune these rows (WP9).
5. **The inter quantiser uses a separate dead zone.** It rounds with an offset of 1/6, against 1/3 for intra (`transform::quant::DeadZone`, `quantise_dz`). Decimation uses a run-length cost per coefficient:
   - an 8x8 costing < 4 is dropped;
   - all luma is dropped when the macroblock total is < 6;
   - a chroma component's AC is dropped below 4.

   These are encoder choices, not normative.
6. **`cost::satd` (WP1) now delegates to `kernels::satd::satd`.** This leaves one SATD implementation (SSOT). The kernel computes the horizontal butterflies as 2·max(|a|, |c|). The outputs are identical: the 1080p stream above was byte-identical before and after the change.
7. **The `SliceKind` given to `SyntaxCtx::gather` comes from the slice header's `SliceType`** inside `slice::write`, not from a separate argument, so that there is one source.
8. **keyint (`Params::keyint`, from the preset row: 250) is applied by `CoreEncoder::next_kind()`.** It returns IDR every keyint frames, never with Infinite. This is fixed-interval placement with no scene cut; WP4's `ratecontrol/keyframe.rs` takes over the decision.
9. **Only list0 initialisation is used.** There is no `ref_pic_list_modification`, no MMCO, and no P_8x8ref0. Each P slice sets `num_ref_idx_active` to the number of frames in the DPB, with the override flag when that differs from the PPS default (refs). `idr_pic_id` alternates 0/1.

## 8.5 Shared types touched (all additive)

- **`params`**: `Params` gains `refs`, `keyint: Keyint`, and `motion: Motion { method: MeMethod, range, subpel, partitions, early_skip }`. All are filled from `PresetRow`. `ConfigError` gains `RefsOutOfRange`, `MeRangeOutOfRange` and `SubpelOutOfRange`.
- **`entropy::writer`**:
  - `SliceKind { I, P { num_ref_idx_active } }` and `MbType::P(Partition)`.
  - `SyntaxCtx` gains `slice` and `inter`. `gather(slice, decisions, cur, ctx)` takes the slice kind as its first argument.
  - `EntropyWriter` gains `skip(ctx, skipped)`, `sub_mb_type(ctx, part, t)`, `ref_idx(ctx, part, idx)` and `mvd(ctx, part, Mv)`.
- **`entropy::mb_layer`**: in P slices, `skip` is called for every macroblock first. A skipped macroblock then calls only `end_mb`.
- **`analysis`**: `LumaMode::{PSkip { mv }, Inter(InterPred)}`, `MbDecision::{is_intra, block_motion}`, and `MotionNb::gather(decisions, ctx)`. `chroma::encode_pred` and `block::transform_quant_dz` take a prediction and a dead zone.
- **`deblock`**: `SliceFilter::new(first_mb, deblock, refs)` takes the reference picture ids of list0. `strength::bs(p: &Side, q: &Side, mb_edge)` replaces the intra-only rule.
- **`syntax`**: `SliceHeader { first_mb, slice_type: SliceType { Idr { idr_pic_id }, P { num_ref_idx_active } }, frame_num, qp, deblock }`. Also:
  - `PicParams::num_ref_idx_l0_default_active`;
  - SPS `max_num_ref_frames = refs`;
  - log2_max_frame_num of 4, or 5 when refs ≥ 15 (COMPAT Q13).

## 8.6 Seams for the next work packages

- **WP3 (CABAC)** needs these neighbour contexts:
  - mb_skip_flag: A/B skipped;
  - mb_type in P: the prefix and suffix bins;
  - ref_idx: refIdxZeroFlag of A/B;
  - mvd: the sum of |mvd| of A and B per component.

  `MbDecision`'s `LumaMode::Inter(InterPred { mvd, .. })` keeps every partition's mvd, and `MotionNb` shows how A/B/C/D map onto 4x4 blocks. Add the mvd/ref neighbours to `SyntaxCtx::gather`. `EntropyWriter::skip` is where CABAC codes mb_skip_flag; the CAVLC run lives inside `Cavlc`.
- **WP4 (rate control)** can replace `CoreEncoder::next_kind()` and call `encode_frame(src, FrameKind)` directly. The early-skip and decimation thresholds read the macroblock QP (`MbCtx::qp`), so a per-MB QP flows through. `level::select` is already called with `dpb_frames = refs`.
- **WP5 (API/CLI)**:
  - `--ref`, `--keyint`/`infinite`, `--me`, `--merange` and `--partitions` map onto `Params::{refs, keyint, motion}`.
  - The `--subme` map (C41) onto `Motion::subpel` 0..3 is still to be written.
  - `RefsOutOfRange`, `MeRangeOutOfRange` and `SubpelOutOfRange` are the validation errors.
- **WP7 (threads)**: the per-MB analysis reads only `decisions[..addr]` (via `Neighbours::gather` and `MotionNb::gather`) and the reference pictures, so the wavefront dependency is the MBs at A, B, C and D. `half_planes` is a pure function of one deblocked plane and can be split into row bands. `RefPicture::refill` reuses evicted buffers.
- **WP8 (High)** must add the 8x8 transform's bS rule (coefficients per 8x8) in `strength::bs`. Inter 8x8 residual would go through `analysis/inter_code.rs`.
- **WP9 (speed)**:
  - SATD in refinement is the largest single cost. Its candidate rings evaluate full `predict_luma` + SATD.
  - The intra check in P (I4x4 prediction) comes next.

## 8.7 Wiring into the WP5 interface

After the rebase onto WP5, the work in 11-wp5-record §11.5 for WP2 is done.

**Settings.**
- `resolve` no longer refuses P-frames.
- `params/resolve_inter.rs` maps the explicit settings over the preset row:

| Setting | Becomes | Clamp or rule |
|---|---|---|
| `keyint` | `Keyint` | 0 and 1 give an IDR every frame; values past `u32::MAX` saturate |
| `min_keyint` | `MinKeyint::Auto` or `Frames` | 0 means auto, as in R14 |
| `scenecut` | `scenecut: u32` | default from the new preset column: 0 in ultrafast, 40 elsewhere (spec 03) |
| `refs` | `refs` | clamped to 1..=16 (C30) |
| `me` | `SearchPattern` | dia is diamond; hex, umh, esa and tesa are hexagon (the warning stays) |
| `merange` | `motion.range` | clamped to 4..=512 |
| `subme` | `motion.subpel` | C41: 0 → 0, 1 → 1, 2–3 → 2, 4–11 → 3 |
| `partitions.p8x8` | `motion.partitions` | |
| `fast_pskip` | `motion.early_skip` | C44 |

- WP2's own `MeMethod` is renamed `SearchPattern`, so it no longer clashes with the settings' x264 `MeMethod`.
- `level_warnings` and `level_of` take `refs` as the DPB size.

**API.**
- `Encoder::encode` codes the kind that `CoreEncoder::next_kind()` gives, and `Picture::frame_type()` and `keyframe()` follow it.
- `FrameSummary` counts intra, inter and P_Skip macroblocks. These counts are exposed as `Picture::mb_counts() -> ext::MbCounts`, which is additive, like the other `ext` methods.
- The AUD `primary_pic_type` is 0 for IDR pictures and 1 for P pictures (Table 7-5).
- The first NAL unit of a P access unit takes the 4-byte start code only when no AUD precedes it.

**CLI.**
- `report::RunTotals` keeps the totals of I and P pictures separately and prints a `frame I:` line and a `frame P:` line (spec 02 §4).
- The `-v` line prints:
  - `NAL=2 Slice:P` for P pictures;
  - `Poc:` as 2 per frame since the last IDR;
  - the picture's own I, P and SKIP macroblock counts.

**Decision for the integrator: scenecut is stored but not acted on.** There is no scene-cut detection before WP4 (`ratecontrol/keyframe.rs`). Any scenecut value therefore gives IDRs exactly every keyint frames, which is x264's scenecut-0 behaviour. No warning is emitted. A warning would change the stderr of every non-ultrafast run, and COMPAT C29 already records that cut positions differ.

**Tests.** These tests used to assert the refusals and now assert the mapping:
- `settings::keyint_forms`;
- `api::setup::r13_keyint`;
- `api::ext::keyint_profile_level`, which also checks the macroblock counts;
- the CLI tests `keyint_forms`, `ref_clamp`, `merange`, `subme_map` and `no_fast_pskip`.

New tests:
- `settings_inter` (6 tests);
- `api::ext::r15_scenecut_zero_spaces_idrs_exactly`;
- `cli::p_frame_lines`;
- an I + P case in `quirk::aud_primary_pic_type`, decoded bit-exactly in both decoders.

**Negative controls.** Each mutation below made its test fail, and each restore left `git diff --exit-code` clean.

| # | Mutation | Test that failed |
|---|---|---|
| W1 | subme 4 mapped to 2 | `subme_map` |
| W2 | ref 0 not clamped | `refs_clamp_to_1_16`, which fails through validation |
| W3 | explicit keyint ignored | CLI `keyint_forms` |
| W4 | the encoder always codes IDR | `r13_keyint`, `keyint_profile_level`, `r15_scenecut_zero_spaces_idrs_exactly` |
| W5 | the P AUD written as type 0 | `aud_primary_pic_type` |
| W6 | skip count taken from the inter count | `keyint_profile_level` |
| W7 | the second summary line labelled `I` | `p_frame_lines` |
| W8 | POC +1 per frame | `p_frame_lines` |
| W9 | dia mapped to hexagon | `me_map` |
| W10 | fast-pskip ignored | `no_fast_pskip` |

## 8.8 CABAC P slices (after WP3)

WP3 merged CABAC for I slices. wp2 was rebased onto it and then gained CABAC P slices, following the WP2 notes in 09 §9.5.

**The rebase.** Every test of both sides was kept:
- The I-only matrix lives in WP3's `tests/common/matrix.rs`, whose `params` now sets keyint 1. The preset's 250 would otherwise put P frames into the I-only cells, CAVLC and CABAC alike.
- `EntropyWriter` keeps WP3's `MbType::i_slice_value` and `CodedSlice { rbsp, bins }`, plus WP2's `SliceKind`, `skip`, `sub_mb_type`, `ref_idx` and `mvd`.
- cabac_zero_words (`stuff`) moved into `encoder/frame.rs` and takes the slice's NAL type.
- The rebased P-frame commits implement the four new `Cabac` methods as `unimplemented!`. Those intermediate commits compile, but CABAC P streams panic in them. The stubs go in "feat(core): CABAC P slices".

**What was wired.**
- `encoder/slice.rs` initialises P slices from `InitSet::Inter(init_idc)`.
- `syntax/slice_header.rs` codes cabac_init_idc in CABAC P slices.
- `Cabac` writes the following through the tested `inter.rs` helpers:
  - mb_skip_flag;
  - P mb_type, from `MbType::p_slice_value`, which is now shared with CAVLC;
  - sub_mb_type;
  - ref_idx_l0 and mvd_l0.
- `NbKind` gains `Skip` and `Inter`. `NbKind`, `NbMb` and `PartNb` move to `entropy/nb.rs`.
- `SyntaxCtx` carries the 6.4.11.7 partitions (ref_idx, mvd) of A's right column, B's bottom row and the current macroblock. Inside the macroblock, the A and B partitions are always partitions coded earlier.
- `coded_block_flag` counts an unavailable neighbour as `!inter`.
- `intra_chroma_pred_mode` counts intra neighbours only.
- The mb_qp_delta context needed no code. A skipped macroblock never calls `qp_delta`, so `end_mb` clears `prev_qp_delta_nonzero`.

**Tests.**
- `cabac_p` (5 tests): cabac_init_idc 0, 1 and 2 in P headers only; the coded_block_flag and intra_chroma_pred_mode rules; and `gather` for skipped, inter, intra and unavailable neighbours.
- `cabac_slice::mb_qp_delta_context_after_a_skipped_macroblock`. It was added after the code, because the rule held by construction.
- The P matrix runs each of its 36 cells with CAVLC and with CABAC (72 cells). The coverage test checks every axis value per coder.
- `p_cabac_init_idc_every_value` decodes init_idc 0, 1 and 2.
- The long runs moved to `conformance_p_long.rs`. They alternate the coders per clip, so each coder meets each of the three long-run configurations, and the full 720p cell runs both coders.
- Every stream is bit-exact in FFmpeg and in OpenH264.

**Negative controls.** Each restore was a fresh write from HEAD, followed by a clean `git diff --exit-code`.

| # | Mutation | Test | Observed |
|---|---|---|---|
| P1 | cabac_init_idc not written | `cabac_p`; `p_cabac_init_idc_every_value` | FAIL; FAIL |
| P2 | P slices always use the idc 0 set | `p_cabac_init_idc_every_value` | FAIL |
| P3 | a skipped neighbour counts as not skipped for mb_skip_flag | `p_cabac_init_idc_every_value`; `p_matrix_sample` | **passes**; FAIL |
| P4 | P mb_type value + 1 (mod 4) | `p_cabac_init_idc_every_value` | FAIL |
| P5 | partition A inside the macroblock read from macroblock A | `cabac_p`; `p_matrix_sample` | FAIL; FAIL |
| P6 | B's top row used for its bottom row | `p_matrix_sample` | FAIL |
| P7 | A's left column used for its right column | `cabac_p`; `p_matrix_sample` | FAIL; FAIL |
| P8 | an unavailable neighbour counts 1 for coded_block_flag of an inter MB | `cabac_p`; `p_matrix_sample` | FAIL; FAIL |
| P9 | intra_chroma_pred_mode counts inter neighbours | `cabac_p`; `p_matrix_sample` | FAIL; **passes** (equivalent) |
| P10 | a skip keeps the previous mb_qp_delta context | `cabac_slice`; `p_matrix_sample` | FAIL; **passes** (equivalent) |
| P11 | sub_mb_type + 1 | `p_matrix_sample` | FAIL |
| P12 | neighbour ref_idx read as 0 | `p_matrix_sample` | FAIL |
| P13 | neighbour mvd components swapped | `p_matrix_sample` | FAIL |
| P14 | mvd y coded with the x contexts | `p_matrix_sample` | FAIL |
| P15 | the entropy axis holds CAVLC twice | `p_sample_covers_every_axis_value` | FAIL |

The three passing cases:
- P3: the init_idc cell is too small to reach the case.
- P9: inter macroblocks carry intra_chroma_pred_mode 0, so in the matrix the mutant is equivalent. The unit test, with a hand-made neighbour, sees it.
- P10: every matrix cell has constant QP, so mb_qp_delta is always 0 and the mutant is equivalent. `cabac_slice` sees it, and WP4's adaptive quantisation will exercise it end to end.
