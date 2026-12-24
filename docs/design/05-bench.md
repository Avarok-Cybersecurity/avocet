# 5. Benchmark method

The benchmark exists to test the thesis of chapter 3 and to publish the result whichever
way it goes. Every published number comes from one JSON line in `bench/results/`, and
every table and chart is generated from those lines.

## 5.1 Fixed inputs

| Item | Pinned value |
|---|---|
| Machine | One machine per results file; spec 06 used Apple M3 Max (12P+4E), 64 GB, macOS 27.2. Recorded per line: CPU brand string, core counts, RAM, OS build |
| x264 | `x264 0.165.3222 b35605a` (Homebrew binary, NEON asm) |
| FFmpeg | 9.1 (Homebrew 9.1_1, with libvmaf); used for decoding and metrics, and as the black-box decoder |
| ffmpeg.wasm | `@ffmpeg/core` 0.13.0 and `@ffmpeg/core-mt` 0.13.0, `@ffmpeg/ffmpeg` 0.13.0, from npm with lockfile integrity hashes |
| openh264 | `openh264` crate 0.9.10 (bundled source build, BSD-2) |
| Pure-Rust encoders | `rusty_h264` 0.19.0, `oxideav-h264` 0.2.1, `less-avc` 0.1.6 |
| Runtimes | Node.js version and Chromium build (Playwright) recorded per line; rustc from `rust-toolchain.toml` |
| Clips | The four 300-frame y4m files of spec 07 (A pedestrian_area 1080p25, B sintel 1080p24, C fourpeople 720p60, D parkrun 720p50), verified by SHA-256 before every session; never committed |

Competitor crates are driven by tiny binaries in `bench/drivers/<crate>/`, each with its
own `Cargo.lock`, using only the crate's documented public API (black box). They read the
whole clip into memory before timing starts, and avocet's own driver does the same.

## 5.2 Cells

| Workload | Encoders | Settings |
|---|---|---|
| H1 wasm | avocet-wasm simd128, avocet-wasm scalar, `@ffmpeg/core`, `@ffmpeg/core-mt` (threads 4 and 8, reference only) | ultrafast, superfast, veryfast; CRF 23 and a fixed bitrate (5000 kbit/s at 1080p, 2500 at 720p); Node.js and Chromium |
| H2 native | avocet CLI, x264 CLI | x264: ultrafast…medium × CRF 18/23/28/33 (the BD curve) × threads 1 and auto; avocet: each preset row at four rates matched to x264's bitrates ±2% |
| H3 lossless | avocet `--qp 0`, `x264 --qp 0 --preset ultrafast`, `less-avc` | threads 1 and auto; fps and file size |
| H4 pure Rust | avocet, rusty_h264, oxideav-h264, openh264 | each encoder's fastest documented setting and one bitrate per clip, matched ±2% |

Equal quality per chapter 3.2: bitrate within ±2%, VMAF and PSNR-Y deltas, SSIM beside.
A cell whose bitrates cannot be matched within ±2% after bisection is published with its
actual bitrates and marked `unmatched`; it never enters a ratio.

## 5.3 Procedure

1. Check clip hashes; record machine and versions.
2. **Load gate**: read `uptime`'s 1-minute load. Above **4.0**, wait (poll every 30 s, up to
   15 minutes); still above 4.0 → the cell is written with `"status": "refused-load"` and no
   timing. Load is recorded before every run and after the last run of a cell.
3. **Warm-up**: one discarded run per cell (fills the page cache, JIT-compiles the wasm).
4. **Five timed runs, each a fresh (cold) process**; the reported figure is the **median**,
   and all five wall times are kept. Runs of different encoders are interleaved
   (A B A B …) so that drift affects both.
5. Timing:
   - native CLIs: wall time of the process (`posix_spawn` to exit), which includes y4m
     parsing for both x264 and avocet; x264's self-reported fps is stored beside it;
   - wasm: `performance.now()` around the encode only. For ffmpeg.wasm the y4m is written to
     its in-memory file system before timing and the timed span is one `exec` of
     `-i in.y4m -c:v libx264 -preset P … out.264`; for avocet-wasm, frames are pre-sliced
     `Uint8Array`s and the span covers `createEncoder` through `flush`. Module download and
     compile are excluded for both and recorded separately;
   - crate drivers: `Instant` around the encode loop.
6. Quality: decode with FFmpeg, then one pass of
   `[dec][ref]libvmaf=feature=name=psnr|name=float_ssim:n_threads=16` (default VMAF
   model vmaf_v0.6.1), mean over frames, exactly as spec 06. Every avocet stream is also
   checked bit-exact (chapter 4.1) and the result stored; a stream that fails is a bug,
   and its cell is not published.
7. Sizes in kbit/s = bytes × 8 ÷ 1000 ÷ (frames ÷ fps), headers included (spec 02 §4).

## 5.4 Result lines

One JSON object per cell per line in `bench/results/<date>-<machine-id>.jsonl`:

```json
{"schema":1,"workload":"H1","encoder":"avocet-wasm","encoder_version":"0.1.0+<git sha>",
 "build":"simd128","runtime":"chromium <build>","clip":"pedestrian_area_1080p25","frames":300,
 "preset":"veryfast","rc":{"mode":"bitrate","value":5000},"threads":1,
 "wall_s_runs":[..5..],"wall_s_median":0.0,"fps":0.0,"kbps":0.0,
 "psnr_y":0.0,"ssim":0.0,"vmaf":0.0,"bitexact":true,"matched_to":"<cell id or null>",
 "load1":{"before":[..5..],"after":0.0},"status":"ok",
 "machine":{"cpu":"…","cores_p":12,"cores_e":4,"ram_gb":64,"os":"…"},"date":"2026-…"}
```

`status` is one of `ok`, `refused-load`, `unmatched`, `failed` (with `"error"`). Lines are
never edited; a re-run appends a new file.

## 5.5 Reports

`bench/report.mjs` (Node, no network) reads every results file and writes
`bench/README.md` (one table per workload: encoder, preset, fps median, kbit/s, VMAF,
PSNR-Y, SSIM, ratio against the x264 cell it is matched to, load) and `bench/charts/*.svg`
(speed vs VMAF per workload; ratio bars with the 2× line drawn). Output is deterministic
(sorted, no timestamps), so CI re-runs the report and fails on `git diff --exit-code`:
the committed tables always equal what the data says. The repository README's headline
table is a generated include of `bench/README.md`, losses included.

Driver: `bench/run.mjs <workload> [--cells filter]`. It refuses to run if `git status` shows
changes under `crates/` (results must name a commit), and writes the commit SHA into every
line.
