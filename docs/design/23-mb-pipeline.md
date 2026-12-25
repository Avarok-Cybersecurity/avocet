# 23. The macroblock pipeline: per-macroblock cost and threads

Status: design, for batches 2 to 4. It replaces the data flow of 2.2 from `MbOutcome` on, and
the driver shapes of chapters 15 and 20. Except for the steps of batch D (23b.3), it does not
change a bit of any stream (decisions D2, D4). Three files:

- this chapter: decisions, data structures, ownership, why the stream cannot change, and the
  constraints on the deblocking step that runs in parallel (23.9);
- [23a](23a-mb-budget.md): the per-stage cycle budget, how each step is re-profiled, memory;
- [23b](23b-mb-steps.md): entropy placement (one pass or split, with simulated numbers), the
  hand-over format, the ordered steps, risks and what is out of scope.

Section 23.9 keeps its number because the deblocking step refers to it.

Parts of this design draw on notes from a study of x264's structure: how its fast presets lay
out per-macroblock state, order the work inside a macroblock and a row, size their kernels and
schedule frame threads. The notes describe ideas in their readers' own words; no x264 code,
table or comment was read for this design or is reproduced here, and every figure quoted from
them is tagged *read* (taken from the notes) or *estimated*. Where this design departs from
x264 it says so.

**Why.** Measured on one thread at `f058329` (M3 Max, cycles per macroblock, 23a.1): the
"plumbing" around the kernels (the macroblock loop, neighbour gathering, copies of
`MbDecision` and `MbOutcome`) costs 880-1900 cycles per macroblock, 30-45 % of x264 ultrafast's
whole encode; `MbDecision` is 1.7 KB (i32 levels) and `MbOutcome` 2.1 KB, returned by value
through three calls, written by the analysis and read again by the slice coder and the loop
filter. avocet executes 3.3-4.3 times x264 ultrafast's instructions per macroblock and keeps up
only because the M3 runs it at 4.0-4.7 instructions per cycle against x264's 2.1-2.3. The
kernels themselves are not slower than x264's (16x16 SATD 74 against 64 cycles, CABAC decision
22-24 against 20, half-sample planes 220-277 against 230 per macroblock; x264's on the same
machine, timed in isolation, *read*): the gap is how often kernels run and what surrounds them.
With frame threads the driver adds 29-48 % CPU over one thread (x264 13-20 %): each row is
copied four times on its way to the shared reference (6 % of all CPU) and storage is allocated
on the caller (43.6 ms at 720p, 94 ms at 1080p, 16 threads). Memory, measured on the CLI
(ubuntu-24.04, FourPeople 720p): 42 MB resident at one thread, 147 MB at 4, 466 MB at 16, about
27 MB per extra picture in flight; x264 16 to 96 MB (23a.4).

## 23.1 Decisions

1. **Per-column context rows, no per-macroblock decision records.** What later macroblocks of
   the same picture read is kept in a context row, one entry per macroblock column, which each
   macroblock overwrites in place, and a left struct on the stack (23.2). What later *pictures*
   read (co-located motion) is the only per-macroblock array kept for a whole picture. No
   analysis call returns a decision; `MbDecision`, `MbOutcome` and `MbPixels` as return values
   go. The macroblock's working state (`MbState`, on the stack) lives from the start of its
   analysis until its syntax and bS are written. A skipped macroblock is a counter increment
   (CAVLC `mb_skip_run`; in CABAC one bin) and a fixed-pattern store into its context entry.
2. **Whole-macroblock transform and quantisation in one kernel call**, in place, 16-bit,
   returning a non-zero mask (16 luma bits, 8 chroma AC bits, DC flags). Everything after it
   (scan, decimation score, dequantisation and inverse transform, CAVLC, CABAC, bS, coded
   block pattern, summaries) iterates the set bits; nothing rescans levels.
3. **bS right after a macroblock is coded**, from the context entries and the mask while they
   are in L1, into a two-row ring; the loop filter runs one row behind, in place, reading the
   ring. The loop filter reads no record.
4. **Intra 4x4: all nine predictions from one edge load** (13 samples, one low-pass pass, each
   directional mode a byte permutation: `tbl` on NEON, `pshufb` on x86, a table in the portable
   kernel), costed against one loaded source block. Each 4x4 block is coded as the search goes,
   because the next block predicts from it; the running total aborts the search as soon as it
   cannot win (the existing `decide::search_limit` rule, so exact); the winner's fifteen coded
   blocks are kept, and only the last block is coded again.
5. **Half-sample planes on demand**, in bands, built by the first reader of a band; none for
   pictures nothing refers to. A non-reference B picture keeps two rows of reconstruction
   (the row being coded and the one above, for intra prediction), not a picture, unless the
   caller asked for reconstructions (`Recon::Every`, record 24.2).
