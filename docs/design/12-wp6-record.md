# 12. WP6 record: WebAssembly

WP6 (06-plan §6.2) delivers:

- the `avocet-wasm` crate (`publish = false`), which depends on `avocet-core` only (design 2.1);
- the npm package `@avarok/avocet` in `crates/avocet-wasm/`, with two modules
  (`avocet_simd.wasm` and `avocet.wasm`), one JS glue for both, a loader, and types;
- the kernels-are-vector gate;
- Node, Chromium and WebKit tests, a CI job, and a first H1 measurement.

It was rebased onto WP3 (CABAC, I slices; 12.7), so every preset encodes with
`keyint: 1` and a constant QP of 1 to 51: `ultrafast` with CAVLC, the others with CABAC. Every other option is checked and either refused
with `code: "unsupported"` (naming the work package) or rejected with its own code.

## 12.1 Running the checks

From `crates/avocet-wasm/`. You need `wasm-bindgen` 0.2.129 (the version the crate pins;
the build refuses any other), `wasm-tools` (1.264.0 here), the `wasm32-unknown-unknown`
target and Node >= 20.

```
npm ci && npx playwright install chromium webkit
npm run build            # both modules into dist/, the gate inside, sizes and SHA-256 printed
npm test                 # pretest builds the release CLI; then Node, then Chromium + WebKit
cargo test -p avocet-wasm -- --test-threads 4
node bench/h1.mjs <node|chromium> <simd128|scalar> <clip.y4m> <frames> <qp> <runs>
```

`AVOCET_MEDIA_DIR` and `AVOCET_ALLOW_NO_MEDIA=1` mean what they mean for the Rust tests
(7.1). Without the media, the three clip cases are left out and the synthetic cases still
run. CI runs that way. The browser tests serve the package with
`test/browser/serve.mjs`, on 127.0.0.1:4791. Their data (each case's frames and the CLI's
stream) go in a `mkdtemp` directory, which the global teardown deletes.

## 12.2 Results

All checks ran on 2026-12-23 with Node v22.23.2, Chromium 147.0.7727.15 and WebKit
(Playwright 1.59.1 builds), with `CARGO_BUILD_JOBS=4`. The workspace's clippy run with
`-D warnings` is clean. So are clippy for `avocet-wasm` on `wasm32-unknown-unknown`, fmt
and the file-length check.

| Suite | Tests | What it shows |
|---|---|---|
| `avocet-wasm` `session` (Rust, native) | 5 | The session's stream equals the x264 API's (`avocet` crate) for the same settings, Annex B and length-prefixed. Failure codes. Frame length per layout. avcC with and without the High fields |
| Node `parity-simd128`, `parity-scalar` | 14 + 14 | Each build's stream equals the release CLI's byte for byte, for every case below. `lastFrame()`'s NAL table tiles each output, and its types match the NAL headers |
| Node `errors` | 32 | 28 `createEncoder` cases, each with its code (table below). Also: the loader refuses a second build; wrong frame size and type; every call after `free`; `presetDefaults` |
| Node `api` | 12 | The loader's choice and the probe. The glue never resolves a module itself. The `.d.ts` code union equals `errorCodes()`. Headers prefix the first frame. `encode` returns a copy. avcC. `Uint8ClampedArray` and subarray input. `frameLength`. `presetDefaults` |
| Playwright `parity.spec` | 28 × 2 browsers | Each build's stream equals the CLI's for every case, in Chromium and in WebKit. `init("auto")` loads simd128 in both. Errors are `AvocetError`s with their codes |

Parity cases (the same list in Node and in the browsers, `test/support/cases.mjs`). Each
runs for both builds:

| Case | Module input | CLI input |
|---|---|---|
| fourpeople 1280x720, frames 0–2, QP 26 | i420 | `--input-csp i420` |
| the same | nv12 (converted in the test) | `--input-csp nv12` |
| the same, `superfast` (CABAC) | i420 | i420 |
| the same, `annexb: false` | i420 | i420; the CLI's start codes are replaced by 4-byte lengths |
| synthetic 18x34, 2 frames, QP 30 (cropping), `ultrafast` and `medium` (CABAC) | i420 | i420 |
| synthetic 64x48, 2 frames, QP 1 and QP 51, 30000/1001, `ultrafast` and `veryfast` (CABAC) | i420 | i420 |
| synthetic 176x144 RGBA, 2 frames, alpha varying | rgba | the same pixels as `--input-csp bgra` |
| the same | bgra | bgra |
| the same, `superfast` (CABAC) | rgba | bgra |

The CLI streams decode bit-exactly in FFmpeg and OpenH264. WP1 and WP5's harness proves
that, including BGRA input. The module's streams are byte-identical to those, so they
decode the same way. The wasm side needs no decoder of its own.

`createEncoder` error codes covered: `invalid-option` (15 shapes, including an unknown
key, a non-integer, a negative width, two rate kinds and `vbvKbit` without
`bitrateKbps`), `unknown-preset` (an index, a capitalised name), `unknown-input` (`yv12`),
`odd-dimension`, `zero-dimension`, `zero-fps`, `unsupported` (CRF, ABR, keyint 250,
"infinite", QP 0), `out-of-range` (QP −1) and `no-level-fits`
(16384x16384). `frame-size` and `freed` are covered on the encoder. `load` and `config` are
not reachable in these tests (12.5).

**Reproducible build.** Two builds into different target directories gave the same bytes
for every file in `dist/`. The modules contain no build-machine path: the repository and
`CARGO_HOME` are remapped, and std's paths are `/rustc/<hash>`. The SHA-256 of `dist/` at
`9ae6494`:

| Module | Raw bytes | gzip -9 | SHA-256 |
|---|---|---|---|
| `avocet.wasm` (scalar) | 168,496 | 70,250 | `f7945f9b…927c24e` |
| `avocet_simd.wasm` (simd128) | 177,871 | 70,466 | `01d1a2d7…b93880` |

The JS adds 30.6 kB raw (9.2 kB gzip). Of that, glue.js is 18.3 kB raw and 3.8 kB gzip.
`npm pack --dry-run` lists 12 files: 155.0 kB packed, 391.8 kB unpacked. A browser loads
one module, about 70 kB gzip.

**kernels-are-vector** (`scripts/kernels-are-vector.mjs`, run by every build). It counts
vector arithmetic: add, sub, mul, abs, neg, shifts, min/max, avgr, dot, extadd/extmul and
saturating ops. Loads and stores do not count, because memcpy produces them as well.

| Kernel | Function in the module | Vector arithmetic ops (simd128) |
|---|---|---|
| SATD (`satd4x4` inlined) | `avocet_core::analysis::cost::satd` | 115 |
| inverse 4x4 transform | `avocet_core::transform::dct4::inverse4x4` | 6 |
| forward 4x4 transform + quantiser (both inlined) | `avocet_core::analysis::luma4::encode` | 79 |
| luma DC scaling | `avocet_core::transform::scale::luma_dc` | 15 |

