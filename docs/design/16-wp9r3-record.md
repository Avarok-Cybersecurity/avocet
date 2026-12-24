# 16. WP9 record: speed, round 3 (the last round for the headline workloads)

Round 3 is the third and last optimisation round the stopping rule (03 §3.5) allows for H1-H3.
It adds hand-written simd128 kernels to the wasm build, two byte-identical search and analysis
savings, one decision change on the lossless path, and the measurements the ship decision
rests on: the equal-quality hull (03 H2's definition) native and wasm, the 720p cells, and H3.

**Result: no workload reaches 2x x264 at equal quality.** The best is 1.50x (16.6).

## 16.1 Running the measurements

From the worktree root, `CARGO_BUILD_JOBS=4`. The clips are 120- and 60-frame cuts of spec 07's
files (header and the first N frames copied byte for byte) in `WP9R3_CLIPS`; ffmpeg.wasm is
`@ffmpeg/core` 0.13.0 (`FFMPEG_CORE_DIR` names its `dist/umd`; run as a black box, never
committed).

| Script | Does |
|---|---|
| `bench/wasm/cell.mjs` | One single-threaded wasm cell, avocet-wasm (simd128) or ffmpeg.wasm's libx264, in Node 22 or headless Chromium, both encoders in the same runtime build (Playwright's Chromium 147, served with COOP/COEP). One warm-up, then timed encodes in the same process or page: avocet `createEncoder`..`flush` over frames in memory, x264 one `core.exec()` with the y4m in MEMFS (its parsing inside the span, as design 5.3 says) |
| `bench/wp9r3_hull.py sweep x264\|avocet` | Per clip and preset: the CRF that lands within 2 % of the clip's target bitrate (bisected), then three points (that CRF and CRF -/+ 3), each scored by one libvmaf pass; avocet's matched point is also checked against FFmpeg's decode of its reconstruction |
| `bench/wp9r3_hull.py time <cells>` | At each matched CRF, the cells in turn, two rounds (interleaved): native x264 (its own fps) and avocet (the driver, encode loop only) three encodes per round, wasm cells three timed encodes per process. Median over all timed encodes. Each cell's stream is compared with the sweep's (avocet byte for byte; ffmpeg.wasm's differs from the CLI's only in its version SEI, so by size within 64 bytes) |
| `bench/wp9r3_hull.py report` | The tables and hull ratios below (`bench/wp9r3_report.py`) |
| `bench/wp9r3_lossless.py` | H3: QP 0, ultrafast, keyint 1 and 250, the six cells interleaved over three rounds; every stream decoded by FFmpeg must equal the source |
| `bench/wp9-identity.sh` | Round 2's identity cells plus QP 0 (24 cells); `WP9_DRIVER` names another driver |
| `bench/controls/wp9r3-controls.py` | Round 3's negative controls (16.5) |

Results: `bench/results/wp9r3-hull.jsonl`, `-lossless.jsonl`, `-threads.jsonl` (machine, git
sha, load before every run and after each cell).

## 16.2 What changed

| Change | Where | Streams |
|---|---|---|
| Hand-written simd128 SAD (16-wide) and SATD (16- and 8-wide, vertical stage lane-wise, first horizontal butterfly as two `i32x4.dot_i16x8`, last as max of the pair through one lane swap), and a 4x4 SATD on u8 source and prediction for Intra_4x4 mode decision. Safe `core::arch::wasm32` only (vectors built from `[u8; 16]`, which LLVM folds into one `v128.load`); `forbid(unsafe_code)` holds. Compiled only for wasm32 + simd128; the portable kernels stay as `sad_portable` / `satd_portable` and are the reference | `kernels/simd128.rs` (new), `kernels/sad.rs`, `kernels/satd.rs`, `analysis/cost.rs` (`satd4x4_of`), `analysis/luma4.rs` | same |
| The diamond and hexagon descents do not score the centre they came from again: it costs more than the centre they moved to and the best only falls, so it cannot win | `inter/search.rs` | same |
| Lossless I macroblocks skip the SATD Intra_16x16 choice that the lossless path discards | `analysis/decide.rs` | same |
| **Decision:** ultrafast's lossless macroblocks try Intra_16x16 only (preset column `lossless_intra4x4`, off in ultrafast only; naming `partitions` decides it for lossless macroblocks too) | `params/presets.rs`, `params/params.rs`, `params/resolve.rs`, `encoder/core.rs` | ultrafast QP 0 only |

