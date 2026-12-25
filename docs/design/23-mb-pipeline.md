# 23. The macroblock pipeline: per-macroblock cost and threads

Status: design, for batches 2 and 3. It replaces the data flow of 2.2 from `MbOutcome` on, and
the driver shapes of chapters 15 and 20, without changing a bit of any stream (decisions D2, D4).

Two measurements drive it. On one thread, "plumbing" (the macroblock loop, neighbour gathering,
copies of `MbDecision` and `MbOutcome`) costs 880-1900 cycles per macroblock, 30-45 % of x264
ultrafast's entire encode; `MbDecision` is 1.7 KB (i32 levels) and `MbOutcome` 2.1 KB, returned by
value through three calls, and a 1080p picture's records are 14 MB, written by the analysis and
read again by the slice coder and the loop filter. With frame threads, the driver adds 29-48 %
CPU over one thread (x264 adds 13-20 %): each row is copied four times on its way to the shared
reference (0.4 ms per frame, 6 % of all CPU), storage is allocated on the caller (43.6 ms at 720p,
94 ms at 1080p, 16 threads), and peak memory grows from 374 to 766 MB (x264: 16 to 96 MB).

## 23.1 Decisions

1. **The record is split by lifetime.** `MbInfo` (96 bytes) is what *other* macroblocks and later
   stages read: kept for the whole picture. `MbCode` (the vector differences and the levels of
   coded blocks only, `i16`) is what only the macroblock's own syntax reads: it lives from the
   analysis of the macroblock until the slice coder has written it, and no longer.
2. **Decide in place.** The analysis writes `MbInfo` into its slot, `MbCode` into the row's level
   buffer and the constructed samples into the row's band of the picture. Nothing is returned by
   value; `MbOutcome`, `MbPixels` as a return value and `store_mb` disappear.
3. **Neighbours come from the info array and one line array**, not from `gather` closures over
   whole records: A, B, C and D are slots of the `MbInfo` array; the samples above are the
   unfiltered bottom line of the row above, kept per column (23.2). Seam 2 of 2.2 stands: the
   neighbour view is passed in, and drivers only choose where it is stored.
4. **Entropy coding is one function with a placement.** `SliceCoder::code_ready` writes, in
   address order, every analysed macroblock of its slice it has not written. Who calls it, and
   when, is the only difference between the modes (23.4). Inline after each macroblock where the
   caller owns the next entropy position; otherwise a per-slice job trailing the analysis by at
   least one row.
5. **Reconstruction lives in one working picture per picture in flight**, written band by band
   by the owner of each row and filtered in place. A reference's published copy is written once
   per row (23.3). Storage comes from pools, built on workers, never on the caller.

## 23.2 Data structures

**`MbInfo`, 96 bytes** (size fixed by a compile-time assertion; 0.35 MB per 720p picture, 0.78 MB
at 1080p, against 6 and 14 MB of records today, held twice by the frame-thread driver):

| bytes | field | read by |
|---|---|---|
| 0 | `kind`: I4x4, I8x8, I16x16, P_Skip, P 16x16 / 16x8 / 8x16 / 8x8, B_Skip, B_Direct, B L0 / L1 / Bi | all |
| 1 | Intra16x16PredMode (0 otherwise) | own syntax |
| 2 | intra_chroma_pred_mode | own syntax, CABAC ctxIdxInc |
| 3 | QP as analysed (AQ applied, not settled) | own syntax |
| 4 | coded_block_pattern: luma bits 0-3, chroma bits 4-5 | CABAC ctxIdxInc |
| 5 | flags: luma DC coded, Cb DC coded, Cr DC coded, codes mb_qp_delta | syntax, CABAC |
| 6-7 | reserved, zero | |
| 8-23 | TotalCoeff per luma4x4BlkIdx `[u8; 16]` (coded mask = count > 0) | CAVLC nC, deblocking bS |
| 24-31 | TotalCoeff of chroma AC blocks `[[u8; 4]; 2]` | CAVLC nC |
| 32-39 | Intra4x4/8x8PredMode per 4x4 block, 16 nibbles, 0xF when not I4x4/I8x8 | MPM (8.3.1.1) |
| 40-47 | refIdx `[[i8; 4]; 2]` per list per 8x8 quadrant, -1 unused | mv prediction, bS, CABAC |
| 48-79 | vectors `[[Mv; 4]; 2]` per list per quadrant | mv prediction, direct, bS, co-located |
| 80-91 | min(\|mvd\|, 255) per list, quadrants 1, 2, 3, x and y `[[[u8; 2]; 3]; 2]` | CABAC mvd ctxIdxInc |
| 92-95 | reserved, zero | |