6. **Mask-driven CAVLC** (run/level from the mask, all zero runs of a block from one table
   entry, 64-bit accumulator, emulation prevention as a separate pass over the finished slice)
   and **a CABAC engine whose state lives in registers**: `low` (64-bit), `range` and the output
   cursor are local variables through the macroblock, bytes spilled 32 bits at a time, one
   packed row per (state, MPS), bypass bins in groups.
7. **A small fixed neighbour window with sentinels** instead of availability branches: absent
   neighbours read as sentinel values chosen so the consumer needs no test (count sentinel
   with the top bit set, intra-mode sentinel negative so the minimum maps to DC, two distinct
   negative reference indices for "unused" and "unavailable"). Target 300-450 cycles per
   macroblock for this bookkeeping, against 880-1900 measured.
8. **Entropy: one pass per macroblock when cores are full, split when cores are idle.** One
   pass analyses, reconstructs and codes a macroblock while it is in cache. When workers are
   idle, CABAC moves off the reference chain into an entropy job fed by a compact bin stream,
   never a decision record. The rule and its simulated numbers are in 23b.1, the format in
   23b.2. CAVLC is always one pass.
9. **Output is byte-identical at every thread count (D2) and with SIMD on or off.** This is a
   property users can test, and the test suite does. `avocet-core` stays `forbid(unsafe_code)`;
   new kernels go into `avocet-simd` behind the runtime table (`Kernels`), with portable
   kernels as the reference (D13).
10. **No dot-product or i8mm work for Apple M3**: x264's dot-product SAD measured 12.9 against
    12.9 cycles and its i8mm six-tap 238 against 230 per macroblock on the M3 (*read*). x86
    kernel figures in this chapter are read from the notes, not measured.

D4 stands with one amendment: analysis still uses static rate estimates and never reads entropy
state, and `mb_layer::write<W: EntropyWriter>` still encodes 7.3.5 once for both coders, but it
reads `MbState` (borrowed, on the stack) instead of a stored `MbDecision`.

## 23.2 Data structures

**Context entry, 48 bytes** (size fixed by a compile-time assertion; one per macroblock column
plus a sentinel entry at each end: 3.9 KB at 720p, 5.9 KB at 1080p, always in L1):

| bytes | field | read by |
|---|---|---|
| 0 | kind (I4x4, I8x8, I16x16, P_Skip, P 16x16/16x8/8x16/8x8, B_Skip, B_Direct, B L0/L1/Bi) | mv prediction, CABAC ctxIdxInc, bS |
| 1 | flags: skip, intra, transform 8x8, coded mb_qp_delta, chroma DC coded Cb/Cr | CABAC, bS |
| 2 | coded_block_pattern (luma bits 0-3, chroma 4-5) | CABAC ctxIdxInc |
| 3 | intra_chroma_pred_mode | CABAC ctxIdxInc |
| 4-7 | TotalCoeff of the bottom 4x4 row, luma | CAVLC nC, CABAC coded_block_flag |
| 8-11 | TotalCoeff of the bottom chroma AC row, Cb and Cr | CAVLC nC, CABAC |
| 12-15 | Intra4x4/8x8PredMode of the bottom row, -1 when not I4x4/I8x8 | MPM (8.3.1.1) |
| 16-19 | refIdx per list for the two bottom 8x8 quadrants, -1 unused, -2 unavailable | mv prediction, bS, CABAC |
| 20-35 | vectors per list for the two bottom quadrants | mv prediction, direct, bS |
| 36-43 | min(\|mvd\|, 255) per list, bottom quadrants, x and y | CABAC mvd ctxIdxInc |
| 44-47 | reserved, zero | |

The **left struct** has the same layout for the right column of the macroblock to the left, and
carries the old contents of entry x-1 (saved before macroblock x-1 overwrote it), which is the
top-left neighbour D. C is entry x+1, B entry x. Motion is exact per 8x8 quadrant: avocet codes
no sub-8x8 partition and direct prediction uses direct_8x8_inference. The mvd clamp keeps the
comparisons of 9.3.3.1.1.7. Slices are whole macroblock rows (2.5), so a slice start resets the
row to sentinels and availability across slices needs no test.

**Sample line**: per column the unfiltered bottom line of the latest coded row (16 Y, 8 Cb, 8 Cr
samples; 32 bytes) plus the saved corner of column x-1. Intra prediction reads the line, never
the picture above its own row, so the loop filter may change that row at any time after it is
coded. The left column comes from the macroblock's own band.

**`MbState`** (stack, one per macroblock in progress): kind, modes, vectors and mvds, the
coefficient block `[i16; 384]` in raster order of blocks, the mask, QP and cbp. It is what
`mb_layer::write`, the bS kernel and the context-entry store read; it is never returned or
stored. Its coefficient buffer is not cleared between macroblocks: the mask says what is valid.

