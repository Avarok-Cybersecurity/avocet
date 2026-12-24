# H.264 encoding ecosystem: Rust crates, browser packages, x264

Research note for avocet. Status as of 2026-12-23. Figures are snapshots and
change daily. Source keys refer to the table at the end; all sources were
retrieved 2026-12-23. Project descriptions are the projects' own claims,
quoted or paraphrased from their registry pages; they were not tested here.
No codec source code was read for this note.

Column notes: "All-time" and "90-day" are crates.io `downloads` and
`recent_downloads` (crates.io counts the last 90 days as recent) [C1].
"Reverse deps" are crates.io reverse-dependency totals where queried [C1],
otherwise lib.rs "Used in N crates (M directly)" [C3]. Version counts come
from the crates.io sparse index [C2].

## 1. Rust crates

### Bindings to C/C++ encoders

| Crate | Latest (versions) | Licence field | All-time | 90-day | Last release | Reverse deps | Repository |
|---|---|---|---|---|---|---|---|
| `x264` | 0.5.0 (8) | MIT | 214,639 | 87,063 | 2022-12-04 | 3 | github.com/quadrupleslap/x264 |
| `x264-sys` | 0.2.3 (5) | MIT | 266,326 | 112,739 | 2026-04-12 | 7 | github.com/rust-av/x264-rs |
| `openh264` | 0.9.10 (52) | BSD-2-Clause | 3,448,437 | 2,292,440 | 2026-11-10 | 92 | github.com/ralfbiedert/openh264-rs |
| `openh264-sys2` | 0.9.10 (39) | BSD-2-Clause | 3,556,500 | 2,400,782 | 2026-11-10 | 13 direct (lib.rs) | same |
| `ffmpeg-next` | 9.1.0 (34) | WTFPL | 10,300,784 | 2,981,036 | 2026-11-11 | 147 direct (lib.rs) | github.com/zmwangx/rust-ffmpeg |
| `ffmpeg-sys-next` | 9.1.1 (31) | WTFPL | 10,704,248 | 3,071,019 | 2026-11-11 | not queried | github.com/zmwangx/rust-ffmpeg-sys |
| `video-toolbox` | 0.3.1 (6) | MIT OR Apache-2.0 | 66,844 | 63,625 | 2026-06-09 | 5 (lib.rs) | github.com/rust-media/apple-media-rs |
| `videotoolbox` | 0.23.0 | MIT OR Apache-2.0 | 25,704 | 18,677 | 2026-12-10 | not queried | github.com/doom-fish/videotoolbox-rs |

Sources: [C1] [C2] [C3].

Notes:

- `x264` is "An x264 wrapper, so that you can safely encode H.264 video"; it
  depends on `x264-sys`, which generates bindings against a system-installed
  x264 found via pkg-config/system-deps [C3]. The `x264` crate's MIT field
  covers the wrapper. The x264 library it links is GPL-2.0 or commercially
  licensed (Section 3). lib.rs lists about 24,500 downloads per month for
  `x264` and 34,500 for `x264-sys` [C3]. `x264-next` is deprecated in favour
  of `x264` [C3].
- `openh264-sys2` "contains a fully self-contained version of OpenH264
  alternatively, a libloading wrapper around precompiled OpenH264 binaries"
  [C3]. Building from the bundled source and loading Cisco's binary differ
  in who pays patent fees (see patents.md, OpenH264). lib.rs reports about
  913,000 downloads per month for `openh264` [C3].
- `ffmpeg-next` is a "Safe FFmpeg wrapper", "currently in maintenance mode",
  compatible with FFmpeg 3.4 to 8.0 [C3]. H.264 encoding through it depends
  on how the linked FFmpeg was built (e.g. with libx264, which makes the
  FFmpeg build GPL [X3]).
- `video-toolbox` gives "Safe bindings to VideoToolbox framework" [C3];
  `videotoolbox` describes "hardware H.264/HEVC/ProRes encode and decode on
  macOS" [C3]. Both call Apple's OS encoder.

### Pure-Rust H.264 encoders found

Search method: lib.rs search "h264 encoder" and crate pages it links,
plus a web search for "pure Rust H.264 encoder" [C3].