Motion per 8x8 quadrant is exact: avocet codes no sub-8x8 partition (sub_mb_type is always 0) and
direct prediction uses direct_8x8_inference. The clamp keeps the comparisons of 9.3.3.1.1.7 (a sum
of two absolute values against 3 and 32). Counts, cbp and flags come from the quantiser's per-block
count (single-thread change 2c): derived once, never by rescanning levels. `FrameSummary`,
`RefPicture::col` (the four corner motions) and the loop filter read `MbInfo`; the deblocking
stage's `EdgeMb` is built from it.

**`MbCode`**, appended to the row's level buffer (`Vec<i16>` plus one `u32` offset per macroblock):
the signed vector differences `[[Mv; 4]; 2]` (inter types other than skip only), then in syntax
order the levels of the blocks the counts say are coded: luma DC (16), luma 4x4 or interleaved
8x8 lists (16 each), chroma DC (4 per component), chroma AC (16 each). A skipped macroblock appends
nothing; the most any macroblock appends is 848 bytes. `i16` holds every level: 7.4.5.3 bounds
levels to -2^(7+bitDepth) .. 2^(7+bitDepth)-1, which for 8-bit video is the `i16` range; lossless
residuals are at most 255.

**Row arrays.** Per picture: `info: [MbInfo]` (one slot per macroblock, write-once); `qp: [u8]`,
the settled QPs; `line: [[u8; 32]]`, per macroblock column the unfiltered last line of the latest
analysed row (16 luma, 8 Cb, 8 Cr samples: 3.8 KB at 1080p). A macroblock reads `line` for its top,
top-right and corner samples and its own band for the left column. Because no analysis reads the
working picture above its own row, the loop filter may change that row at any time after it is
analysed. In the sequential driver these are plain arrays; in the wavefront, `info` slots are
write-once cells and `line` is the wavefront's edge words (stored before the row's progress count
with `Release`, as today).

**Settled QP.** A macroblock without mb_qp_delta takes the QP before it (7.4.5), a forward rule:
the stage that walks the picture in address order writes `qp` (23.4). The slice coder does not
need it: it updates QPY,PRED only at macroblocks that code mb_qp_delta, which is the same value.
No analysis reads a neighbour's QP.

