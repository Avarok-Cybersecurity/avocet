# avocet: design

avocet is an independent H.264/AVC encoder written in Rust (MIT OR Apache-2.0). Its Rust
API is a drop-in replacement for the [`x264`](https://crates.io/crates/x264) crate
**0.5.0**, its command line accepts the commonly used subset of the `x264` CLI
**0.165.3222**, and it ships as a WebAssembly package for browsers and Node.js.

Status: design. Behaviour differences, row by row: [COMPAT.md](COMPAT.md). The
behavioural specification it is built from: [spec/](spec/README.md).

## Chapters

1. [The interface avocet matches](design/01-interface.md): the x264 0.5.0 surface item by
   item, the additive `ext` set, what cannot match and why; the CLI subset (supported,
   ignored with a warning, rejected) and exit codes; the WebAssembly API.
2. [Architecture](design/02-architecture.md): the four crates, the data flow, the core's
   seams (`CoreEncoder`, `FrameJob`, `EntropyWriter`), the module map with the data each
   module owns, the preset table, threads and the CLI's I/O boundary.
3. [Where the speed comes from](design/03-speed.md): x264's baseline on this machine, the
   mechanisms, predictions per headline workload, the stopping rule.
4. [Proof plan](design/04-proof.md): bit-exact conformance against two decoders, table and
   kernel tests, fuzzing, the loom model, the API drop-in crates, rate-control
   differentials, negative controls.
5. [Benchmark method](design/05-bench.md): pinned versions, cells, load gate, cold runs,
   JSONL result lines, generated reports.
6. [Build plan](design/06-plan.md): work packages WP1–WP9, their inputs, files, tests and
   done criteria, and which run in parallel.

## Decisions in one place

- **D1 Interface.** The crate root reproduces `x264` 0.5.0 item for item, so migration is
  `x264 = { package = "avocet", version = "0.1" }` and nothing else. Additions are
  methods on those types plus one module, `avocet::ext`; `Error` stays a unit struct and
  detail comes from `Setup::validate`.
- **D2 Reproducible output.** The bitstream is a function of parameters and input only.
  Thread count changes speed, never bits; slice count comes from an explicit parameter.
- **D3 No B-frames in the MVP.** Every `encode` returns its own frame: no delay, `dts ==
  pts`, POC type 2, `flush` empty. Realtime use needs exactly this. (Superseded for B pictures by design
  chapter 18 and for threads by D14; zerolatency keeps this behaviour.)
- **D4 Analysis is separate from entropy coding.** Mode decision uses static rate
  estimates and writes a complete `MbDecision`; the macroblock syntax (7.3.5) is written
  once, generic over `EntropyWriter`, with CAVLC and CABAC as its two implementations.
- **D5 One parameter source.** Every parameter value originates in the preset and tune
  tables (`params/presets.rs`, `params/tunes.rs`); `Params` has no `Default`. Presets keep
  x264's names and order, with avocet's own tool choices (ultrafast codes CABAC,
  one B picture and quarter-pel motion and is Main; x264's codes CAVLC and is Constrained
  Baseline. With `--tune zerolatency` avocet's is Constrained Baseline too).
- **D6 A pure core.** `avocet-core` is `no_std` + `alloc`, `forbid(unsafe_code)`, with no
  I/O, threads, clocks or logging. The `avocet` crate schedules its row and slice jobs
  (wavefront analysis, per-slice entropy coding, pipelined deblocking) and holds the only
  synchronisation, modelled in loom.
- **D7 Correctness is bit-exact reconstruction.** Over a parameter matrix, FFmpeg's decoder
  and OpenH264's decoder must both reproduce avocet's own reconstruction byte for byte;
  lossless output must equal the source.
- **D8 Inputs.** 4:2:0 8-bit (I420, YV12, NV12, NV21) natively; packed RGB/BGR/BGRA
  converted to 4:2:0 BT.709, because the `x264` crate's only example feeds RGB; every other
  layout and `HighDepth` return `Err` from `build`, never a panic.
- **D9 Interoperability choices follow x264** where a decoder, muxer or player can see
  them: SPS/PPS before every IDR with ids 0/0, VUI timing, automatic profile and level,
  start-code lengths, IDR every keyint without scene cuts, lossless as High 4:4:4
  Predictive with transform bypass, CRF < 1 meaning lossless.
- **D10 Speed is only ever claimed at equal quality.** Bitrate within ±2%, VMAF, PSNR-Y
  and SSIM beside every speed figure. If no workload reaches 2× x264 after the MVP and three
  optimisation rounds per workload, avocet does not ship. Losses are published.
- **D11 Clean room.** Inputs are the behavioural spec, the ITU-T H.264 standard (V16,
  06/2026) and permissive projects' documentation. No x264, FFmpeg codec or other GPL/LGPL
  codec source is read; FFmpeg, OpenH264 and x264 binaries are used as black boxes only.
  Design notes written from a reading of x264's source informed parts of the implementation
  (the macroblock pipeline and threading design, chapter 23 and its parts 23a and 23b); no
  x264 code was copied, and the licence is unchanged (NOTICE).
- **D12 SBIO everywhere.** The CLI reads through `Read`, writes through `Write`, and keeps
  parsing, clamping and reporting in pure functions; `main` is the only place with files,
  clocks and stderr.
- **D13 Native SIMD in one crate.** Hand-written NEON (aarch64) and SSE4.1/AVX2 (x86_64)
  kernels live in `avocet-simd`, the only crate with `unsafe` code, and there only in its
  `neon` and `x86` modules: each intrinsic body is a `#[target_feature]` function behind a
  safe wrapper, every `unsafe` block carries a `// SAFETY:` note, and loads and stores go
  through blocks whose extent is checked once against the slice. The ISA is chosen once
  (`Isa::from_env`, `AVOCET_SIMD=off|force|neon|neon-dot|sse4.1|avx2|avx512`, best tier first), and its kernel table is
  injected into `avocet-core` (`Kernels`, plain function pointers, shared read-only by every
  thread), which stays `forbid(unsafe_code)`. The portable kernels are the reference: each
  native kernel is differential-tested against them, CI runs the whole suite with each table
  the runner can build and with SIMD off, and Miri runs the kernel tests. Output is identical
  for every table. Design chapter 19 records the measurements.
- **D14 Frame threads, deterministic.** With more than one thread, several pictures are in
  flight; a macroblock row reads only reference rows that are final, because vertical
  vectors reach at most 64 samples down (`inter::MAX_DOWN_REACH`), and rate control plans
  each QP from the commits its fixed, rate-mode-chosen lag allows. Thread count still
  changes speed, never bits (D2). Output is delayed by the pictures in flight, as with
  x264's frame threads, except with zerolatency (and with a VBV), where the threads work
  inside each picture and every `encode` returns its own frame. The WebAssembly package
  stays single-threaded: threads there need Web Workers sharing one memory, which on
  `wasm32-unknown-unknown` means a standard library rebuilt with `atomics` and
  `bulk-memory` (a nightly-only `-Z build-std`), cross-origin isolation (COOP/COEP) in
  every embedding page, and a worker-spawning shim in place of `std::thread`. That is
  outside this work package; design chapter 20 records the plan.

## Fuzzing

The target in `fuzz/` runs for two minutes on every pull request and push and for half an hour every week
(`.github/workflows/fuzz.yml`), with overflow checks:

- `y4m_header`: any bytes as a Y4M file: no panic, and every frame holds the bytes that follow its line.

Not covered by a target: the encoder's parameters and pixels, the option strings, and the decoder; they have the unit, property and
conformance tests of [the proof plan](design/04-proof.md).
