# 3. Where the speed comes from (and where it will not)

Every number in this chapter is a **prediction** until chapter 5's harness has measured it.
Measured results replace these tables; predictions that turn out wrong stay visible in the
history of this file.

## 3.1 The baseline

From [spec 06](../spec/06-performance.md), Apple M3 Max, x264 0.165.3222 with its NEON
assembly, clip A (1920x1080, 25 fps, 300 frames):

| x264 cell | fps, threads auto (24) | fps, 1 thread | kbit/s | VMAF | PSNR-Y |
|---|---:|---:|---:|---:|---:|
| ultrafast CRF 23 | 383 | 84.7 | 9997 | 97.32 | 39.84 |
| superfast CRF 23 | 343 | 54.1 | 6473 | 95.11 | 40.74 |
| veryfast CRF 23 | 338 | 35.7 | 4120 | 93.10 | 40.27 |
| ultrafast 5 Mbit/s | 404 | 115.0 | 4619 | 89.05 | 37.47 |
| veryfast 5 Mbit/s | 324 | 32.8 | 4260 | 93.02 | 40.33 |
| ultrafast lossless (`--qp 0`) | 401 | 47.6 | 239535 | bit-exact | ∞ |

x264's kernels are hand-written assembly with fifteen years of tuning. Avocet will **not**
beat its slow presets, and will not beat its fast presets at equal settings by kernel speed
alone. The thesis is narrower: avocet can win where x264's design choices or its build
leave room.

## 3.2 Equal quality, always

A speed figure is never reported without its quality. Two encodes are compared only when
their bitrates are within **±2%** (avocet's rate is tuned per cell by CRF bisection or ABR
to land in the band). "Equal or better quality" means avocet's VMAF ≥ x264's − 0.5 **and**
PSNR-Y ≥ x264's − 0.1 dB, with SSIM reported beside them; outside that, the cell is a
quality loss and is published as one. For H2, quality-per-bit is a BD-rate over four rate
points (CRF 18/23/28/33 for x264, matched bitrates for avocet), computed on VMAF and on
PSNR-Y separately.

## 3.3 Mechanisms, with predicted effect

| # | Mechanism | Predicted effect (1080p, 1 thread) |
|---|---|---|
| M1 | **Fixed-size block kernels** (`&[u8; 16]` rows, constant trip counts, no bounds checks inside) that LLVM autovectorises: NEON on aarch64 (baseline target feature, no runtime dispatch), simd128 in wasm, SSE2/AVX2 via `target-feature` on x86. A CI gate disassembles each named kernel and fails if it contains no vector instructions | SAD/SATD/average within 1.0–1.5× of x264's assembly; 4x4/8x8 transforms 1.5–2.5× slower (transposes autovectorise poorly) |
| M2 | **Half-pel planes computed once per reference** (8.4.2.2.1 values b, h, j for the whole padded picture, right after deblocking). Quarter-pel candidates become one rounded average of two cached planes (Table 8-12), no 6-tap filtering in the search loop | Interpolation ≈ 3 ms per reference picture; quarter-pel refine < 15% of encode time |
| M3 | **SAD-based early skip**: derive the P_Skip mv (8.4.1.1) first; if the predicted block's SAD is under a QP-dependent threshold and the 4x4 DC-only residual would quantise to zero, stop analysing the MB | 2–3× faster P-frames on static content (clip C: x264 itself reports 74% skip MBs at medium) |
| M4 | **MB-row wavefront + slices + pipelined deblocking** (chapter 2.6). Analysis of row y trails row y−1 by two MBs; entropy coding runs per slice; deblocking trails analysis by one row; half-pel planes are built in row bands | Speed-up over 1 thread: 5–7× on 12 performance cores with 1 slice (entropy coding is the serial part), 7–9× with 4 slices |
| M5 | **Cheap tools that x264's fastest preset switches off.** x264 ultrafast has no deblocking, no CABAC, no I4x4, integer-only motion (subme 0) and no AQ. Avocet's cheapest row keeps deblocking, I4x4 (decided by SAD on MBs whose I16x16 cost is high), quarter-pel refine on cached planes and AQ; its next row adds CABAC | Cost 1.2–1.5× x264-ultrafast per MB; bits at equal VMAF 25–40% lower than x264 ultrafast. Without B-frames, avocet's best fast row is predicted to land near x264 **superfast** in BD-rate (±5%) and 10–15% behind veryfast |
| M6 | **The wasm gap.** x264's speed comes from assembly, which a wasm build cannot use; it runs x264's portable C. Avocet's kernels are the same Rust in both builds and autovectorise to simd128 | x264 in wasm predicted 4–8× slower than native x264 per thread; avocet-wasm 1.5–2× slower than native avocet |
| M7 | **Allocation-free steady state.** All per-frame buffers (decisions, RBSP, NAL buffer, recon) are reused; `Data<'_>` borrows the encoder's output buffer | No allocator calls per frame after the first IDR |

