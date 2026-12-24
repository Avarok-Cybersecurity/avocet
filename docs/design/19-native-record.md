# 19. Native record: SIMD kernels and single-thread speed

The goal of this round was native single-thread speed against `x264 --threads 1` at equal
quality, by round 3's hull method (16.3), on the four clips at ultrafast and then superfast.
At the start the hull ratios at ultrafast were 0.81 (parkrun), 0.52 (fourpeople), 0.46
(pedestrian) and 0.40 (sintel); at superfast they were 0.20-0.51. The tools were
hand-written NEON on aarch64 and SSE4.1/AVX2 on x86_64, in one crate that is the only
`unsafe` code (DESIGN D13), plus algorithmic work held to the RD limits.

**Result: native single-thread speed rose 22-40 % at identical output (ultrafast +30-40 %,
superfast +22-29 %). One cell now beats x264 at equal quality: parkrun ultrafast, 1.16x
(was 0.81x). The others did not reach 1.0x:** ultrafast fourpeople 0.76x (was 0.52),
pedestrian 0.68x (0.46), sintel 0.55x (0.40); superfast 0.30-0.62x (0.20-0.51). Every kernel produces the stream of the
portable kernels bit for bit.

## 19.1 Profile, before any change

Machine: Apple M3 Max (aarch64), 120-frame cuts, each clip at its matched CRF, one thread.
avocet was profiled with samply (`bench/profile_summary.py`, `bench/native_stages.py`
buckets leaf functions into stages). x264 was measured only as a black box: speed with one
tool switched at a time (`bench/native_x264_stages.py`, `bench/results/native-x264-stages.jsonl`).

Baseline fps, avocet against x264, ultrafast / superfast:

| clip | avocet uf | x264 uf | avocet sf | x264 sf |
|---|---:|---:|---:|---:|
| parkrun 720p | 73.2 | 192.5 | 31.7 | 92.6 |
| fourpeople 720p | 167.3 | 370.6 | 108.1 | 278.0 |
| pedestrian 1080p | 40.9 | 121.6 | 22.8 | 63.9 |
| sintel 1080p | 48.3 | 139.0 | 26.7 | 72.3 |

avocet's self time by stage (%), ultrafast then superfast:

| stage | park | four | ped | sint | park sf | four sf | ped sf | sint sf |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| SATD | 25.5 | 14.2 | 21.2 | 18.3 | 21.0 | 12.9 | 22.2 | 21.0 |
| DCT / quant / recon | 22.4 | 24.2 | 18.7 | 22.3 | 10.7 | 18.2 | 10.3 | 11.3 |
| sub-pel interpolation / MC | 14.8 | 17.2 | 10.9 | 12.7 | 8.6 | 12.0 | 8.0 | 8.9 |
| intra prediction + decision | 3.5 | 4.9 | 16.5 | 13.1 | 2.3 | 3.5 | 19.3 | 17.8 |
| entropy (CAVLC / CABAC) | 12.4 | 8.4 | 6.6 | 6.8 | 34.7 | 10.1 | 10.5 | 10.3 |
| deblock | 0 | 0 | 0 | 0 | 10.1 | 16.3 | 11.1 | 11.8 |
| motion search (rest) | 5.9 | 5.2 | 6.8 | 4.3 | 3.5 | 2.8 | 4.3 | 3.3 |
| SAD | 4.0 | 1.1 | 5.9 | 4.7 | 1.9 | 1.5 | 3.7 | 2.8 |
| copies / allocation | 4.3 | 9.0 | 4.6 | 7.2 | 2.1 | 6.0 | 3.5 | 4.0 |
| rate control / lowres | 1.9 | 5.4 | 3.2 | 4.0 | 0.9 | 4.0 | 2.1 | 2.1 |
| other | 5.7 | 10.4 | 5.4 | 6.3 | 4.1 | 13.7 | 5.0 | 6.4 |

Ultrafast deblocks in avocet's preset (D5). The profiled build's deblock rows ran fused
into other stages' frames, so their samples landed in "other" and "copies".

