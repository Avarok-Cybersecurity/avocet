# 20. Frame threads: record

Goal: with automatic threads, avocet faster than `x264 --threads auto` at equal quality,
by round 3's hull method (16.3), on the four clips at ultrafast and then superfast; the same
in WebAssembly against ffmpeg.wasm's multi-threaded core. The stream must stay a function of
parameters and input only (decision D2): byte-identical at every thread count.

## 20.1 Design: how the stream stays the same

Before this work the threads ran inside one picture at a time (chapter 15): a row
wavefront for the analysis, deblocking strips, half-sample bands and the lookahead, each
phase a `std::thread::scope`. Frame threads add several pictures in flight. Three things
would make a picture depend on timing, and each is removed:

1. **What a picture reads of its references.** A macroblock row may read a reference only
   where it is final. `MvLimits` now caps vertical vectors at `MAX_DOWN_REACH` = 64 samples
   down (quarter-sample value 255); every vector the search, skip and direct prediction can
   produce stays inside the limits, so macroblock row r reads luma rows no lower than
   16r + 15 + 64 + 3 (the six-tap filter) and the matching chroma rows.
   `inter::ref_rows_needed(r, rows)` turns that into the macroblock rows of the reference
   that must be final (r + 5, at most the picture's rows). `tests/frame_reach.rs` codes a P
   picture whose vectors reach the cap and analyses every macroblock again with the
   reference's rows from that bound on overwritten (luma, the three half-sample planes,
   chroma, the bottom border): the decisions must not change.
2. **Rate control.** A frame's QP may no longer depend on the bits of the frame just
   before it, which is still being coded. The controller now plans and commits by coding
   position with a lag fixed by the rate mode, never by threads (`ratecontrol/lag.rs`):
   none for CQP and CRF without a VBV (their QPs read no bits), 0 with a VBV (each frame
   needs the one before; frames are coded one at a time, with the in-picture threads), and
   `ABR_LAG` = 8 for ABR. Commits that arrive early are held, and frame n's plan applies
   exactly those of frames up to n - 1 - lag, so one thread (which commits at once) and 16
   (which commit late) plan the same QPs. ABR counts the frames planned but not yet applied
   at the bits their own predictor gives them at their planned QP; without that, a tight
   rate tolerance oscillated (the `rc` test `ratetol` turned red).
3. **Planning.** Keyframes, B-picture grouping, reference lists and each QP are decided on
   the caller's thread, in input and coding order. The core's `Context` (what every picture
   reads) is shared through `Arc`; a `FrameTask` is a planned picture with its lists as
   reference identities; planning keeps a DPB of identities (`Dpb<RefMeta>`).

The lookahead's costs are the core's `Context::cost` of the same frames, computed on the
pool, each job taking the previous frame's half-resolution picture from the one before it.

### The driver (`crates/avocet/src/frames/`)

- A persistent pool (`pool/workers.rs`): threads start with the encoder, jobs run in queue
  order. A job may wait only for jobs queued before it, so no wait can deadlock.
- An I or P picture is two jobs. The **analyser** waits, before row r, for each reference to
  have `ref_rows_needed(r)` rows final, analyses the row into a picture of its own (kept
  unfiltered, which is what the row below reads) and hands the row's samples and records to
  the **finisher**. The finisher copies them into the output picture, settles the row's
  QPs, deblocks the row above, publishes the rows now final, and only then entropy-codes,
  so the chain of pictures predicting from each other advances at the speed of the
  analysis.
- Publication (`frames/shared.rs`): k published rows mean luma and half-sample rows below
  16k and chroma rows below 8k are final. The producer builds the rows in a picture of its
  own (the half-sample band needs three luma lines past it), then copies them into the
  shared picture under a write lock and stores the count (`pool/progress.rs`): `Release` on
  the store, `Acquire` on the load. A waiter spins briefly and then sleeps on a condition
  variable; the producer takes the lock after each store before it wakes sleepers, so no
  wake-up is lost. Readers borrow the reference for one macroblock at a time. A producer
  that fails marks its count aborted and every waiter panics instead of hanging.
- A B picture (never a reference here) is queued once its later reference is complete, so
  it does not hold a thread while it waits, and is coded as `Sequential` codes it.
- Output is in coding order, delayed by the pictures in flight, as x264's frame threads
  delay it. With zerolatency (and with a VBV) the threads work inside each picture as
  before and every `encode` returns its own frame.
- The pool has twice as many threads as pictures in flight: a finisher waits for its
  analyser most of the time, so about one thread computes per picture.

## 20.2 Verification

- `rc_lag` (6 tests): the lag per mode; ABR plans independent of when commits arrive; CRF
  never waits; VBV plans each frame after the one before; a plan without its due commit
  panics. Negative controls: ABR applying commits as they arrive turns the delay test red;
  ABR ignoring the frames in flight turns `rc::ratetol` red.
- `frame_reach`: negative control, `ref_rows_needed` one row short: macroblock 1 of row 0
  reads a row it may not.
- Thread invariance: every cell of `thread_invariance*` at 1, 2, 4, 8 and 16 threads, and
  `frame_threads` (CQP, CRF, ABR, VBV; I, P, B; IDR periods of 7 and 250; 1 and 3 slices;
  1 to 3 references; ultrafast, superfast, veryfast; vectors at the reach): byte-identical
  streams and reconstructions, both decoders bit-exact. Negative controls: waiting six rows
  short, and publishing a row early, each change the stream at 2 or 4 threads.
- Loom (`tests/loom_progress.rs`, three preemptions): consumers never read an unpublished
  row, no wake-up is lost, an aborted producer wakes its waiters. Negative controls:
  `Relaxed` store and load (a stale row is read), a wait one row short (a row is read
  before it is written), the wake-up without the lock (a lost wake-up, loom reports a
  deadlock). An acquire load in the sleeping path with `SeqCst` stores also lost a wake-up
  in the model, which is why the sleeper checks under the lock.
- zerolatency on four threads returns every frame from its own call (control: frame threads
  under zerolatency return nothing from the first call).
- Identity cells (`bench/wp9-identity.sh`, 24 cells): 22 equal `main`; pedestrian superfast
  QP 22 and veryfast QP 30 change, from the vector cap (a cap of 128 kept all 24 but leaves
  a longer chain between pictures). Every cell at 8 threads equals 1 thread.

## 20.3 Measurements

(filled from `bench/results/mt-scaling.jsonl`)

## 20.4 WebAssembly

The package stays single-threaded (decision D14). Threads in a browser or Node need Web
Workers sharing one `WebAssembly.Memory`. On `wasm32-unknown-unknown` that requires the
standard library rebuilt with the `atomics` and `bulk-memory` target features, which the
prebuilt standard library for the target does not have: a nightly toolchain and
`-Z build-std`, against the pinned stable toolchain. Pages must also be cross-origin
isolated (COOP/COEP headers) for `SharedArrayBuffer`, and `std::thread::spawn` does not
exist there, so the pool would need a worker-spawning shim. The plan, when a stable
toolchain can build the target with atomics:

1. a second, threaded wasm module beside the two single-threaded ones (scalar and simd128),
   loaded only where `crossOriginIsolated` is true;
2. the frame driver's pool behind a small spawner trait, with Web Workers as the second
   implementation; the progress count and the locks are already std atomics and locks,
   which `atomics` makes real in wasm;
3. the same invariance tests in Node and the browsers, against the single-threaded module's
   streams.