## 3.4 Headline workloads and predictions

| | Workload | Comparison | Predicted avocet / x264 | Confidence |
|---|---|---|---|---|
| **H1** | Browser / wasm | `@avarok/avocet` (simd128) vs `@ffmpeg/core` 0.13.0 (libx264), both single-threaded, Node.js and headless Chromium, presets ultrafast / superfast / veryfast, 720p and 1080p. `@ffmpeg/core-mt` reported beside for reference | ultrafast: x264-wasm 10–20 fps vs avocet 30–50 fps at 1080p → **2–4×**; veryfast row: 4–8 vs 15–25 fps → **2.5–4×**. Against core-mt with 8 threads: 0.5–1.2× (not a headline) | medium: rests on M6, which is measured, not assumed, in WP6 |
| **H2** | Native, equal quality | avocet's speed vs the speed of the x264 preset that reaches the same BD-rate (interpolated along x264's preset curve ultrafast → medium, spec 05 §4 data), 1 thread and all threads | 1 thread: avocet 60–80 fps vs x264 superfast 54 → **1.1–1.5×**; all threads: 350–500 vs 343 → **1.0–1.4×** | medium |
| **H3** | Lossless | High 4:4:4 Predictive, transform bypass, 4:2:0 8-bit (8.5.15 DPCM on horizontal/vertical intra), vs `x264 --qp 0 --preset ultrafast` | 1 thread: 50–75 vs 47.6 fps → **1.05–1.6×**, files 0–10% smaller (x264 ultrafast uses only I16x16/P16x16); all threads: **0.9–1.4×** vs 401 fps. The hot path is CAVLC level coding, which is scalar in both, so assembly buys x264 little here | medium |
| **H4** | Fastest pure-Rust H.264 encoder | vs `rusty_h264` 0.19.0, `oxideav-h264` 0.2.1, `less-avc` 0.1.6 (black-box, published crates) and `openh264` (C++ with assembly, BSD-2, via the `openh264` crate) | vs the Rust encoders: **1.5–5×** at equal quality (not measured yet; low confidence). `less-avc` writes PCM only, so it is compared in H3 by speed *and* file size. vs openh264: **0.7–1.3×** | low |

Read honestly: **H1 is the only workload predicted to clear 2× over x264.** H2 and H3 are
predicted wins below 2×. H4 is likely ≥ 2× but is not a comparison against x264.

## 3.5 Stopping rule

After the MVP (WP1–WP6) and **at most three optimisation rounds per headline workload**
(WP9), if **no** workload reaches **≥ 2× x264's speed at equal-or-better quality** (3.2),
the project does not ship: the result is recorded in `REFRESH.md` with the measurements,
and there is no launch, no release and no site claim. H4 does not count for this rule
because it does not compare against x264.

Whatever ships, **losses are published, never dropped.** If avocet loses native ultrafast
with all threads to x264's 24 frame threads, that row appears in the README table next to
the wins, with the same columns. A cell that was measured is never removed; a cell that
cannot be measured fairly says why.

## 3.6 What we do not do for speed

- No `unsafe` in the core, no hand-written assembly, no `std::arch` intrinsics in the MVP.
  If WP9 shows a kernel that autovectorisation cannot reach, an intrinsic version may be
  proposed then, behind a safe wrapper in the `avocet` crate, with the portable version as
  its differential oracle.
- No quality shortcuts that change correctness: every bit avocet writes decodes bit-exactly
  (chapter 4) at every speed setting.
- No speed claims from synthetic content; only the four clips of spec 07.
