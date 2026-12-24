# 10. WP4 record: rate control and stream structure

WP4 (06-plan §6.2) delivers CQP, CRF, one-pass ABR and VBV, with qpmin/qpmax/qpstep, ipratio,
variance AQ, keyint/min-keyint/scene-cut decisions, and the full Annex A level and profile
rules. It was written while WP2 wrote P frames, on I-only streams; 10.8 records the
integration onto main (WP1, WP2, WP3, WP5, WP6), after which every result here is on IPP
streams with real P slices. This chapter records how the work was checked, the calibration,
the deviations, and the seams (10.7, all wired).

## 10.1 Running the checks

As in 7.1, plus the 300-frame runs of proof 4.4, which take about 4 minutes in release:

```
AVOCET_MEDIA_DIR=~/avarok/avocet-media cargo test --workspace --locked -- --test-threads 4
AVOCET_MEDIA_DIR=~/avarok/avocet-media cargo test --release -p avocet-harness --test rc_clips \
    -- --ignored --test-threads 2 --nocapture        # crf_scale (with VMAF), abr_accuracy, vbv_accuracy
python3 scripts/extract-tables.py --check <h264-202606.txt> crates/avocet-core/data   # 40 tables
```

`crf_scale` needs an FFmpeg built with libvmaf.

## 10.2 What was built

- **`ratecontrol::RateController`** is a pure state machine (SBIO: no I/O, no clock):
  - `plan(FrameType, &FrameCost) -> qp`;
  - `commit(FrameType, &FrameCost, qp, bits) -> Verdict::{Accept, Retry { qp }}`, where
    `bits` is the whole access unit.
  - `FrameCost { intra, inter, histogram_change, mbs }` comes from `ratecontrol::frame_cost`
    on a half-resolution luma (`LowRes`). `intra` is the minimum SATD over DC/V/H prediction
    per 8x8 block. `inter` is a small diamond search on the previous source picture, then
    SATD, never above intra. The cost is the same for every mode and frame type.
- **Modes.**
  - CQP: the P QP is the given QP; I = P − round(6·log2(ipratio)), so I = P − 3 at 1.40.
  - CRF: the P QP = 22 + (CRF − 23), plus 6·(1 − qcomp)·log2(intra cost per MB / 556),
    with qcomp 0.6 and the term held within ±10; I is the ipratio offset below it.
  - ABR: qscale = rate factor × complexity weight × repay. The complexity weight uses the
    frame's cost for its type (intra for I against 556 per MB, inter for P against 207). The
    rate factor is Σ(c_i/w_i)/target. The repay factor clamp(1 + excess/(ratetol·0.5 s of
    bits), ¼, 4) works off past error.
  - Every mode except CQP then applies qpstep, the type offset and qpmin/qpmax, then the VBV
    cap.
- **VBV** (`ratecontrol::vbv::Cpb`) is Annex C's CPB with cbr_flag 0, in exact integer time
  (units of 1/(BitRate·fps_num) s). The initial fullness D is at most CpbSize/BitRate, so no
  access unit can overflow the CPB (proof in the module doc). Only underflow has to be
  prevented:
  - `plan` caps the frame's predicted bits at what the CPB can take while keeping half the
    initial fullness after the frame's period.
  - `commit` returns `Retry` when the bits would underflow anyway, raising the QP by
    round(6·log2(1.05·over)) and at least 1.
  - At QP 51 the frame is accepted and counted in `vbv_violations()`. This happens only when
    the buffer is smaller than a QP-51 access unit.
- **Keyframes** (`KeyframePlanner`). The first frame is an IDR, and so is the frame that
  reaches keyint. A scene cut gives an IDR at or after min-keyint and an I picture before it.
  Auto min-keyint is keyint/10, or one second of frames when keyint is infinite. A scene cut
  needs both of these at sensitivity s:
  - inter/intra > 1 − s/400;
  - a 32-bin luma histogram distance > 5·(80 − s)‰.

  s = 0 is off, as in ultrafast's row; the other rows use 40.
