# 22. Benchmarks on GitHub-hosted runners

The speed figures in chapters 16 to 20 were measured on one desktop machine (an Apple M3 Max)
that other work shared. This chapter describes the workflow that measures the same thing on
GitHub-hosted runners, where anyone can rerun it: `.github/workflows/bench.yml` and the
scripts in `bench/ci/`.

## 22.1 What runs

| Suite | Job | What it measures |
|---|---|---|
| hull-1t | `hull-1t <mode> <group> (<runner>)` | The equal-quality hull of 16.1, one thread, native: quality sweeps of both encoders on the runner, then the matched cells timed |
| hull-wasm | `hull-wasm <node\|chromium> <group> (<runner>)` | The same matched cells in Node and in Chromium (one job per runtime, each timing both encoders): avocet's wasm package (simd128) against ffmpeg.wasm's libx264 (`@ffmpeg/core`, one thread) |
| mt | `mt <mode> <group> (<runner>)` | Native threads: 1, 4 and 16 for both encoders, and each encoder's automatic count as a reference; avocet ultrafast, superfast and veryfast, x264 ultrafast to faster |
| wasm-mt | (a line in the mt job) | Not available: avocet's wasm package is single-threaded (20.4). The suite records that and nothing else |

Runners: `ubuntu-24.04` (x86_64, 4 vCPU; avocet takes its AVX2 and SSE4.1 kernels) and
`macos-15` (arm64, 3 vCPU; NEON). Each suite is one job per runner (hull-wasm one per runner and
runtime). The quality sweep runs once per runner, in the hull-1t job; the other jobs download it.

Triggers: `workflow_dispatch` (inputs: the suites and the rounds), and a push to a branch named
`bench/**`, so the workflow can run on any commit before it is on `main`. Pull requests and
pushes to `main` do not run it. A branch whose name contains `smoke` runs one clip
per group (marked `smoke` in `bench/ci/clips.json`) and one round, to check the workflow itself;
its numbers are not results.

## 22.2 Method

The hull is round 3's (16.1 and `bench/wp9r3_report.py`, whose functions the report imports):

- **Clips.** The 120-frame cuts of the clips in `bench/ci/clips.json` (docs/bench/clips.md:
  sources, licences, targets, the held-out subset): spec 07's four, screen content, talking heads,
  POV sport, one 4K clip and a generated screen share (`bench/ci/gen_screen.py`). Each other cut
  is the source's y4m header and the frames used, fetched with HTTP range requests from media.xiph.org (`bench/ci/fetch_clips.py`, spec 07's method), checked
  against its SHA-256 in the list and cached. Clips run in groups (spec07, wide, 4k, screen), one
  set of jobs per group, so no job runs long; held-out clips are reported in their own table.
- **Sweeps on the runner.** Both encoders are swept on each runner: the runner's x264 is not the
  one earlier chapters used. Per clip and preset, the CRF within 2 % of the clip's target bitrate
  (bisected), then three points (CRF and CRF -/+ 3), each scored by one libvmaf pass (PSNR-Y,
  VMAF, SSIM). avocet's matched stream must decode in FFmpeg to avocet's reconstruction.
- **The matched CRF** is within 2 % of the target bitrate. An encoder's rate can jump between
  neighbouring CRFs with the target inside the jump (x264 veryfast with `--tune psnr` on parkrun:
  31697 or 34156 kbit/s around 33103). Nothing is timed off target: if the search tried two CRFs
  whose rates bracket the target, the cell is swept, timed and (for a differing stream) scored at
  both, and fps and every quality metric are interpolated linearly in log rate to the target
  (peak memory takes the larger of the two). The report marks such a cell "b" and lists both
  points. With no bracket the cell fails. The rule is the same for both encoders
  (`bench/ci/bracket.py`; unit tests in `bench/ci/test_bracket.py`).
