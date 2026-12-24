# 03 — Presets, tunes and profiles

Sources: `x264 --fullhelp` (x264 0.165.3222) and, for the values each preset produces, the
options string x264 writes into every stream it encodes (user-data-unregistered SEI; see 04
§5). Every value below was read from real encodes of an 8-bit 4:2:0 1280x720 60 fps y4m
(`--frames 1 --threads 1`). Tables are ours.

## 1. How the settings are layered

1. The library defaults. These are "medium".
2. A preset changes some of them.
3. A tune applies on top of the preset. At most one *psy* tune is allowed (film,
   animation, grain, stillimage, psnr, ssim). `fastdecode` and `zerolatency` can be added to
   it, e.g. `--tune film,zerolatency`. If two psy tunes are given, the CLI warns
   `only 1 psy tuning can be used: ignoring tune grain` and keeps the first.
4. Explicit user options override both.
5. With `--pass 1`, the fast-first-pass reductions apply unless `--slow-firstpass` is given
   or the preset is placebo.
6. `--profile` applies last and only *removes* features: it overrides everything above, but
   it never adds a feature.

An unknown preset is an error: `x264 [error]: invalid preset 'turbo'`, exit status 255.

## 2. What each preset changes (as documented)

Anything not listed keeps the medium value.

| Preset | Changes from medium |
|---|---|
| ultrafast | no 8x8dct; aq-mode 0; b-adapt 0; bframes 0; no CABAC; no deblock; no mbtree; me dia; no mixed-refs; partitions none; rc-lookahead 0; ref 1; scenecut 0; subme 0; trellis 0; no weightb; weightp 0 |
| superfast | no mbtree; me dia; no mixed-refs; partitions i8x8,i4x4; rc-lookahead 0; ref 1; subme 1; trellis 0; weightp 1 |
| veryfast | no mixed-refs; rc-lookahead 10; ref 1; subme 2; trellis 0; weightp 1 |
| faster | no mixed-refs; rc-lookahead 20; ref 2; subme 4; weightp 1 |
| fast | rc-lookahead 30; ref 2; subme 6; weightp 1 |
| medium | (defaults) |
| slow | direct auto; rc-lookahead 50; ref 5; subme 8; trellis 2 |
| slower | b-adapt 2; direct auto; me umh; partitions all; rc-lookahead 60; ref 8; subme 9; trellis 2 |
| veryslow | b-adapt 2; bframes 8; direct auto; me umh; merange 24; partitions all; ref 16; subme 10; trellis 2; rc-lookahead 60 |
| placebo | bframes 16; b-adapt 2; direct auto; slow-firstpass; no fast-pskip; me tesa; merange 24; partitions all; rc-lookahead 60; ref 16; subme 11; trellis 2 |

Medium defaults, from `--fullhelp`: keyint 250, min-keyint auto (observed 25, i.e.
keyint/10), scenecut 40, bframes 3, b-adapt 1, b-bias 0, b-pyramid normal, CABAC on, ref 3,
deblock 0:0, crf 23, rc-lookahead 40, qpmin 0, qpmax 81 (shown as 69 in the options string
of an 8-bit encode), qpstep 4, ratetol 1.0, ipratio 1.40, pbratio 1.30, aq-mode 1,
aq-strength 1.0, qcomp 0.60, cplxblur 20, qblur 0.5, partitions p8x8,b8x8,i8x8,i4x4,
direct spatial, weightb on, weightp 2, me hex, merange 16, subme 7, psy-rd 1.0:0.0,
mixed-refs on, chroma-me on, 8x8dct on, trellis 1, fast-pskip on, dct-decimate on, nr 0,
deadzone inter 21 / intra 11, cqm flat, chroma-qp-offset 0.

## 3. What each preset produces (from the options strings of real encodes)

8-bit 4:2:0 1280x720 60 fps, CRF 23, `--threads 1`.