- **AQ** (`analysis/aq.rs`): offset = strength·(log2(1 + variance) − frame mean), rounded and
  held within ±12. It is used in CRF and ABR only, as CQP is constant QP.
  - A macroblock without `mb_qp_delta` (P_Skip, or cbp 0 and not I16x16, by
    `MbDecision::codes_qp_delta`) must keep QP_pred. The picture coder therefore settles
    every such macroblock's QP to the predicted value before entropy coding and deblocking
    (`encoder/frame.rs::settle_qp`).
- **Stream structure.**
  - P pictures use nal_unit_type 1, nal_ref_idc 2 and slice_type 5; non-IDR I pictures
    (scene cuts before min-keyint) use nal_unit_type 1, nal_ref_idc 2 and slice_type 7.
  - `encoder/drive.rs::encode_frame` takes the planner's decision; `frame.rs::code_picture`
    codes from the stored reference and changes no state, so a `Retry` re-codes the same
    picture. The reference, frame_num and idr_pic_id are written by `accept` only after
    `Verdict::Accept`.
  - frame_num counts frames since the IDR, mod MaxFrameNum (16).
  - idr_pic_id alternates 0, 1.
  - Non-IDR pictures use sliding-window marking (adaptive flag 0).
  - SPS/PPS precede every IDR. pic_init_qp is the CQP value, the rounded CRF, or 26 for ABR
    (Q20).