- **A target an encoder cannot reach.** If avocet's rate at CRF 51 is still above the target
  (Shaky_Baseball at ultrafast: 21385 kbit/s against 18860.6), the cell is recorded as "cannot
  reach the target: floor N kbit/s at CRF 51" with the stream's bytes by NAL type, counted as a
  loss in every context the suites time, and the sweep goes on to the next preset. The target is
  not moved. An x264 cell that cannot reach it fails the sweep: the hull needs x264's whole preset
  curve.
- **Quality at the target** is the sweep's three points interpolated linearly in log bitrate.
- **The hull ratio** is avocet's speed over x264's speed at avocet's quality plus the tolerance
  (0.1 dB PSNR-Y, 0.5 VMAF), interpolated along x264's preset curve; the slower of the PSNR-Y
  and VMAF bounds applies. "<uf" marks an avocet row below x264 ultrafast's quality (an upper
  bound, never a pass); ">" a row above x264 faster's (a lower bound).
- **Streams.** Every timed avocet stream, native at any thread count and wasm, must equal the
  one-thread sweep's (SHA-256); the report fails otherwise. x264's stream changes with frame
  threads, and ffmpeg.wasm's libx264 is another x264 build than the runner's CLI: such a stream
  is scored once and moved to the target bitrate along the CLI sweep's local slope
  (`bench/ci/quality.py`); the report prints how far its bitrate was from the target.

### Like-for-like modes

Each encoder's preset defaults are not like for like: x264 ultrafast turns adaptive quantisation
(AQ) off and the faster presets turn it on, and AQ trades PSNR for perceived quality. So every
suite runs in three modes (`bench/ci/common.py` `MODES`; one job per mode), each with its own
sweep, and a clip counts as **won** only if avocet is faster at equal quality in both judged modes,
with the same preset:

| Mode | x264 | avocet | Judged on |
|---|---|---|---|
| aq | `--aq-mode 1` (also where the preset's default is 0) | `--aq-mode 1` | VMAF and XPSNR-Y (FFmpeg's `xpsnr` filter, luma) |
| psnr | `--tune psnr` (AQ and psy off) | `--aq-mode 0` | PSNR-Y |
| default | preset defaults | preset defaults | PSNR-Y and VMAF; a reference, never counted alone |

Turning AQ off is never banked as a speed win by itself: the psnr mode turns it off on both sides
and judges on the metric AQ costs. wasm runs every mode the tree's harness can express
(`bench/ci/common.py` `wasm_modes`): a wasm package with AQ options (`bench/wasm/cell.mjs`
`aq-mode=N`) runs all three, with FFmpeg's `-aq-mode` and `-tune psnr` for ffmpeg.wasm's libx264;
an older package runs the default mode only.

### Uncertainty

