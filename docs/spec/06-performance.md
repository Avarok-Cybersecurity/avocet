# 06 — x264 performance baseline on this machine

## Setup

| Item | Value |
|---|---|
| Machine | Apple M3 Max, 16 cores (12 performance + 4 efficiency), 64 GB, macOS 27.2 |
| Encoder | `x264 0.165.3222 b35605a` (Homebrew, NEON + DotProd + I8MM asm enabled, 8/10-bit build) |
| Metrics | `ffmpeg version 9.1` with libvmaf. One pass: `[enc][ref]libvmaf=feature=name=psnr\|name=float_ssim:n_threads=16`, default VMAF model (vmaf_v0.6.1). The values are the arithmetic mean over 300 frames of per-frame PSNR-Y, float SSIM (luma) and VMAF. |
| Clips | The four 300-frame clips in 07 (A, B at 1080p; C, D at 720p) |
| Command | `x264 --no-progress --preset P --threads {0\|1} <rc> -o out.264 clip.y4m` |
| RC cells | CRF 23. "Fixed bitrate" = `--bitrate B --vbv-maxrate B --vbv-bufsize B` (1-second-buffer CBR-like), with B = 5000 kbit/s at 1080p and 2500 kbit/s at 720p. Lossless = `--qp 0` ultrafast. |
| fps | x264's own final line (`encoded 300 frames, F fps`). It includes y4m parsing; the data is in the page cache, and reading the 1080p file takes 0.08 s, so I/O is not the bottleneck. |
| Threads | "auto" = `--threads 0`. x264 picked 24 frame threads at 1080p and 22 at 720p. "1" = `--threads 1` (lookahead_threads 1, no slices). |
| Load | `uptime` 1-minute load was recorded before every encode (field `load1_before`). It ranged from 3.3 to 8.0. The harness waits whenever the load is above 8. The machine was shared with other idle-ish work, and the load figure includes our own previous encode. Expect ±10% run-to-run variation in fps: two back-to-back ultrafast 1080p auto runs gave 375 and 423 fps. |
| Raw data | `data/x264-baseline.jsonl`, one JSON object per cell, 216 rows (plan = perf / crf_sweep / bitrate_accuracy / cbr_threading). |

Encodes ran one at a time. VMAF/PSNR/SSIM come from the decoded `.264` and the source y4m.
Lossless PSNR shows as 60.00 because libvmaf caps PSNR for 8-bit. Bit exactness was checked
separately by SHA-256 of the decoded planes: `lossless_bitexact: true` on all 4 clips.

## Headline: 1080p, the realtime presets

Clip A (pedestrian_area, natural camera, 1080p25):

| Preset / mode | fps threads auto | fps threads 1 | kbit/s | PSNR-Y | SSIM | VMAF |
|---|---:|---:|---:|---:|---:|---:|
| ultrafast CRF 23 | 383 | 84.7 | 9997 | 39.84 | 0.9938 | 97.32 |
| superfast CRF 23 | 343 | 54.1 | 6473 | 40.74 | 0.9950 | 95.11 |
| veryfast CRF 23 | 338 | 35.7 | 4120 | 40.27 | 0.9937 | 93.10 |
| ultrafast 5 Mbit/s | 404 | 115.0 | 4619 | 37.47 | 0.9854 | 89.05 |
| superfast 5 Mbit/s | 356 | 56.3 | 4518 | 39.87 | 0.9929 | 91.58 |
| veryfast 5 Mbit/s | 324 | 32.8 | 4260 | 40.33 | 0.9936 | 93.02 |
| ultrafast lossless | 401 | 47.6 | 239535 | ∞ (bit-exact) | 1.0000 | 99.99 |

Clip B (Sintel trailer, CGI, 1080p24):