| Field | ultrafast | superfast | veryfast | faster | fast | medium | slow | slower | veryslow | placebo |
|---|---|---|---|---|---|---|---|---|---|---|
| Profile reported | Constrained Baseline | High | High | High | High | High | High | High | High | High |
| Level (720p60) | 3.2 | 3.2 | 3.2 | 3.2 | 3.2 | 3.2 | 3.2 | 4.0 | 5.0 | 5.0 |
| cabac | 0 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| ref | 1 | 1 | 1 | 2 | 2 | 3 | 5 | 8 | 16 | 16 |
| deblock (on:α:β) | 0:0:0 | 1:0:0 | 1:0:0 | 1:0:0 | 1:0:0 | 1:0:0 | 1:0:0 | 1:0:0 | 1:0:0 | 1:0:0 |
| analyse (intra:inter hex flags) | 0:0 | 0x3:0x3 | 0x3:0x113 | 0x3:0x113 | 0x3:0x113 | 0x3:0x113 | 0x3:0x113 | 0x3:0x133 | 0x3:0x133 | 0x3:0x133 |
| me | dia | dia | hex | hex | hex | hex | hex | umh | umh | tesa |
| subme | 0 | 1 | 2 | 4 | 6 | 7 | 8 | 9 | 10 | 11 |
| psy_rd | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 | 1.00:0.00 |
| mixed_ref | 0 | 0 | 0 | 0 | 1 | 1 | 1 | 1 | 1 | 1 |
| me_range | 16 | 16 | 16 | 16 | 16 | 16 | 16 | 16 | 24 | 24 |
| trellis | 0 | 0 | 0 | 1 | 1 | 1 | 2 | 2 | 2 | 2 |
| 8x8dct | 0 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| fast_pskip | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 0 |
| chroma_qp_offset (effective) | 0 | 0 | 0 | 0 | −2 | −2 | −2 | −2 | −2 | −2 |
| bframes | 0 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 8 | 16 |
| b_pyramid | – | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| b_adapt | – | 1 | 1 | 1 | 1 | 1 | 1 | 2 | 2 | 2 |
| direct | – | 1 (spatial) | 1 | 1 | 1 | 1 | 3 (auto) | 3 | 3 | 3 |
| weightb | – | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| weightp | 0 | 1 | 1 | 1 | 1 | 2 | 2 | 2 | 2 | 2 |
| keyint / keyint_min | 250/25 | 250/25 | 250/25 | 250/25 | 250/25 | 250/25 | 250/25 | 250/25 | 250/25 | 250/25 |
| scenecut | 0 | 40 | 40 | 40 | 40 | 40 | 40 | 40 | 40 | 40 |
| rc_lookahead | (absent: 0) | (absent: 0) | 10 | 20 | 30 | 40 | 50 | 60 | 60 | 60 |
| mbtree | 0 | 0 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| aq (mode:strength) | 0 | 1:1.00 | 1:1.00 | 1:1.00 | 1:1.00 | 1:1.00 | 1:1.00 | 1:1.00 | 1:1.00 | 1:1.00 |
| rc / crf / qcomp | crf 23.0 / 0.60 | same | same | same | same | same | same | same | same | same |
| qpmin / qpmax / qpstep | 0/69/4 | same | same | same | same | same | same | same | same | same |
| ip_ratio / pb_ratio | 1.40 / (absent) | 1.40/1.30 | 1.40 / (absent) | 1.40 / (absent) | 1.40 / (absent) | 1.40 / (absent) | 1.40 / (absent) | 1.40 / (absent) | 1.40 / (absent) | 1.40 / (absent) |

How to read the encoded fields:
- `analyse=I:P`. The intra mask uses 0x1 = i4x4 and 0x2 = i8x8. The inter mask uses
  0x1 = i4x4, 0x2 = i8x8, 0x10 = p8x8 (16x8/8x16/8x8), 0x20 = p4x4 (8x4/4x8/4x4) and
  0x100 = b8x8 (the `X264_ANALYSE_*` constants in x264.h). For example, 0x113 means
  i4x4+i8x8+p8x8+b8x8 (the default partition set), and 0x133 adds p4x4 ("all").
  ultrafast's `0:0` means "partitions none": 16x16 intra/inter only, plus skip.
- The *effective* chroma_qp_offset becomes −2 whenever psy-RD is active. That happens at
  subme ≥ 6, i.e. in fast, medium and every slower preset. It reaches −3 to −4 when psy-trellis is also non-zero
  (tunes film, grain, stillimage), and it is 0 under `--tune psnr/ssim` (psy off). The PPS
  carries exactly this value: medium writes chroma_qp_index_offset = −2 (04 §3). Matching
  it is a quality-tuning choice, not a compatibility requirement.
- `pb_ratio` is printed only when B-frames are on and mbtree is off. Of the presets, that is
  superfast. Avocet has no need to replicate the string.
- `rc_lookahead` is printed only when it is non-zero.

Bitstream consequences (details in 04):
- ultrafast makes a **Constrained Baseline** stream: profile_idc 66, constraint_set0 and
  constraint_set1 set, CAVLC, no B-frames, POC type 2, one reference frame, deblocking
  disabled in every slice header (disable_deblocking_filter_idc = 1).
- superfast, veryfast, faster and every slower preset make **High** streams. In these streams CABAC is on, the 8x8
  transform is on, 3 B-frames with pyramid make max_num_ref_frames 4 even when ref = 1,
  and POC type is 0.

## 4. Tunes (as documented, with observed results on top of medium)