Short 120-frame clips leave a lot to quality noise alone. Every ratio carries a band
(`bench/ci/quality.py` `band`): avocet's quality is taken one tolerance lower and higher (0.1 dB
PSNR-Y or XPSNR-Y, 0.5 VMAF), which moves the x264 speed it is compared with along x264's preset
curve (this covers the hull interpolation and per-clip quality jitter), and the cell's timing
spread (half the interquartile range of its rounds, avocet's cell and the noisiest x264 cell) is
applied in the unfavourable and favourable directions. A ratio whose band straddles 1.0 is not a
win or a loss that this run can tell apart.

## 22.3 Fairness

- **Same runner, one job.** Within a suite, avocet and x264 run on the same machine in the same
  job, so a slow or fast runner moves both. Ratios are comparable across runs; absolute fps are
  only comparable within one job.
- **Interleaved.** Each round visits every cell once, avocet and x264 alternating (avocet
  ultrafast, x264 ultrafast, avocet superfast, ...). A noisy minute hits neighbouring cells of
  both encoders rather than one encoder's whole column.
- **Medians.** Five rounds by default (`rounds`); the figure is the median. Every line keeps the
  individual runs and the load average before each.
- **What is timed: one clock for both encoders.** Chapters 16 to 20 divided avocet's encode-loop
  fps (its bench driver times only `Encoder::encode` over frames already in memory) by x264's
  self-reported fps, which includes reading and parsing the y4m. Those are two different clocks,
  and the difference favours avocet by a few percent at ultrafast, where encoding is cheapest
  next to input. Here both native encoders are timed by the same external wall clock: the
  benchmark script's `time.perf_counter()` from process start to exit, with the input already in
  RAM (Linux: a copy in tmpfs, `/dev/shm`; macOS: a 2 GiB RAM disk made with `hdiutil attach
  -nomount ram://`, recorded per line as `input`). Each process therefore pays for its own start,
  input reading (avocet reads the whole clip into memory before its loop; x264 streams it) and
  output writing; neither pays for storage. That wall-clock figure is the result. Each encoder's
  own figure is kept too (`fps`: x264's self-reported, avocet's encode loop), and the report shows
  the ratio by that old method beside the new one, so the earlier chapters' figures can be compared.
  Before a clip's rounds each encoder runs one discarded encode, so neither pays for a cold binary
  or a cold clip in its first timed cell (the first smoke run had one such outlier). Measured on
  the smoke runs, a process costs avocet 0.07 to 0.18 s outside its encode loop (startup, reading
  the whole clip into memory and copying each frame before encoding) and x264 0.01 to 0.02 s
  outside its own timer (it streams the y4m while it encodes). At 120 frames that is most of the
  gap between the two ratios; it is a cost of the bench driver's input handling, not of the
  encoder library. Those figures are for the driver as it was, reading the whole clip before its
  loop. The driver now streams its input as x264 does: one frame read into a reused buffer,
  encoded, its NAL units written at once (`bench/drivers/avocet/src/y4m.rs`). The hull-1t job
  builds the whole-clip driver it replaced (the last commit of #10 with it, `0d39bc6`) beside it and requires
  byte-identical streams for every preset at one and four threads, and identical reconstructions
  at one thread (`bench/ci/driver_identity.py`). It also times both drivers' overhead outside the
  encode loop, interleaved; the report prints that per runner (before/after in 22.7).
  Since then the driver maps the clip read-only (`bench/drivers/avocet/src/y4m.rs`), as x264
  does, instead of reading each frame into a buffer: the read cost avocet two copies of every
  frame that x264 does not make. **This changes the basis of avocet's wall-clock figures.** A
  ratio measured before the change must not be set beside a later one without saying so; the
  pull request that made it records the shift, old driver against new in one job.
- **wasm clock.** In wasm both encoders are timed in-process by `performance.now()`: avocet from
  `createEncoder` to `flush` over frames in memory, ffmpeg.wasm around one `exec()` with the y4m
  already in its in-memory file system (its parsing inside the span). Both inputs are in memory;
  one warm-up encode per process or page is discarded.
- **Builds.** avocet: release, the driver's profile (opt-level 3, fat LTO, one codegen unit, panic
  abort; recorded per line with the target features rustc enables), no `RUSTFLAGS`
  and no `-C target-cpu=native`; its SIMD kernels are chosen at run time (AVX2/SSE4.1 detected on
  x86_64, NEON on aarch64). x264: the distribution's package on Ubuntu and Homebrew's on macOS,
  both built with their assembly and run-time CPU detection (`x264 --version`'s build line is
  recorded). Neither side is tuned to the runner.
- **Recorded with every line:** CPU model, logical cores, ISA flags, OS and runner image, rustc,
  avocet's commit and build, x264's version and build line, FFmpeg's version and source, Node,
  Playwright and Chromium, and ffmpeg.wasm's version.

## 22.4 What hosted runners do and do not represent

- They are virtual machines on shared hosts. Neighbours on the same host can take memory
  bandwidth and cache, and each job may land on a different CPU model: the first run's three
  Ubuntu jobs got an AMD EPYC 9V45, an AMD EPYC 7763 and an Intel Xeon Platinum 8573C. The model
  is recorded per line and printed per suite. Ratios are therefore read within a suite (one job,
  one machine), never across suites or runs. That noise is why the cells are interleaved and medians taken, and why a
  difference of a few percent between two runs is not a finding.
- 4 vCPU (Ubuntu) and 3 vCPU (macOS) are far from a desktop's 12 to 16 cores. Thread scaling
  stops early here, and automatic thread counts that suit a desktop can oversubscribe a runner;
  the mt suite's scaling table is how avocet's automatic thread cap is checked on small machines.
  The 4 and 16 threads run anyway: 16 oversubscribes both runners, 4 oversubscribes macos-15
  (3 vCPU) and is the in-capacity multi-thread cell on ubuntu-24.04 (4 vCPU). The report marks
  oversubscribed cells, and the before/after comparison does not count 16 threads towards the bar. Larger hosted runners were
  probed (December 2026): the organisation has no larger Linux runners configured
  (`ubuntu-24.04-8-core` and `ubuntu-latest-8-cores` only queue), and `macos-15-large` /
  `macos-15-xlarge` were refused for the account's billing limit, so the standard runners are used.
- vCPUs on x86 runners are usually hyper-threads, so N threads on N vCPUs can mean two threads per
  physical core.
- The numbers differ from the M3 Max figures of chapters 16 to 20: another CPU (x86_64 with AVX2
  on Ubuntu, an older Apple core on macOS), another x264 build and version, and fewer cores. The
  ratios at equal quality are what to compare; the absolute fps are not.

## 22.5 Tools, pinned

| Tool | Where it comes from |
|---|---|
| x264 | Ubuntu 24.04's `x264` package / Homebrew's `x264` (version recorded) |
| FFmpeg with libvmaf and xpsnr | Linux: a static FFmpeg n9.1 build from BtbN FFmpeg-Builds (a month-end autobuild, which that project keeps; URL and SHA-256 pinned in `bench/ci/install-tools.sh`), since Ubuntu's `ffmpeg` has no libvmaf; macOS: Homebrew's `ffmpeg` (9.1 at the time of writing). Both filters are checked before anything runs; the version, source and configure line are recorded |
| ffmpeg.wasm | `@ffmpeg/core` 0.13.0 from npm, locked with its integrity hash (`bench/ci/ffcore/package-lock.json`); run as a black box |
| Chromium | Playwright 1.59.1's, as pinned by the wasm package |
| Node | 22 (the version is recorded) |
| Rust | `rust-toolchain.toml` |

## 22.6 Running and reading it

- Run: push a commit to a `bench/<name>` branch, or dispatch the workflow on a branch.
- The report opens with the baseline table: per clip, avocet preset and runner, the hull ratio at
  1, 4 and 16 threads and automatic (mt), and in Node and Chromium (hull-wasm).
- Peak memory: every native encode runs under `/usr/bin/time` (GNU `-v` on Linux, BSD `-l` on
  macOS), the same process the wall clock times, and records its maximum resident set size; the
  wrapper is the same for both encoders. A cell's peak is the largest over its rounds.
- A branch whose name ends in `-<group>` (e.g. `bench/fair-before-spec07`) runs only that clip group.
- Before and after: `python3 bench/ci/compare.py <before dir> <after dir>` prints, per judged mode,
  the ratios at 1, 4 and 16 threads and in wasm, both encoders' peak memory, and the per-clip
  verdict, each "before → after".
- Results: each job uploads `ci-<suite>-<mode>-<group>-<runner>.jsonl` (hull-wasm: `ci-hull-wasm-<runtime>-<mode>-<group>-<runner>.jsonl`); the `report` job writes the tables to
  the run's summary and uploads `report.md`.
- Locally, on downloaded artifacts: put the `.jsonl` files in one directory and run
  `python3 bench/ci/report.py <dir>` (Python 3 standard library only).
- Limits: each job has a timeout under GitHub's six hours (hull-1t 300 min, hull-wasm 300, mt
  240); cargo builds are cached (`Swatinem/rust-cache`), as are wasm-bindgen and wasm-tools and
  the clips.

