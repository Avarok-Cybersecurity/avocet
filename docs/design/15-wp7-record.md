# 15. WP7 record: threads

WP7 (06-plan §6.2) makes the `avocet` crate encode on several threads without changing a
byte of the stream (decision D2). The core stays `no_std`, starts no thread and has no
`unsafe`; it gains the parts of a picture as pure functions and a `Schedule` seam, and
the `avocet` crate's `Pool` runs those parts on threads:

- **analysis**: a row wavefront, macroblock (x, y) after (x + 1, y − 1) (6.4.11);
  slices run side by side, since a slice's first row reads nothing above it;
- **entropy coding** of each slice, row by row right behind the analysis (by whichever
  worker finishes a row while the slice's coder is free), the rest beside **deblocking**,
  itself a row wavefront in the order 8.7 needs;
- the **lookahead** costs (`ratecontrol::frame_cost`), a row wavefront of
  half-resolution blocks;
- the new reference's **half-sample planes**, in bands of rows.

`Setup::threads` / `--threads` (0 = automatic: the hardware threads, at most 8, see
Defaults below) selects it;
1 thread is the core's `Sequential` schedule. `avocet-wasm` drives the core directly and
stays single-threaded. `--sliced-threads` sets the slice count to the thread count (COMPAT
C36), and then overrides `--slices`.

## 15.1 Design

### The seam (core, `encoder/schedule.rs`, `encoder/job.rs`)

`trait Schedule { code, half_planes, frame_cost }`. `code` gets a `PictureJob` (everything
read-only a picture's coding needs: geometry, SPS/PPS, analysis and inter parameters,
source, frame kind, QP and AQ offsets, slices, deblocking settings) and fills the
reconstruction, the per-macroblock decisions and the coded slices. `PictureJob` offers
the parts: `mb_ctx`, `analyse` and `store` per macroblock, `settle` / `settle_after`
(the QP of macroblocks without mb_qp_delta, which depends only on the macroblocks before
them), `slice_coder` (a `SliceCoder` that takes a slice's macroblocks as they become
available) and `write` per slice, `deblock_mb` per macroblock into any picture
whose rows are laid out from a given `y0`; `code_slice` and `deblock_picture` are those
parts in order. `inter::interp::half_planes_band` computes any band of rows of the
half-sample planes; `ratecontrol::block_cost` one lookahead block given its left and top
neighbours' vectors. `Sequential` runs everything in order and is the reference.

One change was needed in existing code for the parts to run on a worker's own data:
`analysis::neighbours::mb_a_b` and `MotionNb::gather` now index relative to the **end**
of the decisions slice they get (A = n − 1, B = n − w, C = n − w + 1, D = n − w − 1) instead
of from macroblock 0. Every existing caller passed a prefix ending at the current
macroblock, so nothing changes for them, and a worker can pass a window of 2w records:
the row above, then its own row so far. `SliceCoder` takes the slice's own decisions
for the same reason.

### The pool (`crates/avocet/src/pool/`)

| File | Phase |
|---|---|
| `wavefront.rs` | `Wavefront<W>`: rows claimed in order by `fetch_add`; per row a progress counter; per column W edge words. `Shape { reach, lag }`: column c reads the row above up to c + reach, and a column's words are final `lag` columns later. `ANALYSIS` (1, 0), `DEBLOCK` (0, 1), `LOOKAHEAD` (0, 0) |
| `sync.rs` | The facade: `loom` atomics and `yield_now` under `cfg(all(loom, test))`, `std` (and a spin, then `yield_now`) otherwise |
| `analyse.rs` | Each worker analyses its rows into its own full-size picture. Edge words: the row's last line (16 luma, 8 + 8 chroma samples) per column; the records cross through write-once `OnceLock` cells, set before the edge that announces them |
| `deblock.rs` | Each row is filtered in a private strip (8 lines above + 16, chroma 4 + 8), from whichever worker picture analysed it. Edge words: the 4 last luma and chroma lines per column, final once the macroblock to its right is filtered (the vertical edge of x + 1 changes the last columns of x). The strip's band goes back to the picture: luma [16r − 4, 16r + 12), chroma [8r − 4, 8r + 4) (first and last rows to the picture's edges) |
| `entropy.rs` | One `SliceCoder` per slice behind a mutex. A worker that finishes a row `try_lock`s its slice's coder and codes every ready row (a row is ready when its last record is set); a busy coder is left to its holder. No thread waits for entropy coding; the deblocking phase's workers first finish what is left |
| `mod.rs` | `Pool: Schedule`: lookahead, then analysis (with entropy), settle, deblocking (with the rest of entropy), half-pel planes |
| `halfpel.rs` | Bands of at least 16 rows, one per worker |
| `lookahead.rs` | Edge word: the block's vector; the costs are summed as integers, so their order does not matter |

