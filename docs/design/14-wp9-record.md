# 14. WP9 record: speed, round 1 (per-thread efficiency of the realtime path)

WP9 round 1 (06-plan) makes one thread of the realtime path cheaper. Every change in this
round leaves the output byte for byte as it was: the decision logic is untouched, and the
identity check (14.2) gives the same MD5 for 12 streams after every commit. No preset row
changed (14.6 says why). wasm is not timed: `crates/avocet-wasm` (WP6, PR #7) is not on
`origin/main`, so this round is native only.

## 14.1 Running the measurements

All from the worktree root, `CARGO_BUILD_JOBS=4`, media in `~/avarok/avocet-media`.

| Script | Does |
|---|---|
| `bench/drivers/avocet` | Release driver over the `avocet` crate (own workspace, `codegen-units = 1`, fat LTO, `panic = "abort"`). Reads the whole clip into memory and times only the `encode` loop. Options `--subme`, `--merange`, `--partitions`, `--no-deblock`, `--aq-mode` and `--recon` go through `Settings`; the rate is a QP or `crfX` (round 2) |
| `bench/wp9.py` | One cell: waits for a 1-minute load of 6 or less, encodes once with `--recon` and checks the reconstruction against FFmpeg's decode with `cmp`, then times `--runs` encodes and takes the median. For x264 it bisects CRF to the target bitrate within 2 % and takes x264's own fps. One libvmaf pass gives PSNR-Y, VMAF and SSIM. Appends a line to `bench/results/wp9-<date>.jsonl` with the machine, the load before and after, the git sha and the driver |
| `bench/wp9_rd.py` | Quality at a target bitrate: encodes at several QPs and interpolates PSNR-Y, VMAF and SSIM in log bitrate. Used for every decision experiment (14.6) |
| `bench/wp9-identity.sh` | MD5 of 20-frame streams: pedestrian_area 1080p and fourpeople 720p, ultrafast, superfast and veryfast, QP 22 and 30 and CRF 23 (round 2) |
| `bench/wp9_suite.py` | Round 2's RD points: a CRF sweep per clip against x264 ultrafast at its bitrate, PSNR-Y/VMAF/SSIM interpolated at that bitrate, over pedestrian_area, fourpeople, sintel and parkrun (14.9) |
| `bench/profile_summary.py` | Self and inclusive time per symbol from a `samply` profile; `--inline <binary>` resolves each sample through `atos -i` to the innermost avocet frame |
| `bench/controls/wp9-controls.py` | The negative controls of 14.4 |

`WP9_DRIVER` points `wp9.py` at another driver build (the baseline), `WP9_WAIT_S` sets how long
the load gate waits.

Profiles: `samply record --save-only --unstable-presymbolicate` of the driver, 60 frames of
pedestrian_area 1080p, ultrafast, QP 28.

## 14.2 Results

Machine: Apple M3 Max (aarch64, NEON), one thread. 120 frames, QP 28 for avocet. x264 is
`/opt/homebrew/bin/x264 --threads 1` at the CRF that matches avocet's ultrafast bitrate for
that clip. Every avocet cell's reconstruction equals FFmpeg's decode.

| Clip | Row | Baseline fps | Round 1 fps | Speed-up | kbit/s | PSNR-Y | VMAF | x264 1 thread, same row (fps, kbit/s, PSNR-Y, VMAF) |
|---|---|---|---|---|---|---|---|---|
| pedestrian_area 1080p | ultrafast | 21.5 | 34.2 | 1.59x | 4933 | 39.19 | 90.37 | 83.0, 4983, 37.51, 89.85 |
| | superfast | 20.3 | 32.1 | 1.58x | 4244 | 39.19 | 90.37 | |
| | veryfast | 11.3 | 14.9 | 1.32x | 4169 | 39.20 | 90.39 | 32.5, 4897, 40.49, 94.71 |
| fourpeople 720p | ultrafast | 84.2 | 136.6 | 1.62x | 1748 | 39.24 | 90.64 | 347.1, 1744, 37.35, 88.85 |
| | superfast | 82.2 | 129.4 | 1.57x | 1567 | 39.24 | 90.64 | |
| | veryfast | 53.3 | 72.3 | 1.36x | 1476 | 39.34 | 90.70 | 149.1, 1731, 40.62, 93.32 |

Bitrate, PSNR-Y and VMAF are the same before and after (the streams are identical). At x264's
bitrate (interpolated, 14.6) avocet ultrafast gives 39.22 / 90.53 at 4983 kbit/s (1080p) and
39.24 / 90.64 at 1748 kbit/s (720p), above x264 ultrafast on both clips.

The brief's ffmpeg.wasm x264 figures (1080p ultrafast 34.7 fps, superfast 16.1, veryfast 9.1)
are not re-measured here.

Baseline is `a2cc5d2` (origin/main). Each avocet fps is the median of 3 (baseline) or 5
(round 1) timed runs; the git sha of each line is in the JSONL.

## 14.3 Profile, before and after

Self time, ultrafast, pedestrian_area 1080p, 60 frames.

| Before (`a2cc5d2`, 20.0 fps) | % | After (round 1) | % |
|---|---|---|---|
| satd | 15.4 + 4.1 (strip closure) | satd | 19.7 |
| pred4x4::predict | 13.7 | analyse_mb_with | 9.7 |
| deblock filter_edge | 9.6 | encode_frame (motion search inlined) | 6.8 |
| chroma encode_pred | 7.3 | SyntaxCtx::gather | 5.0 |
| inter_code::code | 6.8 | sad::<16> | 5.0 |
| predict_luma | 4.7 | deblock filter_edge | 4.5 |
| memmove | 4.4 | predict_luma | 4.1 |
| analyse_mb | 3.8 | half_planes | 3.7 |
| sad::<16> | 3.4 | deblock_picture | 3.0 |
| take4 | 3.3 | memmove | 3.0 |
| chroma predict_chroma | 2.8 | inter_code::block_levels | 3.0 |
| half_planes | 2.6 | quant4x4_dz | 2.9 |
| SyntaxCtx::gather | 2.2 | predict_chroma | 2.6 |

After: 34.1 fps under the profiler. SATD's share went up because everything around it got
cheaper: its absolute time per frame fell by about a third.

What changed, in order of the cost it removed:

1. Intra_4x4 prediction (13.7 % self): every mode used to be computed by its equations from
   the neighbours, nine times per block. `pred4x4::Line` builds the 15-sample edge line and its
   two- and three-tap averages once per block, and each mode is a fixed table of 16 indices
   into it (`TAPS`, derived by a `const fn` from the equations of 8.3.1.2).
2. SATD (19.5 %): the horizontal butterflies are fixed lane permutations of whole rows
   (`k ^ bit`), so a 16-wide block is two NEON passes instead of sixteen scalar 4-point
   transforms. 16x16 went from 105 ns to 58 ns in isolation; 8x8 and 4x4 are unchanged.
3. Deblocking (9.6 %): `filter_lanes` filters the sixteen (luma) or eight (chroma) sample sets
   of an edge together, branch-free; the boundary strengths read what they need from each
   macroblock once (`EdgeMb`) instead of per edge segment.
4. Quantisation and residuals: the multipliers are one table per QP%6 and the 4x4 quantiser
   runs in widening lanes; residuals are read from the source in place.
5. Inter prediction: luma and chroma rows are fixed-size arrays averaged in place (the memmove
   per row was 6 % of luma prediction); the half-sample planes run in i16 lanes.
6. The early P_Skip check only asks whether any level survives (`codes_nothing`), and stops at
   the first block the decimation always keeps; it no longer builds the reconstruction.
7. The intra check in P passes its Intra_16x16 choice to `analyse_mb_with` instead of making it
   twice. Decision records keep their storage across pictures.

## 14.4 Tests and negative controls

New tests, each committed before the code it checks:

- `tests/intra.rs`: the proptest also checks `Line::new(&e).predict(mode)` against the
  equations for every mode and edge availability.
- `tests/deblock.rs`: `filter_lanes_vs_equations` (16 random lanes, bS per lane, luma and
  chroma) against 8.7.2.3-8.7.2.4.
- `tests/quant.rs`: `quantiser_is_exact_over_the_whole_coefficient_range` (every |W| up to
  255 x 6 x 6, every position, QP and dead zone). An earlier boundary-only version did not see
  control Q1 and was replaced.
- The SATD and interpolation kernels were already checked against scalar references
  (`tests/satd.rs`, `tests/interp.rs`).

`bench/controls/wp9-controls.py` applies each mutation, runs the test, writes the file back
from `git show HEAD:` and checks `git diff --exit-code`. All ten fail their test and restore
clean:

| Id | Mutation | Test |
|---|---|---|
| P1 | Vertical_Left even rows read one sample further right | intra |
| P2 | the line's last top sample is T6 instead of T7 | intra |
| S1 | the second horizontal butterfly uses bit 1 again | satd |
| S2 | the vertical stage takes min instead of max | satd |
| Q1 | quantiser rounding offset f + 1 | quant |
| D1 | p1' rounds with +1 instead of +2 | deblock |
| D2 | tC drops aq | deblock |
| D3 | bS reads coded blocks transposed | deblock |
| I1 | luma quarter-sample average loses its +1 | interp |
| C1 | chroma MC rounds with +31 | interp |

The workspace tests, fmt, clippy `-D warnings` and the file-length check pass. The harness
conformance tests (`conformance`, `conformance_p`, `conformance_cabac`, `conformance_p_long`)
pass with `AVOCET_MEDIA_DIR` set, so every stream they encode decodes to avocet's
reconstruction in both FFmpeg and OpenH264.

## 14.5 Rejected

- A u32-only quantiser: wrong for coefficients over 2^15 (`quantiser_respects_max_level`). A u32
  fast path with a range check measured slower than u64 widening and was reverted.
- A closure inside the SATD strip, and several other SATD formulations: LLVM scalarised them.

## 14.6 Decision experiments (not applied)

Quality at equal bitrate, interpolated over QPs (`wp9_rd.py`, 120 frames):

| Clip, row, at | Variant | PSNR-Y | VMAF |
|---|---|---|---|
| 1080p ultrafast, 4983 kbit/s | as is | 39.22 | 90.53 |
| | subme 1 | 38.99 | 91.16 |
| | subme 0 | 38.60 | 89.40 |
| | no I4x4 | 39.10 | 89.70 |
| | no deblock | 38.70 | 91.27 |
| 720p ultrafast, 1748 kbit/s | as is | 39.24 | 90.64 |
| | subme 1 | 38.63 | 90.04 |
| 1080p superfast, 4897 kbit/s | as is | 39.64 | 92.54 |
| | subme 1 | 39.47 | 93.15 |
| | subme 1, no deblock | 38.69 | 93.60 |
| 1080p veryfast, 4897 kbit/s | as is (14 fps) | 39.70 | 92.73 |
| | subme 1 (19.7 fps) | 39.54 | 93.46 |
| x264 1080p ultrafast, 4983 | | 37.51 | 89.85 |
| x264 1080p veryfast, 4897 | | 40.49 | 94.71 |
| x264 720p veryfast, 1731 | | 40.62 | 93.32 |

Half-sample-only refinement buys speed and VMAF at 1080p but loses 0.6 dB and 0.6 VMAF at 720p,
so it is not a free change. Dropping I4x4 takes ultrafast's VMAF below x264's. No row changed.
None of the variants brings superfast or veryfast to x264 veryfast's quality: that gap is
tools (B-frames, adaptive quantisation, psy-RD, adaptive dead zone), not speed.

## 14.7 Where H1 and H2 land, and round 2

**H1** (ultrafast, 1080p, one thread, 90 fps at x264 ultrafast's quality per bit): quality
holds (39.22 / 90.53 against 37.51 / 89.85 at 4983 kbit/s), speed does not: 34.2 fps is 38 % of
the target and 0.41x native x264 ultrafast (83 fps; 0.39x at 720p). With WP6's measured wasm
overhead (about 1.25x) avocet's wasm ultrafast would be near 27 fps, about 0.8x the
ffmpeg.wasm x264 figure of 34.7. No further byte-identical work in sight closes 2.6x on one
thread.

**H2** (superfast/veryfast rows: x264 veryfast's quality per bit at 2x x264-wasm veryfast
speed): speed holds for superfast (32.1 fps native, about 26 wasm, against the 25 / 20 targets)
and not for veryfast (14.9). Quality does not hold on either: at 4897 kbit/s superfast gives
39.64 / 92.54 and veryfast 39.70 / 92.73 against x264 veryfast's 40.49 / 94.71 (720p: 39.34 /
90.70 at 1476 against 40.62 / 93.32 at 1731, not yet matched in bitrate). That gap is coding
tools, not speed.

**Round 2** should, in order of measured cost:

1. Spend less on decisions, not kernels (decision changes, each re-verified in both decoders
   with its quality effect): screen the intra check in P (analyse_mb_with, 9.7 %, plus most of
   the 4x4 SATD) by the inter cost; end sub-sample refinement early when a round does not
   improve; cheaper half-sample SATD (SATD is 19.7 %).
2. Incremental entropy contexts: `SyntaxCtx::gather` (5 %) recomputes the neighbourhood per
   macroblock; carry it along the row.
3. The motion search loop (encode_frame self 6.8 %, sad 5 %): multi-candidate SAD in one pass,
   x4 SAD over the diamond.
4. Threads (slices or rows): one thread will not reach 90 fps; 90 fps on 2-3 threads is
   within reach at 34 fps per thread.
5. For H2, quality tools: adaptive quantisation, an adaptive dead zone, B-frames, psy-RD.
6. Time wasm simd128 once WP6 merges.

## 14.8 Seams and shared files

- `frame::Plane::data_mut` (additive) for the lane-wise deblocking gather.
- `deblock::strength::EdgeMb` is the per-macroblock view bS needs; the slice-parallel
  deblocking of a later WP can keep one row of them per slice.
- `inter_code::codes_nothing` and `chroma::codes_nothing` are where a later skip decision
  (rate control, psy) can ask "does anything survive" without coding.
- `pred4x4::Line` predicts all nine modes from one line, the shape a later SIMD or wasm simd128
  kernel needs.
- The KERNELS list of `avocet-wasm` (WP6) names `analysis::cost::satd`,
  `transform::dct4::inverse4x4`, `analysis::luma4::encode` and `transform::scale::luma_dc`;
  all still exist, but its gate should be re-run when WP6 merges.

## 14.9 Round 2: setting

Round 2 starts from round 1 rebased onto origin/main `a154fed` (WP6 wasm, the wasm P-frame
fix, WP8 High/8x8/lossless, WP4 rate control with AQ on in every row). The rebase kept every
stream: the identity cells (`bench/wp9-identity.sh`, now QP 22, 30 and CRF 23, 18 cells) match
origin/main's MD5s before any round-2 change.

Equal quality (design 03): bitrate within ±2 %, VMAF no more than 0.5 and PSNR-Y no more than
0.1 dB below the x264 cell. The x264 cell is `x264 --preset ultrafast --threads 1` at the CRF
that gives the clip's design-03 bitrate (aq 0, no deblocking, subme 0, dia, CAVLC, as spec 03
lists). `bench/wp9_suite.py` sweeps avocet's CRF around it (widening until the target is
bracketed) and interpolates PSNR-Y, VMAF and SSIM at the target bitrate in log rate; 120
frames. Its fps column is the median of three ungated runs at QP 28 under the same load as the
row's other variants: read it within a table, not across tables.