Identity (`bench/wp9-identity.sh`, 24 cells incl. QP 0): every cell keeps round 2's MD5 except
the two ultrafast QP 0 cells, which change with the lossless decision; after merging WP7
(origin/main `e278aea`) all 24 are unchanged again. The wasm streams equal the native ones
(every timed avocet-wasm cell is compared byte for byte with the sweep's native stream).

Speed of the byte-identical changes, interleaved, 120 frames, QP 28 ultrafast, Chromium 147,
load 5-7 (fps, round 2 / round 3 before the WP7 merge / after it):

| Clip | wasm Chromium | native |
|---|---|---|
| pedestrian_area 1080p | 28.7 / **30.8** (+7 %) / 28.7 | 40.5 / 41.5 (+2 %) / 40.1 |
| fourpeople 720p | 98.5 / **105.4** (+7 %) / 94.3 | 155 / 155 (0 %) / 146 |

wasm Node 1080p: +7-10 %. The simd128 kernels cut SATD's share of the wasm profile from 12.3 %
(16x16 + paired 8-wide) to 8.6 % and SAD's from 8.0 % to 3.6 %; the rest of the profile is flat
(16.7). **The WP7 merge costs about 7-10 % single-threaded wasm and 2-6 % native** (same streams):
it takes back round 3's wasm gain. The tables below were timed on round 3 before the merge
(`36f9546`..`74d0770`, wasm module sha256 `4a0c85f7…`); the integrator should look at WP7's
one-thread path (the `Schedule` indirection per macroblock, `EdgeMb` per call in `deblock_mb`).

## 16.3 Equal quality: the hull, native and wasm

Four clips, 120 frames, one thread. Quality at each clip's target bitrate (log-rate
interpolation of the three sweep points); speed at the matched CRF (2 rounds interleaved;
native 6 encodes, wasm 6 timed encodes; median). Load during the timed cells was 5-35 (other
processes' work; per cell in the JSONL), so absolute fps are low by a few percent and noisier for
fourpeople (load up to 35) and parkrun veryfast/faster; the six cells of a row ran
back to back, so the ratios within a row are the result. Every avocet stream equals FFmpeg's
decode of its reconstruction; ffmpeg.wasm writes the CLI's stream for ultrafast and superfast
(and for veryfast/faster on sintel, fourpeople's faster, parkrun's faster); on the other
veryfast/faster cells its stream is 0.04 % smaller (its mbtree sees ffmpeg's time base), so
their quality is taken from the CLI's stream.


#### fourpeople_720p60_300f (target 1744 kbit/s)

| encoder | preset | PSNR-Y | VMAF | SSIM | fps chromium | fps native | fps node |
|---|---|---:|---:|---:|---:|---:|---:|
| avocet | ultrafast | 38.93 | 91.18 | 0.9911 | 103.2 | 150.0 | 96.0 |
| avocet | superfast | 39.32 | 90.94 | 0.9933 | 78.5 | 109.3 | 73.1 |
| avocet | veryfast | 39.54 | 91.28 | 0.9937 | 51.1 | 62.1 | 48.0 |
| x264 | ultrafast | 37.34 | 88.82 | 0.9888 | 120.5 | 401.4 | 105.9 |
| x264 | superfast | 39.91 | 92.15 | 0.9941 | 70.0 | 289.4 | 65.9 |
| x264 | veryfast | 40.63 | 93.27 | 0.9948 | 39.9 | 165.7 | 34.6 |
| x264 | faster | 40.98 | 94.28 | 0.9952 | 24.0 | 106.0 | 20.4 |

| avocet row | runtime | avocet fps | x264 speed at its PSNR-Y | at its VMAF | hull ratio |
|---|---|---:|---:|---:|---:|
| ultrafast | chromium | 103.2 | 84.2 | 75.5 | 1.22x |
| ultrafast | native | 150.0 | 323.6 | 302.9 | 0.46x |
| ultrafast | node | 96.0 | 77.5 | 70.4 | 1.24x |
| superfast | chromium | 78.5 | 77.6 | 78.6 | 1.00x |
| superfast | native | 109.3 | 308.0 | 310.4 | 0.35x |
| superfast | node | 73.1 | 72.2 | 73.0 | 1.00x |
| veryfast | chromium | 51.1 | 74.1 | 74.2 | 0.69x |
| veryfast | native | 62.1 | 299.6 | 299.9 | 0.21x |
| veryfast | node | 48.0 | 69.3 | 69.4 | 0.69x |

#### parkrun_720p50_300f (target 33103 kbit/s)

| encoder | preset | PSNR-Y | VMAF | SSIM | fps chromium | fps native | fps node |
|---|---|---:|---:|---:|---:|---:|---:|
| avocet | ultrafast | 32.85 | 99.93 | 0.9895 | 52.2 | 67.2 | 48.9 |
| avocet | superfast | 33.28 | 99.93 | 0.9939 | 26.8 | 32.8 | 26.1 |
| avocet | veryfast | 33.38 | 99.94 | 0.9941 | 12.6 | 14.7 | 12.8 |
| x264 | ultrafast | 29.98 | 98.44 | 0.9795 | 72.4 | 194.8 | 65.6 |
| x264 | superfast | 33.46 | 99.96 | 0.9942 | 30.5 | 92.3 | 28.8 |
| x264 | veryfast | 33.81 | 99.93 | 0.9947 | 17.1 | 59.5 | 14.5 |
| x264 | faster | 34.38 | 99.95 | 0.9953 | 10.4 | 32.1 | 9.0 |

| avocet row | runtime | avocet fps | x264 speed at its PSNR-Y | at its VMAF | hull ratio |
|---|---|---:|---:|---:|---:|
| ultrafast | chromium | 52.2 | 34.7 | >10.4 | 1.50x |
| ultrafast | native | 67.2 | 103.2 | >32.1 | 0.65x |
| ultrafast | node | 48.9 | 32.6 | >9.0 | 1.50x |
| superfast | chromium | 26.8 | 31.2 | >10.4 | 0.86x |
| superfast | native | 32.8 | 94.0 | >32.1 | 0.35x |
| superfast | node | 26.1 | 29.4 | >9.0 | 0.89x |
| veryfast | chromium | 12.6 | 29.9 | >10.4 | 0.42x |
| veryfast | native | 14.7 | 90.8 | >32.1 | 0.16x |
| veryfast | node | 12.8 | 28.1 | >9.0 | 0.45x |

#### pedestrian_area_1080p25_300f (target 4983 kbit/s)

| encoder | preset | PSNR-Y | VMAF | SSIM | fps chromium | fps native | fps node |
|---|---|---:|---:|---:|---:|---:|---:|
| avocet | ultrafast | 38.63 | 91.23 | 0.9880 | 30.6 | 37.0 | 28.6 |
| avocet | superfast | 39.40 | 90.08 | 0.9920 | 17.6 | 18.7 | 15.3 |
| avocet | veryfast | 39.43 | 90.26 | 0.9920 | 8.8 | 11.5 | 8.9 |
| x264 | ultrafast | 37.51 | 89.84 | 0.9862 | 40.4 | 107.8 | 38.2 |
| x264 | superfast | 39.97 | 93.01 | 0.9935 | 14.6 | 53.6 | 12.9 |
| x264 | veryfast | 40.52 | 94.81 | 0.9945 | 8.4 | 31.0 | 8.2 |
| x264 | faster | 40.82 | 96.57 | 0.9953 | 6.0 | 23.0 | 5.1 |

| avocet row | runtime | avocet fps | x264 speed at its PSNR-Y | at its VMAF | hull ratio |
|---|---|---:|---:|---:|---:|
| ultrafast | chromium | 30.6 | 24.4 | 22.0 | 1.26x |
| ultrafast | native | 37.0 | 76.3 | 71.1 | 0.48x |
| ultrafast | node | 28.6 | 22.3 | 20.0 | 1.28x |
| superfast | chromium | 17.6 | 17.7 | 31.8 | 0.55x |
| superfast | native | 18.7 | 61.2 | 91.6 | 0.20x |
| superfast | node | 15.3 | 15.8 | 29.6 | 0.52x |
| veryfast | chromium | 8.8 | 17.5 | 30.0 | 0.29x |
| veryfast | native | 11.5 | 60.7 | 88.0 | 0.13x |
| veryfast | node | 8.9 | 15.6 | 27.9 | 0.32x |

#### sintel_trailer_1080p24_f480_300f (target 4213 kbit/s)

| encoder | preset | PSNR-Y | VMAF | SSIM | fps chromium | fps native | fps node |
|---|---|---:|---:|---:|---:|---:|---:|
| avocet | ultrafast | 41.81 | 90.73 | 0.9880 | 33.1 | 45.2 | 31.1 |
| avocet | superfast | 44.29 | 91.31 | 0.9943 | 21.2 | 26.4 | 19.7 |
| avocet | veryfast | 44.35 | 91.22 | 0.9944 | 11.0 | 12.7 | 10.6 |
| x264 | ultrafast | 42.07 | 90.27 | 0.9896 | 52.1 | 127.9 | 46.0 |
| x264 | superfast | 46.85 | 95.21 | 0.9976 | 22.3 | 72.6 | 19.7 |
| x264 | veryfast | 47.25 | 95.68 | 0.9980 | 11.9 | 43.2 | 10.1 |
| x264 | faster | 47.47 | 96.46 | 0.9983 | 5.5 | 26.7 | 5.3 |

| avocet row | runtime | avocet fps | x264 speed at its PSNR-Y | at its VMAF | hull ratio |
|---|---|---:|---:|---:|---:|
| ultrafast | chromium | 33.1 | <uf52.1 | 44.2 | <uf0.64x |
| ultrafast | native | 45.2 | <uf127.9 | 114.6 | <uf0.35x |
| ultrafast | node | 31.1 | <uf46.0 | 39.0 | <uf0.68x |
| superfast | chromium | 21.2 | 34.5 | 40.0 | 0.53x |
| superfast | native | 26.4 | 97.1 | 107.2 | 0.25x |
| superfast | node | 19.7 | 30.4 | 35.3 | 0.56x |
| veryfast | chromium | 11.0 | 34.1 | 40.6 | 0.27x |
| veryfast | native | 12.7 | 96.5 | 108.3 | 0.12x |
| veryfast | node | 10.6 | 30.1 | 35.9 | 0.29x |


Reading the hull column (16.1's definition, 03 §3.2 tolerances): "<uf" means avocet does not
reach x264 ultrafast's quality on that metric, so there is no equal-quality x264 point it beats
and the ratio against ultrafast is an upper bound; ">" means x264's VMAF is saturated (parkrun,
99.9+) and does not bind.

**sintel.** avocet ultrafast is 0.26 dB below x264 ultrafast in PSNR-Y here, where round 2 had
+0.004 dB. Both are measurements of the same encoders: x264's CRF is not smooth at this rate
(CRF 28.906 gives 4235 kbit/s at 41.84 dB, CRF 28.93 gives 4183 kbit/s at 42.03 dB), so the
sintel ultrafast comparison carries about ±0.2 dB of x264 jitter, and at today's sweep it is a
quality loss. It is published as one.

**Plain speed, same preset name** (not equal quality): ultrafast avocet/x264, wasm Chromium
0.76 (pedestrian), 0.86 (fourpeople), 0.64 (sintel), 0.72 (parkrun); native 0.34-0.37. At
superfast and veryfast avocet-wasm is faster than x264-wasm on three clips (1.12-1.28x), but
at lower quality than x264's same preset, which the hull accounts for.

**Multi-thread (native, WP7 merged, `bench/results/wp9r3-threads.jsonl`):** avocet 8 threads
against `x264 --threads auto` at the same matched CRFs (x264's frame threads change its stream
slightly; avocet's equals the one-thread stream byte for byte), fps:

| Clip | avocet uf / sf / vf, 8 threads | x264 uf / sf / vf / faster, auto | ultrafast ratio |
|---|---|---|---|
| pedestrian_area 1080p | 165 / 91 / 53 | 962 / 456 / 257 / 164 | 0.17 |
| fourpeople 720p | 439 / 308 / 226 | 2862 / 1741 / 1027 / 628 | 0.15 |
| sintel 1080p | 166 / 85 / 50 | 960 / 421 / 182 / 125 | 0.17 |
| parkrun 720p | 130 / 40 / 36 | 819 / 350 / 252 / 146 | 0.16 |

## 16.4 H3: lossless

QP 0, ultrafast, 60 frames, keyint 1 and 250, three interleaved rounds
(`bench/results/wp9r3-lossless.jsonl`). Every stream decodes in FFmpeg to the source; the wasm
streams equal the native ones. fps (Mbit/s):

| Clip, keyint | avocet native | x264 native | avocet Node | x264 Node | avocet Chromium | x264 Chromium | ratio native / Chromium |
|---|---:|---:|---:|---:|---:|---:|---:|
| pedestrian 1080p, 1 | 31.5 (233.05) | 64.3 (233.03) | 20.7 | 38.7 | 22.6 | 42.7 | 0.49 / 0.53 |
| pedestrian 1080p, 250 | 23.1 (241.26) | 56.5 (230.73) | 16.3 | 34.6 | 17.7 | 38.5 | 0.41 / 0.46 |
| fourpeople 720p, 1 | 67.7 (279.23) | 148.0 (279.24) | 45.0 | 82.7 | 48.8 | 87.5 | 0.46 / 0.56 |
| fourpeople 720p, 250 | 51.7 (254.28) | 134.8 (249.32) | 36.9 | 77.3 | 40.3 | 82.7 | 0.38 / 0.49 |

The Intra_16x16-only decision made ultrafast lossless 1.77x (pedestrian, keyint 1), 1.73x
(fourpeople, keyint 1), 1.24x / 1.14x (keyint 250) faster for 1.3 %, 2.4 %, 0.1 %, 0.1 % more
bits; avocet's intra files now equal x264's within 0.01 %. P-frame lossless is avocet's weak
spot: larger files than its own all-intra (pedestrian) and 2-4.5 % larger than x264's. Not done:
the CAVLC writer (`residual_block` + `BitWriter::put` + `levels::write` are about half of the
lossless profile; tuning them is worth perhaps 1.2x, not the 2-2.5x missing).

## 16.5 Tests and negative controls

New tests (committed before their code): `tests/simd128.rs` (sad16, satd 16/8-wide at every
height, satd4x4 against the portable kernels; random, all-0, all-255 and 0/255 inputs; runs as
`RUSTFLAGS="-C target-feature=+simd128" cargo test -p avocet-core --test simd128 --target
wasm32-wasip1` with wasmtime as runner), `tests/descent.rs` (the integer search against a
descent that scores every neighbour, both patterns, every block size, random windows, lambdas
and predictors), and the lossless column in `tests/presets.rs` and `tests/settings_inter.rs`.
The whole avocet-core suite also passes on wasm32-wasip1 with simd128 (so `sad.rs` and
`satd.rs` check the simd128 dispatch against the definitions), except `vbv`, whose oracle test
catches a panic and cannot unwind under WASI. The harness's lossless cells that ask for
Intra_4x4 now set `lossless_intra4x4` too, so lossless Intra_4x4 stays covered.

`bench/controls/wp9r3-controls.py`: all ten fail their test and restore clean; round 2's 19
still do.

| Id | Mutation | Test |
|---|---|---|
| W1 | SAD's absolute difference keeps one saturating side | simd128 (wasm) |
| W2 | SATD's second dot product uses ones (no difference butterfly) | simd128 (wasm) |
| W3 | 4x4 SATD's vertical stage adds where it subtracts | simd128 (wasm) |
| W4 | SAD reads the reference with the source's stride | simd128 (wasm) |
| W5 | the pair-max lane swap pairs the wrong lanes | simd128 (wasm) |
| W6 | the 8-wide load starts one sample late | simd128 (wasm) |
| N1 | the descent skips the forward neighbour instead of the way back | descent |
| L1 | ultrafast keeps Intra_4x4 in lossless macroblocks | presets |
| L2 | explicit partitions no longer decide the lossless column | settings_inter |
| G1 | the SAD dispatch never takes the simd128 kernel | kernels-are-vector gate (MISSING) |

The kernels-are-vector gate names the two simd128 kernels (`kernels::simd128::satd`,
`kernels::simd128::sad16`) in place of `kernels::satd::satd`, which is now a dispatcher.

After merging origin/main (WP7): the workspace suite with `AVOCET_MEDIA_DIR` passes, 370 tests,
0 failed, including `thread_invariance` and the conformance tests (every stream equals the
reconstruction in FFmpeg and OpenH264; lossless cells in FFmpeg, as WP8 set). clippy
`-D warnings` (native, and wasm32 + simd128 for the core), rustfmt, the file-length check, the
wasm build's gates and `npm run test:node` (79/79) pass.

## 16.6 Verdict

**No headline workload reaches 2x x264 at equal quality.** The best ratio at equal quality is
**1.50x, avocet ultrafast in wasm (Chromium and Node) on parkrun 720p**, against x264 between
ultrafast and superfast on the PSNR-Y curve (VMAF saturated). Next: 1.26-1.28x pedestrian
1080p and 1.22-1.24x fourpeople 720p, wasm ultrafast. Native one thread the best is 0.65x
(parkrun), 8 threads against x264 auto 0.15-0.17x, lossless 0.38-0.56x. sintel ultrafast is a
quality loss (-0.26 dB PSNR-Y). With the WP7 merge's single-thread wasm cost (16.2) the wasm
ratios fall by about a tenth. By the stopping rule (03 §3.5) this was the last round for H1-H3.

## 16.7 Findings for other work packages

- Under CQP with scenecut 0 (ultrafast's row) nothing reads the half-resolution lookahead, yet
  every frame builds it (`LowRes::new` + `frame_cost`, 5.4 % + 0.7 % of the wasm profile; the
  CRF path does read it). Skipping it is byte-identical; it lives in the frame driver (WP7's).
- The half-sample planes are built for every reference even in all-intra streams (keyint 1:
  3 % of lossless), and the deblocking pass walks every edge at QP 0 where nothing can filter
  (1.2 %).
- `SyntaxCtx::gather` and the decision summaries (`cbp_luma`, `*_total_coeff`) recompute per
  macroblock what could be computed once per decision (about 10 % of wasm); a per-decision
  summary would touch `MbDecision` and `entropy/writer.rs`.
- Rejected here: ending sub-sample refinement when the half-sample step does not move
  (+1.5-3 % native on sintel, below noise, and sintel has no PSNR margin); the four-candidate
  SAD for the diamond (about 1 % once the descent skips the way back; removed); I4x4 screening
  in P (round 2 measured the whole I4x4-in-P cost at 1.6 %).

## 16.8 Shared files

Additive: `params/presets.rs` (column `lossless_intra4x4`), `params/params.rs` (field),
`params/resolve.rs` (one line), `encoder/core.rs` (`AnalysisParams.intra4x4` reads it),
`crates/avocet-harness/tests/common/high.rs` (one line), `crates/avocet-wasm/scripts/
kernels-are-vector.mjs` (KERNELS), `bench/drivers/avocet` (`--keyint`, `AVOCET_THREADS`),
`bench/wp9-identity.sh` (QP 0, `WP9_DRIVER`). Untouched: WP7's pool, `encoder/drive.rs`,
`schedule`/`job`, `deblock`, `inter/interp.rs`, `ratecontrol/lowres.rs`.