| Crate | Latest (versions) | Licence | All-time | 90-day | First release | What it says it supports |
|---|---|---|---|---|---|---|
| `less-avc` | 0.1.6 (7) | MIT OR Apache-2.0 | 59,032 | 4,382 | 2022-11-19 | Lossless only, all-intra (PCM macroblocks); 8- and 12-bit mono 4:0:0 and 4:2:0; 8-bit RGB as 4:4:4 (High 4:4:4 Predictive); no `unsafe`; `no_std` + alloc. CAVLC/CABAC listed as "worthy of consideration", not implemented. 0 reverse deps. |
| `rusty_h264` (+ `rusty_h264-encoder`) | 0.19.0 (27) | BSD-2-Clause | 51,672 (facade); 115,225 (encoder crate) | 31,739; 94,803 | 2026-06-27 | Encoder: "Baseline/Main: intra, P-frames, quarter-pel ME, CABAC, adaptive quantization, ABR rate control"; claims every frame decodes bit-exactly under ffmpeg across QP 0–51; `forbid(unsafe_code)` core; portable Rust SIMD on by default, scalar with default features off. Also a decoder. |
| `oxideav-h264` | 0.2.1 (19) | MIT | 24,553 | 21,139 | 2026-04-18 | Encoder: "CAVLC and CABAC. I / P / B pictures. Rate control (CQP, CBR, capped VBR, constant quality). 8 to 14 bit, lossless, and every chroma format. Interlaced coding." No `unsafe`, no C dependencies. States a clean-room policy with ITU-T H.264 (2024-08) as sole source. Also a decoder. |

Sources: [C1] [C2] [C3].

Not found: a `rav1e`-style, widely adopted pure-Rust H.264 encoder from an
established multimedia organisation. All three above are single-maintainer
or small-team projects; two of them were first published in 2026 [C1].
None of their registry pages makes a patent statement [C3].

## 2. In the browser

### npm packages

Weekly downloads are npm's "last-week" counts for 2026-12-16 to 2026-12-22
[N2]. Versions, licences and release dates from the npm registry [N1].

| Package | Latest | Released | Licence field | Weekly downloads | H.264 encoding path |
|---|---|---|---|---|---|
| `@ffmpeg/core` | 0.13.0 | 2026-12-21 | GPL-2.0-or-later | 510,518 | FFmpeg compiled to wasm, single-threaded; build lists x264 [N3] |
| `@ffmpeg/core-mt` | 0.13.0 | 2026-12-21 | GPL-2.0-or-later | 28,353 | Multithreaded variant of the above [N3] |
| `@ffmpeg/ffmpeg` | 0.13.0 | 2026-12-21 | MIT | 1,159,101 | JS wrapper that loads a core package |
| `h264-mp4-encoder` | 1.0.12 | 2020-08-19 | MIT | 133,001 | Wasm build of minih264 (README: "public domain") plus libmp4v2 (MPL 1.1) [N4] |
| `mp4-wasm` | 1.0.6 | 2021-12-14 | MIT | 123,949 | Muxer; H.264 encoding "via WebCodecs" [N4] |
| `mp4-muxer` | 5.2.2 | 2025-07-02 | MIT | 764,493 | Muxer in TypeScript "with support for WebCodecs API" (no encoder) |
| `mediabunny` | 1.66.8 | 2026-12-15 | MPL-2.0 | 9,726,290 | Codecs "hardware-accelerated using the WebCodecs API" [N4] |
| `@remotion/webcodecs` | 4.0.551 | 2026-12-21 | "SEE LICENSE IN LICENSE.md" | 244,999 | "Media conversion in the browser" (WebCodecs) |
| `libav.js` | 6.11.9 | 2026-11-16 | LGPL-2.1 | 2,515 | FFmpeg libraries compiled to wasm |
| `libavjs-webcodecs-polyfill` | 0.5.5 | 2025-07-04 | 0BSD | 6,754 | WebCodecs polyfill on libav.js |
| `@enaium/x264-kmp` | 1.0.1-fixed.0.165.0 | 2026-11-19 | GPL-2.0-only | 75 | "Emscripten-compiled x264 module" |
| `@enaium/openh264-kmp` | 1.0.1-fixed.2.7.0 | 2026-11-19 | BSD-2-Clause | 3,614 | OpenH264 decoder only ("decoder module") |
| `tinyh264` | 0.0.7 | 2021-09-18 | Apache-2.0 | 59,387 | Decoder only |

Sources: [N1] [N2] [N3] [N4]. Searches for `openh264-wasm`,
`@wasm-codecs/openh264` and `x264-wasm` found no such packages [N1]. An npm
search for "openh264" found no wasm OpenH264 *encoder* package [N5].

On ffmpeg.wasm: its documentation lists the toolchain and libraries it is
built with, including x264, and marks only x265 as "@ffmpeg/core-mt only"
[N3]; the npm licence field of both core packages is GPL-2.0-or-later [N1].

Software (wasm) H.264 encoders with the most weekly downloads: `@ffmpeg/core`
(GPL-2.0-or-later, via x264) and `h264-mp4-encoder` (MIT, minih264, last
release 2020). The largest packages by downloads (`mediabunny`,
`mp4-muxer`) do not encode H.264 themselves; they call WebCodecs.

### WebCodecs `VideoEncoder` support