| Clip | Target kbit/s | x264 ultrafast PSNR-Y | VMAF |
|---|---|---|---|
| pedestrian_area 1080p25 | 4983 | 37.51 | 89.85 |
| fourpeople 720p60 | 1744 | 37.35 | 88.85 |
| sintel_trailer 1080p24 | 4213 | 41.84 | 90.29 |
| parkrun 720p50 | 33103 | 30.01 | 98.57 |

A note on sintel: at fixed QP avocet looked below x264 there, because x264's CRF moves bits
from the fades into the rest. Against x264 at constant QP (`--qp`, interpolated the same way,
the `cqp` entries of `bench/results/wp9-x264-refs.json`) avocet was 0.57 dB above. With WP4's
CRF on both sides the comparison is like for like, and that is what the tables use.

## 14.10 Round 2: RD points of the ultrafast row

Deltas against x264 ultrafast at its bitrate (PSNR-Y dB, VMAF). Every row of the table is a
variant of the ultrafast row; `bench/results/wp9-rd-2026-12-23.jsonl` holds the sweeps (its
`driver` names the build: `drv-r2a`/`drv-r2b` round 2 before the row change with the options in
`opts`, `drv-cross` and `drv-noi4p` the same with the ring set to the cross or I4x4 off in P,
`drv-r2d` the final row; `rc: qp` lines are pre-WP4 screens).

