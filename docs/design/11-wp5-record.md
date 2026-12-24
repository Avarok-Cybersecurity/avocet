# 11. WP5 record: the x264 drop-in

WP5 (06-plan §6.2) delivers:

- the `avocet` crate, whose root is the `x264` crate 0.5.0's API item for item, plus `avocet::ext`;
- input conversion in the core;
- the `avocet` command line;
- the drop-in proofs in `compat/`.

It starts from WP1's I-frame-only CAVLC core, so the only configuration that encodes today is
`ultrafast` (or `--tune fastdecode`), keyint 0 or 1, constant QP 1..51. Every other knob is
parsed, resolved and either wired through `Params` or refused with a named error (11.5).

## 11.1 Running the checks

As 7.1, plus:

```
cargo test --manifest-path compat/x264-api/reference/Cargo.toml   # needs libx264 (pkg-config)
cargo +nightly fuzz run y4m_header                                 # from fuzz/
```

| Variable | Effect |
|---|---|
| `AVOCET_X264_CRATE` | A local `x264-0.5.0.crate`. It is still SHA-256-checked. Without it, `compat/x264-fade` downloads the crate with `curl` into the target directory |

`compat/x264-fade` needs the network (or `AVOCET_X264_CRATE`), `curl` and `tar` at test time.

The CLI, quirk and API stream checks read headers with FFmpeg's `trace_headers`. Under
`AVOCET_SKIP_FFMPEG=1` they fail with a message saying so. They do not pass silently.

The reference build is not a workspace member and is not in CI: it links libx264, which is
GPL.

## 11.2 Results

All run on 2026-12-23 with `AVOCET_MEDIA_DIR` set, `--test-threads 4` and `CARGO_BUILD_JOBS=4`.
The workspace passes 220 tests with 1 ignored. fmt, clippy `-D warnings` and the
file-length check are clean, and `--locked` holds.

| Suite | Tests | What it shows |
|---|---|---|
| core `convert`, `convert_rgb` | 9 | The four 4:2:0 layouts agree. Strides and padding are honoured, and plane-count and size errors are reported. RGB/BGR/BGRA convert to BT.709 limited range, all three byte orders agree, and VerticalFlip reads rows bottom-up |
| core `settings`, `settings_layers` | 11 | x264's layering: preset, then tunes, then explicit settings, then profile cap. Clamps (qp 90 → 51), rate precedence, x264's warnings, and the pending tools' errors |
| core `signalling` | 6 | VUI SAR, signal type and chroma location. AUD first in every access unit. Level 1b as `level_idc` 11 + `constraint_set3` below High and 9 from High. Forced levels |
| `compat/x264-api` (`api`) | 55 | Every COMPAT R1–R43 row's named test, plus Q40 (auto traits), Q41 (library silence) and the `ext` set. avocet is used under the name `x264` |
| the same tests against the real `x264` 0.5.0 | 46 | The tests describe x264 0.5 rather than avocet (11.4). Behaviour that differs is gated by the `avocet` feature |
| `compat/x264-fade` | 5 + 1 ignored | `fade.rs` is fetched, its crate's SHA-256 checked, and it compiles unmodified. A tripwire records that it cannot run yet. The fade checker accepts an equivalent stream and rejects a shifted fade |
| harness `inputs_api` | 2 | I420/YV12/NV12/NV21 (one identical stream for all four) and RGB/BGR/BGRA, with and without VerticalFlip, at 176x144, 18x34 and 1918x1078, through the API. Bit-exact in both decoders. RGB luma tracks BT.709 |
| harness `quirk` | 4 | `sar_written`, `signal_type_rgb_only`, `aud_primary_pic_type` and `slice_layout_matches` (1080p: four slices at 0/2040/4080/6120). Read with `trace_headers`, bit-exact in both decoders |
| harness `cli` | 2 | The CLI's y4m stream (SAR, range, colour, chroma location, level 2, deblock, 3 slices, 30000/1001) and its raw stream (34x18, fastdecode). Both decode to the `--dump-yuv` reconstruction in FFmpeg and OpenH264 |
| `avocet-cli` `cli`, `y4m` | 71 + 3 | Every COMPAT `cli::` name, checked in both directions against `cargo test -- --list`. Golden stderr lines and exit codes. One spawned process each for exit 0 and exit 255. A 14-input malformed y4m corpus |
| `fuzz` `y4m_header` | 30 s | 4.8 M executions, no crash |

Matrix cells added: the Input axis (seven layouts × flip × three sizes) and the CLI streams.
Every one decodes byte for byte to avocet's reconstruction in both FFmpeg and OpenH264, and
parses with `trace_headers`.

## 11.3 Negative controls

Each control changed one thing in a separate worktree of HEAD and ran the named suites. It
then wrote the original bytes back with a fresh write and confirmed `git diff --exit-code`.
All 16 controls below made their tests fail and were restored. The CLI's 22 further controls
are in 11.3.1.

