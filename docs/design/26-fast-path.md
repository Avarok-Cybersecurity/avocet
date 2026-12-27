# 26. The fast path: ultrafast and superfast at or below x264's time

Status: design, for the two fastest rows. Figures are from the function-level profile run on
GitHub's ubuntu-24.04 runners (4 cores): three clips (pedestrian 1080p, sintel 1080p, fourpeople
720p), both benchmark modes, matched bitrate. Instructions (Ir) are callgrind counts over 30
frames per cell, under which x264 ran with SSE2 to AVX2 kernels (valgrind has no AVX-512).
Times are cpu-clock samples over 120 frames per cell, where x264 ran with AVX-512. So x264's
instruction counts are those of its AVX2 code, and matching them does not match its time:
**time decides**, and every budget is a time budget. Instruction counts are kept as a
deterministic local check on whether a step removed work.

At matched bitrate avocet took 3.7 times x264's time at ultrafast and 2.06 (one thread) and 2.28
(four threads) times at superfast. The target of this round is x264's time or less at both rows,
at one and four threads, on every reported clip: the three above, a screen-share clip and a
fixed-camera call clip.

## 26.1 Budget per macroblock, every area

Nanoseconds per macroblock: one thread is CPU time; four threads is wall time, idle cores
included (core time divided by four). Each budget is x264's time for the area, times 0.85 for
motion compensation, SAD/SATD, intra, search, mode decision and refinement (where 26.3 removes
work x264 does) and 0.95 elsewhere. The budgets sum to 0.90-0.92 of x264's total.
**ultrafast** (4 threads: wall ns per macroblock, idle cores included)

| area | x264 Ir/MB | avocet Ir/MB | x264 ns/MB 1t | avocet 1t | budget 1t | x264 ns/MB 4t | avocet 4t | budget 4t |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| MC / interpolation | 418 | 8,409 | 40 | 596 | 34 | 20 | 201 | 17 |
| SAD / SATD | 602 | 5,815 | 96 | 517 | 82 | 41 | 172 | 35 |
| frame plumbing | 1,414 | 2,887 | 182 | 446 | 173 | 80 | 214 | 76 |
| lookahead, rate control | 786 | 5,037 | 69 | 345 | 66 | 30 | 128 | 28 |
| idle and waiting | 0 | 0 | 8 | 13 | 8 | 81 | 391 | 77 |
| transform, quantisation | 1,381 | 3,020 | 149 | 274 | 141 | 47 | 87 | 45 |
| intra decision | 335 | 4,719 | 36 | 228 | 30 | 12 | 83 | 10 |
| integer search | 694 | 2,242 | 59 | 153 | 50 | 20 | 55 | 17 |
| entropy | 586 | 619 | 48 | 88 | 46 | 17 | 22 | 16 |
| mode decision | 544 | 1,012 | 40 | 42 | 34 | 18 | 15 | 15 |
| sub-sample refinement | 159 | 184 | 15 | 17 | 12 | 5 | 6 | 4 |
| **total** | | | 740 | 2,717 | 675 (0.91x) | 370 | 1,376 | 340 (0.92x) |

**superfast** (4 threads: wall ns per macroblock, idle cores included)

| area | x264 Ir/MB | avocet Ir/MB | x264 ns/MB 1t | avocet 1t | budget 1t | x264 ns/MB 4t | avocet 4t | budget 4t |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| SAD / SATD | 1,632 | 8,040 | 400 | 830 | 340 | 133 | 275 | 113 |
| MC / interpolation | 2,351 | 9,965 | 366 | 803 | 311 | 135 | 292 | 115 |
| transform, quantisation | 1,548 | 5,012 | 238 | 609 | 227 | 79 | 207 | 76 |
| frame plumbing | 1,698 | 3,054 | 326 | 529 | 310 | 132 | 270 | 126 |
| intra decision | 996 | 6,811 | 102 | 443 | 87 | 38 | 185 | 32 |
| idle and waiting | 0 | 0 | 8 | 8 | 8 | 213 | 584 | 203 |
| lookahead, rate control | 1,966 | 5,037 | 174 | 416 | 165 | 76 | 161 | 72 |
| entropy | 1,322 | 1,849 | 195 | 278 | 185 | 62 | 95 | 59 |
| integer search | 1,523 | 2,535 | 155 | 230 | 132 | 55 | 94 | 47 |
| deblock | 485 | 2,259 | 50 | 174 | 48 | 18 | 77 | 17 |
| mode decision | 661 | 1,037 | 63 | 61 | 53 | 35 | 22 | 29 |
| sub-sample refinement | 628 | 377 | 61 | 33 | 52 | 24 | 19 | 20 |
| **total** | | | 2,138 | 4,416 | 1,916 (0.90x) | 1,001 | 2,282 | 909 (0.91x) |