**Ranking, as time per frame against x264's.** On pedestrian ultrafast avocet spent
24.4 ms a frame and x264 8.2 ms. SATD alone took 5.2 ms, the transform path 4.6 ms and intra
decision 4.0 ms; x264's whole `--partitions i4x4` costs it 1.86 ms. The gap was spread
over every stage, not concentrated in one. That ranked the kernels SATD, then
transform/quantise/reconstruct, then motion compensation, then SAD; intra prediction and
entropy coding are scalar code, not kernels. What x264's own switches cost (ms/frame, from
the JSONL): at ultrafast, `--subme 2` adds 0.2-1.4, `--cabac` 0.2-3.3 and
`--partitions i4x4` 0.1-1.9; at superfast, `--no-cabac` saves 0.1-3.3,
`--partitions none` saves 0.1-1.9 and `--bframes 0` is 0.5-2.0 *faster*.

## 19.2 What was built

| Part | Where |
|---|---|
| `avocet-simd`: `Isa`, a token that only detection (or `Isa::neon()` on aarch64) can make; `Table`, one `Option<fn>` per kernel slot; `AVOCET_SIMD=auto/off/force/neon/sse4.1/avx2` (`Isa::from_env`; an unavailable ISA is an error at `build`) | `crates/avocet-simd/src/{lib,isa,table}.rs`, `isa/detect.rs` |
| `Kernels`: the table with every empty slot filled by the portable kernel, `Copy`, injected through `CoreEncoder::new(params, kernels)` and held in `AnalysisParams`; wasm passes `Kernels::portable()` | `avocet-core/src/kernels/table.rs` |
| NEON: SAD 16/8 (four accumulators, `vabd`/`vpadal`; 8-wide two rows a vector) and their four-candidate forms; SATD 16/8/4 and 4x4 (two blocks per vector, the final butterfly as max); residual, forward 4x4 transform and quantisation of an 8x8 region (exact in i16, quantised in u32 lanes); the quarter-sample average (`vrhadd`); chroma interpolation (`vmull`/`vmlal`, rounding narrow); 4x4 reconstruction | `avocet-simd/src/neon/` |
| SSE4.1: every slot; AVX2: SAD 16 (two rows a register) and SATD 16 (four blocks a register) | `avocet-simd/src/x86/` |
| Callers: motion search (SAD x4 for the diamond's four points), sub-pel refinement, P/B prediction (average, chroma), lowres costs, inter/intra residual coding and reconstruction | `inter/search.rs`, `refine.rs`, `interp.rs`, `chroma_mc.rs`, `analysis/*`, `ratecontrol/lowres.rs` |

**Unsafe scope.** The `unsafe` is confined to `avocet-simd/src/neon/` (`load.rs`, `sad.rs`,
`satd.rs`, `quant.rs`, `mc.rs`, `idct.rs`) and `avocet-simd/src/x86/` (`load.rs`, `sse41.rs`,
`sse41_px.rs`, `avx2.rs`). The crate's lints deny `unsafe_code` outside the two
`#[allow]`ed modules, deny `unsafe_op_in_unsafe_fn`, and make clippy's
`undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block` errors. There are two kinds
of block:
(1) a safe wrapper calling its `#[target_feature]` body: on aarch64 NEON is part of the
target, and on x86_64 a wrapper is reachable only from the table of an `Isa` that detection
built; (2) a load or store through `Block`/`BlockMut`, whose extent
(`(rows - 1) * stride + width <= len`, with overflow checked) is asserted once at
construction and whose accesses assert the row and width. `avocet-core` stays
`forbid(unsafe_code)`.

**Threads.** There is no global or mutable state: the ISA is chosen once per encoder, and
the table is plain function pointers that every worker shares read-only (19.6).

## 19.3 Steps

Each step was measured with `bench/native_step.py`. Before and after builds (or `AVOCET_SIMD`
values) run interleaved, three rounds, each with a median of three encodes. The step is
accepted only with identical streams (`same_stream`). The data is in
`bench/results/native-steps.jsonl`.

| step | park uf | park sf | four uf | four sf | ped uf | ped sf | sint uf | sint sf | load |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 1 NEON SAD + SATD (off vs neon) | +13.6 % | +12.9 % | +3.2 % | +5.8 % | +7.8 % | +12.6 % | +7.2 % | +11.0 % | 4.0-5.1 |
| 2 blocks checked once; SAD x4 in the diamond | +7.1 % | +0.1 % | +2.3 % | +2.4 % | +6.9 % | +4.4 % | +5.5 % | +3.5 % | 5.4-9.1 |
| 3 NEON residual-transform-quantise 8x8 | +5.4 % | +3.0 % | +12.6 % | +7.4 % | +4.9 % | +4.0 % | +7.2 % | +4.1 % | 5.3-6.1 |
| 4 lowres costs through the kernels | +4.5 % | +1.9 % | +3.9 % | +2.6 % | +2.1 % | +3.1 % | +3.2 % | +1.5 % | 5.2-7.2 |
| 5 NEON motion compensation | +3.2 % | +1.8 % | +4.9 % | +4.4 % | +5.2 % | +1.7 % | +4.1 % | +2.4 % | 5.1-10.8 |
| 6 NEON 4x4 reconstruction | +4.5 % | +2.9 % | -0.8 % | -0.6 % | +0.7 % | +1.7 % | +1.5 % | +1.7 % | 4.6-5.6 |
| **cumulative, `main` (`f7b37f4`) against the head** | **+40.3 %** | **+23.7 %** | **+29.5 %** | **+21.9 %** | **+32.8 %** | **+28.8 %** | **+30.8 %** | **+27.3 %** | 4.0-4.6 |

Step 5's first form (`5a` in the JSONL) also replaced the fixed-size row copies of the
unaveraged prediction with a generic loop. That lost 1-4 %, and restoring the copies gave
the row above. Step 6 on fourpeople is within noise. Step 1 was committed with its tests in
the same commit, not test-first; every later kernel slot's differential tests were committed
failing or with the slot empty, before the kernel.

**Algorithmic work.** None was landed this round. The candidates were measured against the
profile and left for the next round: skipping Intra4x4 in P pictures earlier, reusing
`codes_nothing`'s transform in the coded path, and passing macroblock outcomes by reference
(about 2 % of time is `memmove` of `MbOutcome`). Each one changes either the stream (and
needs the RD check on four clips) or a wide interface.

## 19.4 Hull, native and wasm

The hull method is round 3's (16.3), on the 120-frame cuts, one thread. avocet was swept again
at this head (its streams equal `main`'s; the round 3 sweep predates later rounds' tool
changes). x264's sweep and its wasm timings (ffmpeg.wasm, unchanged code) are round 3's;
x264 native and every avocet cell were timed this round. Native: 5 interleaved rounds of 3
encodes each, median, load 3.4-7.6 (the start of every run waited for a 5-minute load of 6 or
less). Wasm: 2 rounds. Data: `bench/results/native-hull.jsonl`; tables:
`WP9R3_ROUND_OUT=bench/results/native-hull.jsonl bench/wp9r3_hull.py report`.

avocet at each clip's target bitrate, with the hull ratio (avocet's speed over the slowest
x264 it equals on both PSNR-Y and VMAF; ">" a lower bound where it passes x264 faster):