Within a wavefront, publication is the hand-over: the edge words are stored `Relaxed`,
then the progress counter with `Release`; the consumer loads the counter with `Acquire`
before reading the words (and the analysis records' `OnceLock` cells, set before the
counter moves). Entropy coding reads those cells through `OnceLock`'s own ordering, and
the slice coders, the worker pictures and the output bands are handed out by mutexes.
A worker that panics marks the grid aborted (a drop guard), and every waiter panics too;
`on_threads` re-raises the first panic on the encoding thread.

### Why the stream cannot change

Every part is the core's own function, given the same inputs as `Sequential` gives it:
the analysis of (x, y) reads the constructed samples of the line above and of its own row
to the left, and the records of A, B, C, D, all final when it runs (the wavefront waits
for them); deblocking of (x, y) sees the samples `deblock_picture` would see at that
macroblock (the strip holds the row above as filtered up to (x + 1, y − 1), which is all
8.7 lets reach it); entropy coding reads settled decisions only; half-pel bands and
lookahead blocks are pure functions of finished data. `conformance::thread_invariance`
checks the bytes (15.3), and against the build before WP7 the streams are also unchanged
(15.3).

### Deviations from design 2.6, and why

1. **One `std::thread::scope` per phase, not per `encode` call.** The core's driver runs
   between the phases (keyframe decision after the lookahead, the VBV re-encode loop,
   the reference update), and the parts borrow data the driver creates inside the call;
   a scope opened around `encode_frame_with` cannot lend its workers data that does not
   yet exist when it opens. A single scope would need the jobs to own their inputs: the
   persistent-pool variant 2.6 assigns to WP9 when spawning costs more than 2 % (15.6).
2. **Entropy coding runs row by row, not slice by slice** (2.6 has `EntropySlice(s)` once
   all rows of s are analysed). With one slice, the default, a whole-slice job starts
   only when the picture is analysed and runs alone on one thread: in the first version
   (whole slices, beside deblocking) it was 40 % of the encoding thread's time at 8
   threads. Coding rows as they are analysed hides it behind the analysis: at 8 threads and one
   slice, 57.7 → 68.8 fps at ultrafast and 25.8 → 36.3 at veryfast (15.7, commit
   e732b7a).
3. **Deblocking starts after the analysis phase** instead of row by row behind it: it
   reads the worker pictures, which the analysis phase still writes; a joint wavefront
   would need the two phases' strips to share rows. Its own wavefront keeps it parallel;
   joining the two is left for WP9 (15.9).
4. **The lookahead is threaded,** which 2.6 does not list: profiling the first
   version (analysis wavefront only) at 8 threads showed the lookahead (`frame_cost` and
   `LowRes::new`) as 24 % of the encoding thread's time, all serial.

### Defaults

**Threads, automatic: the hardware threads, at most 8** (`ext::AUTO_THREADS_MAX`,
`Threads::count`, the one rule for API and CLI). Measured (15.7): with one slice, 8
threads beat 16 by 23 % (1080p ultrafast, 68.8 against 56.1 fps), 36 % (720p ultrafast,
208 against 153) and 4 % (1080p veryfast); the three-run sweep over 8, 10, 12 and 16
threads (`wp7-auto-2026-12-23.jsonl`) puts the best at 8 or 10 everywhere and 16 last or
level. With 4 or 8 slices, 8 and 16 threads are within 12 % either way. Two causes, both
growing with the thread count: each phase starts its workers (15.6: 106 µs per phase at
16 threads, 58 µs at 8), and a wavefront advances at its slowest row, so a row on one of
the machine's four efficiency cores, or preempted by the other load (5-6) on it, holds
up every row below it. A persistent pool (WP9) removes the first; the cap should be
measured again then. Previously auto was `available_parallelism` (16 here).