| Preset / mode | fps threads auto | fps threads 1 | kbit/s | PSNR-Y | SSIM | VMAF |
|---|---:|---:|---:|---:|---:|---:|
| ultrafast CRF 23 | 337 | 101.6 | 8093 | 47.25 | 0.9972 | 98.40 |
| superfast CRF 23 | 290 | 60.3 | 5298 | 48.45 | 0.9985 | 97.94 |
| veryfast CRF 23 | 324 | 41.6 | 3003 | 46.30 | 0.9971 | 95.78 |
| ultrafast lossless | 279 | 61.1 | 80224 | ∞ (bit-exact) | 1.0000 | 99.78 |

Reading the numbers:
- At 1080p with threads auto, ultrafast, superfast and veryfast all land at about
  290–400 fps.
  - Ultrafast's own work is so small that it stops scaling. It got only 3.3–4.5x from 24
    threads, while veryfast got 8–10x.
  - So **single-thread speed is where ultrafast is decided**: about 85–115 fps at 1080p, and
    about 365–375 fps at 720p on the static clip C.
- Lossless ultrafast is about 1.7–1.8x slower than CRF 23 single-threaded at 1080p (clip A:
  47.6 vs 84.7 fps; clip B: 61.1 vs 101.6 fps). The extra time follows the entropy coding
  volume, about 240 Mbit/s on clip A.
- Medium runs at about 13–18 fps per thread at 1080p, and about 140–190 fps with threads
  auto.

Targets for avocet, stated as observable numbers on this machine (same clips, metrics and
commands):
- single-thread ultrafast 1080p ≥ 85 fps at VMAF within 0.5 of x264's at equal bitrate;
- threaded ultrafast 1080p ≥ 380 fps;
- lossless ultrafast 1080p ≥ 48 fps single-thread at ≤ 240 Mbit/s on clip A.

## Full matrix

Columns:
- *fps (auto)* / *fps (1 thr)*: encode speed with threads auto and with one thread.
- *speed-up*: the ratio of the two.
- Quality (PSNR-Y, SSIM, VMAF) is for the threads-auto encode.
- The last two columns are the bitrate and VMAF of the 1-thread encode. CRF is nearly
  thread-invariant. Fixed-bitrate is not; see 05 §5.

### pedestrian_area_1080p25

| Preset | RC | fps (auto) | fps (1 thr) | speed-up | kbps (auto) | PSNR-Y | SSIM | VMAF | kbps (1 thr) | VMAF (1 thr) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ultrafast | CRF 23 | 383 | 84.7 | 4.5x | 9997 | 39.84 | 0.9938 | 97.32 | 10004 | 97.33 |
| ultrafast | CBR 5000 | 404 | 115.0 | 3.5x | 4619 | 37.47 | 0.9854 | 89.05 | 4968 | 90.12 |
| ultrafast | lossless (qp 0) | 401 | 47.6 | 8.4x | 239535 | 60.00 | 1.0000 | 99.99 | 239534 | 99.99 |
| superfast | CRF 23 | 343 | 54.1 | 6.3x | 6473 | 40.74 | 0.9950 | 95.11 | 6498 | 95.15 |
| superfast | CBR 5000 | 356 | 56.3 | 6.3x | 4518 | 39.87 | 0.9929 | 91.58 | 5101 | 93.22 |
| veryfast | CRF 23 | 338 | 35.7 | 9.5x | 4120 | 40.27 | 0.9937 | 93.10 | 4109 | 93.11 |
| veryfast | CBR 5000 | 324 | 32.8 | 9.9x | 4260 | 40.33 | 0.9936 | 93.02 | 4946 | 94.49 |
| faster | CRF 23 | 255 | 21.9 | 11.7x | 4594 | 40.80 | 0.9950 | 95.90 | 4586 | 95.89 |
| faster | CBR 5000 | 244 | 21.5 | 11.4x | 4152 | 40.52 | 0.9943 | 94.72 | 4813 | 96.11 |
| medium | CRF 23 | 142 | 13.4 | 10.6x | 4764 | 40.81 | 0.9949 | 96.71 | 4752 | 96.73 |
| medium | CBR 5000 | 132 | 13.3 | 9.9x | 4371 | 40.55 | 0.9942 | 95.73 | 4783 | 96.61 |