| clip | preset | kbit/s | PSNR-Y | VMAF | native fps | hull | Node fps | hull | Chromium fps | hull |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| parkrun | ultrafast | 33419 | 33.47 | 99.95 | 102.5 | 1.16x | 50.9 | 2.00x | 57.0 | 2.08x |
| parkrun | superfast | 33174 | 33.67 | 99.95 | 39.8 | 0.62x | 23.1 | 1.45x | 25.4 | 1.38x |
| parkrun | veryfast | 32797 | 33.70 | 99.95 | 29.4 | 0.51x | 15.3 | 1.10x | 16.7 | 1.01x |
| fourpeople | ultrafast | 1730 | 39.54 | 92.32 | 223.8 | 0.76x | 99.5 | 1.44x | 115.6 | 1.57x |
| fourpeople | superfast | 1730 | 39.73 | 91.63 | 129.0 | 0.45x | 63.5 | 0.95x | 77.1 | 1.09x |
| fourpeople | veryfast | 1742 | 39.91 | 91.94 | 99.1 | 0.38x | 44.9 | 0.74x | 52.9 | 0.82x |
| pedestrian | ultrafast | 4968 | 38.95 | 91.60 | 53.9 | 0.68x | 27.1 | 1.41x | 31.0 | 1.46x |
| pedestrian | superfast | 5053 | 39.58 | 90.49 | 28.9 | 0.30x | 15.8 | 0.57x | 18.4 | 0.61x |
| pedestrian | veryfast | 5022 | 39.56 | 90.23 | 20.9 | 0.21x | 10.3 | 0.35x | 11.7 | 0.37x |
| sintel | ultrafast | 4194 | 43.18 | 91.66 | 63.0 | 0.55x | 30.8 | 0.84x | 35.5 | 0.85x |
| sintel | superfast | 4231 | 45.08 | 92.18 | 34.0 | 0.34x | 17.8 | 0.58x | 20.9 | 0.60x |
| sintel | veryfast | 4219 | 45.11 | 92.11 | 24.0 | 0.24x | 11.7 | 0.38x | 13.2 | 0.38x |

