# 08 — Pointers into the H.264 standard

## Edition to use

- **Rec. ITU-T H.264 (V16) (06/2026)**, "Advanced video coding for generic audiovisual
  services", in force. Identical text: ISO/IEC 14496-10.
- Landing page: https://www.itu.int/rec/T-REC-H.264-202606-I/en
- Free PDF (854 pages): https://www.itu.int/rec/dologin_pub.asp?lang=e&id=T-REC-H.264-202606-I!!PDF-E&type=items
- The previous edition, V15 (08/2024), has the same clause and table numbering for
  everything below. V15 and V16 only add SEI messages (V16: eleven new ones in Annex D).
  If you prefer V15: https://www.itu.int/rec/T-REC-H.264-202408-S/en
- Conformance specification: **Rec. ITU-T H.264.1 (02/2016)**,
  https://www.itu.int/rec/T-REC-H.264.1/en (see 07 for the bitstreams).

Clause and table numbers below were checked against the V16 PDF. Page numbers are left out
because they move between editions. Each summary is ours.

## Conventions and building blocks

| Topic | Where | Summary |
|---|---|---|
| Arithmetic, Clip3, Median, rounding | 5.1–5.7 | Integer operator semantics used throughout (`>>` is arithmetic, `/` truncates toward zero). |
| Picture formats, chroma sampling, SubWidthC/SubHeightC | 6.2 | Sample arrays per chroma_format_idc, bit depth, and crop geometry. |
| MB/partition/block scans and neighbour derivation | 6.4.1–6.4.13 | Raster MB addressing, 4x4/8x8 block index ↔ position maps, and the A/B/C/D neighbour availability rules. Every predictor and every context index depends on these. |
| Exp-Golomb ue/se/me/te | 9.1, 9.1.1, 9.1.2; Tables 9-1..9-4 | Header coding. me(v) mapping of coded_block_pattern for CAVLC is Table 9-4. |

## Bitstream structure

