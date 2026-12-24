# 05 — Rate control

Sources:
- Documented semantics come from `x264 --fullhelp`, the `x264.h` field comments and
  `ffmpeg -h encoder=libx264`, restated in our own words.
- Measurements come from the black-box runs in `data/x264-baseline.jsonl` and from `-v`
  per-frame logs.
- No algorithmic detail of x264's rate control is described beyond what those public
  sources state. Avocet designs its own controller from the H.264 HRD (Annex C) and the
  targets below.

## 1. Modes (documented semantics)

| Mode | How selected | Meaning |
|---|---|---|
| **CQP** | `--qp N` (`rc.i_rc_method = X264_RC_CQP`, `i_qp_constant`) | Fixed quantiser. N is the P-frame QP; I and B frames are offset by ipratio and pbratio (§3). 0 means lossless (04 §7). In 8-bit, values above 51 are clamped to 51. |
| **CRF** | `--crf F` (default, F = 23.0; `X264_RC_CRF`, `f_rf_constant`) | "Quality-based VBR". One pass, constant *perceptual* quality: complexity-dependent QP around a nominal level, no bitrate target. Range −12…51. **In 8-bit, F < 1 becomes CQP 0 (lossless)**. Above 51 clamps to QP 51. If `--crf` and `--bitrate` are both given, CRF wins. |
| **ABR** | `--bitrate K` (`X264_RC_ABR`, `i_bitrate` kbit/s) | One-pass average bitrate over the whole encode, with `--ratetol` (default 1.0) as the allowed deviation. Multipass: `--pass 1/2/3` with `--stats`. |
| **VBV** | `--vbv-maxrate K` + `--vbv-bufsize K` (`i_vbv_max_bitrate`, `i_vbv_buffer_size`), optional `--vbv-init` (0.9, a fraction ≤ 1 or kbit > 1) | A leaky-bucket constraint applied *on top of* CRF or ABR. maxrate = bitrate with bufsize = bitrate × (seconds of buffer) is the usual "CBR" configuration. Both values must be given, otherwise the CLI warns and ignores the one given (02). With CRF, `--crf-max` caps how far VBV may raise the RF. |
| **Hard CBR** | `--nal-hrd cbr` or `--filler` (`b_filler`) | VBV plus filler data so the stream is exactly CBR. HRD parameters and buffering-period/picture-timing SEIs are written (04). |
| **qpmin / qpmax / qpstep** | `--qpmin 0`, `--qpmax 81`, `--qpstep 4` | Clamp the frame QP and limit the QP change between consecutive frames. qpmax is printed as 69 in the options string of an 8-bit encode. In 8-bit, QPs above 51 behave as 51 (`--qpmin 60` pinned the QP at 51). |
| **qcomp** | `--qcomp 0.60` (`f_qcompress`) | "QP curve compression". 0.0 makes QP track complexity fully, which approaches constant bitrate. 1.0 gives constant QP. In between, complex frames get somewhat higher QP and simple frames somewhat lower QP. |
| **cplxblur / qblur** | 20.0 / 0.5 | Temporal smoothing of complexity before, and of QP after, curve compression. |
| **ipratio / pbratio** | 1.40 / 1.30 | Quantiser-step ratio between I and P, and between P and B frames. In QP units that is +6·log2(ratio): I = P − 2.9 ≈ −3, B = P + 2.3 ≈ +2. |
| **AQ** | `--aq-mode 0..3` (1), `--aq-strength` (1.0) | Per-macroblock QP offsets that redistribute bits between flat and textured areas. Off in ultrafast. The API also accepts caller-supplied per-MB offsets (`quant_offsets`). |
| **mbtree** | on unless `--no-mbtree` (off in ultrafast, superfast and zerolatency) | Lookahead-based propagation that lowers QP on blocks referenced by future frames. Needs `--rc-lookahead` > 0. |
| **rc-lookahead** | 40 (preset-dependent: 0, 0, 10, 20, 30, 40, …) | Frames buffered for frame-type decisions and mbtree. It adds latency of that many frames. |
| **keyint / min-keyint / scenecut** | 250 / auto (keyint/10) / 40 | Maximum IDR spacing; the minimum spacing for scene-cut IDRs; scene-cut aggressiveness (0 = off, giving strictly periodic IDRs). |
| **zones / qpfile** | `--zones`, `--qpfile` | Per-range QP or bitrate multipliers; forced frame types and QPs. Out of MVP scope. |
| **ratetol** | 1.0 | ABR and VBV tolerance. |