The cuts these budgets ask for, against avocet now (one thread): ultrafast motion compensation
17x, SAD/SATD 6x, intra 8x, the lookahead 5x, frame plumbing 2.6x, idle at four threads 5x;
superfast between 1.2x (mode decision) and 5x (intra). No area may stay above its budget unless
another goes further below; the sum is what is held. Motion compensation at ultrafast is
reachable only with full-sample vectors (no half-sample planes), and its SAD/SATD only with SAD
decisions and the skip probe first; both are stream changes (26.4).

## 26.2 How each area gets there

- **Motion compensation:** predictions read in place from the reference; half-sample bands
  built when a block first reads them (23b step 11); ultrafast without sub-sample vectors;
  chroma predicted once, for the winner.
- **SAD/SATD:** SAD for every decision at both rows; four or eight candidates per call;
  refinement of the winner only, eight candidates in two four-way calls (23b step 18).
- **Intra:** no Intra_4x4 in P pictures at ultrafast; three cheap modes first, directional modes
  beside the better of vertical and horizontal, a running total against the inter cost, the
  trial encode kept (23b step 17); not entered where the inter SAD is below a bound.
- **Search and mode decision:** diamond steps of four-way SAD from the best predictor; no search
  behind a skip; every choice a comparison against a cost in hand.
- **Lookahead, transform:** weight statistics computed only where weighted prediction can be
  chosen; the inter 8x8 transform chosen from two Hadamard sums (23b step 19); AVX-512 and
  dot-product tiers.
- **Plumbing, idle:** one row-task chain per picture and one pool (23b steps 12, 13 and 16).
- **Entropy, deblocking:** the bS ring and the loop filter one row behind (23b step 9).

## 26.3 Where avocet does less work than x264

Equal work with equal SIMD gives equality at best. These change the amount of work.

1. **The static path** (26.5): unchanged blocks skip with no prediction, transform or chroma
   work. x264 builds a prediction, four transforms and a quantisation for every skip.
2. **A skip probe without a transform:** a per-4x4 sum of absolute residuals below the exact
   bound (23b step 8) proves every coefficient quantises to zero; the transform runs only where
   the bound fails.
3. **Batched candidates:** one kernel call for each set of four or eight candidates, eight-way
   where AVX-512 is present; the reference rows are loaded once.
4. **Whole-row passes:** the zero-vector SAD of every macroblock of a row in one pass gives the
   static map, seeds the search and orders the work.
5. **Nothing built that nobody reads:** no half-sample band without a reader, no weighted copy
   or weight statistics at ultrafast, no copied prediction for a full-sample vector.

## 26.4 Order of work and gates

Stream-identical first, each its own pull request, gated by the 24 identity cells at 1, 2, 4, 8
and 16 threads with SIMD on and off: predictions read in place; four-way SAD in the search
and refinement; half-sample bands on demand; the exact zero bound before the skip transform.

Then stream changes, ultrafast and superfast only, each measured on its own: full-sample vectors,
no Intra_4x4 in P pictures, no weighted prediction, no B pictures (ultrafast); SAD decisions
with winner-only refinement and the intra order (both rows); the static path and the skip probe
first. Gate: BD-rate at matched rate no worse than x264's same preset in both judged modes (aq:
VMAF and XPSNR; psnr: PSNR-Y), **on each clip as well as on average**, on GitHub's runners. Each
merged step reports its time against x264 at one and four threads, both rows, on all five clips.

## 26.5 The static path

Camera input is rarely identical from one picture to the next, so the test is a bounded
difference, not equality, and it is measured against what the reconstruction was made from, so
that small differences cannot add up unseen.

- **Test.** Per macroblock, each 4x4 block's sum of absolute differences between the current
  source and the *coded source* (the source samples the block's reconstruction was last coded
  from, kept as a plane and rewritten only where a block is coded) must be below the exact
  zero-quantisation bound at the block's QP. One vector pass per row computes it. The skip
  vector must be zero, and the reference block must have been coded at this QP or finer (a
  per-macroblock coded-at QP).
- **No drift.** Because the comparison is with the coded source and not the previous picture, a
  slow fade or pan accumulates difference against an unchanged base until the bound fails, and
  the block is coded again. A block skipped this way also carries an age. Past a limit, or
  whenever the picture's QP falls below the block's coded-at QP (bits allow better), it goes
  through the full analysis once.
- **Work saved.** A skipped block's reconstruction is a row copy, its deblocking strength is
  zero, and its lookahead cost carries over.
- **Tests.** A slow fade (one level per picture over 60 pictures) and a slow pan (one sample
  every four pictures): every block must be coded again before its accumulated difference
  exceeds the bound, and the reconstruction's PSNR against the source must not fall more than
  the full path's by a set margin. Also a static screen with a moving cursor: only the
  cursor's blocks are analysed.

AVX-512 and dot-product kernels for SAD, SATD and MC go in their own files, registered once the
kernel table has tiers.
