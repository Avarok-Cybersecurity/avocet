# 21. Native record, round 2: single-thread speed and weighted prediction

The goal was the same as in chapter 19: single-thread speed at equal quality against
`x264 --threads 1`, by round 3's hull method (16.3), on the four clips. Ultrafast came
first, then superfast, natively and in wasm. At the start (`cc76f8f`, record 19) the native
ultrafast hull ratios were 1.16 (parkrun), 0.76 (fourpeople), 0.68 (pedestrian) and 0.55
(sintel), and superfast was 0.30-0.62. The tools were the RD-neutral kind: work that leaves
the stream byte for byte as it was, plus one standard coding tool, explicit weighted
prediction. Weighted prediction is held to the RD limits (bitrate ±2 %, VMAF ≥ x264 − 0.5,
PSNR-Y ≥ x264 − 0.1 dB at equal bitrate) and is checked on all four clips with both decoders.

**Result.** Every change but one keeps the stream byte for byte; explicit weighted
prediction changes it, and only where a picture's brightness changes (sintel's fade). On
sintel at equal bitrate it gained 2.13 dB PSNR-Y and 2.85 VMAF at ultrafast, 1.20 dB and
2.11 VMAF at superfast (measured before the merge of frame threads; after it, with weights
from the sources, the matched points moved by at most 0.15 dB, table 21.4). The speed of
the round, native and wasm, is measured in CI, see the bench workflow: timing runs go to
GitHub-hosted runners, not to the shared development machine.

## 21.1 Profile, before any change

Machine: Apple M3 Max (aarch64), 120-frame cuts, each clip at its matched CRF, one thread,
samply (`bench/profile_summary.py`). Self time by stage (%), ultrafast then superfast:

| stage | park uf | four uf | ped uf | sint uf | park sf | four sf | ped sf | sint sf |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| SATD | 11.4 | 5.8 | 9.3 | 8.7 | 8.6 | 5.7 | 8.4 | 7.8 |
| intra prediction + decision | 4.6 | 4.7 | 16.0 | 12.5 | 2.6 | 5.5 | 22.7 | 20.9 |
| DCT / quant / recon | 15.6 | 14.5 | 8.8 | 10.5 | 6.8 | 8.3 | 5.2 | 5.3 |
| sub-pel interpolation / MC | 12.4 | 14.7 | 10.9 | 12.3 | 6.4 | 9.6 | 7.8 | 7.8 |
| entropy (CAVLC / CABAC) | 16.0 | 10.3 | 8.7 | 8.8 | 43.1 | 11.9 | 13.1 | 13.6 |
| deblock | 0 | 0 | 0 | 0 | 12.7 | 20.0 | 13.8 | 14.7 |
| motion search (rest) | 8.5 | 6.0 | 11.2 | 8.5 | 5.1 | 3.5 | 6.2 | 5.7 |
| copies / allocation | 8.7 | 10.1 | 8.6 | 9.8 | 3.2 | 8.8 | 5.2 | 4.7 |
| rate control / lowres | 2.6 | 6.2 | 4.9 | 4.6 | 0.9 | 3.8 | 2.2 | 3.0 |
| other | 16.2 | 22.7 | 15.9 | 18.7 | 8.8 | 20.8 | 12.0 | 12.9 |

**Ranking.** At superfast the CABAC engine led on parkrun (43 % entropy, most of it the
binary arithmetic coder), and deblocking took 13-20 % everywhere. On the 1080p clips intra
decision led (16-23 %). Named items that were not kernels came next: `memmove` (7.5-8.5 %),
`inter_code::block_cost` and `codes_nothing` (the early-skip test, up to 19 % inclusive on
fourpeople ultrafast), `MbSummary::of` (4-7 %), `half_planes_band` (3-6 %) and the lookahead
(`lowres::block_cost`, 4-8 %). A later inline-resolved profile found two more:
`core::array::from_fn` builds its array element by element, and it sat inside the intra
predictors, the 8x8 quantiser and the 8x8 scaler (3-4 % on pedestrian superfast). Counting
the levels of skipped macroblocks for the slice writer was also 5.5 % on fourpeople
ultrafast.

**Sintel**, the worst clip, was analysed frame by frame at superfast against x264 at the
matched bitrate (`ffmpeg psnr` per frame, `ffprobe` packet sizes; PSNR from the mean MSE):

| segment | avocet before | avocet after (weights from the reconstruction) | x264 superfast |
|---|---|---|---|
| frames 0-37, fade from black | 944 kB, 40.60 dB | 502 kB, 42.05 dB | 601 kB, 42.58 dB |
| frames 38-45, black | 24 kB, 58.08 dB | 33 kB, 67.16 dB | 22 kB, 71.14 dB |
| frames 46-119 | 1677 kB, 44.49 dB | 2127 kB, 45.64 dB | 1991 kB, 46.29 dB |