| # | Mutation | Tests that went red |
|---|---|---|
| C1 | BT.709 `KR` 2126 → 2990 | core `rgb_converts_with_bt709_limited_range`; harness `rgb_reconstruction_tracks_bt709_luma` |
| C2 | RGB rounding dropped (`sum >> shift`) | `grey_rgb_is_limited_range_grey`, `rgb_converts_with_bt709_limited_range` |
| C3 | NV21 read as NV12 | `native_420_layouts_agree`; harness `input_layouts_decode_bit_exactly` |
| C4 | VerticalFlip ignored | `vertical_flip_reads_rows_bottom_up`; `types::r40_modifier`. At first `r40` stayed **green**: its picture varied along x only. It was fixed in `81401c4` and then went red |
| C5 | qp clamp 51 → 50 | `rate_precedence_and_clamps` |
| C6 | lossless threshold `crf < 1` → `crf < 0` | `rate_precedence_and_clamps` |
| C7 | RGB colour primaries 1 → 2 | harness `signal_type_rgb_only` |
| C8 | SAR not reduced by its gcd | `vui_writes_sar_signal_type_and_chroma_location`; `quirk::sar_written` |
| C9 | AUD primary_pic_type 0 → 2 | `aud_starts_every_access_unit`; `quirk::aud_primary_pic_type` |
| C10 | length prefix off by one | `setup_rate::r08_annexb_false_length_prefix` |
| C11 | colourspace mask keeps the flag bits | `r16_build_errors`, `r22_echo`, `r36_image_accessors`, `r38_encoding_bits`, `r40_modifier` |
| C12 | fade's pinned SHA-256, last digit changed | all three non-ignored fade tests that fetch |
| C13 | fade checker's luma model +2 levels | `fade_check_accepts_an_equivalent_stream` |
| C14 | CLI `--dump-yuv` bytes XOR 1 | harness `cli_y4m_stream_decodes_bit_exactly`, `cli_raw_stream_decodes_bit_exactly` |
| C15 | CLI `--sar` parsed but dropped | `cli_y4m_stream_decodes_bit_exactly` |
| C16 | slice rows split as `i·(rows−2)/count` | `quirk::slice_layout_matches` (and the other quirk streams) |

The reference build is the control for the API test crate itself. Its first run found four
places where the tests had described avocet instead of x264 0.5, all listed in 11.4. Since
then the same 46 tests pass against both.

### 11.3.1 CLI controls

Each was run with `--exact` on the named test, and every one went red:

- `b-adapt` rejected instead of ignored: `ignored_b_options`
- unknown-option quoting: `unknown_option`
- thread cap 129: `sliced_threads_slices`
- kb/s fps inverted: `final_line_format`
- progress `%.0f`: `progress_format`
- short last frame accepted: `exit_zero_cases`, `y4m::malformed_corpus`
- y4m interlace check removed: `y4m::header_errors`
- y4m size cap 2^40: `y4m::header_errors`
- log level fixed at info: `quiet`
- write error ignored: `exit_255_cases`
- empty-input check removed: `exit_255_cases`
- `--sliced-threads` adds no slices: `sliced_threads_slices`
- last psy tune wins: `tune_two_psy_warns`
- colour "undefined" check uses 0: `vui_signal_options`
- profile read from the wrong SPS bit: `level_parse`
- verbose `Poc` width: `verbose_line`
- `--muxer raw` ignored: `muxer_raw_only`
- `--bframes 0` warns: `bframes_warns`
- spawned binary's "could not open" text: `missing_input`
- raw "requires a resolution" text: `input_res_required`
- `--seek` skips nothing: `seek`

One more control was **green** at first: float fps rounded to hundredths, because 29.97 is
the same at both precisions. A 23.976 case was added in `4243752`, and it then went red.

## 11.4 Deviations from the design

**API**

- `Setup::validate(&self, csp, w, h)` takes `build`'s arguments: level and colourspace checks
  need them.
- `ext::ConfigError` wraps the core's `ConfigError` and adds `NegativeDimension`. The core
  works in `u32`, but x264's signatures take `i32`.
- 01-interface listed nine tunes; `TUNES` has eight rows, because `Tune::None` is the absence
  of a row.
- `Params::from_preset` sets `level`, `signal` and `aud` to named constants
  (`LevelChoice::Auto`, `VideoSignal::ABSENT`, `false`), not defaults: they are part of the
  preset row's x264 meaning.
- `Layout::Rgba` was added beside x264's 15 colourspaces, for WP6's browser path. The `x264`
  root never exposes it.
- Library warnings are returned in `Resolved::warnings`, never printed (Q41). The CLI prints
  them.

**Rate control and settings**

- Rate precedence does not depend on call order: qp, then crf, then bitrate. This is x264's
  observed outcome for every order spec 02 lists.
- `ipratio` is resolved and stored but not applied. Under `--qp 26`, x264 codes I-frames at
  QP 23, and avocet codes 26. This belongs to WP4's rate model.