| Topic | Where | Summary |
|---|---|---|
| NAL unit syntax and header | 7.3.1, 7.4.1; **Table 7-1** | 1-byte header (forbidden bit, nal_ref_idc, nal_unit_type). Types used by an MVP are 1, 5, 6, 7, 8, 9 and 12. |
| Emulation prevention | 7.3.1 (the `emulation_prevention_three_byte` loop), 7.4.1 semantics, 7.4.1.1 (informative SODB→RBSP) | Insert 0x03 after any 0x0000 pair that is followed by 0x00–0x03 in the RBSP. |
| AU / NAL ordering rules | 7.4.1.2 (with 7.4.1.2.3 for the order inside an access unit) | AUD first if present, then SPS/PPS, then SEI before the first VCL NAL of the picture, then slices in order. |
| Annex B byte stream | Annex B, B.1.1 (syntax), B.1.2 (semantics) | Start code `00 00 01`, optionally preceded by a `zero_byte`. The zero_byte (4-byte form) is required before SPS, PPS and the first NAL of an AU. |
| RBSP trailing bits | 7.3.2.11 / 7.4.2.11 | Stop bit, then zero-pad to a byte boundary. Slice RBSPs also use cabac_zero_words: 7.3.2.10. |
| SPS | 7.3.2.1.1 (syntax), 7.4.2.1.1 (semantics); scaling lists 7.3.2.1.1.1, Tables 7-2..7-4 | profile/constraint flags, level, chroma format, bit depth, transform bypass, frame_num/POC sizes, ref count, MB dimensions, cropping, VUI. |
| PPS | 7.3.2.2 / 7.4.2.2 | Entropy mode, default ref counts, weighted prediction, init QP, chroma QP offset, deblocking control, transform_8x8_mode_flag (High). |
| SEI container | 7.3.2.3, 7.3.2.3.1 / 7.4.2.3; payloads in Annex D | payloadType and payloadSize are coded as runs of 0xFF plus a last byte. |
| AUD | 7.3.2.4 / 7.4.2.4; **Table 7-5** | primary_pic_type. |
| Filler data | 7.3.2.7 / 7.4.2.7 | For hard CBR. |
| Slice layer | 7.3.2.8 | header + data + trailing bits |
| Slice header | 7.3.3 / 7.4.3; **Table 7-6** (slice_type) | first_mb, slice_type (0..4, plus 5 to mean "all slices in the picture have this type"), pps id, frame_num, idr_pic_id, POC lsb, direct_spatial_mv_pred, ref idx override, cabac_init_idc, slice_qp_delta, deblocking control. |
| Ref list modification | 7.3.3.1 / 7.4.3.1; Table 7-7 | |
| Pred weight table | 7.3.3.2 / 7.4.3.2 | Explicit weighted prediction for P (weightp). An MVP can skip it by setting weighted_pred_flag=0. |
| Dec ref pic marking | 7.3.3.3 / 7.4.3.3; Tables 7-8, 7-9 | Sliding window, or MMCO. An MVP can use sliding window only. |
| Slice data | 7.3.4 / 7.4.4 | mb_skip_run (CAVLC) or mb_skip_flag (CABAC), end_of_slice_flag, MB loop. |
| Macroblock layer | 7.3.5 / 7.4.5; **Tables 7-10, 7-11 (I), 7-13 (P), 7-14 (B), 7-15 (cbp chroma)** | mb_type, transform_size_8x8_flag, coded_block_pattern, mb_qp_delta, I_PCM. TransformBypassModeFlag is defined in 7.4.5 (under mb_qp_delta). |
| MB prediction | 7.3.5.1 / 7.4.5.1; Table 7-16 | prev_intra4x4_pred_mode / rem mode, intra_chroma_pred_mode, ref_idx, mvd. |
| Sub-MB prediction | 7.3.5.2 / 7.4.5.2; Tables 7-17, 7-18 | P_8x8 / B_8x8 sub-types. |
| Residual syntax | 7.3.5.3 (residual), 7.3.5.3.1 (residual_luma), 7.3.5.3.2 (residual_block_cavlc), 7.3.5.3.3 (residual_block_cabac) / 7.4.5.3 | Block order: luma DC (I16x16), luma AC/4x4/8x8, chroma DC, chroma AC. |

## Decoding processes the encoder must mirror (reconstruction must be bit-exact)