The first third of the clip is a fade. Without weighted prediction every P picture of a fade
predicts a brightness it does not have, so avocet spent 57 % more bits on it than x264 for
2 dB less, and the rest of the clip was starved. x264 uses `--weightp` from superfast. With
weighted prediction the fade costs avocet fewer bits than x264, and the bits move to the
rest of the clip. A smaller cost is a lower B-picture quality in the second part (B
pictures 1.5-3.7 dB below x264's). A larger `pbratio` was measured: 0.1 dB, not taken.

## 21.2 What was built

| change | kind | where |
|---|---|---|
| Intra_4x4 and Intra_8x8 searches stop once their running cost cannot be chosen (the cost only grows); `decide::search_limit` is the one rule, ties going to Intra_8x8 as in the decision | byte-identical | `analysis/{luma4,luma8,decide}.rs` |
| CABAC engine writes bytes: `low` holds the bits above the window, `queue` counts them, a carry propagates back into the bytes written; renormalisation by `leading_zeros`; the decision selects both outcomes instead of branching on the bin | byte-identical | `entropy/cabac/engine.rs` |
| Explicit weighted prediction of P slices (below) | changes the stream | `inter/weight.rs`, `analysis/weights.rs`, `analysis/{pmb,motion}.rs`, `encoder/{task,context,job,drive}.rs`, the `avocet` crate's `frames/code.rs`, `syntax/{pps,slice_header}.rs`, `params/{presets,params,profile,resolve}.rs` |
| The lookahead's diamond search reads SADs in place (no 8x8 copy per probe), never probes the position it came from again, and skips duplicate candidates | byte-identical | `ratecontrol/lowres.rs` |
| The early-skip test and chroma noise test skip the zig-zag scan and the cost walk for blocks without a level | byte-identical | `analysis/inter_code.rs` |
| A skipped macroblock's summary is empty without counting its levels | byte-identical | `entropy/summary.rs` |
| Prediction grids, 8x8 quantisation and 8x8 scaling fill zeroed arrays instead of `array::from_fn` | byte-identical | `intra/{mod,pred16x16}.rs`, `transform/{quant,scale}.rs` |

**Weighted prediction** (8.4.2.3, explicit mode, `weighted_pred_flag` 1,
`weighted_bipred_idc` 0). For each P picture `analysis::weights::estimate` compares the
picture's source with the source of RefPicList0[0] (the reference planned last), per
component (luma; Cb and Cr together): the weight is the
ratio of the standard deviations in 1/64 (`luma_log2_weight_denom` and
`chroma_log2_weight_denom` 6) and the offset matches the means, which models a fade exactly.
A weight is kept only when it lowers the co-located absolute difference over every fourth
row by at least 1/16; an unchanged picture, new content or motion stays unweighted. Only
RefPicList0[0] is weighted; every other reference carries both flags 0. Predictions from
reference index 0 are weighted exactly by Equation 8-274 per partition, P_Skip included.
The motion search reads a weighted copy of the reference (all four luma planes and both
chroma planes, weighted once per picture). Weighting
interpolated samples instead of interpolating weighted ones differs only by rounding there;
the coded prediction is the exact one.

**With frame threads** (chapter 20, merged during this round) a P picture starts before
its reference is complete, so the weights cannot read the reconstructed reference. The
first form did: it estimated against the reconstruction. The merged form estimates from the
sources when the picture is planned (`FrameTask::weights`, `encoder/task.rs`), so every
driver plans the same weights and every thread count codes the same stream. The weighted
copy is made where the picture is coded. The sequential driver makes it in `Context::code`
and reuses its storage. A frame thread's analyser makes it once the whole reference is
final, so only pictures that carry weights wait for their reference. `PictureJob` holds the
copy and puts it in place of RefPicList0[0] for the search; a weighted slice analysed
without it fails at once.

It is on in every preset row, except where it would change the profile:
`params::weighted_p` uses it only in streams with P pictures that are Main or more anyway
(B slices or CABAC). Ultrafast codes B pictures, so its streams were already Main; a CAVLC
stream without B pictures stays Constrained Baseline with `weighted_pred_flag` 0. `--profile
baseline` and `--tune fastdecode` turn it off, as x264's fastdecode does. COMPAT Q38 is
updated. With no weight in a slice, `pred_weight_table()` costs 4 bits per P slice (two
zero denominators and two zero flags per reference); every decision is unchanged then.

**Not landed.** A fast path for bS (identical motion through identical lists gives 0) and
deduplicating `EdgeMb::of_kind`'s motion: within noise (-0.5 to +1.3 %), reverted. Counting
non-zero levels in 32-bit lanes: no change, reverted. Deblocking SIMD, NEON 6-tap
half-planes, simd128 kernels beyond chapter 19's and intra pruning in P pictures (it changes
the stream) were not reached.