- `refs`, `scenecut`, `min_keyint`, `aq`, `me`, `merange`, `subme`, `fast_pskip`,
  `qpmin/qpmax/qpstep` and `ratetol` are accepted, range-checked and carried in `Settings`.
  They have no effect on an I-only CQP stream yet (11.5).
- `slice-max-mbs` is refused with `Unsupported("slice-max-mbs")` rather than approximated.

**Signalling**

- SAR is always coded as Extended_SAR (255) with the reduced ratio, except 1:1 (idc 1). A
  decoder reads the same aspect ratio as with the Table E-1 index x264 picks.

**x264 0.5 behaviour, found by the reference build, that avocet does not copy**

- `Encoding::colorspace()` on an encoding that carries flags returns a wrong variant or
  aborts. avocet masks the flags.
- An `Image` with VerticalFlip aborts. avocet encodes it.
- `Modifier` derives no traits. avocet's derives are additive.

The tests assert avocet's behaviour under the `avocet` feature only (COMPAT R38, R40).

**CLI** (the fork's report)

- The unknown-option quoting follows x264's `` `--x' ``.
- An empty input file exits 255. Zero frames on stdin exits 0 with no final line.
- `--quiet` is log level none.
- `--sliced-threads` with automatic threads takes the core count as the slice count, so those
  bytes are machine-dependent. They are deterministic with `--threads N`. The integrator
  should decide this against D2.
- The progress total is estimated from the file size.
- The `\r` progress line is not cleared before a `[debug]` line.

**Commits**

- Test commits come first. `23bc9b3` uses `avocet_harness::trace`, which arrives in
  `a128887`, so 23bc9b3 does not build on its own.
- The CLI's test commit precedes its code in the same way.

## 11.5 Seams: what the integrator wires

Each pending tool fails `build` with a named `ConfigError::Unsupported`, and every refusal
has a test. When a WP lands, remove the refusal in `params/resolve.rs` and update the tests
named here.

**WP2 (P-frames)**

- Drop `"P-frames (keyint > 1, WP2)"` and `"P-frames (the preset's keyint, WP2)"` in `resolve`.
- Map `Settings.keyint`, `min_keyint`, `scenecut` and `refs` to `Params`.
- In `crates/avocet/src/encoder.rs`, frame kinds come from the GOP instead of always
  `FrameKind::Idr`. `Picture::keyframe` and `frame_type` follow from that.
- `FrameSummary` gains inter and skip counts.
- The AUD's `primary_pic_type` must follow the slice types (`aud::PRIMARY_PIC_TYPE_I` is the
  only one today).
- `level_of(&params, &geo, 1)` passes `refs` as the DPB size.

**WP3 (CABAC)**

- Remove the `"CABAC"` refusal in `validate`. `medium` and `Setup::default()` then need only
  WP2 and WP4.

**WP4 (rate control)**

- Replace `"CRF rate control (WP4)"`, `"ABR rate control (WP4)"` and `"VBV (WP4)"`.
- Apply `qpmin/qpmax/qpstep`, `ipratio`, `ratetol` and `aq`.
- Per-frame QP into `Picture`, so the CLI's "Avg QP" and verbose `QP=` stop reporting the
  constant.

**WP8**

- `"8x8 transform (WP8)"` and `"lossless (qp 0)"`, including CRF < 1 → lossless.

**WP7**

- `Setup.threads` is stored and unused.
- `conformance::thread_invariance` (C35) is WP7's.

**When fade runs**

- When `Setup::default()` builds for RGB 480x360, `fade_waits_for_wp2_wp3_wp4` fails. At that
  point delete it and remove the `#[ignore]` on `fade_runs_and_decodes`.

**Tests that assert today's refusals and must be updated**

- The CLI's rate, gop and tools tests.
- `settings_layers`.
- `api::setup_rate`.
- `api::ext::rate_setters_and_precedence` and `tool_setters_reach_the_stream`.

**Shared files changed (all additive)**

- `params/{params,presets,validate,mod}.rs`: `LevelChoice`, `ColourDescription`,
  `VideoSignal`; the `Params` fields `level`, `signal` and `aud`; the `X264_DEFAULT_*`
  constants; `Preset::name` and `from_name`; four `ConfigError` variants.
- `syntax/{sps,vui,mod}.rs`: `constraint_set3`; `Vui::derive` takes the signal.
- `bitstream/{nal,framing}.rs`: `Aud`; `to_length_prefixed`.
- `encoder/{core,mod}.rs`: the AUD, and `EncodedFrame::summary`.
- `input/{layout,mod}.rs`: two `InputError` variants, `from_picture`, `copy_padded` and
  `pad_row`.
- `tests/common/mod.rs`.
- The harness's `Cargo.toml` (dev-dependencies `avocet` and `avocet-cli`), `src/lib.rs`
  (`trace`) and `tests/common/{mod,decoders}.rs`.
- The workspace `Cargo.toml` members.
