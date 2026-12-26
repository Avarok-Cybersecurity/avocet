# 23b. The macroblock pipeline: entropy placement, steps, risks

Part of [chapter 23](23-mb-pipeline.md); budgets in [23a](23a-mb-budget.md).

## 23b.1 One pass or split: the rule

One pass codes each macroblock's syntax in the row task straight after its analysis, while
`MbState` is in L1, and is the cheapest in CPU: nothing is written for a second reader. Its cost
is that entropy sits on the reference chain, so a reference publishes rows at the coder's pace:
at superfast on parkrun the finisher took 29.5 ms per P picture, 22.9 ms of it entropy, against
11.6 ms of analysis (*m*). Split moves the CABAC engine off the chain: the row task binarises
and selects contexts (cheap) and appends bins to a stream (23b.2); an entropy job runs the
engine. It costs the write and the read of the stream.

**Simulated** on the trace-driven model of the frame driver in `bench/sim/` (per-row thread-CPU
costs from traces of avocet at `8af1e5d`; it gives the quiet 16-thread figures of that driver
within 1.2 % and 2.4 %), 120 frames, with the design's driver: one task per row, B pictures by
rows, no hand-over copies, storage allocation left out. Only reference pictures are split, as in
the rule below. Split is assumed to keep 15 % of the entropy cost in the row task and to add
10 % of it on each side for the stream. Speed of split over one pass, pictures in flight equal
to the workers / 1.5 times the workers:

| cores (workers) | parkrun superfast (CABAC) | fourpeople superfast (CABAC) | ultrafast, 3 clips (CAVLC) |
|---|---|---|---|
| 4, two slow (hosted runner) | 0.97 / 0.96 | 1.03 / 1.06 | 0.98-1.00 / 1.02-1.07 |
| 4 | 1.16 / 0.96 | 1.11 / 1.01 | 1.06-1.07 / 0.98-1.00 |
| 8 | 1.27 / 1.07 | 1.13 / 1.07 | 1.06-1.12 / 0.99-1.03 |
| 16 (M3 Max, 12 + 4) | 1.55 / 1.58 | 1.18 / 1.19 | 1.07-1.17 / 1.04-1.14 |
| 32 | 1.98 / 1.98 | 1.21 / 1.21 | 1.11-1.27 / 1.11-1.27 |
| all of the above, entropy at half of today's cost | 0.98-1.56 | 1.01-1.11 | 0.99-1.13 |

The pattern is utilisation. Grouped by the share of cores one pass keeps busy: below 80 %, split
gained 1.08-1.98 (CABAC, mean 1.37) and 1.05-1.27 (CAVLC); 80-90 %, 1.03-1.27 and 1.00-1.17;
90-95 %, 1.01-1.11 and 1.01-1.12; 95 % and above, 0.96-1.01 and 0.98-1.07 (*simulated*). Split
never lost below 95 %, and lost at most 4 % above it. The two placements were simulated for whole
runs; switching between them per picture was not, so step 15 measures the rule itself.

To reproduce (Python 3 standard library only, no build, the same result on any machine):

```
python3 bench/sim/onepass.py --check     # today's driver against the quiet 16-thread figures
python3 bench/sim/onepass.py out.json    # every cell: gain_refs is the table, one_busy / cores
                                         # the utilisation; gain_all splits B pictures too
```

`bench/sim/traces/` holds the five traces, reduced to the per-row costs the model reads.

**The rule.** CABAC streams: at the start of each reference picture the pool looks at its idle
worker time over the last completed picture; if idle time was at least 5 % of worker time, the
picture's rows emit bin streams and the slice's entropy job codes them; otherwise its rows code
inline. Non-reference pictures always code inline (nothing waits on them). In a wavefront inside
a picture (mode b), rows other than the oldest always emit bins. The choice changes where and
when the same bins are coded, never the bytes (23.4), so a timing-dependent rule keeps D2; the
stream is the same at every thread count and the invariance suite checks it at both settings,
forced. CAVLC streams: always one pass. After the CAVLC cut (step 6) split is worth at most 1.09
at 16 cores and 1.13 at 32 (*simulated*), the same idle cores the idle-only wavefront (step 16)
fills; revisit with the row trace after step 16.

## 23b.2 The hand-over: a bin stream

Per row, a `Vec<u16>` (reused) and one `u32` start index per macroblock:

