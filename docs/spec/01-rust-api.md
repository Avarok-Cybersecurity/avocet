# 01 — Rust API surface to match

Clean-room note: everything here comes from the rustdoc pages of the `x264` crate on
docs.rs, the crates.io metadata, the public C header `x264.h` (declarations and their
comments only) and `ffmpeg -h encoder=libx264`. No implementation source was read.
Wording is ours.

## 1. Which Rust routes exist

| Route | Crate / mechanism | Version observed | Licence | What it is |
|---|---|---|---|---|
| Safe wrapper | `x264` | 0.5.0 (2022-12-04; also 0.4.0, 0.3.0, 0.2.x, 0.1.x) | MIT (crate metadata); links GPL libx264 | Small safe builder/encoder API. Repo listed as github.com/quadrupleslap/x264. ~215k downloads. Depends on `x264-sys ^0.2` and `pkg-config ^0.3` (build). |
| Raw FFI | `x264-sys` | 0.2.3 | (per crate) | bindgen-style raw bindings to `x264.h`; docs.rs shows a single re-exported module `x264`. Everything in section 4 below is reachable through it. |
| Via FFmpeg | `ffmpeg-next` / `ffmpeg-sys-next` with an FFmpeg built `--enable-libx264` | n/a | GPL when libx264 enabled | Encoder name `libx264`; options set as AVOptions (section 5). |

`avocet` should offer a drop-in for the `x264` crate surface (section 2) first. The C
param struct (section 4) is the vocabulary that every route ultimately maps to, so we list
the fields an MVP must understand.

## 2. `x264` crate 0.5.0 — complete public surface

All items are at crate root. 40 of 40 items are documented on docs.rs; none carry examples.

### 2.1 Type alias

- `pub type Result<T> = std::result::Result<T, Error>;`

### 2.2 `Error`

- `pub struct Error;` — a unit struct, no fields, no payload, no message. Doc: "something
  bad happened".
- Derives/impls shown: `Clone, Copy, Debug, Eq, Hash, PartialEq`.
- Not shown: `Display`, `std::error::Error`. So callers cannot `?` it into `Box<dyn Error>`.
  (Avocet may add `Display` + `std::error::Error` as a strict superset; that does not break
  source compatibility.)
- There are no error codes or strings to match. Every failure (open failure, encode
  failure, header failure) collapses into `Error`.

### 2.3 `Setup` (builder)

`pub struct Setup` — fields private. Impl `Default` (`Setup::default()`); no `Debug`/`Clone`
listed. Auto traits: `!Send`, `!Sync` (it holds raw pointers inside — i.e. it wraps a
`x264_param_t`).

| Item | Signature | Behaviour per docs |
|---|---|---|
| `preset` | `pub fn preset(preset: Preset, tune: Tune, fast_decode: bool, zero_latency: bool) -> Self` | New builder from a preset + one psy tune + the two non-psy tunes as booleans (maps to `x264_param_default_preset(preset, "tune[,fastdecode][,zerolatency]")`). |
| `default` | `fn default() -> Self` (trait) | Builder with library defaults (no preset/tune; equivalent to the "medium" defaults listed in 03). |
| `fastfirstpass` | `pub fn fastfirstpass(self) -> Self` | Speeds up a first pass (maps to `x264_param_apply_fastfirstpass`). |
| `fps` | `pub fn fps(self, num: u32, den: u32) -> Self` | Frame rate as a rational, frames/second. |
| `timebase` | `pub fn timebase(self, num: u32, den: u32) -> Self` | Timebase for timestamp-driven rate control, seconds per tick. |
| `annexb` | `pub fn annexb(self, annexb: bool) -> Self` | Annex B start codes on/off. **Default true.** With false, each NAL is prefixed by a 4-byte big-endian length (for MP4/MOV). |
| `bitrate` | `pub fn bitrate(self, bitrate: i32) -> Self` | Approximate bitrate limit in kbit/s (1000-based). Switches rate control to ABR. |
| `baseline` | `pub fn baseline(self) -> Self` | Apply Baseline profile restrictions. |
| `main` | `pub fn main(self) -> Self` | Apply Main profile restrictions. |
| `high` | `pub fn high(self) -> Self` | Apply High profile restrictions. |
| `max_keyframe_interval` | `pub fn max_keyframe_interval(self, interval: i32) -> Self` | Max frames between keyframes (keyint). |
| `min_keyframe_interval` | `pub fn min_keyframe_interval(self, interval: i32) -> Self` | Min frames between keyframes (min-keyint). |
| `scenecut_threshold` | `pub fn scenecut_threshold(self, threshold: i32) -> Self` | Scene-cut aggressiveness; 0 guarantees a keyframe exactly every `max_keyframe_interval` frames. |
| `build` | `pub fn build<C: Into<Encoding>>(self, csp: C, width: i32, height: i32) -> Result<Encoder>` | Open the encoder for this input format and size. Fails with `Error` if the library rejects the parameters. Consumes the builder. |