| Variant | pedestrian_area | fourpeople | sintel | parkrun | All four at or above |
|---|---|---|---|---|---|
| WP4 row (AQ on, deblock, square ring) | 26.8 fps, +1.34, **−2.43** | 112 fps, +1.75, +1.56 | 29.6 fps, +0.65, **−2.90** | 45.7 fps, +2.80, +1.37 | no |
| AQ off | 27.1, +1.70, +0.71 | 111, +2.24, +2.55 | 29.9, +0.54, −0.46 | 46.8, +3.15, +1.38 | yes |
| AQ off, no deblock | 33.7, +1.18, +1.32 | 146, +1.78, +2.56 | 37.2, +0.14, +0.71 | 57.7, +3.06, +1.38 | yes |
| **AQ off, no deblock, cross ring (new row)** | 37.1, +1.09, +1.35 | 154, +1.63, +2.44 | 41.0, +0.004, +0.50 | 67.3, +2.84, +1.37 | **yes** |
| AQ off, no deblock, no I4x4 in P | 37.7, +1.00, +0.56 | 146, +1.75, +2.52 | 40.5, **−0.10**, −0.21 | 58.0, +3.06, +1.38 | at the PSNR limit |
| AQ off, no deblock, subme 1 | 36.9, +0.69, +1.94 | 153, +0.89, +2.08 | 41.0, **−0.40**, +0.39 | 64.2, +1.86, +1.34 | no |
| AQ off, no deblock, subme 1, cross | 39.5, +0.68, +1.74 | 161, +0.83, +1.90 | 44.6, **−0.48**, +0.07 | 70.3, +1.62, +1.27 | no |
| AQ off, no deblock, subme 0 | 41.9, +0.24, +0.01 | 169, +0.15, +0.50 | 46.2, **−0.88**, **−0.99** | 76.1, +0.12, −0.00 | no |