| word | meaning |
|---|---|
| bit 15 = 0 | a context-coded bin: bits 0-9 ctxIdx (0-1023), bit 10 the bin, bits 11-14 n, the bypass bins that follow it (0-15) |
| bit 15 = 1 | more bypass bins: bits 11-14 n (1-15) |
| after either, if n > 0 | one word holding the n bypass values, the first in bit 15 |

ctxIdx 276 is the terminating bin (end_of_slice_flag, 9.3.4.5). Nothing else crosses: no
levels, modes or vectors. The engine reads words, keeps `low`, `range` and the cursor in
registers, and loads the context byte of the next word while the current bin renormalises.

Size per macroblock: a skipped one 4 bytes (skip bin, terminating bin); a coded one at the four
clips' matched bitrates 40-120 bytes (20-50 bins, from the entropy stage's cycles at 22 per bin,
*e*); parkrun superfast about 240 bins (*m*) in about 420 bytes (*e*), so a 720p row of 80
macroblocks is at most about 34 KB there. The worst case (lossless, every level large) is
bounded by the macroblock's syntax; the vector grows to it once and is kept.

## 23b.3 Ordered steps

One signed commit per step (`git commit -S`), tests first. **I** is the identity gate every step
runs: the 24 identity cells (`bench/wp9-identity.sh`) against the step's parent, both decoders
bit-exact in the harness, `thread_invariance*` and `frame_threads` at 1, 2, 4, 8 and 16 threads,
and the suite with `AVOCET_SIMD=off` and with each table the runner builds. **M** is the
measurement of 23a.2: instructions per macroblock on the eight cells and the stage table, plus
the memory gates where memory moves. Every new check gets a negative control, recorded in the
batch's record chapter. Steps 1-16 are bitstream-identical.

**Batch A: memory and measurement.**

1. Reference pruning per task, not per batch (`encoder/reorder.rs`). I; M: peak heap -4.7 MB.
2. Gates: instructions per macroblock per cell in the bench scripts, the baseline stage table
   at this commit, and a row trace (thread-CPU per row and stage) behind a feature of the
   `avocet` crate, never in the core. I (trace off); M: the baseline.
3. Pools: recycled source frames, kept half-sample scratch, references built in their padded
   planes, storage built on workers. I; M: peak heap -1..3 MB, caller CPU in `push`.

**Batch B: the per-macroblock pipeline.**

4. Context rows, left struct and sentinels beside today's `Neighbours::gather`; a test compares
   both for every macroblock of the conformance matrix; then `Neighbours`, `MotionNb`,
   `SyntaxCtx` and `EdgeMb` read the window and `gather` goes. I; M: plumbing.
5. Whole-macroblock transform and quantisation kernel (16-bit, in place, mask), portable and
   NEON and SSE4.1, differential-tested; the inter residual, Intra_16x16 and the skip test
   iterate the mask; summaries and cbp come from it. I; M: residual, skip path.
6. Decide in place: `MbState` on the stack, `mb_layer::write` reads it inline after analysis,
   mask-driven CAVLC with a 64-bit writer and emulation prevention as a pass; a skip is a
   counter; `MbDecision`, `MbOutcome` and the per-picture records go, co-located motion is the
   24-byte array. I; M: plumbing, entropy, memory (-5.7 MB).
7. CABAC engine in registers: 64-bit `low`, 32-bit spills, packed state rows, bypass groups,
   significance driven by the mask; a test against the bit-serial reference engine. I; M:
   entropy at superfast. This commit tightens the one-thread memory gate to 32 MB (23a.4).
8. Exact zero bound before the skip transform: per 4x4 block, a sum of absolute residuals below
   which every coefficient quantises to zero, falling back to the transform otherwise. I; M:
   skip path.
9. bS at coding time into the two-row ring; the loop filter one row behind in place reads the
   ring (the 23.9 interface, now fed by the ring). I; M: deblocking.
10. Intra 4x4 and 8x8: nine predictions from one edge load (NEON `tbl`, SSE4.1 `pshufb`,
    portable table), coded as the search goes, the last block not repeated. I; M: intra.
11. Half-sample bands on demand (a once-cell per band), none for unreferenced pictures; an
    unreferenced B picture keeps two rows unless reconstructions are requested. I, plus
    `deblock_unread`-style tests with and without `Recon::Every`; M: reference build, memory.

