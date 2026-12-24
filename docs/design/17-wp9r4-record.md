# 17. WP9 record: speed, round 4 (the owner's final round)

Round 4 is the extra round the owner granted after round 3 (16): after it the project ships or
stops. It does the brief's steps in order: (1) the CAVLC writer, (2) per-macroblock summaries
computed once, (3) WP7's single-thread overhead, (4) skipping work nothing reads, and (5)
because the gate was still missed, the measured search for more. Every change is
byte-identical: the 24 identity cells equal base `47a6285` at the head.

**Result: no workload reaches 2x x264 at equal quality single-threaded.** The best is
**1.75x (Node) / 1.71x (Chromium), avocet ultrafast in wasm on parkrun 720p** (round 3: 1.50x).

## 17.1 Running the measurements

From the worktree root, `CARGO_BUILD_JOBS=4`, clips cut as in 16.1 (`WP9R3_CLIPS`, 120- and
60-frame cuts of spec 07's files, SHA-256 verified), ffmpeg.wasm `@ffmpeg/core` 0.13.0
(`FFMPEG_CORE_DIR`), x264 0.165.3222, FFmpeg 9.1, Node 22.23.2, Playwright's Chromium 147.

| Script | Does |
|---|---|
| `bench/wp9r4_step.py <step> a=<driver>:<pkg> b=...` | One step's before/after: pedestrian 1080p CRF 30.297 and fourpeople 720p CRF 28.417 (round 3's matched ultrafast CRFs, keyint 250, 120 frames), with `--lossless` also QP 0 keyint 1 (60 frames). Builds interleaved, two rounds, native (driver, encode loop) and wasm (Node, Chromium; one warm-up, three timed encodes); every build's stream must equal the first's. `bench/results/wp9r4-steps.jsonl` |
| `bench/wp9r4_run.py hull\|lossless\|threads ...` | Round 3's `wp9r3_hull.py`, `wp9r3_lossless.py`, `wp9r3_threads.py`, unchanged, writing `bench/results/wp9r4-{hull,lossless,threads}.jsonl` |
| `bench/wp9-identity.sh` | The 24 identity cells (`WP9_DRIVER` names another driver) |
| `bench/controls/wp9r4-controls.py` | Round 4's negative controls (17.5) |

The hull reuses round 3's x264 sweep points (same x264 binary; copied with `reused_from`), and
re-sweeps avocet (same CRFs, same streams, every matched stream equal to FFmpeg's decode of its
reconstruction). All timing is new: both encoders, interleaved, at load 2.2-8.0 (per cell in the
JSONL; load was 2.5-5 for almost every cell, against 5-35 in round 3).

## 17.2 What changed

| Step | Change | Where | Streams |
|---|---|---|---|
| 1 | `BitWriter` keeps up to 63 pending bits in a `u64` and spills 8 bytes at a time (`put_fitted` for callers that have proved the width); `ue(v)` is one put. coeff_token, total_zeros and run_before read direct `Code` tables (one index, no column search); `residual_block` builds a non-zero mask once, writes coeff_token with the trailing-ones signs in one put, and levels take fast paths for the suffixLength 0 and short-escape cases | `bitstream/writer.rs`, `bitstream/golomb.rs`, `entropy/cavlc/{writer,levels,coeff_token,zeros,runs}.rs` | same |
| 2 | `MbSummary` (non-zero counts, cbp, coded-DC flags) is computed once per decision and carried in a row ring in `SliceCoder`; `SyntaxCtx::gather_with` and `mb_layer::write` read it instead of recomputing neighbours' counts | `entropy/summary.rs` (new), `entropy/{nb,mb_layer,writer,mod}.rs`, `encoder/slice.rs`, `analysis/decision.rs` (additive `_of` helpers) | same |
| 3 | `deblock_picture` (one thread) keeps each macroblock's `EdgeMb` for its neighbours in a row cache instead of rebuilding three per macroblock, and returns at once when every slice has the filter off; `deblock_mb` (WP7's pool) checks idc before building anything. Edge filtering moved to `deblock/edge.rs` (length limit) | `deblock/{row,edge,mod}.rs` | same |
| 4 | Under CQP the rate controller reads no frame cost (`reads_costs`), so the half-resolution pass runs only when the keyframe planner looks for scene cuts (`FrameCost::UNREAD` otherwise); keyint-1 streams store no reference (no half-sample planes); deblocking skips a macroblock whose largest QP (its own, left, top) leaves alpha at 0 for luma and chroma (8-460: nothing can filter) | `ratecontrol/{controller,types}.rs`, `encoder/{drive,frame}.rs`, `deblock/row.rs` | same |
| 5 | wasm: the 4x4 quantiser runs in u32 lanes (`kernels::simd128::quant4x4`) where \|W\| x MF + f < 2^32 (every 4x4 transform of 8-bit residuals; the u64 path otherwise, simd128 has no cheap 64-bit multiply); macroblock source reads and reconstruction stores copy fixed-size rows (vector loads/stores, not `memcpy` calls) | `transform/quant.rs`, `kernels/simd128.rs`, `encoder/job.rs`, `frame/plane.rs` | same |