| clip | x264 preset | kbit/s | PSNR-Y | VMAF | native fps (this round) |
|---|---|---:|---:|---:|---:|
| parkrun | ultrafast | 32872 | 29.94 | 98.41 | 207.9 |
| parkrun | superfast | 32776 | 33.41 | 99.96 | 96.4 |
| parkrun | veryfast | 33498 | 33.85 | 99.94 | 59.9 |
| parkrun | faster | 32971 | 34.36 | 99.95 | 33.4 |
| fourpeople | ultrafast | 1757 | 37.36 | 88.90 | 450.2 |
| fourpeople | superfast | 1724 | 39.90 | 92.12 | 282.0 |
| fourpeople | veryfast | 1775 | 40.68 | 93.37 | 166.7 |
| fourpeople | faster | 1769 | 41.02 | 94.35 | 102.7 |
| pedestrian | ultrafast | 5033 | 37.55 | 90.01 | 116.4 |
| pedestrian | superfast | 4922 | 39.94 | 92.93 | 62.9 |
| pedestrian | veryfast | 5042 | 40.55 | 94.94 | 35.5 |
| pedestrian | faster | 4991 | 40.82 | 96.59 | 22.5 |
| sintel | ultrafast | 4183 | 42.03 | 90.20 | 131.8 |
| sintel | superfast | 4183 | 46.82 | 95.18 | 74.5 |
| sintel | veryfast | 4235 | 47.27 | 95.71 | 43.3 |
| sintel | faster | 4174 | 47.44 | 96.44 | 27.2 |

**Wasm, `main` against the head** (`bench/native_wasm_ab.py`, Node, simd128, 3 interleaved
rounds, identical streams; `bench/results/native-wasm-ab.jsonl`):

| clip | uf main | uf head | delta | sf main | sf head | delta |
|---|---:|---:|---:|---:|---:|---:|
| pedestrian | 27.22 | 26.48 | -2.7 % | 15.83 | 15.57 | -1.7 % |
| fourpeople | 92.30 | 93.55 | +1.4 % | 64.13 | 62.65 | -2.3 % |
| sintel | 31.65 | 31.22 | -1.4 % | 17.95 | 17.64 | -1.8 % |
| parkrun | 52.21 | 52.11 | -0.2 % | 23.46 | 23.49 | +0.2 % |

The table's first form called the kernels through function pointers in wasm too. That cost
the wasm build 8-11 %, found by building each step's wasm (`7c8c2f7` -2 %, `68ae15a` -7 %).
`Kernels` now calls the portable kernel directly wherever no native ISA can exist, the
portable 8x8 kernel quantises through the simd128 quantiser, and the portable kernels load
rows as fixed-size arrays. A regression of up to 2.7 % on the 1080p clips remains (fourpeople
and parkrun are within noise). It sits in the intra-heavy cells, where the old code
transformed from fixed 16-stride arrays; this round does not remove it.