Notes:
- The `Encoder::builder` doc text mentions `Setup::new`, but no `new` exists on `Setup` in
  0.5.0 — a doc inconsistency. Avocet need not add `new`.
- There is no setter for CRF, QP, VBV, threads, refs, B-frames, slices or level in this
  crate. Defaults for those come from the preset (see 03): e.g. CRF 23 unless `bitrate` is
  called. Threads are "auto" (library default).
- Profile setters are restrictions, not promotions (C header: applying "high" to a
  Baseline-compatible configuration leaves the stream Baseline).

### 2.4 `Encoder`

`pub struct Encoder` — fields private. `Drop` implemented (closes the encoder). `!Send`,
`!Sync`.

| Item | Signature | Behaviour |
|---|---|---|
| `builder` | `pub fn builder() -> Setup` | Same as `Setup::default()`. |
| `encode` | `pub fn encode(&mut self, pts: i64, image: Image<'_>) -> Result<(Data<'_>, Picture)>` | Feed one frame with a presentation timestamp. **Panics** if the image's width, height or encoding differ from the encoder's. Returns the NAL units produced by this call (may be empty because of lookahead/B-frame delay) and the output picture info. |
| `encode_unchecked` | `pub unsafe fn encode_unchecked(&mut self, pts: i64, image: Image<'_>) -> Result<(Data<'_>, Picture)>` | As `encode` without the dimension/format check; caller guarantees they match. |
| `headers` | `pub fn headers(&mut self) -> Result<Data<'_>>` | The stream headers to send before any frame data. Observed: 3 units, SPS + PPS + x264's options SEI (§2.12). Avocet: SPS + PPS, plus an optional SEI of its own. |
| `flush` | `pub fn flush(self) -> Flush` | Consumes the encoder; drain delayed frames. |
| `width` | `pub fn width(&self) -> i32` | Required input width. |
| `height` | `pub fn height(&self) -> i32` | Required input height. |
| `encoding` | `pub fn encoding(&self) -> Encoding` | Required input encoding. |

Lifetimes: the returned `Data<'_>` borrows the encoder mutably; it must be consumed before
the next `encode`/`headers` call. This mirrors the C rule that NAL payload memory is only
valid until the next `x264_encoder_encode`/`x264_encoder_headers` call.

Delay: with the default preset (B-frames 3, lookahead 40, threads auto) the first few
`encode` calls return empty `Data` (len 0). The C API exposes
`x264_encoder_delayed_frames` / `_maximum_delayed_frames`; the Rust crate does not —
callers drain with `flush`.

### 2.5 `Flush`

`pub struct Flush` — private fields, `!Send`, `!Sync`. Not an `Iterator` (no trait impl
listed) — a lending pattern:

- `pub fn next(&mut self) -> Option<Result<(Data<'_>, Picture)>>` — next delayed frame,
  `None` when the encoder holds nothing more. Intended use: `while let Some(r) = flush.next()`.

### 2.6 `Data<'a>` and `Unit<'a>`

`pub struct Data<'a>` — the NAL units of one call, `!Send`, `!Sync`.