Two-clip screens (the sintel/parkrun halves of these runs were cut short; text output only):
AQ off with subme 1: +1.47/+1.33 and +1.73/+2.19; AQ off, no I4x4 in P: +1.60/−0.05 and
+2.22/+2.52; AQ off, cross ring: +1.67/+0.66 and +2.14/+2.44.

**AQ.** WP4 turned AQ on in every row. On the ultrafast row it costs 2.4–2.9 VMAF at x264's
bitrate on pedestrian_area and sintel, helps fourpeople's VMAF by 1 point less than AQ off
does, and is neutral on parkrun; it also costs about 1 % of the time (the energy pass). x264
ultrafast has it off. Decision: AQ off on ultrafast (`RC_ULTRAFAST`), on in every other row.

**Deblocking.** Off on ultrafast: +24 to +32 % fps; PSNR-Y falls 0.4–0.5 dB, VMAF rises on
every clip, and every clip stays above x264 (which does not deblock in ultrafast either:
COMPAT Q33 now reads "same"). A psy tune's offsets no longer turn the filter on for a row
without it, as in x264; `--tune fastdecode` and an explicit `--deblock` behave as before.

**Sub-sample ring.** `Motion::subpel_ring` (new, set per row): Cross tries the four axis
neighbours at each half- and quarter-sample step, Square all eight (as before). Cross on
ultrafast: +9.5 % (pedestrian_area) and +6.3 % (fourpeople) in an interleaved A/B; sintel
stays at x264's PSNR-Y (+0.004 dB) and 0.5 above its VMAF.