### Per-step speed

Interleaved, two rounds, fps before → after, ultrafast (`wp9r4-steps.jsonl`, load 3.3-20,
mostly 4-8; each step against the build before it, so the rows chain):

| pedestrian 1080p CRF | native | Node | Chromium |
|---|---:|---:|---:|
| 1 CAVLC writer | 41.1 → 41.3 (+0.5 %) | 27.7 → 28.0 (+1.0 %) | 29.4 → 29.6 (+0.6 %) |
| 2 summaries | 41.4 → 43.0 (+3.9 %) | 28.1 → 29.5 (+5.0 %) | 29.9 → 31.6 (+5.6 %) |
| 3 one-thread overhead | 42.2 → 45.2 (+7.1 %) | 29.5 → 30.8 (+4.5 %) | 31.1 → 32.8 (+5.5 %) |
| 4 unread work | 43.7 → 43.4 (-0.7 %) | 30.0 → 29.6 (-1.2 %) | 31.9 → 32.0 (+0.3 %) |
| 5 wasm quantiser, row copies | 45.2 → 46.8 (+3.4 %) | 31.7 → 33.1 (+4.4 %) | 33.4 → 35.5 (+6.2 %) |
| **chained** | **+15 %** | **+14 %** | **+19 %** |

| fourpeople 720p CRF | native | Node | Chromium |
|---|---:|---:|---:|
| 1 CAVLC writer | 149.5 → 150.9 (+1.0 %) | 89.6 → 90.0 (+0.5 %) | 95.6 → 95.6 (0 %) |
| 2 summaries | 150.0 → 159.3 (+6.2 %) | 91.6 → 98.8 (+7.9 %) | 96.6 → 103.9 (+7.5 %) |
| 3 one-thread overhead | 162.1 → 180.6 (+11.4 %) | 98.4 → 104.3 (+6.1 %) | 103.6 → 111.3 (+7.4 %) |
| 4 unread work | 169.9 → 171.4 (+0.9 %) | 102.8 → 103.2 (+0.4 %) | 110.1 → 109.5 (-0.6 %) |
| 5 wasm quantiser, row copies | 180.9 → 182.7 (+1.0 %) | 106.2 → 114.4 (+7.8 %) | 113.7 → 119.8 (+5.4 %) |
| **chained** | **+22 %** | **+25 %** | **+21 %** |

QP 0, keyint 1 (lossless all-intra), chained: pedestrian +51 % native / +52 % Node / +52 %
Chromium; fourpeople +64 % / +56 % / +49 %. Step 1 alone is +25-33 % there (the CAVLC writer
was half the lossless profile), step 4 +7-11 % (no half-resolution pass under CQP, no reference
planes, no deblocking walk at QP 0). Step 4 is noise on the CRF ultrafast rows by design: CRF
reads the costs and ultrafast has deblocking off. Parkrun native, not in the step script:
72.5 → 77.4 fps over step 3; the hull below has the rest.

