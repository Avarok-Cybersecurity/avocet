# 23a. The macroblock pipeline: cycle budget, re-profiling, memory

Part of [chapter 23](23-mb-pipeline.md). Steps are numbered as in [23b.3](23b-mb-steps.md).

**Tags.** *m* measured on avocet (M3 Max, one thread, `f058329`, user-mode cycles per
macroblock from `/usr/bin/time -l` scaled by user / (user + system), minimum of three runs,
stage shares from samply at 2000 Hz charged to the innermost stage with inlining resolved;
taken at load 19-64, so cycles may be a few percent high; instruction counts are exact). *e*
estimated. *r* read: from the notes on x264's structure, whose kernel timings were taken on the
same machine by their readers, in isolation, with x264 run as a separate program; x264's
per-stage figures are built from those and are estimates. *x264 total*: x264 0.165.3222 run as
a binary on the four clips, cycles per macroblock (*m*). x86 figures anywhere are *r*, never
measured.

## 23a.1 Per-stage budget, cycles per macroblock

Cells are "now *m* / target *e* / x264 *e,r*". 720p is fourpeople (low motion, mostly skipped)
to parkrun (high motion, 33 Mbit/s); 1080p is sintel to pedestrian. Ranges run from the cheaper
clip to the dearer. Owner: **P** this chapter's pipeline, **D** the decision chapters (their
targets are the bit-identical machine floor; they are listed so the total adds up).

**720p**

| stage | owner | ultrafast | superfast |
|---|---|---|---|
| plumbing: loop, neighbours, copies, API | P | 879-1322 / 300-450 / 300-450 | 1266-1906 / 300-450 / 300-450 |
| entropy | P | 319-1525 / 120-600 / 100-500 | 487-5485 / 250-2900 / 300-4800 |
| deblocking | P | 0 / 0 / 0 | 1600-3393 / 150-600 / 100-550 |
| inter residual and reconstruction | P | 546-2251 / 330-1350 / 370-570 | 570-2459 / 340-1475 / 370-570 |
| skip test, final prediction, P driver | P | 542-710 / 270-355 / 0-300 | 539-624 / 270-310 / 0-300 |
| intra analysis and coding | P | 236-449 / 100-190 / 60-100 | 352-490 / 150-205 / 100-600 |
| reference build (half-sample planes) | P | 239-258 / 100-200 / 0 | 245-277 / 100-250 / 230 |
| sub-pel refinement | D | 212-1636 / 120-900 / 0 | 426-3119 / 235-1715 / 150-250 |
| integer search, vector set-up | D | 187-733 / 120-480 / 250-450 | 164-947 / 105-615 / 250-450 |
| B analysis | D | 404-707 / 240-420 / no B | 429-755 / 260-455 / not estimated |
| lookahead and weights | D | 522-597 / 235-270 / 350-650 | 598-689 / 270-310 / 350-650 |
| **total** | | **4255-10019 / 1935-5215** | **6854-19969 / 2430-9285** |
| x264 same preset, total *m* | | 2090-4531 | 2964-9933 |
| x264 at avocet's quality *m* | | 2866-10915 | 2935-15456 |

**1080p**

| stage | owner | ultrafast | superfast |
|---|---|---|---|
| plumbing | P | 1059-1364 / 300-450 / 300-450 | 1621-1704 / 300-450 / 300-450 |
| entropy | P | 480-558 / 190-220 / 100-300 | 945-1118 / 450-550 / 600-1000 |
| deblocking | P | 0 / 0 / 0 | 2021-2158 / 200-600 / 100-550 |
| inter residual and reconstruction | P | 719-731 / 430-440 / 370-570 | 822-867 / 495-520 / 370-570 |
| skip test, final prediction, P driver | P | 545-657 / 270-330 / 0-300 | 625-628 / 310-315 / 0-300 |
| intra analysis and coding | P | 901-1525 / 380-640 / 60-100 | 1618-2807 / 680-1180 / 300-900 |
| reference build | P | 220-253 / 100-200 / 0 | 235-238 / 100-200 / 230 |
| sub-pel refinement | D | 650-815 / 360-450 / 0 | 1185-1488 / 650-820 / 150-250 |
| integer search, vector set-up | D | 560-861 / 360-560 / 250-450 | 687-871 / 445-565 / 250-450 |
| B analysis | D | 459-493 / 275-295 / no B | 531-567 / 320-340 / not estimated |
| lookahead and weights | D | 698-727 / 315-330 / 350-650 | 711-742 / 320-335 / 350-650 |
| **total** | | **6466-7809 / 2980-3915** | **11032-13155 / 4270-5875** |
| x264 same preset, total *m* | | 2899-2983 | 5519-6173 |
| x264 at avocet's quality *m* | | 4514-4721 | 3694-5148 |