## 21.3 Steps

Timing is measured in CI, see the bench workflow. During development each change was
accepted or reverted by per-process cycle counts on the development machine (not a timing
result, and not repeated here as one): every change kept in 21.2 lowered them on the clips
it touches, and the two reverted ones did not.

## 21.4 Hull, native and wasm

Timing (fps, hull ratios, native and wasm) is measured in CI, see the bench workflow.

Quality at the matched CRF, 120 frames, avocet at the head against x264 `--threads 1` at its
own matched CRF (`bench/results/st2-hull.jsonl`, `bench/results/wp9r3-hull.jsonl`). Rows
marked * were re-swept after the merge of frame threads (the others' streams are unchanged by
it: the identity cells below). Every avocet point decodes in FFmpeg to its reconstruction.

| clip | preset | avocet CRF | kbit/s avocet / x264 | PSNR-Y avocet / x264 | VMAF avocet / x264 |
|---|---|---:|---|---|---|
| parkrun | ultrafast | 22.344 | 33419 / 32872 | 33.47 / 29.94 | 99.95 / 98.41 |
| parkrun | superfast | 21.125 | 33175 / 32776 | 33.67 / 33.41 | 99.95 / 99.96 |
| parkrun | veryfast | 21.125 | 32797 / 33498 | 33.70 / 33.85 | 99.95 / 99.94 |
| fourpeople | ultrafast | 27.367 | 1730 / 1757 | 39.54 / 37.36 | 92.32 / 88.90 |
| fourpeople | superfast | 24.426 | 1730 / 1724 | 39.73 / 39.90 | 91.63 / 92.12 |
| fourpeople | veryfast | 24.413 | 1742 / 1775 | 39.91 / 40.68 | 91.94 / 93.37 |
| pedestrian | ultrafast | 28.93 | 4968 / 5033 | 38.95 / 37.55 | 91.60 / 90.01 |
| pedestrian* | superfast | 26.879 | 5053 / 4922 | 39.58 / 39.94 | 90.49 / 92.93 |
| pedestrian* | veryfast | 26.879 | 5016 / 5042 | 39.56 / 40.55 | 90.25 / 94.94 |
| sintel* | ultrafast | 27.562 | 4207 / 4183 | 45.16 / 42.03 | 94.42 / 90.20 |
| sintel* | superfast | 23.562 | 4260 / 4183 | 46.28 / 46.82 | 94.36 / 95.18 |
| sintel* | veryfast | 23.562 | 4222 / 4235 | 46.39 / 47.27 | 94.37 / 95.71 |

Before the merge sintel's matched points were 4251 kbit/s, 45.31 dB, 94.51 (ultrafast),
4259, 46.28, 94.29 (superfast) and 4222, 46.39, 94.31 (veryfast): estimating the weights
from the sources instead of the reconstruction costs nothing measurable. The superfast and
veryfast rows below x264's quality at the matched point are where they were at the start of
the round; the hull compares speed along each curve, at equal quality.

## 21.5 Tests, controls, gates

- **Byte identity.** With weighted prediction switched off in the preset table (a local
  build, not committed), the 24 cells of `bench/wp9-identity.sh` equal the base's MD5s with
  NEON and with SIMD off. At the head all 24 differ, because their streams now signal
  `weighted_pred_flag` 1 with empty tables: in every cell checked no slice carries a weight
  (`trace_headers`: 0 of 10 `luma_weight_l0_flag` set on pedestrian and fourpeople,
  ultrafast and superfast). Head NEON equals head with SIMD off. After the merge of frame
  threads two cells change (pedestrian, superfast QP 22 and veryfast QP 30), the two that
  frame threads' downward vector reach changes (chapter 20); the other 22 are unchanged.
- **New tests**, each committed before the change it covers except where noted:
  `intra_bound` (the limit cuts exactly at the full cost; the decision equals the full
  searches' rule; `search_limit` is exact with and without ties), `cabac_engine` (the engine
  against a literal bit-serial 9.3.4 encoder, 4000 random bin sequences plus long runs),
  `weighted` (Equation 8-274 for every weight, offset and denominator; inferred weights change
  nothing; a fade gets its weights; unchanged and unrelated pictures get none; the search
  copy weighs every plane; `pred_weight_table()` parses back with a reader written from
  7.3.3.2), `weighted_params` (rows, Baseline and fastdecode, never out of Constrained
  Baseline, keyint 1), `lowres_search` (the lookahead's block costs against a literal reading
  of its description, every ISA), `inter_nothing` (the early-skip test is exactly whether the
  residual codes nothing; chroma noise is the cost sum; committed with the change, before it
  in history), `scale8` (Equations 8-356 and 8-357 with normAdjust8x8 from 8-317 and 8-318),
  and the harness's `conformance_weighted` (24 fade cells, both entropy coders, 1-2
  references, 0-1 B pictures, partitions, 1 or 3 slices, deblocking on and off, four sizes,
  CQP and CRF, fades in and out over two clips and a synthetic pattern: FFmpeg and OpenH264
  decode every stream to avocet's reconstruction byte for byte, `trace_headers` is clean,
  and the PPS and slices carry weights exactly where `weighted_p` says), and after the
  merge `frame_threads_weighted` (fades in and out over a clip and a synthetic pattern at
  ultrafast, superfast and veryfast, B pictures, 1-3 references, 1 or 3 slices, CRF and
  ABR: the same stream and reconstruction at 1-16 threads, both decoders, and weights in
  the stream).