**Eight threads** (`bench/wp9r3_threads.py --threads 8`, `bench/results/native-threads.jsonl`;
avocet's streams equal the one-thread ones; x264 `--threads auto` on 16 cores):

| clip | avocet uf | sf | vf | x264 uf | sf | vf | faster |
|---|---:|---:|---:|---:|---:|---:|---:|
| parkrun | 310.8 | 72.9 | 72.1 | 2131.8 | 918.9 | 614.4 | 330.7 |
| fourpeople | 536.6 | 330.1 | 310.3 | 2858.8 | 1823.8 | 1141.3 | 784.6 |
| pedestrian | 219.0 | 110.0 | 103.5 | 1109.4 | 567.1 | 384.2 | 239.5 |
| sintel | 224.5 | 110.6 | 104.0 | 1124.4 | 524.0 | 329.4 | 217.4 |

Multi-thread is the next work package (19.6). The wavefront within a picture scales 2.4-4.1x;
x264's frame threads scale 6-10x.

## 19.5 Tests, controls, gates

- **Differential.** `avocet-core/tests/simd_kernels/` compares every kernel of every ISA the
  CPU has with the portable kernel. The proptests cover sizes, strides, buffer offsets and
  0/255 runs (512 cases per kernel; 1024 for reconstruction), plus every QP and both dead
  zones with the encoder's caps and two small ones. Exhaustive tests cover the extremes
  (every fraction, every QP, largest blocks). Two more groups: exact-fit buffers (the last
  sample is the slice's last byte), and a short buffer that every kernel of every ISA must
  refuse (`bounds.rs`). `avocet-simd/tests/select.rs` covers `AVOCET_SIMD`.
- **Suites.** At the head the workspace suite with `AVOCET_MEDIA_DIR` passed 423 with 0
  failed and 3 ignored, both with `AVOCET_SIMD=force` (NEON) and with `off`. An earlier commit
  (before the two exact-fit tests) passed 421 with `sse4.1` on x86_64-apple-darwin under
  Rosetta, except `fade_runs_and_decodes`: it builds its example for the aarch64 host, where
  `sse4.1` is rightly refused at `build`. CI runs the suite forced
  (AVX2 on ubuntu, NEON on macOS), with SSE4.1 (ubuntu) and with SIMD off. All green on
  PR #3.
- **Identity.** The 24 cells of `bench/wp9-identity.sh` are equal to `main` (`f7b37f4`) with
  NEON, with SIMD off and with SSE4.1 (x86_64 driver under Rosetta). The wasm parity tests
  (portable kernels) equal the native CLI (NEON) byte for byte: `npm run test:node` 79/79,
  Chromium and WebKit 76/76.
- **Miri** (nightly 2026-08-23) runs the exact-fit and short-buffer tests for
  x86_64-unknown-linux-gnu, with the portable kernels and with `+sse4.1,+avx2` (Miri detects
  exactly the features the build enables, so this covers every SSE4.1 and AVX2 kernel's
  unsafe code): 3 passed each, no UB. CI runs it as the `miri` job. Miri does not implement
  NEON intrinsics (`llvm.aarch64.neon.uabd`, `ushl`), so the NEON kernels are covered by the
  differential, exact-fit and bounds tests, not Miri. The proptests take about 15 minutes
  per kernel under Miri and do not run there.
- **Gates.** clippy `-D warnings`: native all targets, x86_64-apple-darwin all targets, wasm32
  libraries with and without simd128. Also rustfmt, file length (0 over 250), the wasm build
  with kernels-are-vector, and loom wavefront (3 passed).

Negative controls (`bench/controls/native-controls.py`, method of 07 §7.3). Each applies one
mutation, runs the test, expects a failure, restores the file with a fresh write and checks
`git diff --exit-code`:

| id | mutation | test | result |
|---|---|---|---|
| N1-N4 | NEON SAD 16 / 8 (odd row) / 16 x4 / 8 x4: wrong accumulator, row or candidate | simd_kernels | failed; clean |
| N5, N6 | NEON SATD max of the wrong pair; SATD 4x4 wrong half | simd_kernels | failed; clean |
| N7 | NEON quantiser without the cap | simd_kernels | failed; clean (first form passed: 8-bit residuals never reach the encoder's caps, so small caps were added) |
| N8, N9 | NEON average truncating; chroma without rounding | simd_kernels | failed; clean |
| N10 | NEON inverse transform without the half shift | simd_kernels | failed; clean |
| N11 | NEON block bound 16 bytes too loose | simd_kernels bounds | failed; clean (first form passed: the old should-panic test stopped at the portable kernel's panic, so each ISA is now checked) |
| X1-X5 | SSE4.1 SAD 16 / 8 / x4, SATD, SATD 4x4 | simd_kernels | failed; clean |
| X6 | SSE4.1 quantiser without the cap | simd_kernels quant | failed; clean (first form, `min_epu32` to `min_epi32`, is equivalent for values below 2^31) |
| X7-X10 | SSE4.1 average as max; chroma rounding 31; logical half shift; unsigned pack of i32 | simd_kernels | failed; clean |
| X11 | x86 block bound 16 bytes too loose | simd_kernels bounds | failed; clean |
| A1-A3 | AVX2 SAD 16, SAD 16 x4, SATD 16 (under Miri) | simd_kernels exact | failed; clean |
| T1 | AVX2 table's SAD 16 slot given SSE4.1's SAD 8 | simd_kernels exact | failed; clean |
| E1, E2 | `off` picks the best ISA; `force` picks the portable kernels | select | failed; clean |

AVX2 runs natively only on CI: Rosetta has SSE4.1 but not AVX2.

## 19.6 What a frame-parallel design would have to address

Recorded for the multi-thread work package (per-thread costs, from this round's profiles):

- **Kernels** are already thread-safe: chosen once, a `Copy` table of `fn` pointers, no
  state. Workers can share one table or each hold a copy.
- **Reference rows.** A P/B picture's motion search reads its references' reconstruction and
  the three half-sample planes (`half_planes_band`, 2-3 % of time, built per reference
  picture). A frame-parallel encoder must publish reconstructed rows *and* their half-planes
  with row progress (search range + 3 six-tap rows + 3 deblocking rows below the macroblock
  row), as the wavefront does within a picture today.
- **Rate control.** CRF/ABR take each frame's QP from the previous frames' costs and bits;
  lowres `frame_cost` (2-7 %) is serial in display order. Frames coded concurrently need
  their QP decided before their predecessors finish, which is a lookahead-driven estimate
  rather than the actual bits, and VBV must reconcile afterwards.
- **Per-frame memory.** Each frame in flight holds its source, reconstruction, half-planes,
  per-macroblock decisions (`MbDecision` holds every level, about 1.5 KB a macroblock) and
  entropy buffers; at 1080p that is about 15 MB per frame.
- **Entropy and deblocking** are per slice and per picture: each worker would need its own
  coders (no shared state today) and a deblocking pipeline per frame.
- **Copies.** `MbOutcome` is returned by value (about 2 % `memmove` single-threaded). That
  is memory bandwidth, which threads contend for, so it costs more as threads are added.

## 19.7 Verdict

- **Native one thread, ultrafast:** at or above 1.0x on parkrun only (1.16x). Fourpeople
  0.76x, pedestrian 0.68x, sintel 0.55x. Superfast: 0.62 / 0.45 / 0.30 / 0.34. The kernels
  closed about a third of the gap. What remains is spread over scalar code that is not a
  kernel: intra mode decision (17-22 % on the 1080p clips), entropy coding, deblocking at
  superfast, the per-macroblock copies, and P-frame intra analysis that x264's fast presets
  skip. Each of those changes the stream, so it needs the RD check on all four clips.
- **Wasm:** the parkrun and fourpeople ultrafast cells stay above 1.4x (Node 2.00x / 1.44x,
  Chromium 2.08x / 1.57x). The build regressed by up to 2.7 % on the 1080p clips (above).
- **Correctness:** unchanged by construction and by test: the same stream from every ISA, the
  identity cells, both decoders, and the wasm/native parity.