| Tune | Documented changes | Observed options-string differences vs medium |
|---|---|---|
| film (psy) | deblock −1:−1; psy-trellis 0.15 | deblock=1:−1:−1, psy_rd=1.00:0.15, chroma_qp_offset=−3 |
| animation (psy) | bframes +2; deblock 1:1; psy-rd 0.4; aq-strength 0.6; ref doubled if >1 else 1 | ref=6, bframes=5, deblock=1:1:1, psy_rd=0.40:0.00, aq=1:0.60; level rises to 4.0 (DPB) |
| grain (psy) | aq-strength 0.5; no dct-decimate; deadzones 6/6; deblock −2:−2; ipratio 1.1; pbratio 1.1; psy-trellis 0.25; qcomp 0.8 | deadzone=6,6, decimate=0, deblock=1:−2:−2, psy_rd=1.00:0.25, qcomp=0.80, ip_ratio=1.10, aq=1:0.50, chroma_qp_offset=−4 |
| stillimage (psy) | aq-strength 1.2; deblock −3:−3; psy-rd 2.0:0.7 | deblock=1:−3:−3, psy_rd=2.00:0.70, aq=1:1.20, chroma_qp_offset=−4 |
| psnr (psy) | aq-mode 0; no psy | psy=0 (psy_rd omitted), chroma_qp_offset=0. Note: the options string shows `aq=1:0.00`, i.e. AQ strength zero rather than mode 0 |
| ssim (psy) | aq-mode 2; no psy | psy=0, aq=2:1.00, chroma_qp_offset=0 |
| fastdecode | no CABAC; no deblock; no weightb; weightp 0 | cabac=0, deblock=0:0:0, weightb=0, weightp=0 (profile stays High because 8x8dct and B-frames remain) |
| zerolatency | bframes 0; force-cfr; no mbtree; sync-lookahead 0; sliced-threads; rc-lookahead 0 | bframes=0, mbtree=0, rc_lookahead absent. With `--threads 1` it records sliced_threads=0. With threads auto on 720p it records threads=11 lookahead_threads=11 sliced_threads=1, and a 1080p stream at 4 threads shows 4 slices per picture (04 §4) |

**Realtime-relevant combination for avocet.** Use `--preset ultrafast|superfast|veryfast
--tune zerolatency`. This means no B-frames and no lookahead, so every input frame produces
its output frame immediately. Sliced threads give one slice per thread.

## 5. Profiles (`--profile`)

As documented: `--profile` "forces the limits" of the named profile and overrides all other
settings.

| Profile | Restrictions applied | Observed result on medium settings (720p60) |
|---|---|---|
| baseline | no 8x8dct, bframes 0, no CABAC, cqm flat, weightp 0; no interlaced; no lossless | "Constrained Baseline", level 3.2; options: cabac=0, analyse=0x1:0x111, 8x8dct=0, bframes=0, weightp=0 |
| main | no 8x8dct, cqm flat; no lossless | "Main", level 3.2; cabac=1, bframes 3, analyse=0x1:0x111, 8x8dct=0 |
| high | no lossless | "High", level 3.2 (identical to the unconstrained medium) |
| high10 | no lossless; bit depth 8–10 | 8-bit input still reported as "High" (the restriction does not raise the profile) |
| high422 | no lossless; 4:2:0/4:2:2; 8–10 bit | (not exercised) |
| high444 | 4:2:0/4:2:2/4:4:4; 8–10 bit; lossless allowed | (not exercised beyond lossless, see 04 §7) |

Error example: `--profile baseline --qp 0` →
`x264 [error]: baseline profile doesn't support lossless`, exit status 255.

Automatic profile choice, without `--profile`, is the least capable profile that covers the
features in use (observed):

| Features in use | Profile signalled |
|---|---|
| CAVLC, no B, no 8x8, no weighted P, flat CQM | Constrained Baseline (66, cs0=cs1=1) |
| CABAC or B-frames or weighted P, no 8x8 transform | Main (77) |
| 8x8 transform or custom CQM | High (100) |
| `--qp 0` (lossless) in 4:2:0 8-bit, any preset | High 4:4:4 Predictive (244), reported as "High 4:4:4 Predictive" |

Verified with 1-frame encodes (each line is the x264 info line):
- `--no-8x8dct` (medium) prints `profile Main`.
- `--no-8x8dct --no-cabac` (medium, which keeps B-frames and weightp 2) prints `profile Main`.
- `--preset ultrafast --weightp 1` prints `profile Main`.
- `--preset ultrafast --cabac` prints `profile Main`.
- `--preset ultrafast --cqm jvt` prints `profile High`.
- `--qp 0`, with either medium or ultrafast, prints `profile High 4:4:4 Predictive`.

## 6. MVP scope recommendation for avocet

The realtime presets are ultrafast, superfast and veryfast. Together they need:
- I and P slices; B-frames with pyramid for superfast and veryfast (an MVP may ship
  zerolatency-style "no B" first).
- CAVLC (ultrafast) and CABAC (superfast and slower).
- Intra 16x16 plus chroma (ultrafast: "partitions none"); i4x4 and i8x8 for superfast and
  slower.
- Inter 16x16 (ultrafast and superfast use no sub-partitions; veryfast adds p8x8 and b8x8).
- 8x8 transform (superfast and slower); the deblocking filter (all except ultrafast).
- Weighted P "simple" (weightp 1; it can be left off without affecting decodability).
- 1 reference frame for ultrafast, superfast and veryfast; quarter-pel motion vectors.
- Spatial direct and B_Skip (superfast and veryfast).
- CRF rate control with AQ mode 1 (superfast and slower), plus mbtree for veryfast, which
  needs lookahead.