- `pub fn len(&self) -> usize` — number of NAL units (not bytes).
- `pub fn unit(&self, i: usize) -> Unit<'a>` — panics if `i >= len()`.
- `pub fn entirety(&self) -> &[u8]` — all units as one contiguous byte slice (C header
  guarantees payloads of one call are sequential in memory). In Annex B mode this is a
  ready-to-write byte stream fragment (start codes included).

`pub struct Unit<'a>` — one NAL unit.

- `pub fn priority(&self) -> Priority` — the NAL's `nal_ref_idc` as an enum.
- `impl AsRef<[u8]> for Unit<'a>` — the NAL bytes, already encapsulated (start code or
  4-byte length prefix, emulation prevention applied).
- Auto: `Send`/`Sync` when `&'a [u8]` is.

Note: there is no accessor for the NAL type in the safe crate; callers parse byte 4 (Annex B)
themselves. The C struct carries it (`i_type`), see 4.1.

### 2.7 `Picture`

`pub struct Picture` — output info for one encoded frame. `!Send`, `!Sync`, no trait impls.

- `pub fn keyframe(&self) -> bool` — whether this frame is a keyframe (IDR, or recovery
  point when intra-refresh/open-GOP is used).
- `pub fn pts(&self) -> i64` — presentation timestamp (the one the caller passed in).
- `pub fn dts(&self) -> i64` — decoding timestamp. With B-frames the first DTS values are
  negative (C header: "initial frames may have a negative dts"). Observed in CLI streams:
  with 3 B-frames, the first packet's DTS is two frame durations before PTS 0 (see 04).

### 2.8 `Image<'a>` and `Plane<'a>`

`pub struct Image<'a>` — borrowed input picture (private fields; `!Send`, `!Sync`).

| Item | Signature | Notes |
|---|---|---|
| `new` | `pub fn new<E: Into<Encoding>>(format: E, width: i32, height: i32, planes: &[Plane<'a>]) -> Self` | **Panics** if a plane is invalid (wrong count, stride too small, data too short). |
| `bgr` | `pub fn bgr(width: i32, height: i32, data: &'a [u8]) -> Self` | Packed 24-bit BGR. |
| `rgb` | `pub fn rgb(width: i32, height: i32, data: &'a [u8]) -> Self` | Packed 24-bit RGB. |
| `bgra` | `pub fn bgra(width: i32, height: i32, data: &'a [u8]) -> Self` | Packed 32-bit BGRx. |
| `new_unchecked` | `pub unsafe fn new_unchecked(format: Encoding, width: i32, height: i32, planes: &[Plane<'a>]) -> Self` | No validation. |
| `width` / `height` | `pub fn width(&self) -> i32`, `pub fn height(&self) -> i32` | |
| `encoding` | `pub fn encoding(&self) -> Encoding` | |

`pub struct Plane<'a> { pub stride: i32, pub data: &'a [u8] }` — public fields; stride in
bytes per row. Auto `Send`/`Sync`.

### 2.9 `Encoding`, `Colorspace`, `Modifier`

`pub struct Encoding` (Copy, Clone, Debug, Eq, Hash, PartialEq; `From<Colorspace>`):
- `pub fn add_modifier(self, m: Modifier) -> Self`
- `pub fn remove_modifier(self, m: Modifier) -> Self`
- `pub fn has_modifier(self, m: Modifier) -> bool`
- `pub fn colorspace(self) -> Colorspace`

It is a colourspace value OR'd with flag bits, i.e. the C `i_csp` integer.

`#[repr(u32)] pub enum Colorspace` (Copy, Clone, Debug, Eq, Hash, PartialEq). Discriminants equal
the C `X264_CSP_*` values:

| Variant | Value | Layout |
|---|---|---|
| `I420` | 2 | Y, then U, V planes subsampled 2x2 |
| `YV12` | 3 | Y, then V, U planes subsampled 2x2 |
| `NV12` | 4 | Y, then one interleaved UV plane, 2x2 |
| `NV21` | 5 | Y, then one interleaved VU plane, 2x2 |
| `I422` | 6 | Y, U, V planes, 2x1 |
| `YV16` | 7 | Y, V, U planes, 2x1 |
| `NV16` | 8 | Y + interleaved UV, 2x1 |
| `YUYV` | 9 | one packed plane, YUYV order, 2x1 |
| `UYVY` | 10 | one packed plane, UYVY order, 2x1 |
| `V210` | 11 | packed 10-bit 4:2:2 in 32-bit words |
| `I444` | 12 | Y, U, V full-resolution planes |
| `YV24` | 13 | Y, V, U full-resolution planes |
| `BGR` | 14 | packed 24-bit |
| `BGRA` | 15 | packed 32-bit, last byte padding |
| `RGB` | 16 | packed 24-bit |

(C also defines `I400` = 1 (monochrome), not exposed by the crate.)

`#[repr(i32)] pub enum Modifier`: `HighDepth = 8192` (0x2000, 16-bit samples) and
`VerticalFlip = 4096` (0x1000, image stored bottom-up).

Encoded output chroma format follows the input family: 4:2:0 inputs produce 4:2:0 streams,
4:2:2 inputs 4:2:2 (High 4:2:2), 4:4:4/RGB inputs 4:4:4 (High 4:4:4 Predictive) — the
installed library is built `--chroma-format=all`, bit depth 8 and 10 (x264_config.h:
`X264_BIT_DEPTH 0`, `X264_CHROMA_FORMAT 0` = no restriction). **Avocet MVP: I420/YV12/NV12
8-bit only; other values must return `Err(Error)` from `build`, not panic.**

### 2.10 `Preset`, `Tune`, `Priority`