**Slices: 1** (unchanged; x264's default). At 8 threads slices no longer buy speed:
1080p ultrafast 68.8 fps with 1 slice against 66.4 / 67.6 with 4 / 8, veryfast 36.3
against 35.8 / 36.4, while they cost 1.5 % / 2.8 % bits at ultrafast and 1.5 % / 2.9 % at
veryfast (CRF 23, PSNR-Y within 0.004 dB). Before the analysis wavefront, slices were
the only parallel analysis there was: 1 slice gained 1.13x from 4 threads, 8 slices
3.9x at 8 threads (rough runs, load ~12). `--slices` and `--sliced-threads` remain for
whoever wants them (for example to parallelise beyond 8 threads).

## 15.2 Running the checks

As 7.1 and 11.1, plus the loom model, which needs `--cfg loom` and its own target
directory (otherwise the flag rebuilds the whole workspace into the main one):

```
RUSTFLAGS="--cfg loom" CARGO_TARGET_DIR=target/loom \
  cargo test -p avocet --test loom_wavefront --release
```

CI runs it after the test step (`.github/workflows/ci.yml`).

## 15.3 Results

Run on 2026-12-23 with `AVOCET_MEDIA_DIR` set, `--test-threads 4` and
`CARGO_BUILD_JOBS=4`, on wp7 (`bd6ebbc`). The workspace passes 363 tests in 76 suites
with 3 ignored (the minutes-long rate-control accuracy runs, as before), plus the loom
model (3 tests, 15.5). fmt, clippy `-D warnings`, the file-length check and `--locked`
are clean.

| Suite | What it shows |
|---|---|
| harness `conformance::thread_invariance` | The I matrix sample (odd cells under CABAC) at 1, 2, 4 and 16 threads: stream and reconstruction identical to 1 thread, and decoded byte for byte to the reconstruction by FFmpeg and OpenH264 |
| harness `conformance::thread_invariance_p` | Every third cell as a 6-frame P stream (keyint 30, 2 references, CABAC on even cells, p8x8 on odd ones): the same at 1/2/4/16 threads, both decoders bit-exact |
| harness `conformance::thread_invariance_clips` | The four clips at full size, 8 frames, CRF 23: ultrafast with 1 or 4 slices, veryfast with 8 or 3, the fourth clip under VBV 3000/1500: the same at 1/2/4/16 threads, both decoders bit-exact |
| core `interp::halfpel_bands_equal_whole_planes` | Any split into bands (1 row, odd bands, halves) gives the whole planes |
| avocet `pool::tests::lookahead_costs_match_the_core` | The pool's lookahead costs equal `frame_cost` on three panned frames at 2, 4 and 16 threads |
| avocet `loom_wavefront` (3 shapes) | 15.5 |
| CLI `tools::sliced_threads_slices` (changed) | `--sliced-threads --threads 4` gives 4 slices, also over `--slices 2`; `--threads` alone adds none; automatic threads are 8 of 16 and 3 of 3 |
| `compat/x264-api` `ext::threads_never_change_the_bits` (changed) | `Threads::count`: Auto on 16 is `AUTO_THREADS_MAX`, on 0 is 1; Fixed is itself |

Against the build before WP7 (`a154fed`), 1080p pedestrian, 20 frames, CRF 23, ultrafast
and veryfast, 1 and 4 slices, 1/4/16 threads: all twelve streams of `bd6ebbc` are
byte-identical to that build's. In the scaling run (15.7), the six thread counts of each
preset and slice count gave one stream (`same_stream_as_first_thread_count`).

## 15.4 Negative controls

The tests were committed before the code they test (7de5771, d896697), except
`lookahead_costs_match_the_core`, written after its control showed that the invariance
tests could not see a wrong lookahead (it needs the pool's private `Lookahead`, which
did not exist yet). Each control was applied with a scripted edit (its marker counted to prove it
applied), run, and reverted by rewriting the file from a saved copy (`cmp` clean, mtime bumped so
cargo rebuilt it).

| Check | Break | Result |
|---|---|---|
| `thread_invariance_clips` | deblocking ignores the edge words from the row above | red: 649 877 against 150 080 bytes |
| `thread_invariance_clips` | half-pel band computed one row shifted | red: 152 052 against 150 080 bytes |
| `thread_invariance_clips` | coded slices sorted in reverse | red (veryfast, 8 slices) |
| `thread_invariance_clips` | analysis drops the luma line from the row above | red: 155 923 against 150 080 bytes (ultrafast, 1 slice, 2 threads) |
| `thread_invariance_clips` | analysis ignores the record of the macroblock above | red: 150 278 against 150 080 bytes |
| `thread_invariance_clips` | lookahead ignores the vector of the block above | **green**: the costs moved (1 339 169 → 1 341 851 inter SATD on the synthetic frames) but crossed no QP step in 8 frames. Hence the direct check below |
| `pool::tests::lookahead_costs_match_the_core` | the same break | red: inter 1 341 851 against 1 339 169 |
| `interp::halfpel_bands_equal_whole_planes` | the b1 halo one row short below the band (`band.end + 2`) | red (out-of-bounds read of the missing row, interp.rs:78) |
| loom | progress store `Relaxed` | red: "(2, 0) ran before (1, 1) was done" (the deblocking shape, which loom reached first; the failure aborts the run) |
| loom | progress load in `wait` `Relaxed` | red: same |
| loom | `wait` one column short | red in all three shapes |
| `thread_invariance_clips` | streaming entropy settles every row as if it started the slice | red (mb_layer.rs:71) |
| `thread_invariance_clips` | a row counts as ready when its first record is set, not its last | red: a record read before it was set ("set before the row's last") |
| `cli::sliced_threads_slices` | automatic threads before the cap (the test committed first, d896697) | red: `Fixed(16)` against `Fixed(8)` |

## 15.5 Loom

`crates/avocet/tests/loom_wavefront.rs` includes `pool/sync.rs` and `pool/wavefront.rs`
by path and models two workers and the frame thread over a 3 x 3 grid, once per shape
(`analysis_shape`, `deblock_shape`, `lookahead_shape`). Each column's value is computed
from the value the row above published for it; the checks: no column starts before the
column of the row above that its shape waits for has been processed (above-right for
analysis and deblocking, above for the lookahead); every value equals the sequential
one; every row is acknowledged exactly once; the frame thread's joins return after all
of them; the queue is empty after; and no interleaving deadlocks (loom fails on one).
Loom 0.7.3 with `preemption_bound = Some(3)`: 7 s for the three models in release
(unbounded, one model ran for more than 7 minutes without finishing; a bound of 2 took
1 s). Green; the controls in 15.4 turn it red.

## 15.6 Spawn overhead

`std::thread::scope` spawning n − 1 threads that return at once, joined
(`wp7-scope-cost-2026-12-23.jsonl`, median of 2000, load 4.7): 18.5 µs at 2 threads,
30.1 at 4, 58.1 at 8, 105.5 at 16. A P frame opens four scopes (lookahead, analysis,
deblocking with entropy, half-pel planes). Against the frame time at 720p ultrafast
(`wp7-spawn-720p-2026-12-23.jsonl`, fourpeople, 120 frames, CRF 23, 1 slice, median of 3):

| Threads | fps | Frame time | 4 scopes | Share |
|---|---|---|---|---|
| 1 | 48.5 | 20.6 ms | — | — |
| 2 | 81.8 | 12.2 ms | 74 µs | 0.6 % |
| 4 | 142.9 | 7.0 ms | 120 µs | 1.7 % |
| 8 | 208.1 | 4.8 ms | 232 µs | 4.8 % |
| 16 | 152.7 | 6.5 ms | 422 µs | 6.4 % |

Above 2 % from 8 threads, so by 2.6 the per-frame scopes give way to a persistent pool:
WP9's (2.6 assigns it there). That pool needs jobs that own their inputs (`Arc`), since
the parts borrow data the driver creates between phases (15.1, deviation 1). The
measured share is a floor: it leaves out waking a worker that then waits for work.

## 15.7 Scaling

`pedestrian_area_1080p25_300f.y4m`, 120 frames, CRF 23, release build, the CLI's own
fps (y4m reading included, as x264's), one run per cell, every run started at load ≤ 6
(started 4.9-6.0, ended ≤ 7.0; `wp7-scaling-1080p-2026-12-23.jsonl`, avocet `e732b7a`).
"16*" is the previous automatic count (all 16 hardware threads); automatic is now 8.

| Preset | Slices | kbit/s | PSNR-Y | 1 | 2 | 4 | 8 (auto) | 16 | 16* |
|---|---|---|---|---|---|---|---|---|---|
| ultrafast | 1 | 15 757 | 41.670 | 13.3 | 24.1 | 43.0 | **68.8** | 56.1 | 64.7 |
| ultrafast | 4 | 16 001 | 41.669 | 13.2 | 23.9 | 42.3 | 66.4 | 64.8 | 67.3 |
| ultrafast | 8 | 16 197 | 41.666 | 13.3 | 23.7 | 42.8 | 67.6 | 69.5 | 69.3 |
| veryfast | 1 | 13 910 | 41.681 | 5.9 | 11.3 | 21.2 | **36.3** | 34.8 | 36.7 |
| veryfast | 4 | 14 113 | 41.680 | 6.0 | 11.1 | 20.9 | 35.8 | 32.1 | 39.7 |
| veryfast | 8 | 14 316 | 41.679 | 5.9 | 11.1 | 20.9 | 36.4 | 36.6 | 41.2 |

(16 and 16* are the same configuration run twice; their difference is this machine's
noise at 16 threads under the other load, which is itself part of why auto stops at 8.)

Speed-up of 8 threads over 1, one slice: 5.2x ultrafast, 6.2x veryfast. Before the
streaming entropy (`b36946c`, the `-b36946c` files) the same cells were 57.7 and 25.8 fps.

x264 0.165 on the same machine and clip (CRF 23; spec 06 and
`~/avarok/avocet-bench-scout/scout.jsonl`, load ≤ 6):

| Preset | x264, 1 thread | x264, auto | avocet, 1 thread | avocet, auto (8) | avocet / x264, auto |
|---|---|---|---|---|---|
| ultrafast | 84.7 (spec 06) / 105.3 (scout) fps, 10 334 kbit/s, 39.71 dB | 383 (spec 06) / 919 (scout, 24 threads) | 13.3 | 68.8 | 0.18 / 0.07 |
| veryfast | 35.7 / 36.7 fps, 4 209 kbit/s, 40.10 dB | 338 / 311 | 5.9 | 36.3 | 0.11 / 0.12 |

x264 scales 8.7x (ultrafast) and 8.5x (veryfast) with 24 frame threads; avocet 5.2x
and 6.2x with 8 threads and no frame threads. The gap at one thread (8x, 6x) is the
core's per-thread speed, WP9's subject; this build predates WP9's kernels. At CRF 23
avocet also spends 1.5x (ultrafast) and 3.3x (veryfast) x264's bits for 2.0 / 1.6 dB
more PSNR-Y: rate control (WP4) maps CRF differently, so these rows compare speed, not
efficiency.

## 15.8 Shared files changed

| File | Change |
|---|---|
| `avocet-core/src/analysis/neighbours.rs` | `mb_a_b` and `MotionNb::gather` index from the end of the decisions slice (same results for every existing caller) |
| `avocet-core/src/deblock/row.rs`, `deblock/mod.rs` | `deblock_mb` (one macroblock, rows from `y0`) split out of `deblock_picture`'s loop; the body kept at its indentation (in a bare block) so WP9's edits to it merge |
| `avocet-core/src/inter/interp.rs` | `half_planes_band`; `half_planes` calls it for the whole plane; `RefPicture::refill` renamed `refill_samples` and no longer computes the half planes (the schedule does) |
| `avocet-core/src/frame/plane.rs` | `Plane::data_mut` (identical to WP9's) |
| `avocet-core/src/ratecontrol/lowres.rs`, `ratecontrol/mod.rs` | `block_cost`, `BlockCost`, `LowRes::blocks`, `LowRes::costs`; `frame_cost` now loops over `block_cost` (WP9 edits `new` and `block`, other functions) |
| `avocet-core/src/encoder/{core,drive,frame,mod,slice}.rs`, new `job.rs`, `schedule.rs` | The schedule seam; `CoreEncoder` keeps a `decisions` buffer; `encode_frame_with`; `SliceCoder` replaces `slice::write` |
| `avocet-core/src/entropy/writer.rs` | Doc comment only |
| `avocet/src/ext.rs` | `AUTO_THREADS_MAX`, `Threads::count` (additive) |
| `avocet/src/encoder.rs`, `lib.rs`, `Cargo.toml` | The pool behind `Setup::threads`; `loom` as a `cfg(loom)` dev-dependency and the `cfg(loom)` lint allowance |
| `avocet-cli/src/{run,plan}.rs` | `--sliced-threads` overrides `--slices`; automatic threads through `Threads::count` |
| `.github/workflows/ci.yml` | A loom step after the tests |
| `docs/COMPAT.md` | C35: automatic threads at most 8 |

No change to `EntropyWriter`, `MbType`, `Params` or the presets.

## 15.9 Notes for later work packages

- **Merging with WP9.** Both branches change `deblock/row.rs` (WP9 the filter body, WP7
  the loop around it: re-indent nothing, move WP9's body into `deblock_mb`, replace
  `16 * my` / `8 * my` with `y0` / `y0 / 2` in edge rows), `inter/interp.rs` (WP9 the
  filter loops, WP7 the band split), `encoder/core.rs` and `encoder/frame.rs` (both add a
  `decisions` buffer to `CoreEncoder`: keep one), `ratecontrol/lowres.rs` (different
  functions) and `frame/plane.rs` (the same `data_mut`). With WP9's ultrafast
  without deblocking (`job.deblocks()` false), the deblocking phase only gathers the
  rows from the worker pictures into the reconstruction (the strips filter nothing); a
  plain parallel row copy would do that for less.
- **Persistent pool (WP9, 2.6).** Spawning is 4.8 % of a 720p ultrafast frame at 8
  threads (15.6). With a pool, re-measure `AUTO_THREADS_MAX`.
- **Remaining serial work** at 8 threads (sampled, 1080p ultrafast): `LowRes::new`
  (half-resolution copy and histogram, ~6 % of the encoding thread before the lookahead
  was threaded), AQ offsets where on, the rate-control and NAL bookkeeping, y4m reading.
  `LowRes::new` and `aq::offsets` split into row bands like the half-pel planes.
- **Deblocking behind the analysis.** A joint wavefront (deblock row r once rows r and
  r + 1 are analysed) would remove the deblocking phase's start-up and tail; it needs the
  analysis to write its final rows into one picture (or the deblocking strips to read
  across worker pictures, as they already do row by row).
- **Frame-level parallelism** (x264's frame threads) is not used: P frames read the
  previous reference's half-pel planes and the rate controller's state, so overlapping
  frames would need the motion search limited to rows already reconstructed and the
  rate control to decide QPs before the previous frame's size is known. That is how x264
  reaches 8.7x, and it is a decision (D2 holds only if QPs do not depend on timing).

## 15.10 After WP9 rounds 1-2

`origin/main` (`45d3df6`, WP9 #12) merged into wp7 (`f53b0b7`). Conflicts as 15.9
expected: one `decisions` buffer (WP7's); the picture loop stays the `Schedule` call;
WP9's deblocking body is `deblock_mb`'s, which computes `EdgeMb` for the macroblock and
its left and upper neighbours on each call instead of WP9's row cache (deblocking runs
per macroblock on threads). With the loop filter off, as in WP9's new ultrafast row, the
pool's deblocking phase is now a plain parallel row copy from the worker pictures
(`pool/copy.rs`); control: copying Cr for Cb turns `thread_invariance_clips` red
(254 932 against 147 505 bytes).

Checks on `f53b0b7`: the workspace passes 369 tests in 78 suites, 3 ignored; loom 3/3;
`avocet-wasm` builds (`npm run build`), its Node tests pass 79/79 and its Rust tests 5/5.
Against `45d3df6`, 1080p pedestrian, 12 frames, CRF 23, ultrafast, veryfast and medium,
1 and 4 slices, 1/4/16 threads: all 18 streams byte-identical.

The new ultrafast row, 1080p pedestrian, 120 frames, CRF 23, 1 slice, median of 3 runs
started at load ≤ 6 (`wp7-ultrafast-after-wp9-2026-12-23.jsonl`). The first pass's
8-thread runs spread from 72 to 123 fps, so 8 and 16 threads were run five more times
each, alternating, every run started at load ≤ 6; those medians are the ones shown:

| Threads | 1 | 2 | 4 | 8 (auto) | 16 |
|---|---|---|---|---|---|
| fps | 27.7 | 50.9 | 86.6 | 126.0 | 87.0 |

16 994 kbit/s, PSNR-Y 42.008 dB, the same stream at every count. 8 threads: 4.5x one
thread, and 0.33x of x264's 383 fps (spec 06, threads auto). 16 threads are 31 % slower
than 8, which keeps the cap of 15.1.