### sintel_trailer_1080p24

| Preset | RC | fps (auto) | fps (1 thr) | speed-up | kbps (auto) | PSNR-Y | SSIM | VMAF | kbps (1 thr) | VMAF (1 thr) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ultrafast | CRF 23 | 337 | 101.6 | 3.3x | 8093 | 47.25 | 0.9972 | 98.40 | 7985 | 98.40 |
| ultrafast | CBR 5000 | 347 | 100.7 | 3.4x | 4131 | 43.92 | 0.9913 | 94.26 | 4855 | 96.01 |
| ultrafast | lossless (qp 0) | 279 | 61.1 | 4.6x | 80224 | 60.00 | 1.0000 | 99.78 | 80132 | 99.78 |
| superfast | CRF 23 | 290 | 60.3 | 4.8x | 5298 | 48.45 | 0.9985 | 97.94 | 5223 | 97.94 |
| superfast | CBR 5000 | 332 | 59.1 | 5.6x | 4395 | 47.37 | 0.9974 | 96.78 | 4949 | 97.46 |
| veryfast | CRF 23 | 324 | 41.6 | 7.8x | 3003 | 46.30 | 0.9971 | 95.78 | 2924 | 95.76 |
| veryfast | CBR 5000 | 322 | 35.7 | 9.0x | 4271 | 47.81 | 0.9980 | 97.36 | 4853 | 97.98 |
| faster | CRF 23 | 262 | 26.8 | 9.8x | 3310 | 46.99 | 0.9978 | 97.08 | 3251 | 97.08 |
| faster | CBR 5000 | 249 | 23.8 | 10.4x | 4349 | 48.14 | 0.9984 | 97.98 | 4874 | 98.50 |
| medium | CRF 23 | 190 | 18.3 | 10.4x | 3191 | 46.94 | 0.9978 | 97.34 | 3094 | 97.37 |
| medium | CBR 5000 | 159 | 15.5 | 10.3x | 4316 | 48.03 | 0.9984 | 98.15 | 4849 | 98.65 |

### fourpeople_720p60

| Preset | RC | fps (auto) | fps (1 thr) | speed-up | kbps (auto) | PSNR-Y | SSIM | VMAF | kbps (1 thr) | VMAF (1 thr) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ultrafast | CRF 23 | 1593 | 375.7 | 4.2x | 4097 | 39.59 | 0.9930 | 93.60 | 4095 | 93.60 |
| ultrafast | CBR 2500 | 1843 | 365.9 | 5.0x | 2362 | 36.57 | 0.9857 | 87.98 | 2511 | 88.79 |
| ultrafast | lossless (qp 0) | 866 | 103.1 | 8.4x | 254186 | 60.00 | 1.0000 | 99.01 | 254186 | 99.01 |
| superfast | CRF 23 | 1079 | 269.4 | 4.0x | 2039 | 39.76 | 0.9939 | 91.87 | 2033 | 91.86 |
| superfast | CBR 2500 | 936 | 274.3 | 3.4x | 2137 | 38.33 | 0.9908 | 87.64 | 2509 | 89.94 |
| veryfast | CRF 23 | 1069 | 180.0 | 5.9x | 1087 | 38.71 | 0.9917 | 89.12 | 1085 | 89.10 |
| veryfast | CBR 2500 | 1053 | 137.0 | 7.7x | 1859 | 39.66 | 0.9931 | 91.01 | 2405 | 93.09 |
| faster | CRF 23 | 853 | 99.8 | 8.5x | 1303 | 39.71 | 0.9934 | 92.22 | 1302 | 92.25 |
| faster | CBR 2500 | 795 | 83.4 | 9.5x | 1819 | 40.18 | 0.9940 | 92.81 | 2400 | 94.31 |
| medium | CRF 23 | 456 | 59.2 | 7.7x | 1502 | 40.14 | 0.9938 | 93.38 | 1501 | 93.34 |
| medium | CBR 2500 | 419 | 49.7 | 8.4x | 1833 | 40.25 | 0.9939 | 93.39 | 2373 | 94.73 |

