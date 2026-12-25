# 25. Record: batch A of the macroblock pipeline (steps 1-3 of 23b.3)

Design: [23](23-mb-pipeline.md), budgets [23a](23a-mb-budget.md), steps [23b](23b-mb-steps.md).
All three steps leave every stream byte-identical. Measured on an M3 Max (macOS) under heavy
load from other work (1-minute load 40-120), which moves no figure here: instruction counts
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

Memory (CLI, FourPeople 720p, ultrafast, one thread, 120 frames, median of 5 runs of
`/usr/bin/time -l` on macOS): 45.8 MB before (7 runs, 44.0-48.9), 42.5 MB after (40.2-43.2).
macOS's figure moves by a few MB from run to run; the gate itself is GNU time on ubuntu.

Negative controls (each restored by rewriting the file, mtime bumped, `git diff` checked):

- N1: `run_all` without the per-task `prune` (pruning after the batch only): both B-picture
  tests fail, 3 against 2.
- N2: `prune` ignoring the pending tasks' lists: `p_pictures_keep_their_reference_and_the_next`
  panics, "a listed reference is stored" (a P picture's own reference was retired by its
  planning).