**Rejected:** subme 1 and subme 0 (sintel PSNR-Y −0.40 / −0.88), no I4x4 in P (sintel at
−0.10, no margin, and VMAF −0.21; with the cross ring it would fall below), SAD instead of
SATD for the sub-sample decision (pedestrian_area VMAF −0.95, measured before WP4).

The new row is the fastest variant that stays at or above x264 ultrafast on all four clips. Its
streams are the measured variants' streams byte for byte (the suite's driver with
`--aq-mode 0 --no-deblock` and the cross ring against the new preset: `cmp` equal), and the suite
run on the final build (`r2-final` in the JSONL) gives the same four points.

## 14.11 Round 2: byte-identical changes

| Change | Where | Effect (same streams) |
|---|---|---|
| SATD with the vertical stage first, wasm32 only | `kernels/satd.rs` | wasm 16x16 SATD 427 → 131 ns; wasm 1080p ultrafast +50 % at the time |
| 8-wide SATD as one 16-wide strip of eight rows, wasm32 | `kernels/satd.rs` | wasm 1080p ultrafast 16.8 → 18.5 fps (+10 %) |
| `cbp_luma` by 8x8 quadrant fold | `analysis/decision.rs` | native +1.7 %, wasm neutral |
| Lowres downsample by pairs, block by row copies | `ratecontrol/lowres.rs` | native CRF 1080p ultrafast +20 % (lookahead was 2.5 % + the downsample) |
| Lowres histogram in four partial counters, AQ energy in u32 per row | `ratecontrol/lowres.rs`, `analysis/aq.rs` | within noise |

