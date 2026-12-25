# 1. The interface avocet matches

Avocet has three faces: a Rust library whose root reproduces the `x264` crate 0.5.0, a
command-line tool that accepts the commonly used subset of the `x264` CLI, and a
WebAssembly package for browsers and Node.js. All three drive one core (chapter 2).
Behaviour per item, with the test that proves it: [COMPAT.md](../COMPAT.md).

## 1.1 Rust: crate `avocet`, root API = `x264` 0.5.0

**Pinned reference.** `x264` 0.5.0 (crates.io, 2022-12-04, MIT), as described in
[spec 01 §2](../spec/01-rust-api.md). It is the most used safe Rust route to H.264 encoding
(about 87k downloads in 90 days) and its surface is small enough to reproduce exactly.

**Migration is one line.** A project changes only its manifest:

```toml
x264 = { package = "avocet", version = "0.1" }
```

Every `use x264::…` keeps compiling and keeps its meaning. To make that true, the crate root
exports exactly these items with the same names, generic parameters, argument types,
return types, receivers (`self`, `&self`, `&mut self`), lifetimes and `unsafe` markers:

| Item | Shape kept |
|---|---|
| `Result<T>` | `core::result::Result<T, Error>` |
| `Error` | unit struct `pub struct Error;`, derives `Clone, Copy, Debug, Eq, Hash, PartialEq` |
| `Setup` | `Default`; `preset(Preset, Tune, bool, bool)`; `fastfirstpass`, `fps(u32,u32)`, `timebase(u32,u32)`, `annexb(bool)`, `bitrate(i32)`, `baseline`, `main`, `high`, `max_keyframe_interval(i32)`, `min_keyframe_interval(i32)`, `scenecut_threshold(i32)`, all `self -> Self`; `build<C: Into<Encoding>>(self, C, i32, i32) -> Result<Encoder>` |
| `Encoder` | `builder() -> Setup`; `encode(&mut self, i64, Image<'_>) -> Result<(Data<'_>, Picture)>`; `unsafe fn encode_unchecked(..)` same signature; `headers(&mut self) -> Result<Data<'_>>`; `flush(self) -> Flush`; `width`, `height -> i32`; `encoding -> Encoding`; `Drop` |
| `Flush` | `next(&mut self) -> Option<Result<(Data<'_>, Picture)>>` (lending, not `Iterator`) |
| `Data<'a>` | `len() -> usize` (units), `unit(usize) -> Unit<'a>` (panics out of range), `entirety() -> &[u8]` |
| `Unit<'a>` | `priority() -> Priority`; `impl AsRef<[u8]>` |
| `Picture` | `keyframe() -> bool`, `pts() -> i64`, `dts() -> i64` |
| `Image<'a>` | `new<E: Into<Encoding>>(E, i32, i32, &[Plane<'a>])` (panics on invalid planes), `bgr`, `rgb`, `bgra(i32, i32, &'a [u8])`, `unsafe fn new_unchecked(Encoding, i32, i32, &[Plane<'a>])`, `width`, `height`, `encoding` |
| `Plane<'a>` | `pub struct Plane<'a> { pub stride: i32, pub data: &'a [u8] }` |
| `Encoding` | `Copy` value type; `From<Colorspace>`; `add_modifier`, `remove_modifier`, `has_modifier`, `colorspace` |
| `Colorspace` | `#[repr(u32)]`, the 15 variants `I420 = 2` … `RGB = 16` in x264's order and values |
| `Modifier` | `#[repr(i32)]`, `HighDepth = 0x2000`, `VerticalFlip = 0x1000` |
| `Preset` | 10 variants `Ultrafast` … `Placebo`, same order |
| `Tune` | 7 variants `None, Film, Animation, Grain, StillImage, Psnr, Ssim`, same order |
| `Priority` | `#[repr(i32)]`, `Disposable = 0, Low = 1, High = 2, Highest = 3` |

Why the integer types stay `i32` (not `u32`): changing them would break callers that pass
`i32` variables. Negative or zero sizes are rejected by `build` with `Err(Error)`.

**Auto traits.** x264's types are `!Send + !Sync`. Avocet's are `Send` (`Data`, `Unit`
and `Image` also `Sync`); being `Send` is a superset, so no caller breaks. Avocet never
requires `Send` of caller data.