### parkrun_720p50

| Preset | RC | fps (auto) | fps (1 thr) | speed-up | kbps (auto) | PSNR-Y | SSIM | VMAF | kbps (1 thr) | VMAF (1 thr) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ultrafast | CRF 23 | 966 | 201.8 | 4.8x | 35851 | 30.64 | 0.9835 | 99.76 | 35854 | 99.76 |
| ultrafast | CBR 2500 | 1818 | 355.5 | 5.1x | 2027 | 20.63 | 0.7971 | 45.47 | 2612 | 49.39 |
| ultrafast | lossless (qp 0) | 1096 | 93.2 | 11.8x | 363399 | 60.00 | 1.0000 | 99.99 | 363399 | 99.99 |
| superfast | CRF 23 | 1107 | 163.0 | 6.8x | 11419 | 29.22 | 0.9820 | 93.59 | 11451 | 93.61 |
| superfast | CBR 2500 | 1045 | 225.3 | 4.6x | 1841 | 23.38 | 0.9013 | 57.07 | 2612 | 64.40 |
| veryfast | CRF 23 | 887 | 92.4 | 9.6x | 12442 | 30.01 | 0.9858 | 96.74 | 12439 | 96.73 |
| veryfast | CBR 2500 | 1005 | 133.9 | 7.5x | 1781 | 23.50 | 0.9060 | 59.12 | 2550 | 68.56 |
| faster | CRF 23 | 472 | 46.6 | 10.1x | 13863 | 30.90 | 0.9891 | 99.07 | 13878 | 99.07 |
| faster | CBR 2500 | 675 | 69.5 | 9.7x | 1755 | 23.90 | 0.9210 | 65.31 | 2538 | 75.32 |
| medium | CRF 23 | 240 | 26.5 | 9.0x | 14887 | 31.05 | 0.9892 | 99.47 | 14906 | 99.48 |
| medium | CBR 2500 | 421 | 42.9 | 9.8x | 1766 | 23.46 | 0.9167 | 66.21 | 2500 | 75.41 |


## Observations useful for avocet's design

1. **Frame threading scales poorly for ultrafast and well for slower presets.**
   - Speed-up from 1 thread to auto at 1080p: ultrafast 3.3–4.5x, superfast 4.8–6.3x,
     veryfast 7.8–9.9x, faster 9.8–11.7x, medium 9.9–10.6x.
   - At 720p the ultrafast speed-up is 4.2–5.1x.
   - An avocet that is faster per thread but uses slice or wavefront parallelism can beat
     x264's auto-threaded ultrafast.
2. **Zero-latency, sliced-thread ultrafast is as fast as frame-threaded ultrafast** at 1080p
   (427 vs 401 fps in the CBR runs of 05 §5), and it hits the bitrate target much better.
3. **At CRF 23, ultrafast spends 2.4–3.8x the bits of veryfast.** Ultrafast gives up its
   8x8 transform, CABAC, deblocking, B-frames and AQ to buy speed.
   - Clip C at CRF 23: ultrafast 4097 kbit/s / VMAF 93.6, veryfast 1087 kbit/s / VMAF 89.1.
   - At equal bitrate (clip A, 5 Mbit/s): ultrafast VMAF 89.05, veryfast 93.02.
   - Avocet's compression target is the equal-bitrate comparison, not CRF-for-CRF.
4. Thread count changes CRF results only marginally: same kbps within 1–3%, same quality.
   Fixed-bitrate results change substantially (05 §5).
5. Hard content (clip D, parkrun) at 2.5 Mbit/s 720p is starved: VMAF 45–75. It is a good
   stress case for rate control and for AQ in avocet.