The FFmpeg mapping:
- `-crf`, `-qp`, `-b:v`, `-maxrate`, `-bufsize`, `-qmin`, `-qmax`, `-g` (keyint),
  `-keyint_min`, `-sc_threshold` (scenecut), `-rc-lookahead`, `-aq-mode`, `-aq-strength`,
  `-mbtree`, `-nal-hrd`;
- `-x264-params qcomp=…:ipratio=…` for the rest. The `-crf` and `-qp` defaults of −1 mean
  "unset".

## 2. Initial QP signalling

- PPS `pic_init_qp_minus26` carries the nominal QP of the mode: the CRF value rounded, the
  CQP value, 26 for ABR/CBR, and 0 for lossless (04 §3).
- slice_qp_delta then gives each frame's QP.

## 3. First frames and per-type QP (from `-v`, clip A 1080p25, 40 frames)

Mean QP by NAL priority. ref_idc 3 = IDR, 2 = P or reference B, 0 = disposable B.

| Settings | IDR (frame 0) | P / Bref mean | B mean | First 12 frame QPs, in coded order |
|---|---:|---:|---:|---|
| ultrafast `--qp 26` | 23.00 | 26.00 | – | 23 26 26 26 … (I = P − 3) |
| veryfast `--qp 26` | 23.00 | 26.50 (P 26, Bref 27) | 28.00 | 23 26 27 28 28 26 27 28 28 … |
| ultrafast `--crf 23` (no AQ, no mbtree) | 20.00 | 25.03 | – | 20 26 25 25 25 … |
| veryfast `--crf 23` | 24.40 | 25.87 | 27.20 | 24.40 24.68 26.33 27.08 27.23 24.84 … (fractional averages: AQ/mbtree vary QP per MB) |
| medium `--crf 23` | 25.36 | 26.12 | 27.14 | 25.36 25.44 26.36 27.15 27.10 … |
| ultrafast `--bitrate 5000` (ABR) | 27.00 | 29.95 | – | 27 26 26 25 25 25 25 26 30 31 31 31: starts low, then corrects upward |
| veryfast `--bitrate 5000` (ABR) | 19.42 | 28.22 | 29.32 | 19.42 20.64 21.93 22.14 22.45 21.32 22.22 22.64 23.04 29.55 26.57 25.15: the first ~8 frames are far below steady state, then a jump |
| veryfast `--bitrate 5000 --vbv-maxrate 5000 --vbv-bufsize 5000` | 22.04 | 27.20 | 28.91 | 22.04 25.90 27.04 27.79 27.75 26.27 27.80 28.38 28.53 29.22 30.78 31.88: VBV limits the initial over-spend |

What avocet should take from this:
- In CQP, I/P/B offsets are fixed: −3 for I, +1 for reference B, +2 for B.
- In CRF without AQ (ultrafast), the IDR is coded about 5 QP better than P.
- One-pass ABR starts from a guess and converges within about a GOP fraction. With VBV the
  first frames cannot overspend the buffer.

## 4. Bitrate vs CRF (threads auto, 300 frames)

Each cell is kbit/s / VMAF (PSNR-Y in brackets).