## 22.7 Results

Runs of 2026-12-25 on GitHub-hosted runners. Every ratio is avocet's speed over x264's at equal
quality (above 1: avocet is faster); a cell lists ultrafast / superfast / veryfast. Raw lines are in
`bench/results/ci/<run>/` as `.jsonl.gz`; the scripts read them as they are:
`python3 bench/ci/compare.py bench/results/ci/2026-12-25-before-51824138532
bench/results/ci/2026-12-25-after-51824141567` and `python3 bench/ci/ab_report.py
bench/results/ci/2026-12-25-ab-51831978586` print the full tables, with bands and memory.

**Summary.** No clip is won natively, at any thread count. In single-threaded wasm at ultrafast,
sintel, fourpeople and parkrun are won in both judged modes on both runners, in Node and Chromium;
sintel only by point estimate (its macOS aq bands reach 0.92). pedestrian is not won. Multi-thread
wasm does not exist yet, so no clip meets the whole bar.

### Corrected baseline (default mode)

[Run 51809528023](https://github.com/Avarok-Cybersecurity/avocet/actions/runs/51809528023), the first with one external wall clock for both encoders:
preset defaults on both sides, judged on PSNR-Y and VMAF. Its files predate the modes and groups
(schema `ci-bench-1` names), so the current scripts do not read them.

| clip | runner | native t1 | native t4 | wasm Node | wasm Chromium |
|---|---|---|---|---|---|
| pedestrian | ubuntu-24.04 | 0.41 / 0.19 / 0.14 | 0.36 / 0.18 / 0.12 | 1.24 / 0.58 / 0.35 | 1.31 / 0.65 / 0.41 |
| pedestrian | macos-15 | 0.69 / 0.31 / 0.19 | 0.57 / 0.29 / 0.15 | 1.23 / 0.60 / 0.36 | 1.23 / 0.59 / 0.36 |
| sintel | ubuntu-24.04 | 0.45 / 0.33 / 0.25 | 0.36 / 0.31 / 0.20 | 1.30 / 1.00 / 0.66 | 1.37 / 1.06 / 0.72 |
| sintel | macos-15 | 0.67 / 0.52 / 0.36 | 0.55 / 0.42 / 0.30 | 1.26 / 0.95 / 0.63 | 1.29 / 0.97 / 0.61 |
| fourpeople | ubuntu-24.04 | 0.46 / 0.30 / 0.27 | 0.42 / 0.32 / 0.26 | 1.54 / 1.09 / 0.85 | 1.62 / 1.16 / 0.93 |
| fourpeople | macos-15 | 0.85 / 0.54 / 0.41 | 0.75 / 0.47 / 0.39 | 1.51 / 1.10 / 0.81 | 1.75 / 1.13 / 0.86 |
| parkrun | ubuntu-24.04 | 0.86 / 0.72 / 0.56 | 0.71 / 0.63 / 0.45 | 2.10 / 1.89 / 1.32 | 2.14 / 1.77 / 1.27 |
| parkrun | macos-15 | 1.20 / 0.79 / 0.61 | 1.05 / 0.81 / 0.54 | 2.11 / 1.80 / 1.24 | 2.13 / 1.68 / 1.12 |

### Before and after the single-thread batch (#10), judged modes

Before: [run 51824138532](https://github.com/Avarok-Cybersecurity/avocet/actions/runs/51824138532); after: [run 51824141567](https://github.com/Avarok-Cybersecurity/avocet/actions/runs/51824141567). Read each
side against x264. The arrows are NOT the change's effect: the jobs drew six x86_64 CPU models,
and x264 itself moved by 0.6-1.3x between them; the A/B below measures the effect. t4 exceeds
macos-15's 3 vCPUs and t16 exceeds both runners'. wasm is "after" only: the earlier package had no AQ option.
One before job (hull-wasm, Node, ubuntu-24.04, default mode) has no data: the artifact service timed out.

Mode aq (judged on vmaf, xpsnr_y):

| clip | runner | t1 | t4 | t16 | wasm Node (after) | wasm Chromium (after) |
|---|---|---|---|---|---|---|
| pedestrian | ubuntu-24.04 | 0.30 / 0.24 / 0.18 → 0.28 / 0.27 / 0.19 | 0.27 / 0.23 / 0.16 → 0.25 / 0.23 / 0.16 | 0.28 / 0.23 / 0.17 → 0.27 / 0.25 / 0.18 | 0.94 / 0.87 / 0.53 | 0.94 / 0.86 / 0.54 |
| pedestrian | macos-15 | 0.47 / 0.38 / 0.25 → 0.53 / 0.44 / 0.22 | 0.44 / 0.36 / 0.21 → 0.39 / 0.38 / 0.22 | 0.44 / 0.37 / 0.24 → 0.43 / 0.42 / 0.29 | 0.92 / 0.89 / 0.50 | 0.91 / 0.79 / 0.47 |
| sintel | ubuntu-24.04 | 0.35 / 0.31 / 0.24 → 0.32 / 0.35 / 0.26 | 0.30 / 0.29 / 0.20 → 0.27 / 0.28 / 0.19 | 0.30 / 0.28 / 0.20 → 0.29 / 0.29 / 0.21 | 1.08 / 1.09 / 0.71 | 1.03 / 1.04 / 0.71 |
| sintel | macos-15 | 0.57 / 0.48 / 0.34 → 0.55 / 0.54 / 0.36 | 0.51 / 0.45 / 0.28 → 0.45 / 0.49 / 0.29 | 0.51 / 0.45 / 0.28 → 0.54 / 0.57 / 0.36 | 1.00 / 1.04 / 0.66 | 1.05 / 1.03 / 0.62 |
| fourpeople | ubuntu-24.04 | 0.36 / 0.29 / 0.25 → 0.40 / 0.40 / 0.31 | 0.36 / 0.30 / 0.24 → 0.37 / 0.36 / 0.27 | 0.37 / 0.32 / 0.27 → 0.39 / 0.36 / 0.29 | 1.29 / 1.28 / 0.92 | 1.25 / 1.21 / 0.89 |
| fourpeople | macos-15 | 0.57 / 0.46 / 0.37 → 0.64 / 0.59 / 0.45 | 0.52 / 0.44 / 0.31 → 0.52 / 0.46 / 0.33 | 0.53 / 0.45 / 0.36 → 0.63 / 0.60 / 0.44 | 1.24 / 1.34 / 0.91 | 1.29 / 1.28 / 0.84 |
| parkrun | ubuntu-24.04 | 0.70 / 0.68 / 0.55 → 0.70 / 0.72 / 0.55 | 0.67 / 0.63 / 0.45 → 0.61 / 0.69 / 0.46 | 0.57 / 0.57 / 0.45 → 0.58 / 0.65 / 0.48 | 1.70 / 1.96 / 1.36 | 1.64 / 1.79 / 1.27 |
| parkrun | macos-15 | 0.96 / 0.78 / 0.59 → 0.97 / 0.88 / 0.66 | 0.86 / 0.74 / 0.52 → 0.81 / 0.85 / 0.53 | 0.81 / 0.69 / 0.53 → 0.81 / 0.78 / 0.58 | 1.58 / 1.87 / 1.29 | 1.68 / 1.80 / 1.20 |

Mode psnr (judged on psnr_y):

| clip | runner | t1 | t4 | t16 | wasm Node (after) | wasm Chromium (after) |
|---|---|---|---|---|---|---|
| pedestrian | ubuntu-24.04 | 0.33 / 0.31 / 0.24 → 0.36 / 0.38 / 0.27 | 0.34 / 0.31 / 0.22 → 0.33 / 0.34 / 0.22 | 0.34 / 0.30 / 0.22 → 0.33 / 0.33 / 0.24 | 1.03 / 1.04 / 0.65 | 1.24 / 1.19 / 0.77 |
| pedestrian | macos-15 | 0.57 / 0.54 / 0.37 → 0.59 / 0.57 / 0.34 | 0.52 / 0.39 / 0.29 → 0.54 / 0.51 / 0.29 | 0.46 / 0.48 / 0.30 → 0.56 / 0.56 / 0.37 | 1.22 / 0.97 / 0.69 | 1.19 / 1.04 / 0.69 |
| sintel | ubuntu-24.04 | 0.43 / 0.35 / 0.28 → 0.43 / 0.41 / 0.30 | 0.39 / 0.34 / 0.23 → 0.38 / 0.37 / 0.24 | 0.37 / 0.31 / 0.23 → 0.36 / 0.34 / 0.24 | 1.21 / 1.13 / 0.73 | 1.42 / 1.31 / 0.87 |
| sintel | macos-15 | 0.74 / 0.56 / 0.37 → 0.74 / 0.64 / 0.42 | 0.62 / 0.51 / 0.35 → 0.61 / 0.56 / 0.32 | 0.48 / 0.52 / 0.29 → 0.59 / 0.55 / 0.33 | 1.35 / 1.23 / 0.80 | 1.34 / 1.22 / 0.74 |
| fourpeople | ubuntu-24.04 | 0.37 / 0.31 / 0.32 → 0.40 / 0.40 / 0.42 | 0.39 / 0.34 / 0.37 → 0.38 / 0.40 / 0.41 | 0.42 / 0.37 / 0.36 → 0.40 / 0.39 / 0.39 | 1.21 / 1.24 / 1.11 | 1.46 / 1.43 / 1.28 |
| fourpeople | macos-15 | 0.73 / 0.57 / 0.52 → 0.72 / 0.68 / 0.58 | 0.57 / 0.49 / 0.47 → 0.59 / 0.55 / 0.46 | 0.61 / 0.49 / 0.50 → 0.58 / 0.65 / 0.56 | 1.29 / 1.34 / 1.18 | 1.54 / 1.49 / 1.19 |
| parkrun | ubuntu-24.04 | 0.75 / 0.70 / 0.55 → 0.73 / 0.85 / 0.61 | 0.65 / 0.66 / 0.46 → 0.59 / 0.75 / 0.45 | 0.60 / 0.61 / 0.47 → 0.60 / 0.69 / 0.49 | 1.54 / 1.93 / 1.25 | 1.81 / 1.99 / 1.34 |
| parkrun | macos-15 | 1.00 / 0.79 / 0.59 → 0.98 / 0.96 / 0.64 | 0.83 / 0.78 / 0.52 → 0.90 / 0.85 / 0.48 | 0.89 / 0.69 / 0.56 → 0.82 / 0.96 / 0.68 | 1.70 / 2.04 / 1.26 | 1.69 / 1.89 / 1.17 |

Peak memory after #10, ultrafast, aq, MiB, avocet / x264:

| clip | ubuntu-24.04 t1 | ubuntu-24.04 t16 | macos-15 t1 | macos-15 t16 |
|---|---:|---:|---:|---:|
| pedestrian | 78 / 56 | 893 / 251 | 113 / 27 | 881 / 184 |
| sintel | 88 / 56 | 894 / 251 | 128 / 27 | 916 / 185 |
| fourpeople | 38 / 42 | 433 / 122 | 55 / 14 | 442 / 89 |
| parkrun | 38 / 42 | 425 / 123 | 56 / 15 | 456 / 91 |

### Same-job A/B of #10

[Run 51831978586](https://github.com/Avarok-Cybersecurity/avocet/actions/runs/51831978586): before is main ahead of #10, after is #10's encoder; 7 rounds, before
always first (the order swap of 22.8 came later). Streams were byte-identical in all 96 cells.
Geometric mean over the four clips of each cell's median after/before:

| runner, mode (CPU) | ultrafast t1 | t4 | superfast t1 | t4 | veryfast t1 | t4 |
|---|---:|---:|---:|---:|---:|---:|
| ubuntu-24.04, aq (Intel(R) Xeon(R) 6973P-C) | 0.998 | 1.004 | 1.156 | 1.113 | 1.075 | 1.069 |
| ubuntu-24.04, psnr (AMD EPYC 7763 64-Core Processor) | 0.999 | 1.001 | 1.218 | 1.165 | 1.150 | 1.081 |
| macos-15, aq (Apple M1 (Virtual)) | 1.012 | 1.000 | 1.128 | 1.116 | 1.081 | 1.068 |
| macos-15, psnr (Apple M1 (Virtual)) | 0.986 | 1.002 | 1.165 | 1.134 | 1.099 | 1.017 |

superfast and veryfast are faster; ultrafast is unchanged on x86_64. On macos-15 two ultrafast t1
cells read 3-4 % lower in psnr (sintel 0.963, fourpeople 0.965) and not in aq; that is unexplained.

### 4K, one clip, one round (a smoke run)

[Run 51829575121](https://github.com/Avarok-Cybersecurity/avocet/actions/runs/51829575121), Shaky_Baseball, target 18860.6 kbit/s, ubuntu-24.04, one thread. One
timed round gives no band, and one soft, shaky clip does not stand for 4K in general. avocet's
ultrafast cannot reach the target (22.2), so it is a loss; the other presets score below x264's
ultrafast on every metric the mode judges.

| mode | encoder, preset | kbit/s | PSNR-Y | VMAF | XPSNR-Y | fps |
|---|---|---:|---:|---:|---:|---:|
| aq | x264 ultrafast | 18806 | 38.42 | 88.31 | 38.27 | 27.9 |
| aq | avocet superfast | 18932 | 38.47 | 78.11 | 36.12 | 4.7 |
| aq | avocet veryfast | 18709 | 38.90 | 80.15 | 36.69 | 3.6 |
| aq | avocet ultrafast | floor 22975 at CRF 51 | — | — | — | — |
| psnr | x264 ultrafast | 18716 | 39.05 | 93.91 | 37.29 | 35.2 |
| psnr | avocet superfast | 19027 | 38.07 | 83.95 | 34.25 | 6.0 |
| psnr | avocet veryfast | 18634 | 38.40 | 85.22 | 34.76 | 4.8 |
| psnr | avocet ultrafast | floor 21385 at CRF 51 | — | — | — | — |

## 22.8 Same-job A/B of two avocet builds

Separate runs land on separate VMs, and x264, unchanged, moved by up to 0.6-1.3x between two
such jobs on the same CPU model. A change to avocet is therefore measured in ONE job
(`.github/workflows/bench-ab.yml`, `bench/ci/ab.py`): this tree's driver is "before", and the same
driver source built on the "after" encoder (`AFTER`) is the other build. One sweep per runner and
mode gives both the same CRFs. Every round visits avocet-before, avocet-after and x264 at each
preset, at threads 1 and 4, for 7 rounds; the two builds swap places every round (ABBA), so
neither always runs second. Per cell the report (`bench/ci/ab_report.py`) gives:
- after/before as the median of the per-round ratios, with their interquartile range;
- whether the two builds' streams were byte-identical in every round (a difference fails the job);
- each build against the same job's x264 at equal quality.

A change that alters the bitstream sets `AB_SAME_STREAMS` to `false`: the after build is then swept
too (`hull.py sweep --with-after`) and timed at its own CRFs, so both builds sit at the target
bitrate. Streams then differ by design, and the report adds, per cell, each judged metric's
after - before difference at the target bitrate. It closes with the geometric mean of after/before
per preset and thread count, and each build's best and worst cell against x264. The workflow checks
that this tree's encoder and driver are `BEFORE`'s.
