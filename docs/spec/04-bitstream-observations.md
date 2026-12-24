# 04 — Black-box bitstream observations

Method: x264 0.165.3222 encoded the clips in 07 to raw `.264`. The streams were inspected
with `ffprobe -show_streams`, `ffmpeg -c copy -bsf:v trace_headers -f null -` (log level
trace) and a byte-level start-code scan. The main runs used `--threads 4 --frames 30
--keyint 12` on clip A (1920x1080, 25 fps) for ultrafast, superfast, veryfast and medium,
with CRF 23. Other runs are named where used. Nothing here comes from x264 source.

Avocet does **not** need to reproduce any of these choices bit for bit. It must produce
conforming streams with equivalent capability, and it should reproduce choices that affect
interoperability (profile, level, VUI timing, header repetition) so that it is a drop-in
replacement.

## 1. NAL units and their order

Byte stream (raw `.264`, Annex B):

| Access unit | NAL sequence | Notes |
|---|---|---|
| First (IDR) | SPS, PPS, SEI (user data unregistered), IDR slice(s) | The SEI appears **once per stream**, before the first IDR only. |
| Later IDR | SPS, PPS, IDR slice(s) | SPS and PPS are **repeated before every IDR**, identical each time. |
| Non-IDR | slice(s) | No SEI and no parameter sets. |
| With `--aud` | AUD in front of each of the above | `primary_pic_type` follows the picture's own slice type: 0 for I, 1 for P, 2 for B. A medium run read 0 1 2 2 2 1 2 2 |
| With `--nal-hrd vbr\|cbr` | First AU: SPS, PPS, SEI[buffering period, user data unregistered, picture timing], IDR. Later IDR AUs carry buffering period + picture timing; every other AU carries a picture-timing SEI | Verified with keyint 10 over 30 frames |

- nal_ref_idc is 3 for SPS, PPS and IDR slices. It is 2 for reference P slices and for
  reference B slices (b-pyramid "BREF"). It is 0 for disposable B slices and for SEI and AUD.
- Start codes: 4-byte `00 00 00 01` for SPS, for PPS, and for the first NAL of each access
  unit (the AUD if present, otherwise the first slice of a non-IDR picture). 3-byte
  `00 00 01` for SEI, for the IDR slice that follows SPS/PPS/SEI, and for the 2nd and later
  slices of a picture. This is exactly the set of places where Annex B (B.1.2) requires the
  extra `zero_byte`, and no more.
- No end-of-sequence or end-of-stream NALs. No filler, unless hard CBR (`--nal-hrd cbr` or
  `--filler`) is used.
- `ffprobe` reports `is_avc=false`, extradata 38–42 bytes (SPS+PPS), `codec_tag=0`, and
  `mime_codec_string` `avc1.42c028` (Constrained Baseline L4.0) or `avc1.640028` (High
  L4.0).

Keyframe (IDR) period: with no scene cuts, an IDR comes **exactly every `keyint` frames in
display order**. Keyframes fell at 0, 60, 120, 180 and 240 with `--keyint 60`, and at 0 and
250 with the default keyint on 300 frames. `--keyint infinite` (or a keyint longer than the
clip) gives one IDR. `idr_pic_id` alternates 0, 1, 0, 1 between consecutive IDRs.
`--keyint 1`/`0` makes every frame an IDR.

## 2. SPS (8-bit 4:2:0, values per preset)

Clip A 1920x1080p25. The cells are SPS field values.

| Field | ultrafast | superfast | veryfast | medium |
|---|---|---|---|---|
| profile_idc | 66 | 100 | 100 | 100 |
| constraint_set0/1/2/3/4/5 | 1/1/0/0/0/0 | all 0 | all 0 | all 0 |
| level_idc | 40 | 40 | 40 | 40 |
| seq_parameter_set_id | 0 | 0 | 0 | 0 |
| chroma_format_idc | (absent: Baseline, 4:2:0 implied) | 1 | 1 | 1 |
| bit_depth_luma/chroma_minus8 | (absent) | 0/0 | 0/0 | 0/0 |
| qpprime_y_zero_transform_bypass_flag | (absent) | 0 | 0 | 0 |
| seq_scaling_matrix_present_flag | (absent) | 0 | 0 | 0 |
| log2_max_frame_num_minus4 | 0 | 0 | 0 | 0 |
| pic_order_cnt_type | **2** | 0 | 0 | 0 |
| log2_max_pic_order_cnt_lsb_minus4 | – | 2 | 2 | 2 |
| max_num_ref_frames | 1 | 4 | 4 | 4 |
| gaps_in_frame_num_value_allowed_flag | 0 | 0 | 0 | 0 |
| pic_width_in_mbs_minus1 / pic_height_in_map_units_minus1 | 119 / 67 | same | same | same |
| frame_mbs_only_flag | 1 | 1 | 1 | 1 |
| direct_8x8_inference_flag | 1 | 1 | 1 | 1 |
| frame_cropping_flag; crop L/R/T/B | 1; 0/0/0/4 | same | same | same |
| vui_parameters_present_flag | 1 | 1 | 1 | 1 |