| Browser | WebCodecs / `VideoEncoder` | Source |
|---|---|---|
| Chrome (desktop) | Since 94 | [W1][W2] |
| Chrome for Android | Supported (caniuse marks 159 as supported) | [W1][W2] |
| Edge | Since 94 | [W1][W2] |
| Safari (macOS) | `VideoEncoder` since 16.4; caniuse marks 16.4–18.x as partial ("Video-only support") and 26.0+ as full | [W1][W2] |
| Safari on iOS | Since 16.4 (same notes as Safari) | [W1][W2] |
| Firefox (desktop) | Since 130 | [W1][W2] |
| Firefox for Android | Not supported (BCD `version_added: false`; caniuse "n" through 162) | [W1][W2] |
| Samsung Internet | Since 17.0 | [W1] |

API support does not guarantee H.264 encode support: the codec is chosen
with a full codec string, and "individual devices and browsers may only
support a subset" [W3]. A third-party dataset from one site's users
(7,655,853 sessions) reports encoder support of 63.76% across all `avc1`
strings, 99.64% for `avc1.42001f` (Baseline, level 3.1) and about 87% for
many other Baseline/Main/High strings, with no per-browser breakdown and no
collection date shown [W4].

## 3. x264

- **Licence.** "Released under the terms of the GNU GPL" [X1]; the COPYING
  file in the repository is the GNU GPL version 2 [X2]. "x264 is also
  available under a commercial license"; contact x264licensing@videolan.org
  [X1].
- **Version.** x264 uses rolling revisions, not tagged releases. VideoLAN's
  newest prebuilt binary for macOS arm64 is `x264-r3222-b35605a`, dated
  2025-06-08 [X4]. Debian sid/forky package it as
  `2:0.165.3223+git20250910.0480cb0-1` (API build 165, revision 3223) [X5].
- **Speed, as VideoLAN describes it.** "best-in-class performance,
  compression, and features", able to encode "4 or more 1080p streams in
  realtime on a single consumer-level computer" [X1].
- **In FFmpeg.** Enabling GPL components such as libx264 makes the whole
  FFmpeg build GPL [X3].

## Sources (all retrieved 2026-12-23)

| Key | Source |
|---|---|
| C1 | crates.io API, `https://crates.io/api/v1/crates/<name>` and `/reverse_dependencies`, e.g. https://crates.io/api/v1/crates/x264 |
| C2 | crates.io sparse index, e.g. https://index.crates.io/x2/64/x264 , https://index.crates.io/op/en/openh264 |
| C3 | lib.rs crate pages, e.g. https://lib.rs/crates/x264 , https://lib.rs/crates/x264-sys , https://lib.rs/crates/openh264 , https://lib.rs/crates/openh264-sys2 , https://lib.rs/crates/ffmpeg-next , https://lib.rs/crates/less-avc , https://lib.rs/crates/rusty_h264 , https://lib.rs/crates/rusty_h264-encoder , https://lib.rs/crates/oxideav-h264 , https://lib.rs/crates/video-toolbox , https://lib.rs/crates/x264-next ; search https://lib.rs/search?q=h264+encoder |
| N1 | npm registry, `https://registry.npmjs.org/<package>`, e.g. https://registry.npmjs.org/@ffmpeg/core |
| N2 | npm downloads API, e.g. https://api.npmjs.org/downloads/point/last-week/@ffmpeg/core |
| N3 | ffmpeg.wasm documentation, Overview: https://ffmpegwasm.netlify.app/docs/overview |
| N4 | Package READMEs in the npm registry (h264-mp4-encoder, mp4-wasm, mediabunny): https://registry.npmjs.org/h264-mp4-encoder , https://registry.npmjs.org/mp4-wasm , https://registry.npmjs.org/mediabunny |
| N5 | npm search API: https://registry.npmjs.org/-/v1/search?text=openh264 , ?text=x264 , ?text=h264%20encoder%20wasm |
| W1 | caniuse data, WebCodecs: https://raw.githubusercontent.com/Fyrd/caniuse/main/features-json/webcodecs.json (page: https://caniuse.com/webcodecs) |
| W2 | MDN browser-compat-data, VideoEncoder (BCD 8.1.14): https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/VideoEncoder.json (page: https://developer.mozilla.org/docs/Web/API/VideoEncoder) |
| W3 | MDN, WebCodecs API: https://developer.mozilla.org/en-US/docs/Web/API/WebCodecs_API |
| W4 | WebCodecs Fundamentals, codec support table: https://webcodecsfundamentals.org/datasets/codec-support-table/ |
| X1 | VideoLAN, x264: https://www.videolan.org/developers/x264.html |
| X2 | x264 COPYING (licence file): https://code.videolan.org/videolan/x264/-/raw/master/COPYING |
| X3 | FFmpeg, Legal: https://ffmpeg.org/legal.html |
| X4 | VideoLAN artifacts: https://artifacts.videolan.org/x264/release-macos-arm64/ |
| X5 | Debian sources API: https://sources.debian.org/api/src/x264/ |