- **Levels and profiles.**
  - `data/cpb_factors.tsv` is extracted from A.3.1 i/j and Table A-2:
    - Baseline/Main 1000/1200;
    - High 1250/1500;
    - High 10 3000/3600;
    - High 4:2:2 and High 4:4:4 4000/4800.
  - `level::select` applies, in this order:
    - MaxFS and the frame-dimension limit;
    - MaxMBPS;
    - MaxDpbMbs for `refs` frames, with MaxDpbFrames ≤ 16;
    - MaxBR and MaxCPB × the profile's VCL factor (see deviation 6), against the VBV
      maxrate/bufsize, or 2× the ABR target without VBV;
    - level 1b is never chosen.
  - `--level` forces a level (`level_of`); a VBV above the forced level's MaxBR or MaxCPB
    warns as x264 does ("VBV bitrate (X) > level limit (Y)", "VBV buffer (X) > level limit
    (Y)").
  - Profile: CAVLC → Constrained Baseline (66, cs0 = cs1 = 1), CABAC → Main. High and
    High 4:4:4 Predictive carry their factors for WP8.

## 10.3 Results

- **358 tests pass** in `cargo test --workspace` with the clips (no failures). Three
  harness tests are `#[ignore]`d 300-frame runs (`crf_scale`, `abr_accuracy`,
  `vbv_accuracy`), which pass with the command in 10.1. The WASM package's `npm test` passes
  79 Node tests and 76 Playwright tests (Chromium and WebKit, both builds).
- WP4's test binaries: core `aq` 3, `keyframe` 6, `level` 8, `profile` 2, `rate_params` 3,
  `rc` 8, `rc_math` 5, `vbv` 4, `settings_rate` 3; harness `rc_cells` 2, `rc_structure` 4,
  `rc_clips` 2 plus 3 ignored, `inputs` 1. CLI rate, GOP and exit tests sit in `cli`.
- TDD: commit `30743ee` (tests only) was checked out on its own. All nine changed or new
  core test binaries failed to compile against the wp1 code.
- **Bit-exact in FFmpeg and OpenH264, plus clean trace_headers.** Every stream below passed
  all three checks:
  - the matrix cells of 7.2 and WP2/WP3's P cells, unchanged;
  - 10 rate-control cells (`rc_cells`), now IPP: CRF 18/23/28/35/40 with AQ (the QP varies
    per macroblock, P_Skip and cbp-0 inter MBs keep QP_pred), ABR, ABR+VBV and CRF+VBV
    including a cell that forces a `Retry` on a P frame, 1 to 4 slices, all four deblocking
    settings, 18x34 to 1920x1080, keyint 2 and 3;
  - 4 CABAC P cells with AQ (`cabac_p_cells_decode_bit_exactly`: superfast and medium,
    CRF 18/23/30/35, a tight VBV), one synthetic so that it runs without the clips;
  - 7 structure streams (`rc_structure`): P slice_type 5, keyint exact, scene cuts.
  - `x264-fade`'s `fade_runs_and_decodes` (CRF through `Setup::default()`), un-ignored.

  Every VBV stream is also replayed through `tests/synth/hrd.rs`, an independent Annex C
  oracle in rational arithmetic. It found no underflow and no overflow, and
  `vbv_violations` was 0.

| Proof 4.4 row | Result (300 frames, IPP, real P slices) |
|---|---|
| CRF 18→23→28→33 strictly decreasing, each step ÷1.5–5 | A 49036/15520/5594/2874 kbit/s (÷3.16, 2.77, 1.95); B 15755/8806/5215/3364 (÷1.79, 1.69, 1.55); C 24325/4984/1540/772 (÷4.88, 3.24, 1.99); D 77877/37439/15223/5974 (÷2.08, 2.46, 2.55) |
| CRF 23 VMAF ≥ 88, clips A–C | 98.11, 98.30, 93.53 |
| ABR within max(3%, x264's \|error\| + 2) | A 2000 −0.20% (x264 +0.1%), A 6000 −0.49% (−0.4%), B 2000 +6.74% (+5.7%, tol. 7.7), B 6000 −0.15% (−1.5%, tol. 3.5), C 1000 −0.73% (+0.9%), C 3000 −0.98% (+2.5%, tol. 4.5), D 1000 +1.09% (−0.5%), D 3000 −0.20% (+8.5%, tol. 10.5) |
| VBV, 1 s buffer, A within −2%/+1%, C ≥ −10%, never under/overflow | A 4000 −0.47%, C 1500 −0.75%; Annex C replay clean |
| Auto level = x264 on spec 04's rows | `level::matches_x264_rows`, `auto_choice_matches_spec04` |
| keyint exact, idr_pic_id 0/1 (Q22, Q23) | `rc_structure::keyint_exact` (read back from the bitstream), `keyframe::keyint_exact` |

The ABR and VBV targets are spec 05 §5's, unscaled. A = pedestrian 1080p25, B = Sintel
1080p24, C = fourpeople 720p60, D = parkrun 720p50.

The test names map onto COMPAT.md's suites as follows:
- `rc::ipratio_offset`, `rc::qpstep_bound` and `rc::ratetol` are `avocet-core/tests/rc.rs`.
- `rc::keyint_exact` is both `rc_structure::keyint_exact` (bitstream) and
  `keyframe::keyint_exact` (planner).
- `rc::crf_scale`, `rc::abr_accuracy` and `rc::vbv_accuracy` are in
  `avocet-harness/tests/rc_clips.rs`.
- `quirk::auto_profile` is `profile::auto_profile`.
- `quirk::pic_init_qp` is `rate_params::pic_init_qp_is_the_nominal_qp`.

## 10.4 Calibration

Measured on avocet's own IPP streams of spec 07's clips, and on x264's (run as a black box,
`--preset ultrafast`). The probes were deleted; none is committed.

| Constant | Value | Measurement |
|---|---|---|
| `model::REF_INTRA_PER_MB` | 556 | geometric mean of the clips' geometric-mean half-res intra cost per MB over 300 frames: 424 (A), 134 (B), 761 (C), 2203 (D) |
| `model::REF_INTER_PER_MB` | 207 | the same for the inter cost over frames 1–299: 230, 58, 153, 900 |
| `predictor::START_COEFF_I` | 2.9 | geometric mean of bits·qscale/cost over frames 0–2 at QP 18/23/28/33/40 (range 1.93–4.04) |
| `predictor::START_COEFF_P` | 1.3 | the same over P frames, 55 frames with inter cost > 0: geometric mean 1.28 (range 0.15–4.68) |
| `model::QP_AT_ANCHOR`, `CRF_SLOPE` | 22, 1.0 | x264's P QPs move 1:1 with CRF (fourpeople P 21.03 at CRF 18, 26.03 at 23). Anchor 25.5 with slope 1.2 left Sintel's 28→33 step at ÷1.39: Sintel's rate flattens at high QP (2949 → 2331 kbit/s from QP 29.6 to 36.8). |
| scene cut, s = 40 | inter/intra > 0.9 **and** histogram > 20% | On pedestrian, inter/intra exceeds 0.9 on about 60 frames of fast motion and near-black frames; the histogram condition stops those being cut. The four frames where both move are fades. |
| `abr::REPAY_SECONDS`, `MAX_REPAY` | 0.5 s, 4 | 1 s with a factor within ½..2 left Sintel 2000 at +12.19% (tolerance 7.7); the per-type complexity weight then takes it from +7.27% to +6.74% |

x264 black-box facts the CLI matches: `--qp 23` codes I at 20 and P at 23; VBV with
`--qp` warns "VBV is incompatible with constant QP, ignored." and exits 0; at `--level 1`
with `--vbv-maxrate 10000 --vbv-bufsize 20000` it warns "VBV bitrate (10000) > level limit
(64)" and "VBV buffer (20000) > level limit (175)".

## 10.5 Deviations

1. *(Withdrawn.)* The I-only ×4/×8 target scaling is gone; the targets are spec 05's.
2. **VBV safety overrides qpmax.** The VBV cap and `Retry` may raise the QP above qpmax,
   because an underflow is a conformance failure and qpmax is a quality preference.
3. **The lowest lossy QP is 1.** No lossy path produces QP 0 (13.5): the I offset, the
   CRF/ABR plan and AQ are all held at 1 or above. CQP 0 and CRF < 1 are lossless (WP8):
   the controller then codes every frame, I and P, at QP 0 with no offset and no AQ
   (`rc::lossless_codes_every_frame_at_qp_0`; `lossless_source_exact` on IPP streams).
4. **VBV with CQP** warns and is ignored, as x264 does (`VbvIgnoredWithCqp`).
   `RateControl::Cqp` still has no VBV field.
5. **Auto min-keyint for an infinite keyint is one second of frames** (ceil(fps)). x264's
   keyint/10 has no value for an infinite keyint.
6. **The level check uses the VCL factor**, as spec 04 §6 and COMPAT Q18 now say
   (cpbBrVclFactor; the label read "cpbBrNalFactor" before). High 25000 stays at 4.0
   (20000 × 1.25), Constrained Baseline 20000 at 4.0 (× 1.0). The NAL factor is extracted
   too, for an HRD in the VUI.
7. *(Done.)* `--level` forces the level, with x264's VBV warnings above it.
8. **CQP above 51 clamps before the I offset.** x264 applies the ipratio offset before its
   clamp, so `--qp 90` codes I at 51; avocet clamps the QP to 51 first and codes I at 48
   (`cli::rate::qp_clamp`). `--qp 51` gives I 48 in both.
9. **Rate-control SEI text.** The options SEI carries avocet's rate-control fields, for
   example `rc=crf crf=23.00 qpmin=0 qpmax=81 qpstep=4 ipratio=1.40 ratetol=1.00 aq=1:1.00
   keyint=250 min_keyint=auto scenecut=0` (ultrafast), not x264's string (R20).
10. **Knob validation is WP5's.** WP4's own refusals of a scenecut above 100, a min-keyint
    above keyint and an AQ strength out of range are gone; WP5's range checks (non-negative,
    finite) remain. A scenecut above 100 acts as 100, AQ strength is held within 0–6, and a
    min-keyint above keyint only means a scene cut never starts an IDR before keyint does.
    qp, crf and bitrate keep their range checks.
