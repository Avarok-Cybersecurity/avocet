# Compatibility with x264

Reference: the `x264` crate **0.5.0** and the `x264` CLI **0.165.3222 b35605a**, as
specified in [docs/spec/](spec/). One row per public item of the crate (R), per CLI option
in scope (C; options treated identically share a row, and every option is named) and per
observable x264 behaviour from spec 04/05 (Q). Every row is decided. "Same" means a caller
or a decoder cannot tell the difference through that item; "differs" says how. Tests live
in `compat/x264-api` (`api::`), `crates/avocet-cli/tests` (`cli::`), and the core and
conformance suites (`quirk::`, `conformance::`, `rc::`, `level::`). Additions that x264
does not have are listed in [design chapter 1.2](design/01-interface.md).

## Rust API (`x264` 0.5.0 → `avocet` root)

| # | Item | x264 | avocet | Verdict | Test |
|---|---|---|---|---|---|
| R1 | `Result<T>` | alias of `Result<T, Error>` | same alias | same | `api::r01_result_alias` |
| R2 | `Error` | unit struct, Clone/Copy/Debug/Eq/Hash/PartialEq | same; also `Display`, `std::error::Error` | same (additive impls) | `api::r02_error_traits` |
| R3 | `Setup::default` | library defaults (medium, CRF 23, 3 B-frames, ref 3) | avocet's medium row, CRF 23 | differs: tool values are avocet's, at most 1 B-frame | `api::r03_default_is_medium_crf23` |
| R4 | `Setup::preset` | preset + psy tune + fastdecode + zerolatency | avocet rows (ultrafast codes CABAC, where x264's codes CAVLC; its profile is Main either way, as it codes B pictures; decoding cost: `docs/bench/decode-cost.md`); fastdecode = CAVLC, no deblock; zerolatency drops B pictures and frame threads (no delay), and at ultrafast codes CAVLC, which gives Constrained Baseline as in x264 | differs: values | `api::r04_preset_rows` |
| R5 | `Setup::fastfirstpass` | first-pass speedups | accepted, no effect | differs: no-op (one pass only) | `api::r05_fastfirstpass_noop` |
| R6 | `Setup::fps` | rational fps, sets VUI timing | same (Q8) | same | `api::r06_fps_vui_timing` |
| R7 | `Setup::timebase` | tick for timestamp-driven RC | stored; RC uses fps | differs: no VFR rate control | `api::r07_timebase_passthrough` |
| R8 | `Setup::annexb` | default true; false = 4-byte BE lengths | same | same | `api::r08_annexb_false_length_prefix` |
| R9 | `Setup::bitrate` | ABR kbit/s, ignored when CRF set | same | same | `api::r09_bitrate_abr` |
| R10 | `Setup::baseline` | CAVLC, no B, no 8x8, flat CQM, no weightp; Constrained Baseline | same | same | `api::r10_baseline_constrained` |
| R11 | `Setup::main` | no 8x8, flat CQM | same | same | `api::r11_main` |
| R12 | `Setup::high` | forbids lossless | same | same | `api::r12_high_forbids_lossless` |
| R13 | `Setup::max_keyframe_interval` | keyint; 0 and 1 = all IDR | same; negative → `Err` at build | same | `api::r13_keyint` |
| R14 | `Setup::min_keyframe_interval` | 0 = auto (keyint/10) | same | same | `api::r14_min_keyint_auto` |
| R15 | `Setup::scenecut_threshold` | 0 = strictly periodic IDR | 0 same; > 0 avocet's own detector on the same 0–100 scale | differs: cut positions for > 0 | `api::r15_scenecut_zero_exact` |
| R16 | `Setup::build` | `Err(Error)` on rejected params | same, also for unsupported colourspaces and depths; never panics | same | `api::r16_build_errors` |
| R17 | `Encoder::builder` | = `Setup::default()` | same | same | `api::r17_builder_is_default` |
| R18 | `Encoder::encode` | panics on size/format mismatch; may return 0 units | panics the same; returns 0 units while frames wait for an anchor or are in flight on frame threads; with zerolatency always this frame's units | same (zerolatency: no delay, as x264's) | `api::r18_encode_no_delay` |
| R19 | `Encoder::encode_unchecked` | no check (UB on mismatch) | checks, returns `Err(Error)` | differs: safe on broken promise | `api::r19_unchecked_errs` |
| R20 | `Encoder::headers` | SPS, PPS, options SEI | SPS, PPS, avocet SEI | differs: SEI text only | `api::r20_headers_shape` |
| R21 | `Encoder::flush` | consumes; drains delayed frames | consumes; drains delayed frames (none with zerolatency) | same (zerolatency: always empty) | `api::r21_flush_empty` |
| R22 | `Encoder::width/height/encoding` | echo build args | same | same | `api::r22_echo` |
| R23 | `impl Drop for Encoder` | closes the encoder | same | same | `api::r23_drop` |
| R24 | `Flush::next` | `Option<Result<(Data, Picture)>>` | same signature; `None` at once | same | `api::r24_flush_next` |
| R25 | `Data::len` | NAL unit count | same | same | `api::r25_len_units` |
| R26 | `Data::unit` | panics out of range | same | same | `api::r26_unit_panics` |
| R27 | `Data::entirety` | contiguous bytes of all units | same | same | `api::r27_entirety_contiguous` |
| R28 | `Unit::priority` | nal_ref_idc | same values (Q5) | same | `api::r28_priority` |
| R29 | `AsRef<[u8]> for Unit` | encapsulated NAL incl. start code/length | same (Q4) | same | `api::r29_unit_bytes` |
| R30 | `Picture::keyframe` | IDR (or recovery point) | IDR | same | `api::r30_keyframe` |
| R31 | `Picture::pts` | caller's pts | same | same | `api::r31_pts_echo` |
| R32 | `Picture::dts` | may be negative with B-frames | equals pts | differs: no B-frames | `api::r32_dts_equals_pts` |
| R33 | `Image::new` | panics on invalid planes | same | same | `api::r33_image_new_panics` |
| R34 | `Image::bgr/rgb/bgra` | encoded as 4:4:4 RGB | converted to 4:2:0 BT.709 limited | differs: chroma format | `api::r34_rgb_converted` |
| R35 | `Image::new_unchecked` | no validation | validated at `encode`, `Err` on bad planes | differs: safe | `api::r35_unchecked_validated` |
| R36 | `Image::width/height/encoding` | accessors | same | same | `api::r36_image_accessors` |
| R37 | `Plane { stride, data }` | public fields | same | same | `api::r37_plane_fields` |
| R38 | `Encoding` + 4 methods + `From<Colorspace>` | csp OR flag bits | same bits | same | `api::r38_encoding_bits` |
| R39 | `Colorspace` (15, values 2–16) | all encode | same values; I420 YV12 NV12 NV21 RGB BGR BGRA encode, others `Err` at build | differs: scope | `api::r39_colorspace_values` |
| R40 | `Modifier` | HighDepth 0x2000, VerticalFlip 0x1000 | same values; VerticalFlip works, HighDepth `Err` | differs: no high depth | `api::r40_modifier` |
| R41 | `Preset` (10) | order ultrafast…placebo | same order and discriminants | same | `api::r41_preset_order` |
| R42 | `Tune` (7) | x264 tune effects | same variants; deblock offsets, and AQ as x264 sets it (psnr off; ssim on, its aq-mode 2 coded as variance AQ; strengths 0.6 animation, 0.5 grain, 1.2 stillimage), explicit `aq_mode`/`aq_strength` winning; no psy-rd, deadzone or ratio changes | differs: values | `api::r42_tune_variants`, `tune_aq::tunes_set_aq_on_the_preset`, `cli::cli_psy_tunes_set_aq` |
| R43 | `Priority` (0–3) | repr(i32) values | same | same | `api::r43_priority_values` |