**bS ring**: two rows of 36-byte entries (32 bS values, the settled QP, edge flags), written at
coding time, read by the filter one row behind. **Co-located motion**: 24 bytes per macroblock
(kind, refIdx and vector of each quadrant's corner block, the list the co-located rule of
8.4.1.2 picks), kept with a reference picture for direct prediction; it replaces
`RefPicture::col`'s source. **Settled QP**: a macroblock without mb_qp_delta takes the QP
before it (7.4.5), a forward rule, so the stage that codes in address order writes it into the
bS ring; no analysis reads a neighbour's QP.

**Buffers and lifetimes.** Pools, filled on workers when a picture first needs storage: picture
storage (working picture or, for an unreferenced B picture, its two rows; context row, line,
bS ring), reference storage (padded planes, half-sample bands built on demand, co-located
motion) and source frames (recycled; the caller's frame converted into one). Picture storage
returns to its pool when the picture's output is collected, reference storage when the
reference is retired and nothing reads it. Nothing is allocated per frame in the steady state.

## 23.3 Ownership and hand-offs

A row moves through: **code** (analyse, reconstruct into the band, write context entries, line,
bS ring and, in one pass, the syntax), **finish** (deblock the row above in place from the ring;
its top edge changes three lines of the row above that), **publish** (references only: the rows
now final, with their half-sample bands if a reader has asked, written once into the shared
reference under its write lock) and, split mode only, **entropy** (the CABAC engine over the
row's bin stream). Code, finish and publish are the chain other pictures wait on; entropy is not.

| mode | code | finish and publish | entropy |
|---|---|---|---|
| (a) one thread | the caller, rows in order | same thread, one row behind | inline |
| (b) wavefront in a picture | rows claimed in order, each worker into its own strip | the lowest unfinished row's claimant, in row order; one copy of the strip | the oldest row's claimant inline if the coder is caught up, else bin stream |
| (c) frame threads | one row task chain per picture | the same task, one row behind | inline, or split by the rule of 23b.1 |
| (d) shared pool | ready row tasks in coding order; idle workers add (b) inside the oldest picture | the row task of the oldest row | as (c); with (b), as (b) |

Rules every mode keeps: a band has one writer at a time and changes hands by move; a context
entry is read only after the producer's progress says so (in the wavefront, as six `AtomicU64`
words stored before the row's progress count with `Release`, as today's edge words); reference
rows are read only below the published count, through the shared reference; a slice's CABAC
engine has one holder at a time (`try_lock`, nobody waits on it). Copies per row: none for a
non-reference picture, one for a reference (the publish); in mode (b) one more, the price of
parallel writers without `unsafe` code.

## 23.4 Why the stream cannot change

1. Every analysis call gets the inputs it gets today: the neighbour facts (now from context
   entries, which carry every field `Neighbours`, `MotionNb`, `SyntaxCtx` and `EdgeMb` read),
   unfiltered samples above and to the left, reference rows no lower than `ref_rows_needed`,
   the QP planned on the caller's thread in coding order.
2. The syntax of each slice is written in address order from the same values; in split mode
   the bin stream holds exactly the bins and context indices one pass would code, and ctxIdxInc
   depends only on neighbour syntax values, never on the engine's state (9.3.3.1.1), so the
   engine codes the same sequence either way.
3. The loop filter sees each macroblock in address order (or the equivalent wavefront, 15.1)
   with the settled QPs of the forward rule and bS computed from the same values.
4. Placement, pictures in flight, thread count and the one-pass/split rule choose where and
   when these run, never their inputs. Rate control's lag stays fixed by the rate mode (20.1).
5. Half-sample bands are a pure function of the final reference rows; who builds a band does
   not matter, and a band is built once (a once-cell per band).

## 23.9 For the deblocking SIMD step, which runs in parallel

It may change anything under `deblock/` and its kernel slots. To merge cleanly with batch 2:

- keep `deblock_mb(pic, y0, geo, records, filters, chroma_qp_offset, addr, k: &Kernels)` and the
  strip convention of `y0` (the in-picture pool deblocks strips); keep `deblock_picture(...,
  k: &Kernels)`. Both gain the trailing kernel table; `PictureJob`'s two wrappers in
  `encoder/job.rs` pass `&self.analysis.kernels` (a two-line change there; the wrappers'
  signatures and their callers in the `avocet` crate are unchanged);
- build the batched bS input in one function from the record (an `EdgeMb`-like constructor):
  step 9 of 23b.3 replaces that function's source with the bS ring, whose per-quadrant motion
  and coded mask the batched bS can use directly;
- read QPs only through the record's `qp` (step 9 points the loop filter at the settled QP);
- do not change `Picture`, `Plane` or their padding, `MbDecision`, `analysis/`, `entropy/`,
  `encoder/job.rs` beyond the two lines above, `encoder/mbs.rs`, or the `avocet` crate's
  `frames/` and `pool/`; add kernel slots, rename none;
- keep the macroblock early-out a function of the record alone (coded counts, intra, motion), so
  it stays exact whichever placement runs the filter.