**Veryfast** was not profiled per stage. Its whole-encode cost is 1.5-1.7 times superfast's in
instructions (*m*), so 10,300-34,000 cycles at 720p and 16,500-22,400 at 1080p (*e*). The
pipeline stages (P rows) use the same tools as superfast (CABAC, deblocking, Intra_8x8), so their
veryfast targets are superfast's; what veryfast adds (hexagon, partitions, two refinement steps)
is in D rows and belongs to the re-cut of the rows, outside this chapter (23b.6). x264 veryfast,
whole encode *m*: 5469-16569 at 720p, 9840-11565 at 1080p; per stage *e,r*: intra 200-900 (SATD),
sub-pel 300-500 (about five SATDs), integer search with partitions 400-900, the rest as superfast.

How the targets were set: P rows from the steps' mechanisms (plumbing to decision 7's 300-450;
entropy at 0.39 of today for CAVLC and at 10-12 cycles per bin plus binarisation for CABAC, about
240 bins per macroblock on parkrun superfast *m*, 20-50 elsewhere *e*; deblocking at x264's level;
residual and skip path at 0.60 and 0.50; intra at 0.42; half-sample bands on demand). D rows at
the machine floor factors of the single-thread measurements (sub-pel 0.55, search 0.65, B 0.60,
lookahead 0.45). Only deblocking, sub-pel and CABAC rest on prototypes (luma deblocking of eight
edges 1360 to 349 cycles, bS 352 to 21.5, CABAC 24.1 to 17.6 cycles per iteration, refinement
1343 to 854; all *m*, outputs equal); the rest are judgments from the profile. The totals before
profile-guided optimisation; PGO measured 4-13 % fewer cycles with identical streams (*m*).
Batch 2's deblocking kernels and skipped deblocking of unread pictures (record 24) landed after
these figures and are re-profiled by step 1.

## 23a.2 How each step is re-profiled

| what | tool | metric | pass | fail |
|---|---|---|---|---|
| stage cost | `bench/profile_summary.py` over samply (2000 Hz, inlining resolved) on the eight cells (four clips, ultrafast and superfast, 120 frames, matched CRF) | cycles per macroblock per stage | the step's stage within its target range in 23a.1, or at least half of the predicted saving where the target needs later steps | the stage moves less than a quarter of the prediction: revert or re-plan |
| whole encode | `/usr/bin/time -l` (macOS) and `perf stat` (Linux runners) on the bench driver | instructions per macroblock, per cell | down in the cells the step targets; no cell up by more than 1 % | any cell up by more than 1 % without a recorded reason |
| speed | the bench workflow (chapter 22) on hosted runners, once per batch | fps and busy cores (CPU over wall) for avocet and x264 at 1, 2, 4, 8 and 16 threads | the batch's expected range (23b.3) | below the previous batch at any thread count |
| threads | row trace (step 2), the trace-driven model of the frame driver | thread-CPU per row and stage; extra CPU over one thread | extra CPU falls towards x264's 13-20 % | extra CPU rises |
| memory | GNU `time -v` and a heap profiler on ubuntu-24.04, CLI, FourPeople 720p and a 1080p clip | peak resident set; peak heap by allocation site | the gates of 23a.4 | any gate exceeded |
| bytes | the identity and invariance suites (23b.3) | stream and reconstruction bytes | identical | any byte differs |