| Topic | Where | Summary |
|---|---|---|
| POC | 8.2.1, 8.2.1.1 (type 0), 8.2.1.3 (type 2) | x264 uses type 2 when there are no B-frames and type 0 otherwise (see 04). |
| Ref list init | 8.2.4, 8.2.4.1, 8.2.4.2 | P: descending PicNum. B: by POC distance. |
| Ref marking | 8.2.5, 8.2.5.3 (sliding window), 8.2.5.4 (MMCO) | |
| Intra 4x4 luma | 8.3.1; 8.3.1.1 (mode prediction, most-probable mode), 8.3.1.2 (9 modes, sub-clauses 8.3.1.2.1–.9); **Table 8-2** | Includes the rule that substitutes top-right samples when they are unavailable. |
| Intra 8x8 luma (High) | 8.3.2; 8.3.2.1, 8.3.2.2 (reference sample filtering 8.3.2.2.1, then 9 modes); Table 8-3 | |
| Intra 16x16 luma | 8.3.3, 8.3.3.1–8.3.3.4; Table 8-4 | V, H, DC, Plane. |
| Intra chroma | 8.3.4, 8.3.4.1–8.3.4.4; Table 8-5 | DC (computed per 4x4 sub-block), H, V, Plane. |
| I_PCM | 8.3.5 | Raw samples; useful as an escape and for lossless fallback. |
| Inter: mv / refidx derivation | 8.4.1 | |
| P_Skip mv | 8.4.1.1 | Zero mv if A or B is unavailable or is a zero-mv ref0 neighbour; otherwise the median predictor. |
| B_Skip / Direct | 8.4.1.2 (spatial 8.4.1.2.2, temporal 8.4.1.2.3); Tables 8-6..8-9 | x264 default is spatial direct (direct_spatial_mv_pred_flag=1 observed). |
| MV prediction | 8.4.1.3, 8.4.1.3.1 (median), 8.4.1.3.2 (neighbour motion data) | Includes the directional rules for 16x8 and 8x16 partitions. |
| Chroma mv | 8.4.1.4; Table 8-10 (field only) | Frame coding: the chroma mv equals the luma mv, read at 1/8 chroma-sample units. |
| Inter sample prediction | 8.4.2, 8.4.2.1 (ref picture selection), 8.4.2.2 | |
| Luma interpolation | **8.4.2.2.1**; Tables 8-11, 8-12 | 6-tap (1,−5,20,20,−5,1) half-sample filter, quarter samples by rounded averaging, edge samples clamped. |
| Chroma interpolation | **8.4.2.2.2** | Bilinear at 1/8 sample: ((8−x)(8−y)A + …+32)>>6. |
| Weighted prediction | 8.4.2.3, 8.4.2.3.1 (default), 8.4.2.3.2 (weighted); 8.4.3 (implicit and explicit weights) | |
| Residual transform decoding: overview | 8.5 | |
| 4x4 luma | 8.5.1 | |
| Intra16x16 luma (DC Hadamard) | 8.5.2, 8.5.10 | 4x4 Hadamard on the 16 DC coefficients, then scaling. |
| 8x8 luma (High) | 8.5.3, 8.5.13 (8.5.13.1 scaling, 8.5.13.2 transform) | |
| Chroma (4:2:0) | 8.5.4, 8.5.11 (8.5.11.1 2x2 DC transform, 8.5.11.2 DC scaling) | |
| Zig-zag scans | 8.5.6 (4x4, Table 8-13), 8.5.7 (8x8, Table 8-14) | Frame scans; field scans are not needed in the MVP. |
| Chroma QP | 8.5.8; **Table 8-15** (QPc from qPI) | Applies chroma_qp_index_offset; the second offset is used for Cr in High. |
| Scaling functions, LevelScale | 8.5.9 | normAdjust tables (v matrix) times flat-16 or a custom matrix. The encoder's quantiser is the inverse of these; how the encoder rounds is its own choice and not normative. |
| 4x4 scaling and inverse transform | 8.5.12, 8.5.12.1, 8.5.12.2 | The integer core transform, with rounding (x+32)>>6. |
| Picture construction | 8.5.14 | pred + residual, clipped to the sample range. |
| **Lossless (transform bypass)** | 7.4.2.1.1 (`qpprime_y_zero_transform_bypass_flag`), 7.4.5 (TransformBypassModeFlag when QP′Y = 0), the bypass branches inside 8.5.1–8.5.4, 8.5.10–8.5.12, and **8.5.15** (intra residual DPCM for horizontal/vertical modes) | Only allowed in High 4:4:4 Predictive (A.2.7). Other profiles require the flag to be 0 (A.2.1–A.2.6). |
| Deblocking | **8.7** (order and edges), 8.7.1, 8.7.2, 8.7.2.1 (bS), 8.7.2.2 (thresholds; **Tables 8-16 α/β and 8-17 tC0**), 8.7.2.3 (bS<4), 8.7.2.4 (bS=4) | Uses FilterOffsetA/B from slice_alpha_c0_offset_div2/beta. disable_deblocking_filter_idc 1 means off; 2 means don't filter across slice edges. |

## Entropy coding

