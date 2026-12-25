# 25. Record: batch A of the macroblock pipeline (steps 1-3 of 23b.3)

Design: [23](23-mb-pipeline.md), budgets [23a](23a-mb-budget.md), steps [23b](23b-mb-steps.md).
All three steps leave every stream byte-identical. Measured on an Apple-silicon Mac (macOS)
shared with other work, every encode started below a 1-minute load of 40: instruction counts
and peak resident sets only, nothing timed.

## 25.1 Step 1: reference pruning per task

`CoreEncoder::run_all` pruned the store once per batch of tasks. A batch plans every task
first, so planning can retire a reference that the batch's first task no longer needs while
the batch still constructs a new one: with one B picture and one reference (ultrafast's row)
the store held the reference before the anchor, the anchor's reference and the new one, three
pictures' storage where two are ever read. `prune` now runs before each task and keeps what
planning holds or a task still to run lists (`drive.rs`, `reorder.rs`).
`CoreEncoder::reference_pictures` reports the storage held (in use or spare; it is never
freed, so it is the peak).

Tests: `reference_pruning` (core): two references' storage with one B picture, with IDR
pictures every 7 frames, and without B pictures (one reference: two; three references: four).
The first two failed before the change (3 against 2).

Identity (I of 23b.3): `bench/wp9-identity.sh` now takes `WP9_THREADS` and runs every cell at
each thread count. The 24 cells at 1, 2, 4, 8 and 16 threads (NEON) and at one thread with
`AVOCET_SIMD=off` are identical to the parent's (merge `00907c4`), every thread count gives
the one-thread stream and NEON equals off. The core suite passes (254 tests).

Memory: 25.5 (44.4 MB before, 41.7 MB after).

Negative controls (each restored by rewriting the file, mtime bumped, `git diff` checked):

- N1: `run_all` without the per-task `prune` (pruning after the batch only): both B-picture
  tests fail, 3 against 2.
- N2: `prune` ignoring the pending tasks' lists: `p_pictures_keep_their_reference_and_the_next`
  panics, "a listed reference is stored" (a P picture's own reference was retired by its
  planning).

## 25.2 Step 2: gates and the row trace

- `bench/instr.py`: instructions per macroblock on the eight cells of 23a.2 (four clips,
  ultrafast and superfast, matched CRF, 120 frames, one thread), whole driver process,
  `/usr/bin/time -l` on macOS, `perf stat -e instructions:u` on Linux; minimum of `--runs`;
  `--baseline <step>` fails a cell up by more than 1 % or whose stream MD5 differs. Results go
  to `bench/results/instr.jsonl`.
- `bench/memory_gate.py`: the one-thread 720p gate of 23a.4 (CLI, FourPeople, ultrafast,
  peak resident set, median of `--runs`), `--limit-mb 45` until step 7.
- The bench driver reads only the frames it encodes (it read the whole clip, about 0.9 GB for
  a 1080p clip, whose page faults added noise to the counts), and with `--features trace`
  writes the row trace to `AVOCET_TRACE=<file.tsv>`.
- The row trace: feature `trace` of the `avocet` crate (Unix; `rustix`'s
  `CLOCK_THREAD_CPUTIME_ID`, no `unsafe` here), never in the core. On one thread the encoder
  runs `trace::Traced`, a `Schedule` that runs the core's steps in `Sequential`'s order and
  reads the clock per macroblock row for analysis and entropy coding, per picture for
  deblocking and half-sample planes, per frame for the lookahead. `Encoder::row_trace` and
  `Flush::row_trace` return the samples. The threaded drivers are not traced yet (step 12
  needs them). The encoder's choice of driver moved to `encoder/threading.rs`.
- Not done locally: the baseline stage table (samply, cycles) is a timing measurement and
  belongs on the hosted runners (23a.2).

Tests: `row_trace` (avocet, feature `trace`): the traced one-thread stream equals two frame
threads' at ultrafast, superfast and veryfast with B pictures and slices; every picture has
one analysis and one entropy sample per row, in order, one lookahead sample per frame, and
half-sample samples. Negative controls: T1 the traced schedule not settling a slice's QPs
(both tests fail); T2 analysis rows labelled one too high (the structure test fails); T3 no
half-sample sample (the structure test fails).

## 25.3 Step 3: pools

- Source frames: `SourceFrame::convert_into` converts into given storage (every sample written,
  padding included); `CoreEncoder::source_storage` hands out a recycled source's storage and
  `recycle_source` takes back a coded task's source once nothing holds it (planning's
  last-reference source included, when it is replaced). The `avocet` encoder converts each
  frame into `source_storage`, and the frame-thread driver recycles each reported picture's
  source.