**`unsafe` items.** `encode_unchecked` and `new_unchecked` keep their `unsafe fn` marker
(removing it would make existing `unsafe { }` blocks warn, not fail, but the signature is
part of the surface). Their bodies contain no `unsafe` code: `encode_unchecked` performs
the same checks as `encode` and returns `Err(Error)` instead of panicking, so a broken
caller promise can never become undefined behaviour. The crate uses
`#![deny(unsafe_code)]` with a local `allow` on exactly these two declarations.

### Behaviour that cannot or will not match

| x264 0.5.0 behaviour | Avocet | Why |
|---|---|---|
| B-frames (3 by default) and lookahead delay: early `encode` calls return 0 units, `flush` drains | MVP has no B-frames and no lookahead. Every `encode` returns its own frame. `flush` yields nothing. `dts == pts` | Zero latency is the realtime use case. Callers already handle both (the x264 zerolatency path behaves the same way) |
| `Picture` returned with 0 units is meaningless | Never happens; `Picture` is always defined | Any value is compatible |
| 4:2:2, 4:4:4, 10-bit (`HighDepth`), packed 4:2:2, V210 inputs encode | `build` returns `Err(Error)` | Out of MVP scope. Never a panic |
| Packed `RGB`/`BGR`/`BGRA` encode as 4:4:4 RGB (High 4:4:4 Predictive) | Converted to 4:2:0 BT.709 limited range; VUI signals primaries/transfer/matrix = 1 | The x264 crate's only example (`examples/fade.rs`) feeds `Colorspace::RGB`; it must run |
| Library logs `[info]`/`[error]` lines to stderr | Silent. The library never writes to stdout or stderr | A library should not print; the CLI prints instead |
| Options SEI with x264's text | Avocet's own `user_data_unregistered` SEI, own UUID, `avocet <version> - options: …` | Content is informative only (spec 04 §5) |
| `Tune`/`Preset` set x264's tool values | Same names and order; values come from avocet's preset table (chapter 2.4) | Avocet's tools differ; the order speed↔quality is kept |
| Frame threads by default | Threads never change the bitstream (decision D2) | Reproducible output |
| `fastfirstpass` speeds up pass 1 | Accepted, no effect (no multipass) | One-pass only |
| Rate control reads timestamps (VFR) | Rate control assumes the `fps` rate; pts/dts are passed through | VFR rate control is out of MVP scope |

Odd sizes: 4:2:0 cannot represent an odd luma width or height (cropping works in units of
two samples, 7.4.2.1.1), so `build(I420, 63, 48)` returns `Err(Error)` exactly like x264.

## 1.2 The additive extension set

Everything below is **new**: methods on the x264 types, and new types that live in one
module, `avocet::ext`, never at the root. A crate written against x264 0.5.0 (including one
that does `use x264::*`) therefore sees no new root name except `ext`. Each addition closes
a gap that today forces people to the raw C API.

| Addition | Signature (all on `Setup`, `self -> Self`, unless noted) | Justification |
|---|---|---|
| CRF | `crf(f32)` | The x264 crate cannot set CRF, the default mode; `< 1.0` means lossless in 8-bit, as in x264 |
| CQP | `qp(u8)` | Fixed-quality encodes and the conformance matrix need it; `0` is lossless |
| Threads | `threads(ext::Threads)`, `enum Threads { Auto, Fixed(NonZeroU16) }` | Worker count; never affects bits |
| Slices | `slices(NonZeroU16)` | RTP/low-latency packetisation and slice parallelism |
| Entropy coder | `cabac(bool)` | Choose CAVLC (Baseline decoders) or CABAC |
| Deblocking | `deblock(Option<(i8, i8)>)` | `None` = off; `Some((alpha, beta))`, each −6..6 |
| References | `refs(u8)` | 1..16 |
| Keyint as unsigned | `keyint(Keyint)`, `enum Keyint { Frames(NonZeroU32), Infinite }` | `max_keyframe_interval(i32)` cannot express "infinite" |
| VBV | `vbv(maxrate_kbps: u32, bufsize_kbit: u32)`, `vbv_init(f32)` | Capped CRF and CBR-like streaming |
| Profile / level | `profile(Profile)`, `level(Level)` (`Level::Auto` or a Table A-1 row) | Level forcing for device targets |
| Lossless | `lossless()` | Clear spelling of `qp(0)` |
| Quality stats | `stats(Stats { psnr: bool, ssim: bool })`; `Picture::stats() -> Option<FrameStats>` | Benchmarks and RC tuning without a second decode |
| NAL type | `Unit::nal_type() -> NalType` | Callers parse byte 4 today |
| Frame type | `Picture::frame_type() -> FrameType` (`Idr`, `I`, `P`) | Muxers need it |
| Validation detail | `Setup::validate(&self) -> core::result::Result<(), ConfigError>` | `Error` must stay a unit struct (a field would break `Err(Error)` patterns), so detail comes from here |
| `Display` + `std::error::Error` for `Error` | text `"avocet: encoder error"` | Lets `?` convert into `Box<dyn Error>` |
| `Debug`, `Clone` for `Setup` | derive | Builders are commonly cloned |
| `Encoder::reconstruction(&self) -> ext::Frame<'_>` | the last reconstructed picture | Bit-exact testing (chapter 4) |

