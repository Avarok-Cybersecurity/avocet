# 18. B-frames record: quality tools up x264's preset curve

The owner's final speed round. Round 4 (17) left the best workload at 1.71x (Chromium) /
1.75x (Node), avocet ultrafast in wasm on parkrun 720p, against a gate of 2x x264 at equal
quality, single-threaded. Rounds 1-4 made avocet faster at a fixed quality; this round makes
it better at a fixed speed, which moves it up x264's preset curve, where x264 is slower.
The tool is the one x264 itself leans on from superfast up: B pictures.

**Result: one single-threaded workload reaches 2x x264 at equal quality by round 3's
hull method: avocet ultrafast in wasm on parkrun 720p, 2.10x (Chromium) / 2.23x (Node)**
(round 4: 1.71x / 1.75x). Against the nearest *measured* x264 encode of equal quality (x264
superfast) the same cell is 1.88x / 1.97x (18.5). Native one thread stays below 1x (0.81x).

## 18.1 Feasibility

Measured before any code (x264 0.165.3222 as a black box, the four clips, 120 frames, at
each clip's target bitrate): adding B pictures to x264's ultrafast row raises its PSNR-Y by
1.0-1.6 dB at equal or higher speed (parkrun 29.98 dB to 31.60 dB with `--bframes 1`); the
macroblock tree with lookahead added about nothing at a speed cost and was rejected.

The hull (17.3) put a number on what avocet needed: on parkrun its quality sits between
x264 superfast (33.46 dB) and veryfast (33.81), where x264's speed falls by 1.8x per 0.35
dB. 2x in Chromium needed **+0.54 dB PSNR-Y at equal speed** (+0.60 dB at -10 % speed;
Node +0.53 dB; native one thread +1.3 dB, out of reach). x264's own B gain (+1.0-1.6 dB on
its ultrafast) made the wasm target plausible and the native one not.

## 18.2 What was built