Notes:
- **log2_max_frame_num is always 4 bits, and POC LSB is always 6 bits.** This holds for
  keyint 12, 60, 250, 1000 and infinite alike. frame_num simply wraps mod 16.
- max_num_ref_frames: with 3 B-frames and pyramid it was 4 at both ref 1 (superfast,
  veryfast) and ref 3 (medium). Without B-frames it equals ref: 1 for ultrafast, and 3 for
  lossless medium, which drops the B-frames (see §7). Avocet must signal enough for its own
  reference structure; copying these numbers is not needed.
- Cropping: 1080 is coded as 1088 (68 MB rows), with frame_crop_bottom_offset 4, in units
  of 2 luma rows for 4:2:0. 720 needs no crop (frame_cropping_flag 0).
- POC: type 2 whenever there are no B-frames (ultrafast, zerolatency, lossless). Type 0 with
  B-frames. pic_order_cnt_lsb counts 2 per frame, so frame n in display order has POC 2n
  within the GOP.

### VUI

| Field | Value |
|---|---|
| aspect_ratio_info_present_flag / aspect_ratio_idc | 1 / 1 (square) when the y4m says `A1:1`. 0 when the SAR is unknown (y4m `A0:0`, or raw input without `--sar`) |
| overscan_info_present_flag | 0 |
| video_signal_type_present_flag | 0 (no range, primaries, transfer or matrix unless `--range`, `--colorprim`, `--transfer`, `--colormatrix` or `--videoformat` is given) |
| chroma_loc_info_present_flag | 0 |
| timing_info_present_flag | 1: **num_units_in_tick = fps_den, time_scale = 2 × fps_num**. 25 fps gave 1 / 50, 60 fps gave 1 / 120. |
| fixed_frame_rate_flag | 1 (CFR input) |
| nal_hrd_parameters_present_flag / vcl | 0 / 0 (nal 1 with `--nal-hrd`) |
| pic_struct_present_flag | 0 |
| bitstream_restriction_flag | 1 |
| motion_vectors_over_pic_boundaries_flag | 1 |
| max_bytes_per_pic_denom / max_bits_per_mb_denom | 0 / 0 |
| log2_max_mv_length_horizontal / vertical | 11 / 11 at 1080p L4.0 |
| max_num_reorder_frames | 0 without B-frames, **2** with 3 B-frames and pyramid |
| max_dec_frame_buffering | = max_num_ref_frames (1 or 4 here) |

With `--nal-hrd cbr --bitrate 3000 --vbv-maxrate 3000 --vbv-bufsize 3000` (veryfast), the
HRD fields were:
- `cpb_cnt_minus1 = 0`, `bit_rate_scale = 0`, `cpb_size_scale = 2`;
- `bit_rate_value_minus1 = 46874` and `cpb_size_value_minus1 = 46874` (both mean
  3,000,000 bits);
- `cbr_flag = 1`;
- `initial_cpb_removal_delay_length_minus1 = 18`, `cpb_removal_delay_length_minus1 = 12`,
  `dpb_output_delay_length_minus1 = 6`, `time_offset_length = 0`;
- `low_delay_hrd_flag = 0`.

## 3. PPS (values per preset)

| Field | ultrafast | superfast | veryfast | medium |
|---|---|---|---|---|
| pic_parameter_set_id / seq_parameter_set_id | 0/0 | 0/0 | 0/0 | 0/0 |
| entropy_coding_mode_flag | 0 | 1 | 1 | 1 |
| bottom_field_pic_order_in_frame_present_flag | 0 | 0 | 0 | 0 |
| num_slice_groups_minus1 | 0 | 0 | 0 | 0 |
| num_ref_idx_l0_default_active_minus1 | 0 | 0 | 0 | 2 (ref 3) |
| num_ref_idx_l1_default_active_minus1 | 0 | 0 | 0 | 0 |
| weighted_pred_flag | 0 | 1 | 1 | 1 |
| weighted_bipred_idc | 0 | 2 (implicit) | 2 | 2 |
| pic_init_qp_minus26 | −3 | −3 | −3 | −3 |
| pic_init_qs_minus26 | 0 | 0 | 0 | 0 |
| chroma_qp_index_offset | 0 | 0 | 0 | −2 |
| deblocking_filter_control_present_flag | 1 | 1 | 1 | 1 |
| constrained_intra_pred_flag | 0 | 0 | 0 | 0 |
| redundant_pic_cnt_present_flag | 0 | 0 | 0 | 0 |
| transform_8x8_mode_flag | (absent) | 1 | 1 | 1 |
| pic_scaling_matrix_present_flag | (absent) | 0 | 0 | 0 |
| second_chroma_qp_index_offset | (absent) | 0 | 0 | −2 |