Instruction counts are the per-step gate because they do not move with load; cycles are
reported beside them and checked against the instruction count (a step that saves instructions
but not cycles has moved the bottleneck, and the record says where). Timing claims come only
from the hosted bench.

## 23a.3 Expected effect by step group

| group (23b.3) | measured basis | expected |
|---|---|---|
| neighbour window, decide in place, inline entropy (4-7) | plumbing 880-1900 *m*; entropy fixed part 170-300 *m* | 500-1300 cycles per macroblock on every cell, 8-20 % |
| whole-macroblock residual kernel (5) | residual 546-2459, skip path 539-710 *m* | 400-1200 |
| entropy writers (6, 7) | 22 cycles per bin, 558 cycles to write 24 bits at pedestrian ultrafast *m* | CAVLC 100-450 at ultrafast; CABAC 100-2600 at superfast |
| bS at coding time (9) | bS 352 *m*, filter one row behind | on top of record 24: the bS walk and record reads |
| intra kernel (10) | 249 cycles per 4x4 search, 184 of them prediction *m* | 500-1600 on the 1080p clips |
| bands on demand (11) | 220-277 *m* | 70-200 on low-motion clips |
| driver and pool (12-16) | copies 6 % of CPU, allocation on the caller *m* | 1.1-1.25 once cores are full; 1.3-1.5 at 4-16 threads with B by rows (simulated) |

## 23a.4 Memory budget

Measured on the CLI (ubuntu-24.04, FourPeople 720p, ultrafast): 42 MB peak resident at one
thread, flat in clip length (36.9 MB at 60 frames, 41.8 at 300, 42.0 at 600), 38.35 MB peak
heap; 147 MB at 4 threads, 466 MB at 16. The 374 MB at one thread reported earlier was the old
bench driver's copy of the whole clip, not the encoder. Peak heap at one thread, by site (*m*):

| site | MB | fix (step) |
|---|---:|---|
| half-sample planes of four references | 12.64 | on demand (11); three references after pruning per task (1) |
| full planes of those references | 6.32 | three references (1) |
| about six unpadded pictures alive, a new source per frame | 8.29 | source pool (3) |
| per-macroblock records, 1.68 KB x 3600 | 6.06 | context rows (4-7): 0.09 MB of co-located motion |
| half-sample scratch, allocated per computation | 2.11 | kept scratch, reference built in its padded planes (3) |
| y4m read buffer | 2.10 | CLI, unchanged |

A fourth reference appears after the first IDR because the reorder step prunes once per batch,
not per task (`reorder.rs`). Pruning per task saves 4.7 MB, the 96-byte or smaller records 5.7
MB, the pools 1-3 MB: about 24-28 MB of heap at one thread (*e*), most of the rest being the
half-sample planes that ultrafast's sub-sample refinement uses, which bands on demand reduce
on low-motion content.

Per picture in flight after batch 3, 720p / 1080p (*e*, from the layouts of 23.2):

| buffer | reference P | unreferenced B |
|---|---|---|
| working picture, padded | 1.6 / 3.4 MB | two rows: 0.07 / 0.10 MB |
| source (pooled) | 1.4 / 3.1 | 1.4 / 3.1 |
| half-sample bands, all built | up to 3.2 / 7.0 | none |
| co-located motion, context row, line, bS ring | 0.10 / 0.22 | 0.01 / 0.02 |
| bin stream (split mode, trailing rows) | 0.03-0.10 / 0.05-0.15 | same |
| **total** | **about 6.4 / 13.8** | **about 1.5 / 3.3** |

Gates (peak resident set by `/usr/bin/time -v`, ubuntu-24.04 runners, 720p, 120 frames):

- **16 pictures in flight: at most 160 MB** (466 MB measured today, so it is met by batch C;
  alternating P and B, about 8 x 6.4 + 8 x 1.5 + 28 MB of base = 91 MB *e*).
- **One thread: at most 45 MB from now** (42 MB measured today plus a margin, so nothing
  regresses), **at most 32 MB once steps 1, 3 and 4-7 have landed**; the gate moves in the
  commit that completes step 7. This replaces the earlier 60 MB.

Recorded beside them, not gated: 1080p at 16 in flight, target at most 330 MB.