11. **Ultrafast has AQ** (design 2.4), although x264's ultrafast row has aq-mode 0.

## 10.6 Negative controls

Each control used the same procedure:
- a script (not committed) applied one text mutation;
- it ran the named test binary and required the listed tests to fail;
- it restored the file by rewriting its saved bytes, so that cargo rebuilds;
- `git diff --exit-code` (or a byte compare with the saved copy, for a file with
  uncommitted edits) confirmed the restore.

Every row failed as expected and restored cleanly. Rows marked *observed* were the code at
the time, seen failing in the 300-frame run. The rows naming `drive.rs`, `frame.rs`,
`resolve_rate.rs`, `warnings.rs`, `predictor.rs`, `cabac/writer.rs`, the CLI, the WASM
package and the scenecut parameter were run after the integration (10.8); the others were
run on the I-only code and the tests they name are unchanged.

Two checks are themselves controls, and they run on every `cargo test`:
- `vbv::oracle_catches_underflow_and_overflow`;
- `rc_clips::abr_tolerance_control`, proof 4.5's ×1.1 bitrate log. It fails 7 of the 8 cells;
  the eighth is clip D at 3000, whose tolerance x264's own +8.5% widens to 10.5%. A ×1.15 log
  fails all 8.

| Check | Mutation | Test binary | Failed |
|---|---|---|---|
| VBV never underflows | `controller.rs`: `Retry` disabled | core `vbv` | `vbv_never_overflows` |
| Encoder honours `Retry` | encoder: `Retry` accepted as is | harness `rc_cells` | `rc_cells_decode_bit_exactly` (Annex C replay underflows) |
| Re-plan re-codes from the stored reference | `drive.rs`: `accept` before re-coding on `Retry` | harness `rc_cells` | `rc_cells_decode_bit_exactly` |
| Table A-2 | `cpb_factors.tsv`: High 1250 → 1251 | core `level`; `extract-tables.py --check` | `table_a2_matches_standard`, `matches_x264_rows`; exit 1 |
| DPB cap | `level.rs`: `dpb_frames <= 16` dropped | core `level` | `cpb_size_and_dpb_frames_bound_the_level` |
| ABR peak = 2× | `level.rs`: × 1 | core `level` | `rate_demand_follows_the_rate_control` |
| Profile | `profile.rs`: CABAC → High | core `profile` | `auto_profile`, `every_preset_row_follows_its_tools` |
| ipratio | `controller.rs`: offset × 0 | core `rc` | `ipratio_offset`, `crf_scale_on_the_model` |
| CRF scale | `model.rs`: slope 0.6 | core `rc`; harness `rc_clips` | `crf_scale_on_the_model`; `crf_scale_quick` |
| CRF calibration | anchor 25.5, slope 1.2 (*observed*) | harness `rc_clips --ignored` | `crf_scale`: Sintel 28→33 ÷1.39 |
| ABR repay | `abr.rs`: repay ≡ 1 | core `rc` | `abr_accuracy_on_the_model`, `ratetol` |
| ABR on clips | `abr.rs`: 1 s, ½..2 (*observed*) | harness `rc_clips --ignored` | `abr_accuracy`: Sintel 2000 +12.19% |
| ABR weight per type | `model.rs`: P weighed by intra | core `rc_math` | `abr_weights_a_frame_by_the_cost_of_its_type` |
| P predictor start | `predictor.rs`: P from the I coefficient | core `rc_math` | `predictors_start_from_the_measured_coefficients` |
| qpmin/qpmax | `controller.rs`: clamp dropped | core `rc` | `qp_bounds` |
| AQ only in CRF/ABR | `controller.rs`: AQ also in CQP | core `rc` | `ipratio_offset` |
| AQ sign | `aq.rs`: mean − log | core `aq` | `flat_gets_lower_qp_than_texture` |
| Lossless route | `rate.rs`: CRF lossless below 0.5 | core `rate_params` | `crf_below_one_routes_to_lossless` |
| Preset knobs | `presets.rs`: ultrafast scenecut 0 → 40 | core `presets` | `table_total_and_monotone` |
| keyint | `keyframe.rs`: `next > k` | core `keyframe` | `keyint_exact`, `keyint_one_and_infinite`, `scene_cuts_respect_min_keyint` |
| min-keyint | `keyframe.rs`: min-keyint ignored | core `keyframe` | `scene_cuts_respect_min_keyint` |
| scenecut parameter | `keyframe.rs`: params' scenecut ignored | core `keyframe` | `scene_cuts_respect_min_keyint` |
| Scene-cut metric | `keyframe.rs`: histogram condition always true | core `keyframe` | `scene_cut_threshold` |
| Histogram | `lowres.rs`: every sample in bin 0 | core `keyframe`; harness `rc_structure` | `metric_separates_cuts_from_motion`; `scene_cut_starts_an_idr` |
| settle_qp (P with AQ) | `frame.rs`: QP not settled | harness `rc_cells` | `rc_cells_decode_bit_exactly`, `cabac_p_cells_decode_bit_exactly` |
| WP2's P10: a skip keeps the previous mb_qp_delta context | `cabac/writer.rs`: `skip` copies the previous flag | harness `rc_cells`, with and without clips | `cabac_p_cells_decode_bit_exactly` |
| mb_qp_delta presence | `decision.rs`: `codes_qp_delta` always true | harness `rc_cells` | `rc_cells_decode_bit_exactly` |
| Non-IDR I is a reference | `frame.rs`: I with nal_ref_idc 0 | harness `rc_structure` | `scene_cut_starts_an_idr` |
| P planned as P | `drive.rs`: P planned as I | CLI `cli` | `p_frame_lines`, `qp_clamp` |
| idr_pic_id | never toggled | harness `rc_structure` | `keyint_exact` |
| frame_num wrap | mod 15 | harness `rc_structure` | `frame_num_wraps` |
| ipratio knob | `resolve_rate.rs`: ×10 | core `settings_rate` | `knobs_reach_params` |
| vbv-init in kbit | `resolve_rate.rs`: always permille | core `settings_rate` | `knobs_reach_params` |
| VBV with CQP warns | warning dropped | core `settings_layers` | `soft_warnings` |
| VBV above a forced level | `warnings.rs`: level check dropped | core `settings_rate` | `vbv_above_a_forced_level_warns` |
| CRF over bitrate, clamp 51 | `resolve_rate.rs`: order swapped; clamp dropped | core `settings` | `rate_precedence_and_clamps` |
| Per-frame QP in the CLI | `run.rs`: the params' QP | CLI `cli` | `verbose_line`, `p_frame_lines`, `info_block_tags`, `qp_clamp` |
| Non-IDR I counted as I | `report.rs`: by kind == Idr | CLI `cli` | `scene_cut_before_min_keyint` |
| WASM per-frame QP | `session.rs`: I reported at P's QP | Node parity | 14 of 19 cases per build |
| WASM frame type | `session.rs`: P reported as IDR | Node parity | the 5 P-frame cases |
| WASM preset row | `core.js`: scenecut constant 40 | Node `api` | `presetDefaults returns the preset table row` |
| Lossless I frames at QP 0 | `controller.rs`: I offset applied at CQP 0 | core `rc`; harness `conformance`, `conformance_cabac` | `lossless_codes_every_frame_at_qp_0`; `lossless_source_exact`, `lossless_source_exact_cabac` (red before the fix) |
| WASM kernels gate | KERNELS names `analysis::cost::satd` (main's) | `kernels-are-vector.mjs` | `MISSING`, build exits 1 |

Four first attempts at a control passed, and each led to a fix:
- **Ignoring `Retry`.** No VBV cell ever produced a `Retry`, so a cell was added whose first
  plan overshoots (commit `a2db263`).
- **Dropping `settle_qp`.** It passed `rc_structure`, whose window has no cbp-0 I_NxN MB;
  `rc_cells` catches it.
- **The CLI's non-IDR I count** passed: no CLI test made a scene cut before min-keyint, so
  `scene_cut_before_min_keyint` was added.
- **min-keyint in the planner** passed with an auto value equal to the test's; the test now
  uses min-keyint 12, distinguishable from keyint/10.

## 10.7 Seams (all wired)

1. P frames are coded: nal_ref_idc 2, slice_type 5, planned as `FrameType::P` on the inter
   cost (`encoder/drive.rs`). The P→I mapping and `CoreEncoder::next_kind()` are gone; the
   keyframe planner decides IDR, I and P from keyint, min-keyint and the preset's scenecut
   (0 = off).
2. `Retry` re-codes the same frame from the stored reference; `accept` writes the new
   reference only after `Verdict::Accept`.
3. `MbDecision::codes_qp_delta` covers P_Skip and inter cbp 0; `settle_qp` uses it. WP2's
   P10 control (skip and the CABAC prev-qp_delta context) is now exercised end to end:
   `rc_cells::cabac_p_cells_decode_bit_exactly` fails under the P10 mutant, with and
   without the clips (10.6).
4. The P predictor starts from the measured coefficient (10.4).
5. The level's DPB demand is `refs`, not `MAX_NUM_REF_FRAMES`.
6. The ABR/VBV targets are unscaled; the 300-frame runs pass (10.3).
7. WP5 (11.5): CRF, ABR, VBV, qpmin, qpmax, qpstep, ipratio, ratetol and AQ go through
   `resolve` and the CLI/API (`params/resolve_rate.rs`); `Picture::qp` is the frame's QP and
   the CLI's Avg QP averages it; `--level` forces the level; VBV with CQP warns and is
   ignored.
8. WP6 (12.6): `lastFrame().qp` is the frame's QP and `lastFrame().type` is IDR, I or P from
   the core's decision. The refusal tests for CRF, ABR and keyint now expect success (the
   `unsupported` example is lossless qp 0); the parity suite adds IPP cases (clip at CQP 26
   and CRF 23, CAVLC and CABAC; 64x48 keyint 4 with ABR and CRF) and `cliStream` takes the
   rate and keyint. `presetDefaults` gains keyint, scenecut and aqStrength. The kernels gate
   names `kernels::satd::satd`: `analysis::cost::satd` is now inlined into its callers.