pic_init_qp gets the nominal value of the rate-control mode:
- CRF: the CRF value, rounded. CRF 18 gave minus26 = −8, CRF 23 gave −3, CRF 30 gave +4.
- CQP: the QP. `--qp 30` gave +4.
- ABR and CBR: 26 (minus26 = 0).
- Lossless: 0 (minus26 = −26).

Slices code their QP relative to it via slice_qp_delta.

## 4. Slice headers

Per-slice choices seen in the 30-frame keyint-12 runs:

| Field | ultrafast | superfast / veryfast / medium |
|---|---|---|
| slice_type | 7 (I, all-same) on IDR, 5 (P) otherwise | 7 for I, 5 for P, 6 for B: always the "+5" form, i.e. one slice type per picture |
| GOP pattern (decode order) | I P P P … | I P B B B P B B B … (with 3 B-frames + pyramid the decode order is P, Bref, B, B; e.g. POC 8, 4, 2, 6) |
| first_mb_in_slice | 0 (1 slice) | 0 |
| frame_num | +1 per reference picture, mod 16, reset to 0 at IDR | |
| idr_pic_id | 0, 1, 0, … | |
| no_output_of_prior_pics_flag / long_term_reference_flag | 0 / 0 | |
| num_ref_idx_active_override_flag | 0 (refs fixed at 1) | 1 on most P/B slices: the active count is set per picture (e.g. l0 = 1 for the first P after an IDR, up to 4 later in medium) |
| ref_pic_list_modification_flag_l0 | 0 | 0, except on some P slices in medium (ref > 1) |
| pred_weight_table | absent (weightp 0) | present on P slices (weightp ≥ 1), with luma_log2_weight_denom 0 when no weight is applied |
| adaptive_ref_pic_marking_mode_flag | 0 | mostly 0; 1 on some pictures with B-pyramid (MMCO used) |
| direct_spatial_mv_pred_flag | – | 1 on all B slices (spatial direct) |
| cabac_init_idc | – | 0 always |
| slice_qp_delta | e.g. −3 (IDR), then 3, 2, 2 … | varies per frame, e.g. 7, 7, 8, 7, 8, 3 … (AQ/mbtree; MB-level deltas on top) |
| disable_deblocking_filter_idc | **1** (off) in every slice | 0 (on) |
| slice_alpha_c0_offset_div2 / slice_beta_offset_div2 | – | 0 / 0. These carry `--deblock a:b` directly: `--tune film` gives −1/−1 |

### Slices and threads

| Options (1080p, 68 MB rows) | Slices per picture | first_mb_in_slice values |
|---|---|---|
| default (frame threads) | 1 | 0 |
| `--slices 4` | 4 | 0, 2040, 4080, 6120: bands of 17 rows (120 MBs per row) |
| `--sliced-threads --threads 4` | 4 | 0, 2040, 4080, 6120 |
| `--tune zerolatency --threads 4` | 4 | same |
| `--tune zerolatency` (threads auto: 16) | 16 | bands of ~4 rows |
| `--sliced-threads --threads 16` | 16 | |
| `--sliced-threads --threads 8 --slices 3` | 8 (the thread count overrides `--slices`) | |
| `--sliced-threads --threads 1` | 1 (sliced threading is dropped: `sliced_threads=0`) | |

Slices are always whole MB rows split as evenly as possible. Slice types are the same for
all slices of a picture.

## 5. SEI written by x264

- payloadType **5 (user_data_unregistered)**. payloadSize is coded with 0xFF extension
  bytes (e.g. `05 FF FF A8`, i.e. 678 bytes for medium).
- UUID: `dc45e9bd-e6d9-48b7-962c-d820d923eeef`.
- Then an ASCII, NUL-terminated string:
  `x264 - core 165 r3222 b35605a - H.264/MPEG-4 AVC codec - Copyleft 2003-2025 - http://www.videolan.org/x264.html - options: cabac=1 ref=3 …`
  This is the full effective parameter list as `key=value` pairs separated by spaces. 03
  uses it as the source of truth for preset values.
- It occurs once, in the first access unit, between PPS and the first slice.
- With `--nal-hrd`: buffering period (type 0) and picture timing (type 1) SEIs are also
  written (§1). With `--pic-struct`, picture timing carries pic_struct. Recovery point SEIs
  (type 6) are used with `--intra-refresh` or `--open-gop` (documented; not exercised).