`pub enum Preset` (Copy, Clone, Debug, Eq, Hash, PartialEq), in order:
`Ultrafast, Superfast, Veryfast, Faster, Fast, Medium, Slow, Slower, Veryslow, Placebo`
(implicit discriminants 0..9 — the same numbering as the C "preset may be given as a
number" rule).

`pub enum Tune` (same derives): `None, Film, Animation, Grain, StillImage, Psnr, Ssim`.
(`fastdecode` and `zerolatency` are the two booleans of `Setup::preset`.)

`#[repr(i32)] pub enum Priority` (same derives): `Disposable = 0, Low = 1, High = 2,
Highest = 3` (= `nal_ref_idc`). Observed in x264 streams: SPS/PPS/IDR slices 3 (Highest),
reference P/B 2 (High), non-reference B 0, SEI 0 (see 04).

### 2.11 Thread-safety summary

`Encoder`, `Setup`, `Image`, `Data`, `Picture`, `Flush` are all `!Send + !Sync` in 0.5.0
(raw pointers inside). Avocet types can be `Send` (a superset is compatible), but must not
require `Send` of user data.


## 2.12 Black-box behaviour of `x264` 0.5.0 (observed)

A throwaway program built against `x264 = "=0.5.0"` and Homebrew libx264 0.165.3222. It used
only the documented signatures; the crate source was not read. Frames were 64x48 I420
synthetic gradients.

| Probe | Observed |
|---|---|
| `Setup::default().build(I420, 64, 48)` then `headers()` | 3 units: SPS (priority Highest, 27 B incl. start code), PPS (Highest, 10 B), SEI (Disposable, 689 B: the options string). Start codes are 4, 4 and 3 bytes. Library prints `profile High, level 1.0`. |
| Default setup, 6 × `encode` | **All six calls return 0 units** (lookahead and B-frame delay). Everything comes out of `flush()`. |
| `Picture` returned with 0 units | **Meaningless**: `keyframe=true`, `pts=0`, and an uninitialised-looking `dts` (e.g. 6103728384). Callers must ignore `Picture` when `Data::len() == 0`. Avocet should return a defined value; any value is compatible. |
| First frame out (default) | 4 units: SPS, PPS, SEI, IDR. The headers are repeated in-band although `headers()` was already called, so repeat-headers is on. `dts = -2` with pts 0, so DTS starts two frame ticks early with 3 B-frames/pyramid. |
| Later frames (default) | One slice NAL each, in decode order: pts 4, 2, 1, 3, 5 with dts −1, 0, 1, 2, 3. nal_ref_idc 2 for P/Bref and 0 for B. |
| `Setup::preset(Ultrafast, None, false, true)` (zerolatency) | Every `encode` returns its own frame immediately. Frame 0 is SPS+PPS+SEI+IDR. pts == dts. Constrained Baseline. |
| `.annexb(false)` | No start codes. Each unit has a 4-byte big-endian length prefix (SPS 24 B = 4 + 20). |
| `.baseline().bitrate(500).max_keyframe_interval(3)` on veryfast | First 4 `encode` calls return nothing (rc lookahead 10). After that, an IDR every 3 frames, each preceded by SPS+PPS. The SEI appears only before the first IDR. |
| Width 63 with I420 | `build` returns `Err(Error)`. libx264 logs `x264 [error]: width not divisible by 2 (63x48)` to stderr. |
| `encode` with a 32x32 image on a 64x48 encoder | Panics with an `assert_eq` failure (left 32, right 64). |
| `Image::new(I420, …)` with one plane | Panics with an assertion failure on the plane count. |
| Logging | libx264's `[info]` lines (cpu caps, profile/level, end-of-stream statistics) go to **stderr by default**; the crate exposes no log control. Avocet should be quiet by default or follow the same convention. Either way it must not write to stdout. |

## 3. COMPAT rows (one per public item)

Status column for implementers to fill in.

| # | Item | Kind | Must-match behaviour | Status |
|---|---|---|---|---|
| R1 | `x264::Result<T>` | alias | `Result<T, Error>` | |
| R2 | `x264::Error` | unit struct | Copy/Clone/Debug/Eq/Hash/PartialEq; no payload | |
| R3 | `Setup::default` | fn | defaults = library defaults (03, "medium") | |
| R4 | `Setup::preset` | fn | preset + tune + fastdecode + zerolatency | |
| R5 | `Setup::fastfirstpass` | fn | apply first-pass speedups (no-op for 1-pass MVP acceptable if documented) | |
| R6 | `Setup::fps` | fn | rational fps; sets VUI timing (04 §VUI) | |
| R7 | `Setup::timebase` | fn | timestamp tick | |
| R8 | `Setup::annexb` | fn | default true; false = 4-byte BE length prefix | |
| R9 | `Setup::bitrate` | fn | ABR in kbit/s | |
| R10 | `Setup::baseline` | fn | no CABAC, no B, no 8x8dct, flat CQM, no weightp; signal Constrained Baseline when satisfied | |
| R11 | `Setup::main` | fn | no 8x8dct, flat CQM | |
| R12 | `Setup::high` | fn | no lossless | |
| R13 | `Setup::max_keyframe_interval` | fn | keyint | |
| R14 | `Setup::min_keyframe_interval` | fn | min-keyint | |
| R15 | `Setup::scenecut_threshold` | fn | 0 disables scene-cut I frames | |
| R16 | `Setup::build` | fn | `Err(Error)` on invalid params/unsupported format | |
| R17 | `Encoder::builder` | fn | = `Setup::default()` | |
| R18 | `Encoder::encode` | fn | panics on size/format mismatch; may return 0 units | |
| R19 | `Encoder::encode_unchecked` | unsafe fn | no check | |
| R20 | `Encoder::headers` | fn | SPS+PPS (+ optional SEI) for the whole stream | |
| R21 | `Encoder::flush` | fn | consumes; drains delayed frames | |
| R22 | `Encoder::width/height/encoding` | fns | echo build args | |
| R23 | `impl Drop for Encoder` | trait | releases resources | |
| R24 | `Flush::next` | fn | `Option<Result<(Data, Picture)>>` | |
| R25 | `Data::len` | fn | count of NAL units | |
| R26 | `Data::unit` | fn | panics out of range | |
| R27 | `Data::entirety` | fn | contiguous bytes of all units | |
| R28 | `Unit::priority` | fn | nal_ref_idc | |
| R29 | `impl AsRef<[u8]> for Unit` | trait | encapsulated NAL bytes | |
| R30 | `Picture::keyframe` | fn | | |
| R31 | `Picture::pts` | fn | | |
| R32 | `Picture::dts` | fn | may be negative with B-frames | |
| R33 | `Image::new` | fn | panics on invalid planes | |
| R34 | `Image::bgr/rgb/bgra` | fns | packed RGB inputs (MVP: may convert to 4:2:0 or return Err at build) | |
| R35 | `Image::new_unchecked` | unsafe fn | | |
| R36 | `Image::width/height/encoding` | fns | | |
| R37 | `Plane { stride, data }` | struct | public fields | |
| R38 | `Encoding` + 4 methods + `From<Colorspace>` | struct | csp OR flags | |
| R39 | `Colorspace` (15 variants, values 2..16) | enum | repr(u32) values | |
| R40 | `Modifier` (HighDepth 0x2000, VerticalFlip 0x1000) | enum | repr(i32) values | |
| R41 | `Preset` (10 variants) | enum | order | |
| R42 | `Tune` (7 variants) | enum | order | |
| R43 | `Priority` (0..3) | enum | repr(i32) values | |

## 4. The C API concepts behind it (from `x264.h`, build 165)

`X264_BUILD` is 165; the open function is versioned (`x264_encoder_open_165`) so mismatched
headers fail at link time.

### 4.1 NAL output

`x264_nal_t`: `i_ref_idc` (priority 0..3), `i_type` (NAL type: 1 slice, 5 IDR slice, 6 SEI,
7 SPS, 8 PPS, 9 AUD, 12 filler; 2-4 data partitions unused), `b_long_startcode`,
`i_first_mb` / `i_last_mb` (slice extent), `i_payload` (bytes incl. start code/length),
`p_payload`, `i_padding`. Payload is fully encapsulated. In non-Annex-B mode the 4-byte
start code is replaced by a 4-byte size equal to `i_payload - 4`.

Black-box: in the CLI's Annex B output the first NAL of every access unit (AUD, or SPS, or the
first slice) and every SPS/PPS get a 4-byte start code (`00 00 00 01`); SEI NALs, the IDR
slice that follows the headers, and second-and-later slices of a picture get 3-byte start
codes (`00 00 01`). Decoders accept either; matching this is cosmetic (see 04 §1).