**Batch C: threads.**

12. Frame-thread driver on context rows: one row-task chain per picture (code, finish one
    behind, publish once); no hand-over vectors, no scratch picture. I; M: extra CPU, copies.
13. One pool of W workers taking ready row tasks in coding order; pictures in flight a
    documented parameter: an `in_flight` column in the preset and tune tables (presets `Auto`,
    resolved from W and the memory budget; zerolatency 1), an `ext` setter, a COMPAT row. One
    in flight is today's in-picture mode (zerolatency and every VBV) on the persistent pool.
    I; M: hosted bench including zerolatency and VBV cells, which must not slow down.
14. B pictures by rows, waiting on both references. I; M: busy cores.
15. Bin stream and entropy job; the rule of 23b.1, with the invariance suite run at both forced
    settings. I; M: superfast at 4-16 threads.
16. Idle-only wavefront: idle workers join the oldest picture's rows, I pictures first. I; M:
    first output, 16-thread fps, 4-core runner (must not lose).

**Batch D: steps that change the stream.** Each is a preset-table change on top of batch B's
kernels, held to the RD limits (bitrate ±2 %, VMAF ≥ x264 − 0.5, PSNR-Y ≥ x264 − 0.1 dB at equal
bitrate) with like-for-like quality tables on the four clips **with AQ on and with AQ off**, both
decoders, and still identical across threads and SIMD tables.

17. Intra search order at the fast rows: Intra_16x16's three cheap modes first, then only the
    directional modes next to the better of vertical and horizontal.
18. Sub-pel at the fast rows scored by SAD on plane pointers, four candidates per call, on the
    winning partition only; SATD on the best two as the middle setting.
19. Inter 8x8 transform chosen by comparing the 8x8 and 4x4 Hadamard sums of the residual, using
    an 8x8 variant of step 5's kernel.

## 23b.4 Risks

- **Width of batch B.** Steps 4-6 touch what every stage reads. Each new structure lands beside
  the old with a differential test before the old one is removed.
- **Wavefront and context rows.** The ring of context rows per row in flight is new
  synchronisation; it goes into the loom model, and a negative control publishes an entry
  before it is written.
- **The one-pass gain from cache is a hypothesis** (14 % of extra threaded CPU attributed to
  footprint, not measured). The row trace of step 2 tests it at step 12.
- **Targets are estimates.** Only deblocking, sub-pel and CABAC rest on prototypes; the totals
  compound judgments. Plan on two thirds of the saving.
- **Narrower cores.** Every cycle figure is from one wide core; x86 is read, not measured, and
  x264's AVX2 is mature. A register-resident CABAC engine may spill on x86's 16 registers.
- **On-demand bands under frame threads** can make a reader wait for a builder; measured at step
  11 with the trace, falling back to eager bands per picture when most macroblocks refine.
- **Merge.** Batch 2's branch carries an earlier copy of this chapter; the merge keeps this one
  and its 23.9, which includes that branch's amendment.

## 23b.5 Measurement cadence

Instructions per macroblock per step on the development machine (deterministic); timing only
from the hosted bench, once per batch, before and after, with busy cores for avocet and x264.

## 23b.6 Out of scope

Rate control and the lookahead (frame QP from temporal cost, keyframe quality, macroblock tree);
the static-region path driven by a change map; the re-cut of the preset rows (veryfast's
partitions and hexagon, ultrafast with CABAC, AQ defaults); trellis and lambda-aware block
dropping; the downward reach of vectors by thread count or by content; segment parallelism;
threads in WebAssembly; sliced threads; dot-product and i8mm kernels on Apple; AVX-512 kernels
and any x86 measurement; the CAVLC split (23b.1).

## 23b.7 Published background (all unverified, cited from memory)

Bin buffering between binarisation and arithmetic coding: Sze and Budagavi, IEEE TCSVT 22, 2012.
CABAC: Marpe, Schwarz and Wiegand, IEEE TCSVT 13, 2003. Loop filter: List et al., IEEE TCSVT 13,
2003. All-zero block bounds: Moon, Kim and Kim, IEEE TCSVT 15, 2005. Intra mode pruning: Pan et
al., IEEE TCSVT 15, 2005. Staggered frame decoding: Meenderinck et al., J. Signal Processing
Systems 57, 2009.