| Clip | Preset | CRF 18 kbps / VMAF | CRF 23 | CRF 28 | CRF 33 |
|---|---|---|---|---|---|
| pedestrian_area_1080p25 | ultrafast | 29784 / 99.9 (PSNR 42.6) | 9997 / 97.3 (PSNR 39.8) | 4447 / 88.6 (PSNR 37.3) | 2180 / 74.9 (PSNR 34.8) |
| pedestrian_area_1080p25 | superfast | 22137 / 99.4 (PSNR 42.9) | 6473 / 95.1 (PSNR 40.7) | 2796 / 85.7 (PSNR 38.6) | 1501 / 70.6 (PSNR 36.0) |
| pedestrian_area_1080p25 | veryfast | 12680 / 98.7 (PSNR 42.2) | 4120 / 93.1 (PSNR 40.3) | 2102 / 82.6 (PSNR 38.1) | 1194 / 65.9 (PSNR 35.4) |
| pedestrian_area_1080p25 | medium | 12809 / 99.5 (PSNR 42.4) | 4764 / 96.7 (PSNR 40.8) | 2529 / 88.9 (PSNR 38.9) | 1470 / 75.9 (PSNR 36.6) |
| sintel_trailer_1080p24 | ultrafast | 14257 / 99.2 (PSNR 50.2) | 8093 / 98.4 (PSNR 47.2) | 4367 / 95.5 (PSNR 44.2) | 2386 / 88.5 (PSNR 40.8) |
| sintel_trailer_1080p24 | superfast | 10561 / 99.1 (PSNR 51.3) | 5298 / 97.9 (PSNR 48.5) | 2821 / 94.7 (PSNR 45.8) | 1604 / 87.4 (PSNR 42.9) |
| sintel_trailer_1080p24 | veryfast | 5653 / 98.3 (PSNR 48.8) | 3003 / 95.8 (PSNR 46.3) | 1707 / 89.4 (PSNR 43.5) | 1050 / 77.2 (PSNR 40.4) |
| sintel_trailer_1080p24 | medium | 5807 / 98.9 (PSNR 49.3) | 3191 / 97.3 (PSNR 46.9) | 1852 / 92.9 (PSNR 44.4) | 1138 / 84.0 (PSNR 41.7) |
| fourpeople_720p60 | ultrafast | 10883 / 96.7 (PSNR 42.3) | 4097 / 93.6 (PSNR 39.6) | 1989 / 88.7 (PSNR 37.0) | 896 / 79.0 (PSNR 34.0) |
| fourpeople_720p60 | superfast | 9454 / 95.4 (PSNR 42.1) | 2039 / 91.9 (PSNR 39.8) | 873 / 85.1 (PSNR 37.2) | 447 / 74.2 (PSNR 34.3) |
| fourpeople_720p60 | veryfast | 2596 / 94.2 (PSNR 41.1) | 1087 / 89.1 (PSNR 38.7) | 563 / 80.3 (PSNR 35.8) | 304 / 65.7 (PSNR 32.8) |
| fourpeople_720p60 | medium | 3914 / 96.0 (PSNR 42.1) | 1502 / 93.4 (PSNR 40.1) | 811 / 87.9 (PSNR 37.6) | 480 / 78.1 (PSNR 34.8) |
| parkrun_720p50 | ultrafast | 69152 / 100.0 (PSNR 35.1) | 35851 / 99.8 (PSNR 30.6) | 16794 / 88.4 (PSNR 26.9) | 6884 / 69.7 (PSNR 23.7) |
| parkrun_720p50 | superfast | 28212 / 100.0 (PSNR 32.8) | 11419 / 93.6 (PSNR 29.2) | 4322 / 76.0 (PSNR 25.9) | 1520 / 52.5 (PSNR 23.0) |
| parkrun_720p50 | veryfast | 30403 / 100.0 (PSNR 33.4) | 12442 / 96.7 (PSNR 30.0) | 4781 / 82.2 (PSNR 26.8) | 1712 / 59.9 (PSNR 23.8) |
| parkrun_720p50 | medium | 34492 / 100.0 (PSNR 34.5) | 14887 / 99.5 (PSNR 31.1) | 5989 / 91.1 (PSNR 27.8) | 2390 / 74.5 (PSNR 24.8) |