### 4.2 Parameters (`x264_param_t`) — the fields an MVP must honour

| Group | Fields | Default (medium) |
|---|---|---|
| Threads | `i_threads` (0 = auto), `i_lookahead_threads`, `b_sliced_threads`, `b_deterministic`, `i_sync_lookahead` | auto; auto picks 1.5x logical cores for frame threads (24 on 16 cores at 1080p; capped lower at small heights: 22 at 720p) |
| Picture | `i_width`, `i_height`, `i_csp`, `i_bitdepth`, `i_level_idc` (-1 auto), `i_frame_total` | |
| VUI | `vui.{i_sar_width,i_sar_height,i_overscan,i_vidformat,b_fullrange,i_colorprim,i_transfer,i_colmatrix,i_chroma_loc}` | SAR unknown → no aspect_ratio_info; SAR 1:1 (e.g. y4m `A1:1`) → aspect_ratio_idc 1; others "undef" (not written) |
| GOP | `i_frame_reference` (3), `i_dpb_size`, `i_keyint_max` (250), `i_keyint_min` (0=auto → keyint/10, observed 25), `i_scenecut_threshold` (40), `b_intra_refresh`, `i_bframe` (3), `i_bframe_adaptive` (1), `i_bframe_bias` (0), `i_bframe_pyramid` (2=normal), `b_open_gop` | |
| Loop filter | `b_deblocking_filter` (1), `i_deblocking_filter_alphac0`, `i_deblocking_filter_beta` (0,0; range -6..6) | |
| Entropy | `b_cabac` (1), `i_cabac_init_idc` (0) | |
| Misc | `b_interlaced`, `b_constrained_intra`, `i_cqm_preset` (flat), custom CQMs | |
| Logging | `pf_log`, `p_log_private`, `i_log_level`, `b_full_recon`, `psz_dump_yuv` | |
| Analysis | `analyse.{intra,inter,b_transform_8x8,i_weighted_pred,b_weighted_bipred,i_direct_mv_pred,i_chroma_qp_offset,i_me_method,i_me_range,i_mv_range,i_subpel_refine,b_chroma_me,b_mixed_references,i_trellis,b_fast_pskip,b_dct_decimate,i_noise_reduction,f_psy_rd,f_psy_trellis,b_psy,i_luma_deadzone[2],b_psnr,b_ssim}` | see 03 |
| Rate control | `rc.{i_rc_method (CQP 0/CRF 1/ABR 2), i_qp_constant, i_qp_min, i_qp_max, i_qp_step, i_bitrate, f_rf_constant, f_rf_constant_max, f_rate_tolerance, i_vbv_max_bitrate, i_vbv_buffer_size, f_vbv_buffer_init, f_ip_factor, f_pb_factor, b_filler, i_aq_mode, f_aq_strength, b_mb_tree, i_lookahead, 2-pass stats, f_qcompress, f_qblur, f_complexity_blur, zones}` | see 05 |
| Cropping | `crop_rect.{i_left,i_top,i_right,i_bottom}` — added to the implicit mod-16 crop | 0 |
| HDR SEI | `mastering_display.*`, `content_light_level.*`, `i_alternative_transfer` | off |
| Muxing | `b_aud` (0), `b_repeat_headers` (SPS/PPS before every keyframe; the CLI's raw output does repeat them before every IDR, observed), `b_annexb` (1), `i_sps_id` (0), `b_vfr_input` (1), `b_pulldown`, `i_fps_num/den`, `i_timebase_num/den`, `b_tff`, `b_pic_struct`, `b_fake_interlaced`, `b_stitchable` | |
| Slicing | `i_slice_max_size`, `i_slice_max_mbs`, `i_slice_min_mbs`, `i_slice_count`, `i_slice_count_max` | 0 (one slice) |
| Low latency | `nalu_process` callback (per-NAL, requires no frame threads) | null |

Functions: `x264_param_default`, `x264_param_parse(param, name, value)` (returns 0,
`X264_PARAM_BAD_NAME` -1, `X264_PARAM_BAD_VALUE` -2, `X264_PARAM_ALLOC_FAILED` -3; range
checks happen at open, not parse), `x264_param_cleanup`, `x264_param_default_preset(param,
preset, tune)` (presets may be given as "0".."9"; tunes joined with any of `,./-+`, at most
one psy tune), `x264_param_apply_fastfirstpass`, `x264_param_apply_profile(param, profile)`
(profiles `baseline, main, high, high10, high422, high444`). The documented CLI ordering is:
default_preset → user options → apply_fastfirstpass → apply_profile.

Encoder: `x264_encoder_open`, `x264_encoder_reconfig` (subset of params, takes effect on the
next encoded frame), `x264_encoder_parameters` (read back effective params),
`x264_encoder_headers` (SPS+PPS, returns byte count, negative on error),
`x264_encoder_encode(h, &nal, &n, pic_in, pic_out)` (returns bytes, 0 if nothing output yet,
negative on error; `pic_in = NULL` drains), `x264_encoder_close`,
`x264_encoder_delayed_frames`, `x264_encoder_maximum_delayed_frames`,
`x264_encoder_intra_refresh`, `x264_encoder_invalidate_reference(h, pts)`,
`x264_nal_encode` (for the `nalu_process` path).

Pictures: `x264_picture_t { i_type (force type: AUTO 0, IDR 1, I 2, P 3, BREF 4, B 5,
KEYFRAME 6), i_qpplus1 (force QP+1; 0 = auto), i_pic_struct, b_keyframe, i_pts, i_dts,
param (per-frame reconfig), img, prop, hrd_timing, extra_sei, opaque }`,
`x264_image_t { i_csp, i_plane, i_stride[4], plane[4] }`,
`x264_image_properties_t { quant_offsets (per-MB float QP offsets, requires AQ), mb_info
(X264_MBINFO_CONSTANT), out: f_ssim, f_psnr_avg, f_psnr[3], f_crf_avg }`.
`x264_picture_init`, `x264_picture_alloc(pic, csp, w, h)` (-1 on bad csp/alloc),
`x264_picture_clean`.

Levels: `x264_levels[]` — table of `{level_idc, mbps, frame_size, dpb, bitrate, cpb,
mv_range, mvs_per_2mb, slice_rate, mincr, bipred8x8, direct8x8, frame_only}` terminated by
`level_idc = 0`. These are the H.264 Table A-1 values (see 08); avocet should derive its own
table from the standard.

Name tables exported as constants: presets, tunes, profiles, `x264_motion_est_names`
(`dia hex umh esa tesa`), `x264_direct_pred_names` (`none spatial temporal auto`),
`x264_b_pyramid_names` (`none strict normal`), overscan, video format, full range, colour
primaries/transfer/matrix names (indexed by their Annex E code points), NAL-HRD names
(`none vbr cbr`).

## 5. FFmpeg `libx264` AVOptions (ffmpeg 9.1)

Capabilities: `dr1 delay threads reorderedopaque flush reconframe`. Pixel formats:
`yuv420p yuvj420p yuv422p yuvj422p yuv444p yuvj444p nv12 nv16 nv21 yuv420p10le yuv422p10le
yuv444p10le nv20le gray gray10le`.

| AVOption | Type / default | Maps to |
|---|---|---|
| `preset` | string, "medium" | preset |
| `tune` | string | tune |
| `profile` | string | apply_profile |
| `fastfirstpass` | bool, true | fast first pass |
| `level` | string | `--level` |
| `passlogfile`, `stats` | string | stats file |
| `wpredp` | string | weightp |
| `a53cc` | bool, true | A/53 captions SEI |
| `x264opts` | string | `key=value:...` raw x264 options |
| `x264-params` | dictionary | same, `:`-separated `key=value` (preferred) |
| `crf` | float, -1 (unset) | `--crf` |
| `crf_max` | float, -1 | `--crf-max` |
| `qp` | int, -1 | `--qp` |
| `aq-mode` | int: none 0, variance 1, autovariance 2, autovariance-biased 3 | |
| `aq-strength` | float | |
| `psy` | bool auto | |
| `psy-rd` | string "rd:trellis" | |
| `rc-lookahead` | int | |
| `weightb` | bool auto | |
| `weightp` | int: none 0, simple 1, smart 2 | |
| `ssim` | bool | print SSIM |
| `intra-refresh` | bool | |
| `bluray-compat` | bool | |
| `b-bias` | int | |
| `b-pyramid` | int: none 0, strict 1, normal 2 | |
| `mixed-refs`, `8x8dct`, `fast-pskip`, `aud`, `mbtree` | bool auto | |
| `deblock` | string "alpha:beta" | |
| `cplxblur` | float | |
| `partitions` | string list | |
| `direct-pred` | int: none 0, spatial 1, temporal 2, auto 3 | |
| `slice-max-size` | int | |
| `nal-hrd` | int: none 0, vbr 1, cbr 2 | |
| `avcintra-class` | int | |
| `me_method` / `motion-est` | int: dia 0, hex 1, umh 2, esa 3, tesa 4 | |
| `forced-idr` | bool, false | forced keyframes become IDR |
| `coder` | int: default -1, cavlc/vlc 0, cabac/ac 1 | |
| `b_strategy` | int | b-adapt |
| `chromaoffset` | int | chroma QP offset |
| `sc_threshold` | int | scenecut |
| `noise_reduction` | int | nr |
| `udu_sei` | bool, false | pass user-data-unregistered side data as SEI |
| `mb_info` | bool, false | |

Generic AVCodecContext options also map through (bitrate `-b:v`, `-g` keyint,
`-keyint_min`, `-bf`, `-refs`, `-qmin`/`-qmax`, `-maxrate`, `-bufsize`, `-threads`,
`-slices`, `-flags +cgop`, `-flags -global_header` etc.). With a global-header muxer (MP4),
ffmpeg asks for SPS/PPS once in extradata and turns off header repetition.