Non-reference B pictures in a fixed pattern (x264's `--b-adapt 0`, no pyramid), CAVLC and
CABAC, with the 8x8 transform, slices and every thread count:

| Part | Where |
|---|---|
| Reordering: a frame waits until `bframes` follow it or an IDR / I picture / the end comes; the anchor is coded first, then the waiting frames as B; an IDR arriving turns the last waiting frame into a P picture | `encoder/reorder.rs`, `encoder/drive.rs` (`plan_frame` / `code_frame`) |
| POC type 0, `pic_order_cnt_lsb` 2 per frame since the IDR (log2_max_poc_lsb from the reorder span), VUI `max_num_reorder_frames` 1 and `max_dec_frame_buffering` = max_num_ref_frames = max(refs, 2) (C.4.5.2) | `syntax/sps.rs`, `vui.rs`, `slice_header.rs`, `params.rs::dpb_frames` |
| B slices: slice_type 6, nal_ref_idc 0, frame_num = PrevRefFrameNum + 1, direct_spatial_mv_pred_flag 1, one active reference per list, AUD primary_pic_type 2 | `syntax/slice_header.rs`, `aud.rs`, `encoder/frame.rs` |
| RefPicList0/1 by POC with the swap rule (8.2.4.2.3) | `frame/dpb.rs::lists_b` |
| Spatial direct (8.4.1.2.2): refIdx by MinPositive over A, B, C (D), colZeroFlag from the anchor's corner blocks (direct_8x8_inference 1), per 8x8 quadrant | `inter/direct.rs`, the anchor's `RefPicture::col` |
| Decision: B_Skip when the direct prediction leaves nothing to code; else the cheapest of B_Direct_16x16, B_L0 / B_L1 / B_Bi_16x16 (one search per list seeded with the direct vector; Bi averages the two, 8-273) by SATD + lambda x bits; Intra_16x16 / 4x4 only next to intra (18.4) | `analysis/bmb.rs`, `analysis/bpred.rs` |
| Syntax: B mb_type (Table 7-14), ref_idx / mvd per list, CAVLC and CABAC (mb_skip ctxIdx 24-26, mb_type prefix 27-35, intra suffix 32; ctxIdxInc excluding B_Skip / B_Direct neighbours, 9.3.3.1.1.3), mvd and ref_idx contexts per list | `entropy/` |
| Deblocking bS of B edges (8.7.2.1: same pictures, vectors compared pairwise) | `deblock/strength.rs`, `deblock/control.rs` |
| Rate control: a B frame type with its own predictor; QP offset +6 log2(pbratio) (CQP: P QP + round of it, at most 51) | `ratecontrol/` |
| Interface: `--bframes`, `--pbratio` (CLI, `Settings`); tunes as x264 (animation +2, zerolatency 0, `--bframes` wins); Baseline, keyint 1 and lossless code none; CAVLC with B is Main; the options SEI names `bframes` and `pbratio` only when there are B pictures | `params/`, `avocet-cli` |
| Output in decoding order: `Encoder::encode` returns the next coded frame or empty `Data`, `Flush` the rest, dts = pts of output k-1 (the first pts - 1), `FrameType::B`; the CLI writes the dump in output order; wasm `encode` returns late frames, `flush()` the rest, `presetDefaults().bframes` | `crates/avocet` (`times.rs`, `ready.rs`), `avocet-cli` (`sink.rs`), `avocet-wasm` |

16x8 / 8x16 B partitions, temporal direct, weighted prediction and reference B pictures were
not built: the 16x16 types already carried the gain (18.4), and every extra search costs the
speed the hull is about.

### OpenH264 findings (black-box)

Two OpenH264 behaviours had to be found by running streams (x264's as well as avocet's):

1. **The `openh264` crate's default decoder refuses every B stream.** It flushes after each
   `decode`, which with reordering ends in `dsOutOfMemory` (16384) on the first B picture,
   x264's streams included. The harness now decodes with `flush_after_decode(NoFlush)` and
   drains with `flush_remaining` (`tests/common/decoders.rs`).
2. **OpenH264 does not filter the internal edges of a B_Skip macroblock.** 8.7.2.1 gives
   them bS 1 where the quadrants' spatial-direct motion differs, and FFmpeg filters them;
   OpenH264 treats B_Skip like P_Skip (one motion, no internal edges). Verified by making
   avocet's filter skip them: OpenH264 then matched and FFmpeg did not. avocet therefore
   codes a direct macroblock whose quadrants move differently as B_Direct_16x16 with no
   residual (one ue(v) of mb_type more, `bmb.rs::uniform`), whose edges both decoders filter.
   Control O1 below shows the conformance matrix catching it.

## 18.3 Running the measurements

From the worktree root, `CARGO_BUILD_JOBS=4`, the clips of 16.1 (`WP9R3_CLIPS`, 120-frame
cuts of spec 07's files, SHA-256 verified), ffmpeg.wasm `@ffmpeg/core` 0.13.0
(`FFMPEG_CORE_DIR`), x264 0.165.3222, FFmpeg 9.1, Node 22.23.2, Playwright 1.59.1's
Chromium, Apple M3 Max, macOS 27.2.

| Script | Does |
|---|---|
| `bench/bframes_rd.py <preset> "<args>" ...` | RD points per row and B setting: the CRF at each clip's target bitrate (2 %), PSNR-Y / VMAF / SSIM, one timed encode (indicative). `bench/results/bframes-rd.jsonl` |
| `bench/bframes_run.py reuse` / `hull sweep\|time\|report` | Round 3's hull (`wp9r3_hull.py`, unchanged) writing `bench/results/bframes-hull.jsonl`; `reuse` copies round 4's 48 x264 sweep points once (`reused_from`) |
| `bench/wp9-identity.sh` | The 24 identity cells |
| `bench/controls/bframes-controls.py` | This round's negative controls (18.6) |

The hull reuses round 4's x264 sweep points (same x264 binary), re-sweeps avocet at the head's
code (every matched stream equal to FFmpeg's decode of its reconstruction: 12/12
`bitexact_ffmpeg`) and re-times every cell, both encoders interleaved (two rounds, six
encodes per cell, median), the wasm streams equal to the native ones (`same_stream_as_sweep`;
ffmpeg.wasm's veryfast and faster streams differ from the CLI's by the 0.04 % 17.3 explains).

The machine was shared with other work this time, with load bursts to 49. Each clip and row
was timed only after the 1-minute load fell to 5, and timed again (up to four times) when the
load during it rose above 6; `bench/results/bframes-hull-runs.jsonl` keeps every run,
including those of the code before 18.4's last change, and `bframes-hull.jsonl` the sweep and
the run with the lowest load of each group (`attempt`, `attempt_max_loads` per line). Every
group but one stayed at 6.6 or below; parkrun veryfast's best of four peaked at 6.9 and its
ratios carry that. The headline group, parkrun ultrafast, ran at load 3.7-4.7. The sweep's
lines carry `-dirty` where test files and `validate.rs` (a no-op revert, 18.8) were edited
while it ran; the driver it ran was built from `a66400f`.

## 18.4 RD points and the preset rows

`bench/results/bframes-rd.jsonl` (head's code; the CRF bisected to each clip's target bitrate
within 2 %; PSNR-Y / VMAF / one-encode native fps, indicative only):

| row | clip | no B | 1 B, pbratio 1.6 | 2 B, pbratio 1.8 |
|---|---|---:|---:|---:|
| ultrafast | pedestrian | 38.59 / 91.09 / 44 | 38.95 / 91.60 / 41 | 39.02 / 91.71 / 41 |
| ultrafast | fourpeople | 38.91 / 91.15 / 180 | 39.54 / 92.32 / 183 | 39.79 / 92.51 / 183 |
| ultrafast | sintel | 41.87 / 90.86 / 50 | 43.18 / 91.66 / 50 | 43.36 / 91.50 / 47 |
| ultrafast | parkrun | 32.85 / 99.94 / 76 | 33.47 / 99.95 / 77 | 33.41 / 99.96 / 76 |
| superfast | pedestrian | 39.38 / 89.98 / 26 | 39.58 / 90.49 / 24 | 39.61 / 90.66 / 22 |
| superfast | fourpeople | 39.33 / 90.97 / 124 | 39.73 / 91.63 / 110 | 39.79 / 91.69 / 107 |
| superfast | sintel | 44.20 / 91.12 / 28 | 45.08 / 92.18 / 27 | 44.68 / 91.22 / 27 |
| superfast | parkrun | 33.33 / 99.94 / 35 | 33.67 / 99.95 / 34 | 33.58 / 99.96 / 32 |
| veryfast | pedestrian | 39.44 / 90.31 / 13 | 39.56 / 90.23 / 15 | 39.58 / 90.40 / 16 |
| veryfast | fourpeople | 39.52 / 91.24 / 67 | 39.91 / 91.94 / 72 | 39.91 / 91.88 / 75 |
| veryfast | sintel | 44.30 / 91.11 / 13 | 45.11 / 92.11 / 17 | 44.93 / 91.71 / 18 |
| veryfast | parkrun | 33.38 / 99.94 / 15 | 33.70 / 99.95 / 20 | 33.60 / 99.96 / 23 |

One B picture raises PSNR-Y on every clip and row (+0.12 to +1.31 dB) and VMAF on all but
veryfast pedestrian (-0.08), at -10 % to +30 % speed (B pictures skip more and search less
than veryfast's P pictures). Two buy at most another 0.25 dB (fourpeople ultrafast), lose
0.1-0.4 dB on parkrun and sintel, and cost speed on the 1080p clips in ultrafast and
superfast; in veryfast they are 8-15 % faster for 0.0-0.2 dB less, a trade the hull does not
reward there (veryfast's ratios stay at or below 1.15x either way), so every measured row
takes one. pbratio, with one B picture in ultrafast (PSNR-Y / VMAF (kbit/s)):

| clip | 1.30 (x264's) | 1.45 | **1.60** | 2.00 |
|---|---:|---:|---:|---:|
| pedestrian | 38.88 / 91.55 (4958) | | 38.95 / 91.60 (4968) | 38.85 / 90.90 (4927) |
| fourpeople | 39.56 / 92.37 (1771) | 39.57 / 92.37 (1755) | 39.54 / 92.32 (1730) | 39.65 / 92.43 (1741) |
| sintel | 43.27 / 91.94 (4227) | | 43.18 / 91.66 (4194) | 43.09 / 91.16 (4215) |
| parkrun | 33.29 / 99.95 (32603) | 33.45 / 99.95 (33291) | 33.47 / 99.95 (33419) | 33.35 / 99.92 (32850) |

1.60 is best on parkrun and level elsewhere within the 2 % rate window; 2.00 is about 10 %
faster on parkrun but costs 0.5-0.7 VMAF on pedestrian and sintel, so it does not hold on all
four clips. The rows faster to placebo were not measured and code none.

The decision itself was measured once more after the first hull run: a B macroblock had tried
Intra_16x16 (and 4x4) whenever its best inter cost exceeded the skip bound, which on parkrun
is almost every macroblock, and intra won almost none. Trying it only next to intra (left or
upper macroblock intra in both lists, or an intra co-located block) gave parkrun +3.7 % speed
at the same PSNR-Y and size, fourpeople the same, sintel +0.5 % bits / -0.01 dB, pedestrian
-0.007 dB; dropping intra entirely cost sintel 2.3 % and pedestrian 1.4 % bits and was not
taken, nor was taking direct without searching when its cost is under the skip bound (no
gain on parkrun, sintel +3.6 % bits). Reusing each luma prediction (`bpred.rs`) is
byte-identical and changed native speed by under 1 %.

## 18.5 Equal quality: the hull

Round 3's method (16.3, `bench/wp9r3_report.py`): quality at each clip's target bitrate
(log-rate interpolation of three sweep points), x264's speed interpolated along its preset
curve at avocet's quality plus the tolerance (0.1 dB PSNR-Y, 0.5 VMAF), the slower of the two
metrics binding. kbit/s are the matched points' (within 2 % of the target). Ratios Chromium /
native / Node; `<uf` marks an upper bound. Every avocet row has one B picture (18.4).

| clip | preset | avocet kbit/s | avocet PSNR-Y / VMAF | avocet fps Chr / nat / Node | x264 same preset: kbit/s, PSNR-Y / VMAF, fps Chr / nat / Node | hull ratio Chr / nat / Node |
|---|---|---:|---:|---:|---:|---:|
| pedestrian 1080p | ultrafast | 4968 | 38.96 / 91.63 | 32.7 / 43.3 / 31.2 | 5033, 37.51 / 89.84, 46.2 / 145.6 / 41.3 | 1.19x / 0.46x / 1.26x |
| pedestrian 1080p | superfast | 5053 | 39.54 / 90.28 | 19.2 / 24.1 / 18.1 | 4922, 39.97 / 93.01, 20.2 / 72.7 / 18.4 | 0.53x / 0.20x / 0.56x |
| pedestrian 1080p | veryfast | 5022 | 39.54 / 90.11 | 12.5 / 14.6 / 11.9 | 5042, 40.52 / 94.81, 10.8 / 39.1 / 9.2 | 0.33x / 0.12x / 0.35x |
| pedestrian 1080p | x264 faster | | | | 4991, 40.82 / 96.57, 6.1 / 23.2 / 5.1 | |
| fourpeople 720p | ultrafast | 1730 | 39.57 / 92.35 | 118.4 / 183.4 / 114.7 | 1757, 37.34 / 88.82, 133.3 / 469.8 / 126.1 | 1.49x / 0.52x / 1.55x |
| fourpeople 720p | superfast | 1730 | 39.74 / 91.65 | 80.2 / 117.9 / 74.5 | 1724, 39.91 / 92.15, 75.0 / 342.2 / 70.1 | 1.05x / 0.34x / 1.04x |
| fourpeople 720p | veryfast | 1742 | 39.91 / 91.94 | 56.4 / 72.8 / 53.0 | 1775, 40.63 / 93.27, 42.1 / 188.0 / 36.8 | 0.81x / 0.23x / 0.83x |
| fourpeople 720p | x264 faster | | | | 1769, 40.98 / 94.28, 24.5 / 112.9 / 20.7 | |
| sintel 1080p | ultrafast | 4194 | 43.21 / 91.71 | 37.5 / 51.3 / 35.5 | 4183, 42.07 / 90.27, 56.1 / 154.1 / 49.4 | 0.84x / 0.40x / 0.90x |
| sintel 1080p | superfast | 4231 | 45.05 / 92.12 | 21.6 / 27.7 / 20.5 | 4183, 46.85 / 95.21, 23.1 / 76.7 / 20.6 | 0.59x / 0.25x / 0.63x |
| sintel 1080p | veryfast | 4219 | 45.10 / 92.09 | 13.9 / 16.5 / 13.3 | 4235, 47.25 / 95.68, 12.2 / 45.1 / 10.6 | 0.38x / 0.15x / 0.40x |
| sintel 1080p | x264 faster | | | | 4174, 47.47 / 96.46, 7.2 / 28.4 / 6.1 | |
| parkrun 720p | ultrafast | 33419 | 33.43 / 99.94 | 60.8 / 76.0 / 58.7 | 32872, 29.98 / 98.44, 76.4 / 233.8 / 70.8 | 2.10x / 0.81x / 2.23x |
| parkrun 720p | superfast | 33174 | 33.66 / 99.95 | 26.8 / 33.4 / 26.2 | 32776, 33.46 / 99.96, 32.3 / 103.0 / 29.8 | 1.39x / 0.51x / 1.55x |
| parkrun 720p | veryfast | 32797 | 33.75 / 99.95 | 17.6 / 20.3 / 17.2 | 33498, 33.81 / 99.93, 17.8 / 61.1 / 15.5 | 1.03x / 0.35x / 1.15x |
| parkrun 720p | x264 faster | | | | 32971, 34.38 / 99.95, 10.6 / 35.1 / 9.3 | |

Against round 4 (17.3), ultrafast in wasm: parkrun 1.71x / 1.75x to **2.10x / 2.23x**,
fourpeople 1.34x / 1.37x to 1.49x / 1.55x, pedestrian 1.17x / 1.23x to 1.19x / 1.26x, and
sintel from below x264 ultrafast's PSNR-Y (`<uf` 0.68x / 0.74x) to above it, 0.84x / 0.90x.
The B pictures cost speed on the 1080p clips (pedestrian Chromium 35.7 to 32.7 fps) and
nothing on parkrun (62.6 to 60.8 fps) and fourpeople (123.0 to 118.4), and bought 0.3-1.4 dB
PSNR-Y everywhere (parkrun 32.85 to 33.43 dB, sintel 41.81 to 43.21). Native one thread the
best is still 0.81x (parkrun).

What the parkrun ratio rests on. avocet ultrafast (33.43 dB, VMAF 99.94) is within the
tolerance of x264 superfast as measured (33.46 dB, 99.96), which runs at 32.3 fps in Chromium
and 29.8 in Node: **1.88x / 1.97x against a measured x264 point**. The hull credits avocet
with x264's quality at 33.53 dB (avocet + 0.1 dB), 29 % of the way from superfast to
veryfast, where x264 interpolates to 28.9 / 26.4 fps: 2.10x / 2.23x. That is round 3's
definition, unchanged; the first figure is what a reader who wants a real x264 encode on the
other side should quote. VMAF does not bind (avocet + 0.5 is above every x264 row: `>`).

## 18.6 Tests and negative controls

New tests, committed before their code (`08f474f`; at that commit the workspace's tests do
not compile against round 4's code: no `pb_ratio_x100`, `Settings::pbratio`, `NbKind::Direct`,
list-1 partition fields, ...):

- `avocet-core/tests/bframes.rs` (6): RefPicList0/1 by POC with the swap (8.2.4.2.3);
  MinPositive and colZeroFlag; spatial direct per quadrant (8.4.1.2.2) incl. both refIdx
  negative and the colZero override; bS of bi-predicted blocks (8.7.2.1); the B mb_type bins
  (Table 9-37, the generated `cabac_mb_type_b.tsv`); the POC lsb span.
- `avocet-core/tests/settings_bframes.rs` (5): `--bframes` clamping and range, none for
  keyint 1 / lossless / Baseline, Main and the DPB with B, `--pbratio` and `validate`, the
  tunes (animation +2, zerolatency 0, `--bframes` wins); `rc.rs::pbratio_offset`.
- `avocet-harness/tests/conformance_b.rs` (5): a 60-cell matrix (30 cells per entropy coder:
  1-3 B pictures, the 8x8 transform, 1/3 slices, 1/3 references, three deblocking settings,
  IDR periods 5, 7 and infinite, partitions, five sizes from 16x16 to 1918x1078, CQP and CRF,
  synthetic and the four clips), every stream decoded by FFmpeg **and** OpenH264 bit-exactly
  to avocet's reconstruction in output order; a coverage check of the sample; decoding-order
  structure and signalling (`trace_headers`: POC type 0, reorder 1, slice_type 6, nal_ref_idc
  0, spatial direct, max_dec_frame_buffering 2); thread invariance with B through the
  `avocet` crate at 1/2/4/16 threads (four clips, CAVLC and CABAC, slices, CRF with AQ and a
  VBV); the API's delay, flush, dts (first negative, increasing, never after pts).
- `avocet-cli/tests/cli/ignored.rs::bframes_code_b_pictures` (B slices, `frame B:` line, the
  dump in output order, the options SEI naming bframes/pbratio only with B), the wasm
  session's `encode_then_flush_equals_the_rust_api`, the Node API's late frames and flush,
  `presetDefaults().bframes`.
- Existing I/P suites ask for `bframes = 0` where they test I/P structure (matrices,
  `rc_structure`, `signalling`, `mb_rows`, `cabac_slice`, profile/preset rows); the parity
  suites (Node, Chromium, WebKit) compare the stream including the flushed frames.

`bench/controls/bframes-controls.py`: all 15 fail their test (a test failure, not a build
error) and restore clean (`git diff --exit-code`), run in a second worktree at `a66400f`:

| Id | Mutation | Test |
|---|---|---|
| O1 | B_Skip for every direct macroblock (the OpenH264 workaround off) | conformance_b matrix: OpenH264, sintel 1080p, B 2, frame 2, Y (632, 614) 32 vs 33 |
| P1 | MinPositive's max and min swapped | bframes |
| P2 | colZeroFlag accepts vectors up to +-2 | bframes |
| P3 | no RefPicList1 swap | bframes |
| P4 | mb_type ctxIdxInc counts B_Direct neighbours | conformance_b matrix (CABAC) |
| P5 | single-list bS ignores the reference picture | bframes |
| S1 | log2_max_poc_lsb one bit short | bframes |
| S2 | max_num_reorder_frames 0 | conformance_b structure |
| S3 | options SEI names `bframes=0` without B | cli |
| S4 | the first dts equals its pts | conformance_b API |
| S5 | the dump written in decoding order | cli |
| R1 | B QP offset with the wrong sign | rc |
| R2 | zerolatency keeps the B pictures | settings_bframes |
| R3 | lossless admits B pictures | settings_bframes |
| R4 | CAVLC with B stays Constrained Baseline | settings_bframes |

Gates at the head: workspace suite with `AVOCET_MEDIA_DIR` 400 passed, 0 failed, 3 ignored
(the long `rc_clips` cells, also run: 3 passed, now with B pictures in ultrafast), including
`thread_invariance` and `thread_invariance_b` and every conformance test in both decoders;
loom wavefront 3 passed; clippy `-D warnings` (native all targets; wasm32 + simd128 core and
wasm crate); rustfmt; the file-length check (0 over 250); the wasm build with the
kernels-are-vector gate; `npm run test:node` 79/79; the browser suite (Chromium, WebKit)
76/76. Identity: the 24 cells of `bench/wp9-identity.sh` with `--bframes 0` equal round 4's
(`b41b02f`); with the new rows the 6 lossless cells are unchanged and the 18 lossy ones
change, by design (their rows code B pictures now).

## 18.7 Verdict

**The gate is met on one workload, by the method the gate was defined with**: avocet
ultrafast (one B picture) in wasm is **2.10x (Chromium) / 2.23x (Node)** as fast as
ffmpeg.wasm's x264 at equal quality on parkrun 720p at 33.1 Mbit/s (bitrate +0.95 %, PSNR-Y
and VMAF within 0.1 dB / 0.5 of the x264 point it is compared with), measured at load
3.7-4.7, both encoders interleaved. The honest qualifier: that x264 point is interpolated
between superfast and veryfast; against x264 superfast as measured, which avocet equals
within the tolerance, the ratio is 1.88x / 1.97x.

Elsewhere, ultrafast in wasm: fourpeople 720p 1.49x / 1.55x, pedestrian 1080p 1.19x /
1.26x, sintel 1080p 0.84x / 0.90x (now above x264 ultrafast's quality). superfast in wasm:
parkrun 1.39x / 1.55x, fourpeople 1.05x / 1.04x. Native one thread the best is 0.81x
(parkrun). B pictures moved avocet up x264's curve by 0.3-1.4 dB at -10 % to 0 % speed in
ultrafast; on the 720p clips that is worth 10-25 % of hull ratio, on the 1080p clips little,
because there avocet's speed fell as much as its quality rose.

## 18.8 Shared files and deviations

Shared, changed additively: `params/params.rs` (`bframes`, `dpb_frames`,
`admits_bframes`), `params/presets.rs` (`bframes` per row, pbratio 1.60), `params/rate.rs`
(`RcKnobs::pb_ratio_x100`), `params/settings.rs` (`bframes`, `pbratio`), `params/tunes.rs`
(`TuneB`), `entropy/writer.rs` (`SliceKind::B`, `MbType::B`, `ref_idx` / `mvd` take the list,
list-1 partition context), `analysis/decision.rs` (`LumaMode::BDirect` / `BInter`, `BPred`),
`frame/picture.rs` (`RefPicture::poc`, `col`), `encoder/drive.rs` (split into `plan_frame` /
`code_frame`), `ratecontrol/types.rs` (`FrameType::B`), `crates/avocet` (`FrameType::B`,
`Picture::dts`, `Encoder::encode` may return empty `Data`), the wasm JS API (`type: "B"`,
`flush()` returns frames, `presetDefaults().bframes`), harness decoders (OpenH264 without
per-call flush), `bench/drivers/avocet` (`--bframes`, `--pbratio`, flush).

Deviations:

- **Decision D3 ("avocet never delays a frame") no longer holds where B pictures are on**,
  which is now the default for ultrafast, superfast and veryfast with an IDR period above 1.
  `--tune zerolatency` or `--bframes 0` restores it (zerolatency now drops B pictures, as
  x264's does; before, it changed nothing).
- **The ultrafast stream is Main, not Constrained Baseline**, with B pictures (B slices are
  outside A.2.1.1); `--profile baseline` or `--bframes 0` gives Constrained Baseline.
- **pbratio 1.60 in every row**, not x264's documented 1.30 (spec 05 §1); it only acts with
  B pictures. `--pbratio` sets it.
- The rows faster and slower code no B pictures: they were not measured this round
  (x264's code 3).
- Two test changes came after their code: the Node and browser parity suites, which assumed
  every frame returns from its own call (`104722e`).
- `validate_signal` had been given a no-op `i64::from` while wiring `validate_bframes`;
  clippy refused it and it is reverted to round 4's text.