## CLI (`x264` 0.165 → `avocet`)

| # | Option / behaviour | x264 | avocet | Verdict | Test |
|---|---|---|---|---|---|
| C1 | `[options] -o out in` | syntax | same | same | `cli::invocation` |
| C2 | y4m by extension | auto-detect | same | same | `cli::y4m_auto` |
| C3 | `-` stdin | raw unless `--demuxer y4m` | same | same | `cli::stdin_raw` |
| C4 | `--input-res` | required for raw; error 255 when missing | same | same | `cli::input_res_required` |
| C5 | `--input-csp` | 15 layouts | i420 yv12 nv12 nv21 rgb bgr bgra; others error 255 | differs: subset | `cli::input_csp_subset` |
| C6 | `--fps` | float or rational; overrides y4m | same | same | `cli::fps_override` |
| C7 | `--timebase` | timestamp tick | accepted, pass-through | same | `cli::timebase` |
| C8 | `--frames` | stop after N | same | same | `cli::frames` |
| C9 | `--seek` | skip N | same | same | `cli::seek` |
| C10 | `-o`, `--output`, `-o -` | missing → error 255 | same | same | `cli::output_required` |
| C11 | `--muxer`, output extension | raw, mkv, flv (mp4 needs GPAC) | raw/auto; mkv flv mp4 error 255 | differs: no containers | `cli::muxer_raw_only` |
| C12 | `--demuxer` | auto raw y4m avs (lavf, ffms if built) | auto raw y4m; others error 255 | differs: subset | `cli::demuxer_subset` |
| C13 | `--preset` | names or 0–9; invalid → 255 | same parsing; avocet rows | differs: values | `cli::preset_parse` |
| C14 | `--tune` | comma list, one psy tune (warning on two) | same parsing and warning; avocet effects | differs: values | `cli::tune_two_psy_warns` |
| C15 | `--profile` | baseline main high high10 high422 high444; restrictions only | same | same | `cli::profile_restricts` |
| C16 | `--level` | `4.1`, `41`, `1b`; invalid → 255 | same | same | `cli::level_parse` |
| C17 | `--crf` | −12…51, clamp, < 1 → lossless | same | same | `cli::crf_clamp_lossless` |
| C18 | `--qp`, `-q` | 0–81, > 51 → 51, 0 lossless | same | same | `cli::qp_clamp` |
| C19 | `--bitrate`, `-B` | ABR; CRF wins when both | same | same | `cli::crf_beats_bitrate` |
| C20 | `--vbv-maxrate` | warns and ignores without bufsize | same | same | `cli::vbv_maxrate_alone_warns` |
| C21 | `--vbv-bufsize` | warns and ignores without maxrate | same | same | `cli::vbv_bufsize_alone_warns` |
| C22 | `--vbv-init` | fraction ≤ 1 or kbit > 1 | same | same | `cli::vbv_init` |
| C23 | `--qpmin`, `--qpmax` | clamp frame QP; > 51 acts as 51 | same | same | `cli::qp_bounds` |
| C24 | `--qpstep` | max QP change between frames | same meaning | same | `rc::qpstep_bound` |
| C25 | `--ipratio` | I vs P step ratio | same meaning | same | `rc::ipratio_offset` |
| C26 | `--ratetol` | ABR tolerance | same meaning, own controller | same | `rc::ratetol` |
| C27 | `--keyint`, `-I`, `infinite` | IDR spacing; 0/1 all IDR | same | same | `cli::keyint_forms` |
| C28 | `--min-keyint`, `-i` | auto = keyint/10 | same | same | `cli::min_keyint_auto` |
| C29 | `--scenecut`, `--no-scenecut` | x264 detector; 0 = off | off same; on = avocet detector | differs: cut positions | `rc::keyint_exact` |
| C30 | `--ref`, `-r` | 1–16, 0 → 1 | same | same | `cli::ref_clamp` |
| C31 | `--cabac`, `--no-cabac` | entropy mode | same | same | `cli::cabac_flag` |
| C32 | `--deblock a:b`, `-f`, `--no-deblock` | −6…6, 7 → 6 | same | same | `cli::deblock_clamp` |
| C33 | `--slices` | whole MB rows, even split | same layout | same | `quirk::slice_layout_matches` |
| C34 | `--slice-max-mbs` | MBs per slice | same | same | `cli::slice_max_mbs` |
| C35 | `--threads` | speed, and VBV bitrate, change; 200 → 128 | speed only; same clamp; 0 (auto) = the hardware threads, at most AUTO_THREADS_MAX (design 20) | differs: bits thread-invariant | `conformance::thread_invariance`, `cli::sliced_threads_slices` |
| C36 | `--sliced-threads` | one slice per thread | same | same | `cli::sliced_threads_slices` |
| C37 | `--aq-mode` | 0–3 | 0, 1; 2 and 3 → 1 with warning | differs: modes 2/3 | `cli::aq_mode_map` |
| C38 | `--aq-strength` | float | same meaning, own formula | differs: per-MB offsets | `cli::aq_strength` |
| C39 | `--me` | dia hex umh esa tesa | dia hex; umh esa tesa → hex with warning | differs: search set | `cli::me_map` |
| C40 | `--merange` | search range | same | same | `cli::merange` |
| C41 | `--subme` | 0–11 | 0–11 mapped onto avocet refine levels | differs: per-level work | `cli::subme_map` |
| C42 | `--partitions` | i4x4 i8x8 p8x8 p4x4 b8x8 all none | same names; p4x4 and b8x8 ignored with warning | differs: no sub-8x8, no B | `cli::partitions` |
| C43 | `--8x8dct`, `--no-8x8dct` | High 8x8 transform | same | same | `cli::dct8x8` |
| C44 | `--no-fast-pskip` | disables early skip | disables avocet's early skip | same | `cli::no_fast_pskip` |
| C45 | `--chroma-qp-offset` | PPS offset | same | same | `cli::chroma_qp_offset` |
| C46 | `--sar` | aspect_ratio_info | same | same | `quirk::sar_written` |
| C47 | `--range --colorprim --transfer --colormatrix --videoformat --chromaloc` | VUI signal fields | same | same | `cli::vui_signal_options` |
| C48 | `--aud` | AUD per AU | same (Q7) | same | `quirk::aud_primary_pic_type` |
| C49 | `--psnr`, `--ssim` | summary lines plus psy warnings | same line formats; no psy warnings (no psy) | differs: no warning lines | `cli::psnr_ssim_lines` |
| C50 | `--quiet` | drops `[info]`, keeps progress and final line | same | same | `cli::quiet` |
| C51 | `--no-progress` | drops progress line | same | same | `cli::no_progress` |
| C52 | `--verbose`, `-v` | per-frame debug line | same field order | same | `cli::verbose_line` |
| C53 | `--log-level` | none error warning info debug | same | same | `cli::log_level` |
| C54 | `--dump-yuv` | reconstruction | same | same | `conformance::matrix_sample` |
| C55 | `--help --longhelp --fullhelp --version` | x264 text | avocet text | differs: wording | `cli::help_exit0` |
| C56 | `--bframes` | 0–16 | 0 silent; > 0 warns, uses 0 | differs: no B-frames | `cli::bframes_warns` |
| C57 | `--b-adapt --b-bias --b-pyramid --weightb --no-weightb --direct --open-gop` | B-frame tools | warn, ignore; `faster` and slower choose B pictures by content, the faster presets code a fixed pattern | differs: ignored | `cli::ignored_b_options` |
| C58 | `--mbtree --qcomp --cplxblur --qblur --crf-max` | RC heuristics | warn, ignore | differs: ignored | `cli::ignored_rc_options` |
| C58a | `--rc-lookahead --no-mbtree` | frames looked ahead; lower QPs for what later pictures copy, off | same meaning from `medium` on with B pictures; the faster presets look ahead for nothing | differs: `medium` and slower only | `cli::lookahead_options` |
| C59 | `--psy --no-psy --psy-rd --trellis --deadzone-inter --deadzone-intra --nr --no-dct-decimate` | psy/quant heuristics | warn, ignore | differs: ignored | `cli::ignored_psy_options` |
| C60 | `--weightp --mixed-refs --no-mixed-refs --no-chroma-me` | analysis options | warn, ignore | differs: ignored | `cli::ignored_analysis_options` |
| C61 | `--lookahead-threads --non-deterministic --stitchable --force-cfr --slow-firstpass` | threading/mux options | warn, ignore | differs: ignored | `cli::ignored_misc_options` |
| C62 | `--pass --stats` | multipass | error 255 | differs: rejected | `cli::rejected_multipass` |
| C63 | `--zones --qpfile` | per-range overrides | error 255 | differs: rejected | `cli::rejected_zones` |
| C64 | `--interlaced --tff --bff --fake-interlaced --pulldown` | interlace | error 255 | differs: rejected | `cli::rejected_interlace` |
| C65 | `--nal-hrd vbr\|cbr`, `--filler` | HRD SEI, filler | `none` accepted; others error 255 | differs: rejected | `cli::rejected_hrd` |
| C66 | `--intra-refresh` | periodic intra refresh | error 255 | differs: rejected | `cli::rejected_intra_refresh` |
| C67 | `--cqm` (non-flat), `--cqmfile`, `--cqm4*`, `--cqm8*` | custom matrices | `flat` accepted; others error 255 | differs: rejected | `cli::rejected_cqm` |
| C68 | `--slice-max-size` | bytes per slice | error 255 | differs: rejected | `cli::rejected_slice_max_size` |
| C69 | `--bluray-compat --avcintra-class` | special formats | error 255 | differs: rejected | `cli::rejected_formats` |
| C70 | `--tcfile-in --tcfile-out --index` | timecodes, index | error 255 | differs: rejected | `cli::rejected_timecodes` |
| C71 | `--input-depth`/`--output-depth` ≠ 8, `--output-csp` ≠ i420 | high depth, 4:2:2/4:4:4 | error 255 | differs: rejected | `cli::rejected_depth_csp` |
| C72 | unknown option | `unrecognized option`, 255 | same text with `avocet:` | same | `cli::unknown_option` |
| C73 | missing input file | `could not open input file`, 255 | same | same | `cli::missing_input` |
| C74 | exit 0 cases | warnings, low level, truncated input, 0 frames | same | same | `cli::exit_zero_cases` |
| C75 | exit 255 cases | any `[error]` | same; also output write failure | same | `cli::exit_255_cases` |
| C76 | final line | `encoded N frames, F fps, R kb/s` | same format and arithmetic | same | `cli::final_line_format` |
| C77 | progress line | `[P%] n/N frames, F fps, R kb/s, eta …` | same format | same | `cli::progress_format` |
| C78 | `[info]` statistics block | x264's histograms | avocet's own lines, same tags | differs: content | `cli::info_block_tags` |
| C79 | odd width/height with 4:2:0 | error 255 | same | same | `cli::odd_size_error` |