- **Suites.** The workspace suite with `AVOCET_MEDIA_DIR` passed 444 with 0 failed and 3
  ignored before the merge of frame threads and 455 with 0 failed and 3 ignored after it
  (thread invariance at 1-16 threads and the frame-thread tests included), with
  `AVOCET_SIMD=force` (NEON) and with `off`. loom wavefront: 3 passed. Miri
  (nightly 2026-08-23), exact-fit and short-buffer kernel tests for x86_64-unknown-linux-gnu,
  portable and `+sse4.1,+avx2`: 3 passed each (no `unsafe` code changed this round).
- **Wasm.** Both modules build with kernels-are-vector; `npm run test:node` 79/79 before
  and after the merge, Chromium and WebKit 76/76 before it (wasm streams equal the native
  CLI's).
- **Gates.** clippy `-D warnings` (after the merge again: native all targets, wasm32
  libraries with and without simd128): native all targets, x86_64-apple-darwin all targets,
  wasm32 workspace libraries with and without simd128. rustfmt; file length (452 files, 0
  over 250). Every hull sweep point was checked against FFmpeg's decode of the
  reconstruction (`bitexact_ffmpeg` true in all 12 matched cells).

Negative controls (`bench/controls/st2-controls.py`, method of 07 §7.3): one mutation,
the test, expect a failure, restore the file with a fresh write from `git show HEAD:`,
check `git diff --exit-code`. All failed as expected and restored clean:

| id | mutation | test |
|---|---|---|
| I1, I2 | Intra_4x4 limit off by one; Intra_8x8 limit `>` for `>=` | intra_bound |
| I3 | `search_limit` without the tie term (first form, the call site's `+1`, passed: random content never ties; the rule became one function with an exact test) | intra_bound |
| C1, C2 | CABAC carry dropped in the byte writer; in termination | cabac_engine |
| C3 | MPS flipped on every LPS, not only at state 0 | cabac_engine |
| L1 | lookahead SAD with the block's stride instead of the plane's | lowres_search |
| L2 | every candidate skipped as a duplicate | lowres_search |
| L3 | the diamond skips every position but the previous centre (first form, skipping the centre itself, passed: it is never a neighbour) | lowres_search |
| Z1 | a block counted as level-free when its first level is 0 | inter_nothing |
| Z2 | chroma noise skips blocks whose second level is 0 (first form passed: both answers of the early-skip test share the chroma rule, so a direct test of the rule was added) | inter_nothing chroma_noise |
| S1 | the empty summary marks Cb's DC coded | summary |
| G1, G2 | prediction grid with x and y swapped; plane prediction transposed | intra8, intra16 |
| G3 | 8x8 quantiser multipliers reversed | dct8 |
| G4 | 8x8 scaling without rounding (first form, under `dct8`, passed: its bound tolerates the rounding; `scale8` was added) | scale8 |
| W1 | Equation 8-274 without the rounding term | weighted |
| W2 | predictions weighted for reference index 1 instead of 0 | conformance_weighted |
| W3 | `pred_weight_table()` not written | conformance_weighted |
| W4 | every weight kept | weighted unchanged |
| W5 | fastdecode keeps weighted prediction | weighted_params |
| W6 | weighting allowed in Constrained Baseline | weighted_params |
| W7 | weighting allowed with keyint 1 | weighted_params |
| F1 | a frame thread's weighted copy made without waiting for the whole reference | frame_threads_weighted |
| F2 | a frame thread's weighted picture analysed without the copy | frame_threads_weighted |

## 21.6 Verdict

- Quality: weighted prediction closes most of sintel's gap at superfast (fade 944 kB at
  40.60 dB before, 502 kB at 42.05 dB after, x264 601 kB at 42.58 dB) and adds 2.1 dB at
  ultrafast; no other clip's stream changes beyond the signalled flag.
- Speed against x264, native and wasm, ultrafast and superfast: measured in CI, see the
  bench workflow.
- Not reached: deblocking SIMD, NEON half-planes, further simd128 kernels, intra pruning in
  P pictures (21.2).