- **Avocet will not imitate the contents.** It may write its own user_data_unregistered SEI
  with its own UUID and version string, or none at all. Tools only use the x264 SEI to read
  the encoder settings, and ffprobe/ffmpeg show it as "User Data Unregistered SEI message"
  without depending on it.

## 6. Automatic profile and level

Profile: the least capable profile that covers the features in use (03 §5). Constrained
Baseline sets constraint_set0 = constraint_set1 = 1. Main and High set no constraint flags.

Level: x264 picks the lowest level whose Table A-1 limits hold for frame size (MaxFS),
MB rate (MaxMBPS), DPB size (MaxDpbMbs), and bitrate/CPB when VBV is set. Measured with
2-frame encodes (same result for ultrafast and medium unless noted):

| Resolution @ fps | Level |
|---|---|
| 176x144 @ 15 | 1.0 |
| 352x288 @ 30 | 1.3 |
| 640x480 @ 30 | 3.0 |
| 1280x720 @ 30 | 3.1 |
| 1280x720 @ 60 | 3.2 |
| 1920x1080 @ 25 / 30 | 4.0 |
| 1920x1080 @ 60 | 4.2 |
| 2560x1440 @ 60 | 5.1 |
| 3840x2160 @ 30 | 5.1 |
| 3840x2160 @ 60 | 5.2 |

DPB pushes the level up: at 720p60, medium with `--ref 8` (preset slower) is 4.0 and with
`--ref 16` it is 5.0.

Bitrate pushes it too (1080p30):
- With VBV, the check is `vbv-maxrate` against MaxBR × cpbBrVclFactor (Table A-2).
  - High: 25000 stays 4.0, while 25001 and 50000 give 4.1. That is MaxBR 20000 × 1.25 for
    L4.0.
  - Constrained Baseline (ultrafast): 20000 stays 4.0, while 20001 gives 4.1. That is
    MaxBR 20000 × 1.0.
- ABR without VBV behaves as if the peak were 2× the target. At High, 10000 gives 4.0,
  20000 to 31250 give 4.1, and 31251 and 50000 give 5.0. (4.2 is skipped because it has the
  same MaxBR as 4.1.)
- `--level` forces the level_idc. When the forced level is too low the encode only warns
  (see 02).

## 7. Lossless (`--qp 0`, also any `--crf` < 1 in 8-bit)

| Field | ultrafast `--qp 0` | medium `--qp 0` |
|---|---|---|
| Profile | **High 4:4:4 Predictive**, profile_idc 244, no constraint flags | same |
| chroma_format_idc | 1 (still 4:2:0) | 1 |
| qpprime_y_zero_transform_bypass_flag | **1** | 1 |
| pic_order_cnt_type | 2 | 2: B-frames are turned off (`bframes=0`) |
| max_num_ref_frames | 1 | 3 |
| entropy_coding_mode_flag | 0 (CAVLC) | 1 (CABAC) |
| transform_8x8_mode_flag | absent | 1 |
| pic_init_qp_minus26 | −26, with slice_qp_delta 0 → QP 0 everywhere | same |
| chroma_qp_index_offset | 0 | 0 (psy is switched off: `psy=0`) |
| slice types | I then P | I then P only |
| options string differences | `rc=cqp qp=0` | `psy=0 trellis=0 fast_pskip=0 bframes=0 mbtree=0 rc=cqp qp=0` |

- Decoded output is bit-identical to the source. SHA-256 of the decoded planes equalled
  SHA-256 of the y4m planes on all four clips; see `lossless_bitexact` in
  `data/x264-baseline.jsonl`.
- Bitrate is very high: ~229 Mbit/s for 1080p25 clip A with ultrafast (8 frames), and
  ~197 Mbit/s with medium.
- `--profile baseline|main|high` with `--qp 0` is an error (`… profile doesn't support
  lossless`).

## 8. Things avocet should match for drop-in compatibility

1. Annex B output. SPS+PPS before every IDR (repeat headers), with the same IDs (0/0).
2. Profile and level chosen automatically by the rules in §6. Constrained Baseline is
   signalled with constraint_set0+1.
3. VUI timing as num_units_in_tick = den and time_scale = 2·num, with fixed_frame_rate_flag
   = 1. SAR is copied from the input. bitstream_restriction with correct
   max_num_reorder_frames and max_dec_frame_buffering, which lets decoders output frames
   with minimum delay.
4. Mod-16 padding with frame cropping, in the bottom and right offsets.
5. An IDR exactly every keyint frames when scene-cut detection is off.
6. Without B-frames, use POC type 2, so that zero-latency decoders never wait.
7. Lossless signalled as High 4:4:4 Predictive with transform bypass.