`ConfigError` is a `#[non_exhaustive]` enum with `Display`; it names the parameter and the
violated range, e.g. `OddDimension { width, height }`, `UnsupportedColorspace(Colorspace)`,
`ProfileForbidsLossless(Profile)`.

Setter precedence follows x264: `crf` (or `qp`) set ⇒ `bitrate` is ignored; the last of
`baseline`/`main`/`high`/`profile` wins and only removes tools; `lossless()` with a
Baseline/Main/High restriction is `Err(Error)` at `build` (x264: "profile doesn't support
lossless").

## 1.3 CLI: binary `avocet` (crate `avocet-cli`)

Reference: the `x264` 0.165.3222 command line as recorded in
[spec 02](../spec/02-cli.md). The binary is a drop-in for scripts that call
`x264 [options] -o out.264 in.y4m`: same spellings, same exit statuses, same tagged stderr
lines (`avocet [error]: …` in place of `x264 [error]: …`; scripts match the tag, not the
program name) and the same final line `encoded N frames, F fps, R kb/s`.

Input: y4m (by extension or `--demuxer y4m`), raw planar (`--input-res`), `-` for stdin.
Output: raw Annex B (`.264`, any extension except the container ones below), `-o -` for
stdout. Containers stay out of scope: use `ffmpeg -i out.264 -c copy out.mp4`.

**Supported in the MVP** (each mapped to one `Params` field; option text as x264):
`--preset --tune --profile --level --crf --qp/-q --bitrate/-B --vbv-maxrate --vbv-bufsize
--vbv-init --qpmin --qpmax --qpstep --ipratio --ratetol --keyint/-I (incl. infinite)
--min-keyint/-i --scenecut --no-scenecut --ref/-r --cabac --no-cabac --deblock/-f
--no-deblock --slices --slice-max-mbs --threads --sliced-threads (= slices per thread)
--aq-mode (0, 1) --aq-strength --me (dia, hex) --merange --subme --partitions --8x8dct
--no-8x8dct --no-fast-pskip --chroma-qp-offset --frames --seek --fps --timebase
--input-res --input-csp (i420 yv12 nv12 nv21 rgb bgr bgra) --demuxer (auto raw y4m)
--muxer (auto raw) -o/--output --sar --range --colorprim --transfer --colormatrix
--videoformat --chromaloc --aud --psnr --ssim --quiet --no-progress --verbose/-v
--log-level --dump-yuv --help --longhelp --fullhelp --version`.

**Accepted and ignored, with one `avocet [warning]:` line naming the option** (exit 0):
`--bframes N` (N > 0; uses 0; `--bframes 0` is silent), `--b-adapt --b-bias --b-pyramid
--weightb --no-weightb --direct --open-gop --rc-lookahead --mbtree --no-mbtree --psy
--no-psy --psy-rd --trellis --mixed-refs --no-mixed-refs --no-chroma-me --no-dct-decimate
--deadzone-inter --deadzone-intra --nr --weightp --crf-max --pbratio --qcomp --cplxblur
--qblur --lookahead-threads --non-deterministic --stitchable --force-cfr
--slow-firstpass`; `--me umh|esa|tesa` (uses hex, warns); `--aq-mode 2|3` (uses 1,
warns). These change only x264's internal search or quality heuristics, never the meaning
of the stream, so ignoring them cannot break a pipeline.

**Rejected** with `avocet [error]: <option> is not supported` and exit 255:
`--pass --stats --zones --qpfile --interlaced --tff --bff --fake-interlaced --pulldown
--nal-hrd vbr|cbr --filler --intra-refresh --cqm (other than flat) --cqmfile --cqm4*
--cqm8* --slice-max-size --bluray-compat --avcintra-class --tcfile-in --tcfile-out
--index --input-depth/--output-depth other than 8 --output-csp other than i420
--input-csp i400|i422|yv16|nv16|yuyv|uyvy|v210|i444|yv24 --demuxer avs|lavf|ffms
--muxer mkv|flv|mp4` and output extensions `.mkv .flv .mp4`. Each changes the meaning of
the output, so silently ignoring it would produce a stream the caller did not ask for.

Clamping matches spec 02 (`--crf 60` → 51, `--qp 90` → 51, `--ref 0` → 1, `--deblock 7`
→ 6, `--threads 200` → 128). An unknown option prints `avocet: unrecognized option
'--x'` and exits 255.

| Situation | Exit |
|---|---|
| Success, including warnings, a forced level that is too low, a truncated last frame, 0 input frames | 0 |
| Any `[error]` (bad value, unknown or rejected option, no output, unreadable input, `build` failure) | 255 |
| Write failure on the output (e.g. broken pipe) | 255, after one `[error]` line |

Help text, the `[info]` statistics block and the progress line are avocet's own wording;
only the final `encoded …` line and the tag format are kept byte-compatible.

## 1.4 WebAssembly: crate `avocet-wasm` → npm `@avarok/avocet`

Target `wasm32-unknown-unknown` only (no WASI), built with `wasm-bindgen`. Two binaries
ship in one package, `avocet_simd.wasm` (simd128) and `avocet.wasm` (scalar); the loader
picks the first that `WebAssembly.validate` accepts. MVP is single-threaded: no
`SharedArrayBuffer`, so it runs on pages without cross-origin isolation. The package is
ESM, typed (`.d.ts`), and has no runtime dependencies.

```ts
import { createEncoder } from "@avarok/avocet";   // async: instantiates the module once

const enc = await createEncoder({
  width: 1280, height: 720,          // required, even
  fps: [30, 1],                      // required
  input: "i420",                     // required: "i420" | "nv12" | "rgba" | "bgra"
  preset: "veryfast",                // required: x264 preset names
  rate: { crf: 23 },                 // required: { crf } | { qp } | { bitrateKbps, vbvKbit? }
  keyint: 250,                       // required: frames or "infinite"
  annexb: true,                      // required: false = 4-byte length prefixes (MP4)
});
const hdr: Uint8Array = enc.headers();             // SPS + PPS (+ SEI)
const nals: Uint8Array = enc.encode(frame);        // frame: Uint8Array in the input layout
const info = enc.lastFrame();                      // { keyframe, type, qp, nals: [{type, offset, length}] }
const tail: Uint8Array = enc.flush();              // empty in the MVP (no delay)
const avcC: Uint8Array = enc.decoderConfig();      // AVCDecoderConfigurationRecord for muxers
enc.free();                                        // releases wasm memory
```

Every option is required (no hidden defaults; `presetDefaults(name)` returns the table row
for callers who want one). Amended (record 24.6): x264's tunings `tune` (its `--tune` value),
`aqMode` and `aqStrength` are optional; omitted, the preset's values apply, as they do for an
x264 caller who does not give those options, and the stream is the one without them. Errors throw `AvocetError` (`code`, `message`), e.g.
`code: "odd-dimension"`. `encode` copies the output out of wasm memory, so the returned
array stays valid after the next call. `rgba` input comes straight from
`CanvasRenderingContext2D.getImageData` or `VideoFrame.copyTo`; conversion to 4:2:0 runs in
the core (the same code the Rust `Image::rgb` path uses). A threaded build (wasm threads,
requires cross-origin isolation) is a later work package, not the MVP.