## 17.3 Equal quality: the hull

Round 3's method (16.3, `bench/wp9r3_report.py`): quality at each clip's target bitrate
(log-rate interpolation of three sweep points), speed at the matched CRF (two interleaved
rounds, six encodes per cell, median), x264's speed interpolated along its preset curve at
avocet's quality plus the tolerance (0.1 dB PSNR-Y, 0.5 VMAF), the slower of the two metrics
binding. kbit/s are the matched points' (within 2 % of the target). Ratios Chromium / native /
Node; `<uf` marks an upper bound (avocet below x264 ultrafast's quality).

| clip | preset | avocet kbit/s | avocet PSNR-Y / VMAF | avocet fps Chr / nat / Node | x264 same preset: kbit/s, PSNR-Y / VMAF, fps Chr / nat / Node | hull ratio Chr / nat / Node |
|---|---|---:|---:|---:|---:|---:|
| pedestrian 1080p | ultrafast | 4924 | 38.63 / 91.23 | 35.7 / 46.8 / 34.0 | 5033, 37.51 / 89.84, 45.7 / 143.8 / 41.1 | 1.17x / 0.46x / 1.23x |
| pedestrian 1080p | superfast | 4931 | 39.40 / 90.08 | 21.6 / 26.8 / 20.6 | 4922, 39.97 / 93.01, 20.2 / 71.7 / 18.3 | 0.57x / 0.22x / 0.60x |
| pedestrian 1080p | veryfast | 4996 | 39.43 / 90.26 | 11.0 / 12.5 / 10.6 | 5042, 40.52 / 94.81, 10.8 / 38.9 / 9.2 | 0.31x / 0.11x / 0.33x |
| pedestrian 1080p | x264 faster | | | | 4991, 40.82 / 96.57, 6.1 / 24.1 / 5.2 | |
| fourpeople 720p | ultrafast | 1734 | 38.93 / 91.18 | 123.0 / 185.6 / 117.0 | 1757, 37.34 / 88.82, 133.7 / 473.2 / 124.5 | 1.34x / 0.48x / 1.37x |
| fourpeople 720p | superfast | 1751 | 39.32 / 90.94 | 88.8 / 126.0 / 83.4 | 1724, 39.91 / 92.15, 75.1 / 348.1 / 70.6 | 1.04x / 0.34x / 1.05x |
| fourpeople 720p | veryfast | 1718 | 39.54 / 91.28 | 55.4 / 68.1 / 52.5 | 1775, 40.63 / 93.27, 42.2 / 188.0 / 36.8 | 0.69x / 0.19x / 0.70x |
| fourpeople 720p | x264 faster | | | | 1769, 40.98 / 94.28, 24.7 / 112.2 / 21.0 | |
| sintel 1080p | ultrafast | 4242 | 41.81 / 90.73 | 38.3 / 52.3 / 36.4 | 4183, 42.07 / 90.27, 55.9 / 155.2 / 49.5 | <uf0.68x / <uf0.34x / <uf0.74x |
| sintel 1080p | superfast | 4141 | 44.29 / 91.31 | 22.9 / 28.8 / 21.7 | 4183, 46.85 / 95.21, 23.2 / 81.7 / 20.9 | 0.54x / 0.23x / 0.57x |
| sintel 1080p | veryfast | 4174 | 44.35 / 91.22 | 11.6 / 13.3 / 11.2 | 4235, 47.25 / 95.68, 12.3 / 45.7 / 10.7 | 0.27x / 0.10x / 0.29x |
| sintel 1080p | x264 faster | | | | 4174, 47.47 / 96.46, 7.2 / 28.6 / 6.1 | |
| parkrun 720p | ultrafast | 33147 | 32.85 / 99.93 | 62.6 / 80.0 / 60.2 | 32872, 29.98 / 98.44, 76.9 / 227.8 / 71.1 | **1.71x** / 0.68x / **1.75x** |
| parkrun 720p | superfast | 33520 | 33.28 / 99.93 | 28.4 / 35.4 / 27.7 | 32776, 33.46 / 99.96, 32.2 / 105.2 / 30.3 | 0.86x / 0.33x / 0.89x |
| parkrun 720p | veryfast | 33149 | 33.38 / 99.94 | 13.9 / 15.4 / 13.5 | 33498, 33.81 / 99.93, 17.8 / 63.6 / 15.5 | 0.44x / 0.15x / 0.46x |
| parkrun 720p | x264 faster | | | | 32971, 34.38 / 99.95, 10.7 / 34.4 / 9.4 | |

Against round 3: avocet's wasm ultrafast fps rose 13-20 % (parkrun Chromium 52.2 → 62.6,
fourpeople 103.2 → 123.0, pedestrian 30.6 → 35.7). x264's measured speeds rose too (6-25 %),
because round 3 timed at load 5-35 and round 4 at 2-5: pedestrian's ratio is lower than round
3's (1.17x against 1.26x) for that reason, not because avocet slowed. ffmpeg.wasm's veryfast
streams (and pedestrian's faster) are 0.04 % smaller than the CLI's (`same_stream_as_sweep`
false; 16.3 explains: its mbtree sees ffmpeg's time base), so their quality is the CLI's.

Parkrun ultrafast needs about 73 fps in Chromium (64 in Node) for 2x: 17 % (Node 6 %) more
than it has.

### 8 threads

`bench/results/wp9r4-threads.jsonl` (avocet `AVOCET_THREADS=8`, every stream equal to the
one-thread sweep's; x264 `--threads auto`; native, three interleaved rounds):

| Clip | avocet uf / sf / vf, 8 threads | x264 uf / sf / vf / faster, auto | ultrafast: same preset / hull |
|---|---:|---:|---:|
| pedestrian 1080p | 206 / 113 / 70 | 1195 / 653 / 405 / 257 | 0.17x / 0.23x |
| fourpeople 720p | 548 / 347 / 264 | 3231 / 1969 / 1312 / 928 | 0.17x / 0.23x |
| sintel 1080p | 216 / 117 / 71 | 1201 / 637 / 396 / 261 | 0.18x / <uf0.18x |
| parkrun 720p | 309 / 72 / 68 | 2200 / 914 / 630 / 353 | 0.14x / 0.30x |

Load 6.2-11 (the run is short and parallel; x264's frame threads change its stream slightly,
so the hull column uses the one-thread sweep's quality). Round 3: 0.15-0.17x same preset.
Avocet's 8-thread ultrafast is 4.4x its one-thread speed (pedestrian), x264's 8.3x.

## 17.4 H3: lossless

QP 0, ultrafast, 60 frames, three interleaved rounds (`wp9r4-lossless.jsonl`, load 3.2-9.6).
Every stream decodes in FFmpeg to the source; the wasm streams equal the native ones. fps
(Mbit/s):

| Clip, keyint | avocet native | x264 native | avocet Node | x264 Node | avocet Chromium | x264 Chromium | ratio native / Node / Chromium |
|---|---:|---:|---:|---:|---:|---:|---:|
| pedestrian 1080p, 1 | 47.2 (233.05) | 69.3 (233.03) | 31.4 | 41.3 | 33.0 | 43.7 | 0.68 / 0.76 / 0.76 |
| pedestrian 1080p, 250 | 29.6 (241.26) | 57.4 (230.73) | 22.0 | 35.3 | 23.3 | 38.7 | 0.52 / 0.62 / 0.60 |
| fourpeople 720p, 1 | 100.5 (279.23) | 146.0 (279.24) | 67.5 | 82.5 | 71.9 | 84.8 | 0.69 / 0.82 / 0.85 |
| fourpeople 720p, 250 | 68.8 (254.28) | 137.1 (249.32) | 52.4 | 77.3 | 54.9 | 80.1 | 0.50 / 0.68 / 0.69 |

Round 3: 0.49 / 0.53, 0.41 / 0.46, 0.46 / 0.56, 0.38 / 0.49 (native / Chromium). Lossless
improved most (steps 1 and 4), but stays below x264.

## 17.5 Step 5: what was measured and not kept

Parkrun ultrafast is the closest workload; x264's curve there costs about 2.5 % of the ratio
per 0.1 dB of PSNR-Y. Each candidate was measured on parkrun and pedestrian with a CRF sweep
(PSNR-Y / VMAF at the target, `rd.py`-style) or timed interleaved, before any commit:

| Candidate | Measured | Verdict |
|---|---|---|
| Quant dead zone (intra 1/3 → 1/4, 1/5, 1/7; inter 1/6 → 1/2) | parkrun ±0.015 dB, pedestrian -0.6 to +0.06 dB | no ratio gain |
| chroma QP offset +2 / +4 in ultrafast | parkrun +0.01 / +0.02 dB | luma-metric gaming for nothing; not done |
| `--subme 4` / `1` / `0` | +0.22 dB for -14 % speed / -1.2 dB for +8 % / -2.8 dB | the row's subpel level is already the best trade |
| no Intra_4x4 (`--partitions 0,0`) | parkrun -0.01 dB +1.4 %; pedestrian -0.21 dB, -0.9 VMAF | no |
| no intra at all in P | parkrun -0.01 dB, +10 % native; pedestrian -3.9 dB | no |
| intra-in-P gated by texture (SATD or SAD of the source against its mean) | parkrun +3.6-6.9 % native at -0.004 dB; pedestrian -0.04 to -1.1 dB | quality cost on pedestrian beats the gain |
| Intra_16x16 V/H/DC SATD from one Hadamard of the source (linearity; byte-identical, tested) | +2 % native, 0 % wasm | reverted: no wasm gain for the code |
| hand-written simd128 forward/inverse 4x4 transform | +0.5 % wasm | reverted (noise) |

Kept (byte-identical): the u32-lane quantiser and fixed-size row copies (step 5 in 17.2,
+4-8 % wasm). The final wasm profile of parkrun ultrafast (Node, named build) is flat: SATD
13.7 % (sub-sample refinement and the Intra_16x16 check), `inter_code::code` 13.0 % (inlined
transform/quant/reconstruct), `residual_block` 7.4 %, luma and chroma motion compensation
9.6 %, half-sample planes 4.5 %, then nothing above 4 %. 17 % more speed at equal quality
would need many such changes or a decision change that holds on all four clips; none found
holds on pedestrian.

## 17.6 Tests and negative controls

New tests, committed before their code: `tests/cavlc_identity.rs` (the writer and
`residual_block` bit for bit against a reference bit-at-a-time writer, with 0-63 bits of
lead-in; random put/ue sequences; the `put` width check), `tests/summary.rs` (summary equals
the decision's derivations; `gather_with` equals `gather` across slice starts),
`tests/deblock_picture.rs` (the row cache equals `deblock_mb` in address order over two slices
and idc mixes; an alpha-0 macroblock still filters edges with a high-QP neighbour),
`tests/unread_costs.rs` (`reads_costs`, CQP plans equal with and without costs, alpha-0
soundness), `tests/simd128.rs` (the u32 quantiser against the u64 one, declining exactly above
its limit), `tests/mb_rows.rs` (each plane reconstructs its own source), and in the harness
`rc_structure::scene_cut_under_cqp` (a cut under CQP still starts an IDR picture).

`bench/controls/wp9r4-controls.py`: all 17 fail their test and restore clean (`git diff
--exit-code`):

| Id | Mutation | Test |
|---|---|---|
| B1 | the writer's spill drops one bit | cavlc_identity |
| B2 | trailing-ones signs shifted | cavlc_identity |
| B3 | level sign inverted in levelCode | cavlc_identity |
| B4 | coeff_token column one nC off | cavlc_residual |
| S1 | the summary ring reads B from the wrong column | conformance_p (both decoders) |
| S2 | luma_dc_coded set for non-I16x16 | summary |
| D1 | the deblock row cache reads the wrong column above | deblock_picture |
| D2 | "all slices off" becomes "any slice off" | deblock_picture |
| U1 | CQP reads costs | unread_costs |
| U2 | the alpha-0 skip ignores the left neighbour's QP | deblock_picture |
| U3 | references stored only in keyint-1 streams | conformance_p |
| U4 | no half-resolution pass for the scene-cut detector under CQP | rc_structure |
| Q1 | the u32 quantiser multiplies by f | simd128 (wasm) |
| Q2 | the u32 limit raised past 2^32 / MF | simd128 (wasm) |
| R1 | Cr read from the Cb plane | mb_rows |
| R2 | stored rows doubled | mb_rows |
| R3 | source luma rows doubled | mb_rows |

(B1-B4, S1-S2, D1-D2, U1-U4, Q1-Q2, R1-R3.) Two first attempts did not discriminate and were
replaced by real tests: U1's `|| cpb.is_some()` clause was unreachable (CQP has no VBV) and is
removed; R1/U2 are invisible to the decoders (both sides stay consistent), hence `mb_rows` and
the alpha-0 neighbour test.

Gates at the head: workspace suite with `AVOCET_MEDIA_DIR` 382 passed, 0 failed, 3 ignored
(the long `rc_clips` cells, also run: 3 passed), including `thread_invariance` (1/2/4/16) and
the conformance tests in FFmpeg and OpenH264; loom wavefront 3 passed; clippy `-D warnings`
(native all targets, wasm32 + simd128 core and wasm crate); rustfmt; the file-length check
(391 files, 0 over 250); the wasm build with the kernels-are-vector gate; `npm run test:node`
79/79; avocet-core on wasm32-wasip1 + simd128 184 passed (except `vbv`, as in 16.5). Identity:
the 24 cells of `bench/wp9-identity.sh` equal base `47a6285`.

## 17.7 Verdict

**No workload reaches 2x x264 at equal quality single-threaded.** The best honest claim:
**avocet ultrafast in wasm is 1.75x (Node) / 1.71x (Chromium) faster than ffmpeg.wasm's x264
at equal quality on parkrun 720p** (high-motion, high-bitrate), 1.34-1.37x on fourpeople 720p
and 1.17-1.23x on pedestrian 1080p; superfast in wasm is 1.04-1.05x on fourpeople. Native one
thread the best is 0.68x (parkrun); lossless 0.50-0.85x; sintel ultrafast stays below x264
ultrafast's PSNR-Y. Round 4 raised avocet's own speed 14-25 % on the lossy step workloads and
49-64 % on lossless, all byte-identical.

## 17.8 Shared files

Changed minimally and additively: `analysis/decision.rs` (three `_of` helpers),
`entropy/mb_layer.rs` (takes the summary), `entropy/writer.rs` (gathering moved to
`summary.rs`), `entropy/nb.rs`, `encoder/slice.rs` (summary ring), `encoder/drive.rs` and
`encoder/frame.rs` (WP7's frame driver: lowres only when read, no reference in keyint-1
streams), `encoder/job.rs` (row copies), `ratecontrol/controller.rs` (`reads_costs`),
`ratecontrol/types.rs` (`FrameCost::UNREAD`), `deblock/row.rs` and `deblock/edge.rs` (WP7's
deblocking split, row cache, skips), `frame/plane.rs` (`put_block` fixed-size rows),
`transform/quant.rs` (dispatch), `crates/avocet-harness/tests/rc_structure.rs` (one test),
`bench/wp9r3_hull.py` (entry point as `main()`).