The SATD order is a target split: the order NEON likes (horizontal butterflies as lane
permutes) scalarises under simd128, the vertical-first order vectorises there and is about half
as fast on NEON. `satd_vertical_first` is public and tested against the definition on every
target, so the wasm path is covered by the native test run. A lane-accumulating SAD was tried and
reverted (wasm slower, native +1 %).

## 14.12 Round 2: speed, before and after

Interleaved runs (`main`, round 1, round 2 in turn, best of three each), 120 frames, QP 28, one
thread, Apple M3 Max. Native is the release bench driver; wasm is the simd128 build through
`crates/avocet-wasm/bench/h1.mjs` (keyint 250, the same stream as native byte for byte) in
Node 22 and headless Chromium 147. The 1-minute load was 5–12 during these runs (other processes'
work on the machine), so the absolute figures are low by a few percent and the ratios are the
result; `bench/wp9.py`'s gated cells could not get a load of 6 or less for long enough.

`main` is origin/main `a154fed`; round 1 is round 1 rebased onto it; round 2 is the final
commit. fps as main / round 1 / **round 2** (round 2 over main):

| Clip | Row | Native | wasm, Node 22 | wasm, Chromium |
|---|---|---|---|---|
| pedestrian_area 1080p | ultrafast | 21.4 / 31.3 / **41.3** (1.93x) | 14.7 / 20.9 / **25.6** (1.74x) | 16.4 / 23.4 / **29.0** (1.77x) |
| | superfast | 19.0 / 26.4 / **28.6** (1.50x) | 13.0 / 17.3 / **18.3** (1.40x) | 14.7 / 19.1 / **20.3** (1.39x) |
| | veryfast | 11.0 / 13.3 / **14.0** (1.28x) | 6.6 / 8.7 / **9.0** (1.36x) | 7.6 / 9.8 / **10.1** (1.32x) |
| fourpeople 720p | ultrafast | 79.8 / 117.2 / **159.1** (1.99x) | 54.6 / 72.0 / **91.0** (1.67x) | 61.4 / 79.2 / **99.1** (1.61x) |
| | superfast | 76.7 / 108.2 / **126.0** (1.64x) | 51.8 / 69.6 / **74.0** (1.43x) | 58.0 / 74.6 / **80.5** (1.39x) |
| | veryfast | 51.6 / 66.9 / **72.8** (1.41x) | 32.0 / 42.1 / **44.9** (1.41x) | 37.2 / 47.3 / **50.4** (1.36x) |

superfast and veryfast streams are identical in all three columns. ultrafast's round-2 stream is
the new row's: at QP 28 it is 5.4 % (1080p) and 8.0 % (720p) larger, which is why the RD points of
14.10, at equal bitrate, are the quality comparison. Of round 2's ultrafast gain over round 1
(1.32x native, 1.24x Chromium at 1080p), the row change is most: deblocking off about 1.24x, the
cross ring 1.06–1.10x, AQ off 1.01x; the rest is the lookahead and the kernels. On wasm the SATD
order and the paired 8-wide strip also lift superfast and veryfast (1.06x), which change no
decision.

The wasm overhead (native over Chromium) is now 1.42x at 1080p ultrafast and 1.61x at 720p;
WP6's figure was about 1.25x before the native kernels pulled ahead.

## 14.13 Round 2: tests and controls

New tests: `tests/sad.rs` (SAD against the definition), `satd_vertical_first` in
`tests/satd.rs`, `tests/refine.rs` (the ring), and the preset tests for ultrafast's AQ,
deblocking and ring; WP4's tests that took AQ or deblocking from the ultrafast row now set them
explicitly (core `rc.rs`, `settings*.rs`, harness `rc_structure.rs`, `inputs.rs`, CLI
`rate.rs`, x264-api `setup.rs`, wasm `api.test.mjs`).

`bench/controls/wp9-controls.py` now has 19 controls; all fail their test and restore clean:
S3/S4 (vertical-first SATD, paired 8-wide strip), A1 (SAD), R1/R2/R4 (ultrafast's AQ,
deblocking, ring), R3 (a tune does not turn deblocking on), F1/F2 (the cross's offsets, the
ring dispatch), plus round 1's ten.