Trends:
- **+5 CRF cuts the bitrate by about 2x (median 2.05x; range 1.63–4.64x over all 48 steps).**
  - Medium on clip A: 12809 → 4764 → 2529 → 1470 kbit/s, ratios 2.7, 1.9, 1.7.
  - The extreme ratio (4.6x) is clip C superfast going from CRF 18 to 23, where the static
    background drops to skip.
- ultrafast at a given CRF spends 1.5–4.2x the bits of veryfast or medium, because it has no
  AQ or psy. That spend buys a higher PSNR and VMAF at the same CRF.
- "Same CRF ≠ same quality across presets." Avocet's CRF must be monotonic and of a similar
  scale, so that `--crf 23` means "visually good". It does **not** need to reproduce x264's
  bitrate at each CRF.

## 5. Bitrate-mode accuracy (target vs achieved, threads auto, 300 frames)

ABR = `--bitrate T` alone. CBR = `--bitrate T --vbv-maxrate T --vbv-bufsize T` (a 1 s buffer).

| Clip | Preset | Target | ABR achieved | CBR (maxrate=bufsize=target) achieved |
|---|---|---:|---:|---:|
| pedestrian_area_1080p25 | ultrafast | 2000 | 2003 (+0.1%) | 1746 (-12.7%) |
| pedestrian_area_1080p25 | ultrafast | 6000 | 5974 (-0.4%) | 5605 (-6.6%) |
| pedestrian_area_1080p25 | veryfast | 2000 | 1989 (-0.5%) | 1593 (-20.4%) |
| pedestrian_area_1080p25 | veryfast | 6000 | 6008 (+0.1%) | 5231 (-12.8%) |
| pedestrian_area_1080p25 | medium | 2000 | 1967 (-1.6%) | 1680 (-16.0%) |
| pedestrian_area_1080p25 | medium | 6000 | 5883 (-1.9%) | 5326 (-11.2%) |
| sintel_trailer_1080p24 | ultrafast | 2000 | 2114 (+5.7%) | 1708 (-14.6%) |
| sintel_trailer_1080p24 | ultrafast | 6000 | 5910 (-1.5%) | 4931 (-17.8%) |
| sintel_trailer_1080p24 | veryfast | 2000 | 2233 (+11.7%) | 1643 (-17.8%) |
| sintel_trailer_1080p24 | veryfast | 6000 | 6317 (+5.3%) | 5151 (-14.2%) |
| sintel_trailer_1080p24 | medium | 2000 | 2185 (+9.3%) | 1696 (-15.2%) |
| sintel_trailer_1080p24 | medium | 6000 | 6290 (+4.8%) | 5212 (-13.1%) |
| fourpeople_720p60 | ultrafast | 1000 | 1009 (+0.9%) | 894 (-10.6%) |
| fourpeople_720p60 | ultrafast | 3000 | 3074 (+2.5%) | 2874 (-4.2%) |
| fourpeople_720p60 | veryfast | 1000 | 940 (-6.0%) | 692 (-30.8%) |
| fourpeople_720p60 | veryfast | 3000 | 2990 (-0.3%) | 2314 (-22.9%) |
| fourpeople_720p60 | medium | 1000 | 919 (-8.1%) | 707 (-29.3%) |
| fourpeople_720p60 | medium | 3000 | 2930 (-2.3%) | 2313 (-22.9%) |
| parkrun_720p50 | ultrafast | 1000 | 995 (-0.5%) | 847 (-15.3%) |
| parkrun_720p50 | ultrafast | 3000 | 3254 (+8.5%) | 2422 (-19.3%) |
| parkrun_720p50 | veryfast | 1000 | 989 (-1.1%) | 653 (-34.7%) |
| parkrun_720p50 | veryfast | 3000 | 3092 (+3.1%) | 2170 (-27.7%) |
| parkrun_720p50 | medium | 1000 | 994 (-0.6%) | 697 (-30.3%) |
| parkrun_720p50 | medium | 3000 | 3070 (+2.3%) | 2150 (-28.3%) |


### VBV/CBR accuracy depends on threading