The scalar build has 0 vector instructions of any kind (it must have none, so that it
validates without simd128). The gate reads the wasm-bindgen output before
`wasm-tools strip --all`. Stripping removes custom sections only (names, producers), so
the shipped code is the gated code. SAD and sub-pel interpolation do not exist on this
base (they are WP2's). See 12.6.

## 12.3 Negative controls

Each control changed one thing in the worktree, rebuilt `dist/` where the change needed
it, and ran the named suites. It then wrote the original bytes back with a fresh write
(which bumps the mtime) and confirmed `git diff --exit-code`. All 21 went red and were
restored.

| # | Mutation | Tests that went red |
|---|---|---|
| W1 | `Options::settings` passes qp + 1 | Node parity (7 of 9: QP 51 clamps back), Rust `session_stream_equals_the_rust_api`, Playwright clip i420 in both browsers |
| W2 | `frame_len` one byte too long | Node api: 5 tests, including `frameLength`. Rust `frame_length_follows_the_layout` and the stream test. At first the run named the api file without its directory, so only the errors file ran and stayed **green**; the corrected run is the one listed |
| W3 | `annexb: false` ignored | Node parity (length-prefixed case), Rust stream test |
| W4 | I420 Cb and Cr swapped in `split` | Node parity: every i420 case; Playwright 18x34 in both browsers |
| W5 | avcC lengthSizeMinusOne 3 → 1 | Node `decoderConfig is the avcC…` |
| W6 | avcC High fields also for profile 100 | Rust `avcc_has_the_high_profile_fields_only_above_main` |
| W7 | `OddDimension` coded as `zero-dimension` | Node errors (odd width), Rust `failures_carry_their_codes`, Playwright errors in both browsers |
| W8 | the integer check accepts fractions | Node errors (width 64.5, qp 26.5), Rust `failures_carry_their_codes` |
| W9 | `chooseBuild` inverted | Node `the loader picks simd128…`, Playwright `auto loads the simd128 build` in both browsers |
| W10 | probe opcode `0xfd 0x0c` → `0xfd 0x7c` | Node `the loader picks simd128…` (the probe no longer validates) |
| W11 | `RawFailure` not wrapped in `AvocetError` | Node errors: 21 tests. Playwright errors in both browsers |
| W12 | width's type check removed (wasm-bindgen coerces `"64"`) | Node errors `width a string` |
| W13 | unknown option keys accepted | Node errors `an unknown option` |
| W14 | `freed` thrown as a plain `Error` | Node errors `every call after free`, Playwright errors in both browsers |
| W15 | a code missing from the `.d.ts` union | Node `the .d.ts union lists exactly…` |
| W16 | the glue left unpatched | Node `the glue never resolves a module itself` |
| W17 | simd128 built with `-simd128` | gate: all 4 kernels SCALAR; build exits 1 |
| W18 | scalar built with `+simd128` | gate: scalar has 2834 vector instructions; build exits 1 |
| W19 | gate's arithmetic pattern matches nothing | gate: all 4 kernels SCALAR; build exits 1. A first version only dropped `add` and stayed **green**, because `sub` still matched. It was replaced by this one |
| W20 | test helper `toLengthPrefixed` keeps the zero_byte | Node parity (length-prefixed case) |
| W21 | a kernel's function renamed in `KERNELS` | gate: `MISSING …satd8x8`; build exits 1 |

## 12.4 First H1 measurement (informational)

H1 is the browser/wasm workload (design 5.2). These cells used the first 120 frames of
each clip, `ultrafast`, QP 26 and `keyint: 1`. That makes the stream **I-frames only and
CAVLC**: no P-frames, CABAC or rate control exist on this base. All runs were single
thread. Each cell had one discarded warm-up run and then three timed runs, and the table
gives the median. The timed span is `createEncoder` through `flush`, with frames
pre-sliced in memory (design 5.3). The 1-minute load was 5.2–10.4 during the runs, above
chapter 5's 4.0 gate, so these numbers are informational only.

| Clip | Runtime | Build | Runs (s) | fps | kbit/s |
|---|---|---|---|---|---|
| pedestrian_area 1080p25 | Node 22.23.2 | simd128 | 14.70 / 14.78 / 14.81 | **8.12** | 18,489 |
| pedestrian_area 1080p25 | Node 22.23.2 | scalar | 15.29 / 15.40 / 15.61 | 7.79 | 18,489 |
| pedestrian_area 1080p25 | Chromium 147 | simd128 | 13.62 / 13.58 / 13.52 | **8.83** | 18,489 |
| pedestrian_area 1080p25 | Chromium 147 | scalar | 14.17 / 14.14 / 14.15 | 8.48 | 18,489 |
| fourpeople 720p60 | Node 22.23.2 | simd128 | 6.60 / 6.60 / 6.60 | **18.18** | 28,460 |
| fourpeople 720p60 | Node 22.23.2 | scalar | 7.02 / 7.01 / 7.02 | 17.09 | 28,460 |
| fourpeople 720p60 | Chromium 147 | simd128 | 6.07 / 6.07 / 6.08 | **19.77** | 28,460 |
| fourpeople 720p60 | Chromium 147 | scalar | 6.34 / 6.36 / 6.32 | 18.91 | 28,460 |

For reference, the native release CLI with the same settings and `--threads 1` reported
10.71 fps at 1080p and 23.86 fps at 720p. The bitrates were the same: 18,489 and 28,460
kbit/s.

What this shows:

- **M6 (wasm vs native)**: the simd128 module runs at 1.21× (Chromium) to 1.32× (Node) of
  native's time per frame. The prediction was 1.5–2×, so this is better than predicted.
- **simd128 vs scalar**: only 4–6 % faster. The gated kernels are vectorised, but most of
  the time goes elsewhere: CAVLC, mode decision, intra prediction and deblocking. That is
  WP9's first profiling target.
- **Against ffmpeg.wasm** (brief context: x264 single-thread warm, ultrafast, 34.7 fps at
  1080p and 107 fps at 720p): avocet is 3.9×/5.4× slower in Chromium today. This is not
  an equal-settings comparison. x264's ultrafast codes P-frames at CRF 23. avocet codes
  only I-frames, at 6–10× the bitrate. No ratio from this table may be published. The real
  H1 cells wait for WP2 and WP4, and then for WP9.

## 12.5 Deviations from the design

**API (design 1.4)**

- `presetDefaults(name)` is async, because it needs the module. It returns the preset
  table row: entropy, intra4x4, deblock, slices and chroma QP offset. That row has no rate
  or keyint columns yet, so it gives no values for those options.
- The package adds `init(build)`, `loadedBuild()`, `errorCodes()`, `BUILDS`, `SIMD_PROBE`,
  `chooseBuild` and `encoder.frameLength`. `init` is optional: benchmarks and tests use it
  to choose a build, and it refuses a second, different build because the glue is a
  singleton per realm.
- The loader validates a 43-byte probe module with one `v128.const`, not each full
  module. On an engine without simd128 it then never downloads the simd module. The choice
  is the same: the probe validates exactly when simd128 does.
- Unknown option keys are rejected (`invalid-option`), so a misspelled required option
  cannot pass unnoticed.
- JS checks only the types. Values (integers, ranges, names, frame sizes) are checked once,
  in Rust (`options.rs`). Numbers cross as f64 for that reason.
- Error codes: the 13 core `ConfigError` variants map to 12 codes. Both input refusals
  are `unsupported-input`. `ProfileForbidsLossless` needs a profile option, which this API
  lacks. It and any future variant (the enum is `#[non_exhaustive]`) map to `config`
  until they get a code. `load` and `freed` come from the loader.
- Node and the browser have separate entry points (`exports` conditions `node` and
  `default`). They differ only in how they read module bytes.

**Build**

- The wasm-bindgen glue is patched in one place. Its default URL (`avocet_bg.wasm` beside
  `import.meta.url`) is replaced by a throw, so bundlers do not look for a file the
  package does not ship. The build fails if that line or the glue's first line changes.
  It also fails if the two builds' glue differ.
- `[profile.wasm]` (inherits release; fat LTO, one codegen unit, `panic = "abort"`) was
  added to the root `Cargo.toml`, so native release settings are unchanged.
  `CARGO_ENCODED_RUSTFLAGS` carries the target feature (`-simd128` for scalar, stated
  explicitly) and the path remaps.
- No `wasm-opt`. That means one tool fewer and nothing to pin for reproducibility. It is a
  lever for WP9.
- The avcC builder (`src/avcc.rs`) lives in the wasm crate, its only user. If the Rust API
  gains `decoderConfig`, it moves to the core.

**Repository**

- `cargo deny check bans` failed on WP5's wildcard path dependencies. After the rebase
  (12.7), `crates/avocet` and `crates/avocet-cli` give `version = "0.1.0"` beside `path`,
  and `cargo deny check` passes.
- The test commit (`3e8fd61`) comes before the crate's sources (`9ae6494`), so it does not
  build on its own. WP5 did the same.

## 12.6 Seams: what later work packages wire

- **WP2**:
  - Add SAD and the interpolation functions to `KERNELS` in
    `scripts/kernels-are-vector.mjs`. If a named kernel is inlined, the gate fails with
    `MISSING`, so name the function that holds it, as `luma4::encode` is named for the
    forward transform.
  - `Session::encode` always passes `FrameKind::Idr`, exactly as `crates/avocet` does. Put
    the GOP decision in the core, so that both bindings take it from one place rather
    than duplicating it. `lastFrame().type` already allows `"I"` and `"P"`.
- **WP2, WP4**: these tests assert today's refusals and must be updated:
  - `errors.test.mjs`: the CRF, ABR, keyint 250 and "infinite" rows;
  - `session.rs`: `failures_carry_their_codes`;
  - the browser errors test: `unsupported`.

  Add parity cases for P-frames and CRF to `test/support/cases.mjs`. The CLI
  oracle needs only new arguments in `cliStream`.
- **WP4**: `lastFrame().qp` reads `Params::qp()`. Switch it to the per-frame QP.
- **WP8**: the avcC High fields use the D8 constants (4:2:0, 8-bit), and the test for
  them already exists. Lossless needs a code if a profile option is added.
- **WP9**: H1 is dominated by code outside the gated kernels (12.4). `bench/h1.mjs` is the
  driver. The real H1 bench adds the ffmpeg.wasm cells, the load gate and five cold runs.
- **Preset table**: when rows gain keyint or rate columns, extend `RawPresetRow`,
  `presetDefaults` and the `PresetRow` type.

**Shared files changed (all additive)**

- Root `Cargo.toml`: the `crates/avocet-wasm` member and `[profile.wasm]`.
- `Cargo.lock`: wasm-bindgen 0.2.129 and its build dependencies (bumpalo, cfg-if,
  once_cell, proc-macro2, quote, rustversion, syn, unicode-ident, wasm-bindgen-macro,
  -macro-support, -shared). All are MIT or Apache-2.0, and `cargo deny check licenses`
  passes.
- `.github/workflows/ci.yml`: a `wasm` job. It installs pinned wasm-bindgen-cli and
  wasm-tools, builds, gates, and runs the Rust, Node and Playwright suites.
- No file in `avocet-core`, `avocet` or `avocet-cli` changed.

## 12.7 Rebase onto WP1 + WP5 + WP3 (main)

The branch was rebased with `git rebase --onto origin/main ea53940 wp6`, with no
conflicts. The changes are:

- `presetDefaults` reads `Entropy::Cabac { .. }`, which now carries the P-slice
  `cabac_init_idc`. Its output is unchanged.
- The "CABAC presets are unsupported" error case is gone, because CABAC builds now. Its
  place is taken by CABAC parity cases: `superfast` on the clip and on 176x144 RGBA,
  `medium` on 18x34, and `veryfast` at QP 1 and 51. In both builds, in Node, Chromium and
  WebKit, they are byte-identical to the CLI. The Rust session test now compares
  `ultrafast` and `superfast` with the x264 API.
- A negative control forced CAVLC in `Options::settings` (`cabac = Some(false)`). All 5
  CABAC parity cases went red, and so did `session_stream_equals_the_rust_api`. The file
  was restored with a fresh write, and `git diff --exit-code` was clean.
- `crates/avocet` and `crates/avocet-cli` now give their path dependencies
  `version = "0.1.0"`. `cargo deny check`: advisories, bans, licenses and sources are ok.
- Sizes with the CABAC coder linked in:

  | Module | Raw bytes | gzip -9 |
  |---|---|---|
  | `avocet.wasm` | 192,219 | 79,521 |
  | `avocet_simd.wasm` | 201,783 | 79,888 |

  `npm pack --dry-run` gives 174.1 kB packed and 439.4 kB unpacked. The gate's counts are
  unchanged.
- The H1 numbers in 12.4 were measured before the rebase, and the CAVLC path they time is
  unchanged.

The checks were run after the rebase:

- fmt, clippy (workspace, and `avocet-wasm` on wasm32) and the line guard are clean.
- `cargo test --workspace`: 249 passed, 1 ignored.
- Node: 72 passed. Playwright: 56 passed.