- Half-sample planes: computed in bands of 16 padded rows whose 16-bit intermediate rows are
  kept (`CoreEncoder`'s `half_scratch`; the frame-thread publisher keeps its own), not a whole
  plane of them allocated per reference (2.1 MB at 720p). Bands are independent, so the planes
  are unchanged. The pool's threaded bands keep one per band as before.
- References built in their padded planes: `RefPicture::blank` is zeroed storage, and every
  reference, the first ones included, is constructed in spare or blank storage
  (`refill_samples`, then the schedule's half-sample planes). `RefPicture::new` is built the
  same way. The frame-thread driver no longer computes half-sample planes of a blank picture to
  make storage.
- Storage built on workers (frame threads): the analyser's and finisher's storage and the
  publisher's local reference are built on the worker that first uses them; the caller only
  pops spares or takes zeroed allocations.

Tests: `source_pool` (core): recycled source storage gives the fresh stream at ultrafast,
superfast and medium, with at most four source buffers for 16 frames; the banded planes with
dirty kept rows equal one band over the whole padded picture with fresh rows.

Negative controls: P1 `copy_padded` skipping the padding when the storage already looks
padded (a reused-storage shortcut): the recycled stream differs. P2 `recycle_source` dropping
the storage: 16 buffers for 16 frames, the bound fails. P3 the band's first two intermediate
columns not computed (stale kept entries read): the planes differ. Two weaker controls showed
what the tests cannot see and were replaced: a region never written in any frame (the
chroma plane, or the last row) stays zero in fresh and recycled storage alike, so it changes
both streams the same way; and kept rows of -7 vanish in rounding, hence 9000.

## 25.4 Gates for all three steps

Identity, run again with every encode started only below a 1-minute load of 40: each step
against its parent, the 24 cells at 1, 2, 4, 8 and 16 threads (NEON) and at one thread with
`AVOCET_SIMD=off`, identical; every thread count gives the one-thread stream; NEON equals
off. Step 2 with the trace on gives the trace-off streams. The workspace suite with all
features passes after step 3: 477 tests (470 before, 3 ignored).

## 25.5 Instructions per macroblock and peak resident set

`bench/instr.py`, 120 frames, one thread, NEON, minimum of 3 runs, every run started below a
1-minute load of 40 (`bench/results/instr.jsonl`). All three drivers read only the frames they
encode (the step-2 reader built into the parent's and step 1's code). Every step is within the
1 % gate; the streams' MD5s equal the base's.

| clip | preset | base | step 1 | step 2 | step 3 |
|---|---|---:|---:|---:|---:|
| fourpeople | ultrafast | 19981 | 20073 (+0.46 %) | 19994 (+0.07 %) | 20078 (+0.49 %) |
| fourpeople | superfast | 26135 | 26217 (+0.31 %) | 26169 (+0.13 %) | 26208 (+0.28 %) |
| parkrun | ultrafast | 43020 | 43048 (+0.07 %) | 43075 (+0.13 %) | 43148 (+0.30 %) |
| parkrun | superfast | 74338 | 74305 (-0.04 %) | 74387 (+0.07 %) | 74426 (+0.12 %) |
| pedestrian | ultrafast | 35537 | 35597 (+0.17 %) | 35545 (+0.02 %) | 35602 (+0.18 %) |
| pedestrian | superfast | 53664 | 53687 (+0.04 %) | 53780 (+0.22 %) | 53752 (+0.16 %) |
| sintel | ultrafast | 28186 | 28228 (+0.15 %) | 28182 (-0.02 %) | 28272 (+0.30 %) |
| sintel | superfast | 41666 | 41776 (+0.26 %) | 41735 (+0.17 %) | 41816 (+0.36 %) |

Peak resident set (`bench/memory_gate.py`, CLI, FourPeople 720p, ultrafast, one thread, 120
frames, median of 5, started below load 40; gate 45 MB): base 44.4 MB (43.7-49.2), step 1
41.7 MB (39.9-42.4), step 2 41.6 MB (38.6-41.9), step 3 32.2 MB (32.1-32.3). The
one-thread 720p gate of 23a.4 passes from step 1 on.

Gate negative controls: G1 the base driver with `AVOCET_SIMD=off` against the NEON baseline
(same streams): every cell fails, instructions up 58-66 %. G2 a wrapper script that encodes
twice and appends a byte: every cell fails on its stream; its count was the script's own
(macOS counts the process `time` starts), so `instr.py` now says the driver must be the binary
or exec it. G3 `memory_gate.py` on the base CLI with a 40 MB limit: fails (median 46.2 MB).
An earlier set of counts taken under load from other work (up to +2 % on a cell) was
discarded: the kernel's share of retired instructions grows with contention.