9. WP8: `RateControl::is_lossless()` is the single test; `Params::lossless()`, the profile
   and the controller all read it. The refusal is gone.

## 10.8 Integration onto main

`wp4` was rebased onto main (WP1, WP5, WP3, WP2), then onto WP6, keeping every test of both
sides. WP6's fix (#9) and WP8 (#10) were then merged in (a merge commit: every one of the
16 commits conflicted with WP8 in the same files, so the conflicts were resolved once).
The wasm session takes its frame kind from the core's keyframe planner, like the API; the
lossless cases flip from refused to encoding, and the browser error example is now
`no-level-fits`. The parts that changed shape:
- `encoder/picture.rs` became `encoder/frame.rs` and `encoder/drive.rs` around WP2's
  P-picture coder.
- WP5's `resolve` refused CRF, ABR and VBV; `params/resolve_rate.rs` resolves them instead,
  and the WP5 tests that asserted those refusals or a constant QP now assert x264's
  black-box behaviour (10.4).
- `cabac_slice` pins deblocking alpha 1 so its header stays unaligned now that CQP 33 codes
  the IDR at 30.

Observations for later work packages:
- Sintel's R-Q curve flattens at high QP. At CQP 36 avocet gives 1885 kbit/s against x264's
  1491, with 71% P_Skip against 75%: a mode-decision gap (WP2), not rate control.
- Fourpeople's CRF 18→23 step is ÷4.88, near the proof's ÷5 limit.