Same clips, `cbr` = `--bitrate T --vbv-maxrate T --vbv-bufsize T`.

| Clip | Preset | Mode | threads | Target | Achieved | fps |
|---|---|---|---:|---:|---:|---:|
| pedestrian_area_1080p25 | ultrafast | cbr threads auto | 24 | 4000 | 3634 (-9.1%) | 401 |
| pedestrian_area_1080p25 | ultrafast | cbr threads 1 | 1 | 4000 | 3953 (-1.2%) | 121 |
| pedestrian_area_1080p25 | ultrafast | cbr zerolatency auto | 16 | 4000 | 3992 (-0.2%) | 427 |
| pedestrian_area_1080p25 | ultrafast | cbr bufsize 2x | 24 | 4000 | 3984 (-0.4%) | 390 |
| pedestrian_area_1080p25 | veryfast | cbr threads auto | 24 | 4000 | 3340 (-16.5%) | 345 |
| pedestrian_area_1080p25 | veryfast | cbr threads 1 | 1 | 4000 | 3912 (-2.2%) | 37 |
| pedestrian_area_1080p25 | veryfast | cbr zerolatency auto | 16 | 4000 | 3956 (-1.1%) | 352 |
| pedestrian_area_1080p25 | veryfast | cbr bufsize 2x | 24 | 4000 | 3846 (-3.8%) | 346 |
| fourpeople_720p60 | ultrafast | cbr threads auto | 22 | 1500 | 1373 (-8.4%) | 2191 |
| fourpeople_720p60 | ultrafast | cbr threads 1 | 1 | 1500 | 1486 (-1.0%) | 430 |
| fourpeople_720p60 | ultrafast | cbr zerolatency auto | 11 | 1500 | 1488 (-0.8%) | 1806 |
| fourpeople_720p60 | ultrafast | cbr bufsize 2x | 22 | 1500 | 1455 (-3.0%) | 1908 |
| fourpeople_720p60 | veryfast | cbr threads auto | 22 | 1500 | 1055 (-29.6%) | 1046 |
| fourpeople_720p60 | veryfast | cbr threads 1 | 1 | 1500 | 1372 (-8.5%) | 164 |
| fourpeople_720p60 | veryfast | cbr zerolatency auto | 11 | 1500 | 1352 (-9.8%) | 1138 |
| fourpeople_720p60 | veryfast | cbr bufsize 2x | 22 | 1500 | 1218 (-18.8%) | 1102 |


Findings:
- **One-pass ABR lands within about ±2% on natural content**, but strays by up to +12%
  (Sintel, veryfast, 2 Mbit/s) and −8% (clip C, medium, 1 Mbit/s) over 300 frames.
- **VBV-constrained runs undershoot.** With x264's default frame threading (22–24 threads)
  they come in 4–35% under the target: the controller is conservative when many frames are
  in flight.
  - With `--threads 1` or `--tune zerolatency` (sliced threads, no lookahead) the error drops
    to about −1 to −2% on natural content, and to about −9% on clip C at veryfast (lots of
    skip).
  - Doubling the buffer helps partially.
  - Avocet's realtime target should be the zerolatency or 1-thread figures: achieve
    ≥ −2%/+1% on clip A and ≤ −10% on clip C at 1 s VBV. It must never overflow the
    VBV buffer.
- CBR without filler is "capped VBR": under-target bitrates are legal. For hard CBR use
  `--nal-hrd cbr` (filler NALs, type 12).

## 6. Keyframe placement

- With scenecut on (default 40), extra I/IDR frames may appear at cuts. With
  `--no-scenecut` or `scenecut_threshold(0)` (Rust), IDR is exactly every keyint frames.
- min-keyint (auto keyint/10) bounds scene-cut IDR spacing; closer cuts get a non-IDR I.
- Clips A–D contain no hard cuts. On these clips IDRs fell exactly at multiples of keyint
  in every preset (04 §1).
- `--keyint 1` (or 0) gives all-IDR. B-frames are forced to 0 and `keyint_min=1`.