**Buffers and lifetimes.** Three pools, filled on workers when a picture first needs storage:
picture storage (working picture, `info`, `qp`, `line`, one level buffer per row in flight),
reference storage (padded planes, three half-sample planes, co-located motion) and source frames
(the caller's frame converted into a recycled padded frame). Picture storage returns to its pool
when the picture's output is collected; level buffers return as soon as the coder has written
their row; reference storage returns when the reference is retired and nothing reads it (today's
rule). Nothing is allocated per frame in the steady state, and the pools never shrink below the
pictures in flight.

## 23.3 Ownership and hand-offs

A row moves through four stages: **analyse** (decide, reconstruct into the band, write `info`,
`line` and `MbCode`), **finish** (settle the row's QPs, deblock it in place, which is row order:
its top edge changes the three lines above), **publish** (references only: the rows now final,
16 luma lines with their half-sample band and 8 chroma lines, written once into the shared
reference under its write lock; k published rows mean what they mean in 20.1) and **code**
(entropy). Analyse, finish and publish are the chain other pictures wait on; code is not.

| mode | analyse | finish and publish | code |
|---|---|---|---|
| (a) one thread | the caller, rows in order, straight into the working picture | same thread, one row behind | inline after every macroblock |
| (b) wavefront in a picture | rows claimed in order; each worker into its own strip (one band), handed to finish by move | the lowest unfinished row's claimant, in row order; one copy of the strip into the working picture | opportunistic: whoever finishes a macroblock tries the slice's coder |
| (c) frame threads (today's driver, after batch 2) | one task per picture, straight into the working picture | the same task, one row behind | inline, except reference pictures with pictures waiting on them: a trailing job |
| (d) shared pool (batch 3) | ready row tasks taken in coding order; idle workers add a wavefront inside a picture (b) | the row task of the oldest row of the picture | as (c); with (b) inside a picture, as (b) |

Rules every mode keeps: a row's band has one writer at a time and changes hands by move; `info`
slots are written once and read only after the producer's progress says so; a picture's rows of
a reference are read by later pictures only below the published count, through the shared
reference, never through the working picture; the coder of a slice has one holder at a time (a
`try_lock`; nobody waits on it); a level buffer belongs to the row's analyser until its row is
complete, then to the coder. The working picture of a reference becomes the output picture (the
copy the caller may ask for); a non-reference picture is never copied.

Copies per row: today four (analyser to vector, to output picture, to publisher picture, to
shared reference). After batch 2: none for a non-reference picture, one for a reference (the
publish); in mode (b), one more (strip to working picture), the price of parallel writers without
`unsafe` code.

## 23.4 Entropy: one code path, a scheduling choice

`SliceCoder::code_ready(&mut self, info: &InfoView, levels: &mut RowLevels, frontier: usize)`
writes macroblocks `next..frontier` of its slice in address order, reading `MbInfo` of the
macroblock and of A and B, and the macroblock's `MbCode`; it then drops the level buffers of rows
it has finished. `frontier` is the first macroblock of the slice not yet analysed. Placements:

- **Inline**: the thread that has just analysed macroblock m holds the coder and `next == m`, so
  it codes m while its levels are in L1, and the row's level buffer never holds more than one
  macroblock (it is rewound whenever the coder catches up). One thread is always inline; in a
  wavefront, the claimant of the oldest unfinished row of a slice is.
- **Trailing**: after a row completes, its finisher queues the slice's coding job unless it is
  running; the job codes up to the frontier, releases the coder and checks the frontier once
  more before it exits, so no completed row is left without a coder. It trails by at least one row.

Which placement runs changes only the thread and the moment: the same macroblocks reach the same
function in the same order with the same inputs, and the coder's state belongs to its slice. So
the reports agree, each for its case: inline where nobody waits on the rows (one thread,
non-reference pictures, ultrafast where the threaded study found entropy off the chain worth 1.0
times), trailing where it is on the reference chain (superfast parkrun: the finisher took 29.5 ms
per P picture, 22.9 of them entropy, against 11.6 ms of analysis; off the chain, 1.48 times).
Batch 3 measures the switch per preset; the default comes from that measurement.

## 23.5 Why the stream cannot change

1. Every analysis call gets the inputs it gets today: neighbour records (now projected into
   `MbInfo`, which carries every field `Neighbours`, `MotionNb`, `SyntaxCtx` and `EdgeMb` read),
   unfiltered samples above and to the left, reference rows no lower than `ref_rows_needed`, and
   the QP planned on the caller's thread in coding order.
2. The slice coder writes each slice in address order from settled-equivalent QPs (23.2); its
   CAVLC or CABAC state is the slice's own.
3. The loop filter sees each macroblock in address order (or the wavefront that is equivalent to
   it, 15.1), with the settled QPs of the forward rule.
4. Placement, pictures in flight and thread count choose where and when these run, never their
   inputs. Rate control's lag stays fixed by the rate mode (20.1): pictures in flight are never
   an input to a QP, so under ABR at most `ABR_LAG` + 1 pictures plan ahead and the rest wait.
5. Proof per step: the 24 identity cells against `main`, `thread_invariance*` and `frame_threads`
   at 1, 2, 4, 8 and 16 threads, both decoders bit-exact; a test that `MbInfo` and `MbCode`
   rebuild exactly the `MbDecision` of every macroblock of the conformance matrix before the old
   record is removed; and a negative control per new hand-off (publishing `info` before the
   record is written, a trailing coder released without its final frontier check, a band handed
   over before its last macroblock): each must change a stream or fail the loom model.

## 23.6 Memory budget

Per picture in flight, after batch 2 (720p / 1080p): working picture 1.6 / 3.4 MB, `MbInfo` 0.35 /
0.78, source 1.4 / 3.1, level buffers 0.07-2.9 / 0.1-6.7 (one row inline; worst case a whole picture
of trailing levels, typically a fraction), plus for a reference its shared copy with half-sample
planes 4.8 / 10.3. Against today's 25 / 60 MB (two pictures, two full record vectors, two reference
pictures), that is about 8 / 18 MB for a reference P picture and 4 / 9 for a B picture. Budget, a
gate on hosted Linux runners (peak resident set, 120 frames): 16 pictures in flight at 720p at most
160 MB, down from 766 MB; one thread at most 60 MB.

## 23.7 Expected effect

| change | research figure | expected |
|---|---|---|
| in-place decisions, `i16` levels, no `MbOutcome` copies | plumbing 880-1900 cycles/MB; copies 1-3 % | with the next two rows: 500-1100 cycles/MB saved on every cell, 8-20 % (single-thread change 2) |
| row arrays instead of `gather` closures | `MbSummary::of`, `gather_with` per macroblock, skipped or not | included above |
| inline entropy | entropy fixed part 170-300 cycles/MB | included above |
| driver waste (frame threads) | copies 6 % of CPU, page faults, 14 % unexplained extra work | 1.1-1.25 at 4, 8 and 16 threads (threaded change 4) |
| shared pool, pictures in flight by memory | 0.55-1.2 T cores busy for T pictures | 1.32-1.34 at 4, 1.42-1.44 at 8, 1.33-1.50 at 16 (change 1) |
| entropy off the chain | as 23.4 | 1.0 at ultrafast, 1.48 superfast parkrun, 1.03-1.06 elsewhere (change 2) |
| opportunistic wavefront | first output 20.7 ms | 9.7 ms; +8-14 % at 16 threads (change 3) |

CPU overhead of threads should fall from +29-48 % over one thread towards x264's +13-20 %. On the
4-vCPU hosted runners the threaded changes are worth at most 1.13 times (the cores are full);
there the per-macroblock work of batch 2 is what moves the result.

## 23.8 Steps

One signed commit per step, each byte-identical, each with its identity test and an instruction
count per macroblock (deterministic on a given build); one hosted benchmark per batch, before and
after, with busy cores (CPU over wall time) for avocet and x264 at each thread count.

**Batch 2: bitstream-identical single-thread work and driver waste.**

1. `MbInfo` and `MbCode` produced beside `MbDecision`, with the rebuild test (23.5).
2. Readers moved to `MbInfo`: neighbours, `SyntaxCtx`, `EdgeMb`, co-located motion, summary.
3. Decide in place: the analysis writes `info`, `MbCode` and its band; `MbOutcome` removed; the
   `line` array; settled QPs as a row array.
4. `SliceCoder::code_ready` over `MbInfo` and level buffers; inline in the sequential driver; the
   in-picture pool's per-row `help` becomes the opportunistic placement; `MbDecision` removed.
5. Frame-thread driver: analysis straight into the working picture, finish in place, one copy
   on publish, no hand-over vectors, no scratch picture or second record vector.
6. Pools built on workers (source, picture, reference); the memory gate.

**Batch 3: worker pool, entropy job, wavefront.**

7. One pool of T workers taking ready row tasks in coding order (the oldest picture first; the
   lookahead and B pictures below it); B pictures by rows as their references progress.
8. Pictures in flight set by a documented parameter, not by T: a new `in_flight` column of the
   preset and tune tables (presets `Auto`, resolved from T and the memory budget; zerolatency 1),
   an explicit `ext` setter, a COMPAT row. One picture in flight is today's in-picture mode, used
   by zerolatency and by every VBV (lag 0); it runs on the same persistent pool, which removes
   the per-phase thread start (106 µs per phase at 16 threads, 15.6), and `encode` still returns
   its own frame. The hosted benchmark includes zerolatency and VBV cells, which must not slow
   down, and the existing zerolatency control stays.
9. The trailing entropy job for reference pictures with waiters (23.4), with its measurement.
10. The opportunistic wavefront: idle workers join the oldest picture's rows, I pictures first.

**Batch 4: compression changes** (each changes the stream once, held to the RD limits): not in
this chapter.

## 23.9 For the deblocking SIMD step, which runs in parallel

It may change anything under `deblock/` and its kernel slots. To merge cleanly with batch 2:

- keep `deblock_mb(pic, y0, geo, records, filters, chroma_qp_offset, addr)` and the strip
  convention of `y0` (the in-picture pool deblocks strips); keep `deblock_picture`;
  (as landed, record 24.1: both take the kernel table as a trailing argument, which
  `PictureJob`'s wrappers pass; the wrappers' signatures are unchanged);
- build the batched bS input in one function from the record (an `EdgeMb`-like constructor):
  step 2 replaces that function's source with `MbInfo`, whose per-quadrant motion and coded mask
  the batched bS can use directly;
- read QPs only through the record's `qp` (step 3 points the loop filter at the settled array);
- do not change `Picture`, `Plane` or their padding, `MbDecision`, `analysis/`, `entropy/`,
  `encoder/job.rs`, `encoder/mbs.rs`, or the `avocet` crate's `frames/` and `pool/`; add kernel
  slots, rename none;
- keep the macroblock early-out a function of the record alone (coded counts, intra, motion), so
  it stays exact whichever placement runs the filter.