| Topic | Where | Summary |
|---|---|---|
| CAVLC overview | 9.2 | |
| coeff_token (nC selection, VLC tables) | 9.2.1; **Table 9-5** | nC comes from the neighbours' total_coeff. Chroma DC uses nC −1 (4:2:0) or −2 (4:2:2). |
| Levels (suffixLength adaptation) | 9.2.2, 9.2.2.1; Table 9-6 | |
| total_zeros | 9.2.3; **Tables 9-7, 9-8, 9-9** | |
| run_before | 9.2.3; **Table 9-10** | |
| Combining levels and runs | 9.2.4 | |
| CABAC overview | 9.3 | |
| Context init | 9.3.1.1; **Table 9-11** (which ctxIdx ranges apply to which slice types); **Tables 9-12 … 9-33** (m, n per ctxIdx for I and for cabac_init_idc 0..2) | preCtxState = Clip3(1,126,((m*Clip3(0,51,SliceQPY))>>4)+n). |
| Engine init | 9.3.1.2 | |
| Binarisation | 9.3.2 (U 9.3.2.1, TU 9.3.2.2, UEGk 9.3.2.3, FL 9.3.2.4, mb_type/sub_mb_type 9.3.2.5 with **Tables 9-36, 9-37, 9-38**, cbp 9.3.2.6, mb_qp_delta 9.3.2.7); **Table 9-34** (binarisation, maxBinIdxCtx and ctxIdxOffset per syntax element) | |
| ctxIdx derivation | 9.3.3.1, 9.3.3.1.1.x (per-element ctxIdxInc from neighbours), 9.3.3.1.2, 9.3.3.1.3 (residual: coded_block_flag, significant/last, abs_level); **Tables 9-39, 9-40, 9-41, 9-42, 9-43** | |
| Arithmetic decoding (normative) | 9.3.3.2 (9.3.3.2.1 decision, 9.3.3.2.2 renorm, 9.3.3.2.3 bypass, 9.3.3.2.4 terminate); **Table 9-44 rangeTabLPS, Table 9-45 transIdxLPS/MPS** | |
| **Arithmetic encoding (informative, this is what the encoder needs)** | **9.3.4** (9.3.4.1 init, 9.3.4.2 EncodeDecision, 9.3.4.3 RenormE/PutBit, 9.3.4.4 bypass, 9.3.4.5 terminate and flush, 9.3.4.6 byte stuffing / cabac_zero_words) | |

## Profiles, levels, HRD, VUI, SEI

| Topic | Where | Summary |
|---|---|---|
| Baseline / Constrained Baseline | A.2.1, A.2.1.1 | Constrained Baseline: Baseline plus constraint_set1 (the Main subset). x264 signals profile_idc 66 with constraint_set0=1 and constraint_set1=1. |
| Main | A.2.2 | CABAC, B-slices, weighted prediction; no 8x8 transform. |
| High | A.2.4 | Adds 8x8 transform, 8x8 intra and scaling matrices. Progressive High and Constrained High are A.2.4.1 and A.2.4.2. |
| High 4:4:4 Predictive | A.2.7 | The only profile allowing transform bypass (lossless). profile_idc 244. |
| Level limits | A.3; **Table A-1** (MaxMBPS, MaxFS, MaxDpbMbs, MaxBR, MaxCPB, MaxVmvR, MinCR, MaxMvsPer2Mb); A.3.1 (Baseline/Main), A.3.2 (High family); A.3.3 with Tables A-2..A-5 (cpbBrVclFactor/NalFactor: 1200 for High vs 1000) | x264 chooses the smallest level whose limits fit (see 04 §6). |
| Informative level aids | Tables A-6 (max fps per frame size), A-7 (DPB frames per frame size) | |
| HRD | Annex C (C.1 CPB, C.2 DPB, C.3 bitstream conformance) | VBV = CPB model. |
| VUI | Annex E: E.1.1 (VUI syntax), E.1.2 (HRD params), E.2.1 (semantics); Tables E-1 (SAR), E-2 (video_format), E-3/E-4/E-5 (primaries, transfer, matrix) | timing_info: x264 writes num_units_in_tick = fps_den and time_scale = 2·fps_num (see 04). |
| SEI payloads | Annex D: D.1.2/D.2.2 buffering period, D.1.3/D.2.3 picture timing, D.1.7/D.2.7 **user data unregistered** (16-byte UUID + bytes), D.1.8/D.2.8 recovery point | |
| Byte stream | Annex B (see above) | |