Both decoders: the full workspace suite with `AVOCET_MEDIA_DIR` (harness conformance in FFmpeg
and OpenH264, every stream equal to the reconstruction) passes at the final commit: 364 tests,
0 failed. clippy `-D warnings`, rustfmt and the file-length check pass; the wasm build's
vector gate passes and `npm run test:node` passes 79/79. The wasm stream equals the native
stream for ultrafast and superfast.

Identity: every superfast and veryfast cell of `bench/wp9-identity.sh` keeps origin/main's
MD5 through round 2; the ultrafast cells change with the row (three decision commits, each
checked to give the measured variant's stream) and are re-baselined at the final commit.

Shared files touched in round 2 (all additive or the row change): `params/presets.rs` and
`params/params.rs` (the row, `SubpelRing`), `params/resolve.rs` (a tune does not turn
deblocking on), `inter/refine.rs` and `analysis/motion.rs` (the ring), WP4's
`ratecontrol/lowres.rs` and `analysis/aq.rs` (same results, faster), `encoder/frame.rs` and
`encoder/core.rs` (the decisions buffer is reused across frames), `docs/COMPAT.md` (Q33),
`crates/avocet-wasm/bench/h1.mjs` (`--preset`, `--keyint`, `--out`) and
`crates/avocet-wasm/test/node/api.test.mjs`. `encoder/drive.rs` and `pool` are untouched.

## 14.14 Where round 2 leaves H1, and round 3

**H1, native.** At 1080p one thread, ultrafast is 41 fps (about 43 at low load), 1.93x
origin/main, at a quality per bit above x264 ultrafast on all four clips (14.10). x264
ultrafast, one thread, is 83 fps: avocet is at 0.50x (0.46x at 720p against 347 fps).

**H1, wasm.** Single-thread wasm simd128 1080p ultrafast: **29.0 fps in Chromium**, 25.6 in
Node, against the 70 fps target (41 %) and against the brief's ffmpeg.wasm x264 ultrafast 34.7
fps (0.84x). 720p: 99 fps in Chromium.

**Round 3 estimate (single thread).** What is left, from a `node --cpu-prof` profile of the
final wasm build (ultrafast row, 1080p, QP 28, self time): SATD 16x16 11.3 %, I4x4 in P
(`luma4::encode`) 8.9 %, SAD 16 7.3 %, `SyntaxCtx::gather` 4.1 %, `block_levels` 4.0 %,
`lowres::frame_cost` 3.9 %, `half_planes` 3.5 %, `cbp_luma` 2.8 %, chroma levels and
prediction 5.1 %, the 8-wide SATD 2.4 %, `memcmp` 2.3 %, `predict_luma` 2.3 %.

1. Hand-written simd128 kernels through `core::arch::wasm32` (safe functions, so
   `forbid(unsafe_code)` holds) for SATD, SAD, the six-tap planes and quantisation: LLVM's
   autovectoriser leaves most of the 1.4–1.6x wasm overhead on the table. Expect 1.25–1.4x on
   wasm, nothing native.
2. Decisions: screen the intra check in P by the inter cost (I4x4 only where the inter SATD
   is high), stop the sub-sample step when the half-sample round does not move, x4 SAD over the
   diamond: 1.10–1.20x on both, each against the RD gate (sintel is at +0.00 dB already, so any
   further loss there must be bought back elsewhere).
3. Entropy contexts carried along the row instead of `gather` per macroblock: 1.04x.
4. Found in this round, not done because `encoder/drive.rs` is WP7's: under CQP with
   scenecut 0 (ultrafast's row) nothing reads the half-resolution costs (the controller
   returns the fixed QP, and its bit predictors only serve a VBV), yet every frame builds them
   (`LowRes::new` plus `frame_cost`, about 5 % on wasm, 3–4 % native). Skipping
   them there is byte-identical. Under CRF, ABR and VBV they feed the rate control and stay.

Together: native 1080p ultrafast about 48–55 fps, wasm Chromium about 40–48 fps single-thread.
70 fps wasm 1080p does not come from one thread; it needs WP7's threads (two workers at round-3
speed would reach it) or a row whose quality margin pays for subme 1 (which loses sintel by
0.4 dB today).