## Observable behaviour (spec 04, 05)

| # | Behaviour | x264 | avocet | Verdict | Test |
|---|---|---|---|---|---|
| Q1 | headers before every IDR | SPS + PPS repeated, identical | same | same | `quirk::headers_every_idr` |
| Q2 | parameter-set ids | SPS 0, PPS 0 | same | same | `quirk::ids_zero` |
| Q3 | SEI | once, first AU, between PPS and slice | same position, own UUID and text | same (position) | `quirk::sei_once_first_au` |
| Q4 | start-code length | 4 bytes before SPS, PPS, first NAL of AU; else 3 | same | same | `quirk::start_code_lengths` |
| Q5 | nal_ref_idc | 3 SPS/PPS/IDR, 2 P, 0 SEI/AUD | same | same | `quirk::ref_idc_values` |
| Q6 | no end-of-sequence, end-of-stream or filler NALs | none | same | same | `quirk::no_eos_filler` |
| Q7 | AUD `primary_pic_type` | per slice type | same | same | `quirk::aud_primary_pic_type` |
| Q8 | VUI timing | num_units_in_tick = den, time_scale = 2·num, fixed_frame_rate 1 | same | same | `quirk::vui_timing` |
| Q9 | SAR | from y4m `A` or `--sar`; absent when unknown | same | same | `quirk::sar_written` |
| Q10 | video_signal_type | absent unless options given | same, except RGB input writes BT.709 colour description | differs: RGB input only | `quirk::signal_type_rgb_only` |
| Q11 | bitstream_restriction | reorder 0 without B; dec buffering = ref frames | same | same | `quirk::bitstream_restriction` |
| Q12 | POC type | 2 without B-frames | 2 always | same | `quirk::poc_type_2` |
| Q13 | frame_num bits | 4 always | 4 for refs ≤ 14; 5 for 15–16 | differs: refs ≥ 15 | `quirk::frame_num_bits` |
| Q14 | max_num_ref_frames | = ref without B | same | same | `quirk::max_num_ref_frames` |
| Q15 | cropping | mod-16 padding, right/bottom offsets | same | same | `quirk::crop_offsets` |
| Q16 | Constrained Baseline signal | profile 66, cs0 = cs1 = 1 | same | same | `quirk::constrained_baseline_flags` |
| Q17 | auto profile | least capable profile covering the tools | same rule | same | `quirk::auto_profile` |
| Q18 | auto level | Table A-1 MaxFS/MaxMBPS/DPB; VBV vs MaxBR × cpbBrVclFactor; ABR as 2× peak; 1b never chosen | same rule | same | `level::matches_x264_rows` |
| Q19 | forced level too low | warnings, encodes with that level_idc | same | same | `cli::level_too_low_warns` |
| Q20 | pic_init_qp | rounded CRF, CQP value, 26 for ABR, 0 lossless | same | same | `quirk::pic_init_qp` |
| Q21 | slice_type | "+5" form (one type per picture) | same | same | `quirk::slice_type_plus5` |
| Q22 | idr_pic_id | alternates 0, 1 | same | same | `rc::keyint_exact` |
| Q23 | IDR placement, scenecut off | exactly every keyint | same | same | `rc::keyint_exact` |
| Q24 | keyint 0 or 1 | all IDR | same | same | `api::r13_keyint` |
| Q25 | CRF < 1 (8-bit) | lossless: CQP 0, High 4:4:4 Predictive, transform bypass | same | same | `conformance::lossless_source_exact` |
| Q26 | lossless with baseline/main/high | error | same (`Err`, CLI 255) | same | `api::r12_high_forbids_lossless` |
| Q27 | CRF and bitrate both set | CRF wins | same | same | `cli::crf_beats_bitrate` |
| Q28 | QP above 51 | CRF, QP, qpmin clamp to 51 | same | same | `cli::qp_clamp` |
| Q29 | CQP per-type offsets | I = P − 3 (ipratio 1.4) | same, derived from ipratio | same | `rc::ipratio_offset` |
| Q30 | bitrate at a given CRF | x264's curve | own monotone scale, +5 CRF ≈ ÷2 | differs: different bitrate per CRF | `rc::crf_scale` |
| Q31 | ABR accuracy | ±2% natural, up to +12% | within max(3%, x264 + 2 points) | differs: own controller, bounded | `rc::abr_accuracy` |
| Q32 | VBV undershoot | 4–35% under target with frame threads | thread-invariant, 1-thread-like accuracy | differs: better at high thread counts | `rc::vbv_accuracy` |
| Q33 | ultrafast deblocking | off (idc 1); a psy tune's offsets do not turn it on | same (WP9 round 2: measured faster at equal or better quality, 14-wp9-record) | same | `api::r04_preset_rows` |
| Q34 | cabac_init_idc | 0 | 0 | same | `quirk::cabac_init_idc_zero` |
| Q35 | deblock offsets | slice_alpha/beta_offset_div2 from `--deblock` | same | same | `cli::deblock_clamp` |
| Q36 | slice boundaries | first_mb at even row splits (0, 2040, 4080, 6120 at 1080p/4) | same | same | `quirk::slice_layout_matches` |
| Q37 | zerolatency with threads | slices = threads | no slices added | differs: deterministic | `api::r04_preset_rows` |
| Q38 | weighted prediction | weightp ≥ 1 from superfast | explicit weights for RefPicList0[0] (luma and chroma) in P slices at every preset, where the stream is Main or more anyway (never in Constrained Baseline); off under `--profile baseline` and `--tune fastdecode` | differs: avocet's own weight estimate; no weighted bi-prediction | `conformance::weighted_fades_decode_bit_exact` |
| Q39 | chroma_qp_index_offset | −2 when psy is on | 0 unless `--chroma-qp-offset` | differs: no psy | `quirk::chroma_qp_offset_default` |
| Q40 | auto traits | `!Send`, `!Sync` | `Send` (some `Sync`) | differs: superset | `api::auto_traits` |
| Q41 | library logging | `[info]`/`[error]` to stderr | silent library | differs: no output | `api::library_is_silent` |
| Q42 | lossless reference/entropy settings | follow the preset (refs, CABAC) | same rule from avocet rows | same | `conformance::lossless_source_exact` |
| Q43 | reconstruction of non-reference pictures | x264 deblocks every picture | deblocked only when read (`--dump-yuv`, `--psnr`, `--ssim`; in the library `ext` `Setup::reconstruction(true)` or the stats), otherwise not filtered; `Encoder::reconstruction()` (an `avocet` addition, not in the x264 crate) is an error without the request; the stream is the same either way | differs: work skipped | `deblock_unread::unread_pictures_keep_the_stream_and_read_ones_decode` |
| Q44 | CRF 51 | P frames at QP 51 | same, whatever the frame's complexity (frame QPs are lifted towards 51 from CRF 45 up) | same | `rc_crf_top::crf_51_codes_p_frames_at_qp_51` |

Totals: 166 rows (43 API, 79 CLI, 44 behaviour); 57 differ (15 API, 30 CLI, 12 behaviour), 109 are the same.
