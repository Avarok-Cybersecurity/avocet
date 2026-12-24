# 02 — The `x264` command line (MVP subset)

Sources: `x264 --help`, `--longhelp` and `--fullhelp` of x264 0.165.3222 b35605a (Homebrew
build, `--chroma-format=all`, no lavf/ffms/GPAC/L-SMASH), plus black-box runs. All the
messages quoted below are real stderr output. The help text is paraphrased.

## 1. Invocation

```
x264 [options] -o outfile infile
```

- **infile**: a `*.y4m` file (YUV4MPEG2, auto-detected by extension), raw planar YUV (any
  other extension; needs `--input-res`), or `-` for stdin. Stdin defaults to raw, so a piped
  y4m needs `--demuxer y4m`. Without lavf/ffms support no other containers are readable.
  For an unknown extension with `--input-csp`, this build first tries Avisynth
  (`avs [error]: failed to load avisynth`) and then falls back to raw, without failing.
- **outfile** sets the container by extension: `.264` (or any other extension) is a raw
  Annex B byte stream, `.mkv` is Matroska, `.flv` is Flash Video. `.mp4` needs GPAC or
  L-SMASH, which this build lacks: `x264 [error]: not compiled with MP4 output support`
  (exit 255). `-o -` writes the raw byte stream to stdout. `--muxer raw|mkv|flv` overrides
  the extension.
- The three help levels list progressively more options:
  - `--help`: profile, preset, tune, keyint, tff/bff, pulldown, bitrate, crf, vbv-maxrate,
    vbv-bufsize, pass, output, sar, fps, seek, frames, level, quiet, vf.
  - `--longhelp` adds: slow-firstpass, bframes, b-adapt, b-pyramid, open-gop, no-cabac,
    ref, no-deblock, deblock, slices, qp, rc-lookahead, aq-strength, stats, partitions,
    direct, weightp, me, subme, psy-rd, no-8x8dct, trellis, nr, cqmfile, muxer, demuxer,
    input-fmt, input-csp, output-csp, input-depth, output-depth, input-range, input-res,
    index, bluray-compat, avcintra-*, stitchable, verbose, no-progress, log-level, psnr,
    ssim, threads.
  - `--fullhelp` lists everything (summarised in 03 and below).

## 2. MVP option table

"Default" is the medium-preset value. "Observed" lists black-box findings on this build.

| Option | Syntax / values | Default | Observed behaviour |
|---|---|---|---|
| input format | auto from extension; `--demuxer auto\|raw\|y4m\|avs` | auto | y4m header gives size, fps (`F`), SAR (`A`) and chroma (`C`). The y4m info line looks like `y4m [info]: 1280x720p 0:0 @ 60/1 fps (cfr)` ("0:0" is the SAR; it shows 0:0 even for A1:1). A raw input prints `yuv [info]: ...` or `raw [info]: ...`. A truncated final frame is silently dropped. |
| `--input-res WxH` | e.g. `1280x720` | — | Required for raw. Missing: `raw [error]: raw input requires a resolution.` then `x264 [error]: could not open input file \`raw.yuv'` (exit 255). An odd width with 4:2:0: `x264 [error]: width not divisible by 2 (1279x720)`, `x264 [error]: x264_encoder_open failed` (exit 255). Height is checked the same way. |
| `--input-csp` | i400 i420 yv12 nv12 nv21 i422 yv16 nv16 yuyv uyvy i444 yv24 bgr bgra rgb | i420 | nv12 input encodes to 4:2:0. |
| `--fps` | float or rational `30000/1001` | 25 for raw; y4m header value for y4m | For raw input, `--fps 30000/1001` is echoed as `@ 30000/1001 fps`. On a y4m it overrides the rate (bitrate, VUI timing and level all follow), but the y4m info line still prints the header rate. |
| `--frames N` | int | all | Stops after N frames. A larger N than the file holds just encodes what exists. |
| `--seek N` | int | 0 | Skips the first N input frames. |
| `-o, --output` | path | — | Missing: `x264 [error]: No output file. Run x264 --help for a list of options.` (exit 255). |
| `--preset` | ultrafast … placebo (or 0–9) | medium | Invalid: `x264 [error]: invalid preset 'turbo'` (255). |
| `--tune` | film, animation, grain, stillimage, psnr, ssim, fastdecode, zerolatency; comma-joined | none | Two psy tunes: `x264 [warning]: only 1 psy tuning can be used: ignoring tune grain`, then the encode continues. |
| `--profile` | baseline, main, high, high10, high422, high444 | auto | `--profile baseline --qp 0`: `x264 [error]: baseline profile doesn't support lossless` (255). See 03 §5. |
| `--level` | `4.1`, `41`, `1b`, … | auto | `4.1` and `41` both give level 4.1. `1b` gives "level 1b". `--level 9.9`: `x264 [error]: invalid argument: level = 9.9` (255). Too low a level only warns (see below) and the encode still runs with the requested level_idc. |
| `--crf` | float, −12…51 | 23.0 | Above 51 clamps to QP 51 (`--crf 60` gives Avg QP 51.00). For 8-bit, **any crf < 1 (e.g. −12, 0, 0.5, 0.9) becomes lossless CQP 0** (options string `rc=cqp qp=0`, profile High 4:4:4 Predictive). `--crf 1` is ordinary CRF. |
| `-q, --qp` | int 0–81 (0 = lossless) | — (unset) | Selects CQP. In 8-bit, values above 51 clamp to 51 (`--qp 90` gives Avg QP 51.00). `--qp 0` is lossless (04 §7). |
| `-B, --bitrate` | kbit/s | — | Selects ABR. **If `--crf` is also given, CRF wins**: `--bitrate 500 --crf 20` encodes as `rc=crf` and ignores the bitrate. |
| `--vbv-maxrate` | kbit/s | 0 | Without bufsize: `x264 [warning]: VBV maxrate specified, but no bufsize, ignored`. |
| `--vbv-bufsize` | kbit | 0 | Without maxrate: `x264 [warning]: VBV bufsize set but maxrate unspecified, ignored`. With CRF and both set: capped CRF, options string `vbv_maxrate=… vbv_bufsize=… crf_max=0.0 nal_hrd=none`. |
| `--vbv-init` | float | 0.9 | Initial buffer fullness, as a fraction (≤1) or in kbit (>1). |
| `-I, --keyint` | int or `infinite` | 250 | IDR exactly every keyint frames when there are no scene cuts (keyframes at 0, 60, 120, … for `--keyint 60`). `--keyint 0` and `--keyint 1` both give all-IDR with bframes forced to 0 (the options string records keyint=1 keyint_min=1). `infinite` gives a single IDR. |
| `-i, --min-keyint` | int | auto: keyint/10 (25 for 250; 6 for `--keyint 60`; 1 for keyint 1) | Scene cuts closer than this become non-IDR I frames. |
| `--no-scenecut` / `--scenecut N` | int | 40 | `scenecut=0` in the options string when disabled. |
| `-b, --bframes` | int 0–16 | 3 | 17 is clamped to 16. |
| `-r, --ref` | int 1–16 | 3 | 0 is clamped to 1. `--ref 20` drives the auto level to 5.0 at 720p (DPB). |
| `--no-cabac` | flag | CABAC on | CAVLC. |
| `--no-deblock` | flag | on | disable_deblocking_filter_idc = 1 in every slice. |
| `-f, --deblock a:b` | ints −6…6 | 0:0 | Goes into slice_alpha_c0_offset_div2 and slice_beta_offset_div2. 7 is clamped to 6. |
| `--threads N` | int; 0 = auto | auto | Auto means 1.5 × logical cores: 24 on this 16-core machine at 1080p, and 22 at 720p, where it is limited by the 45 MB rows. 200 is clamped to 128. The options string records `threads=` and `lookahead_threads=`. |
| `--sliced-threads` | flag | off | One slice per thread, rectangular row bands (04 §4). Lower latency and lower efficiency. |
| `--slices N` | int | 0 (1 slice) | Rectangular bands of whole MB rows. On 1080p (68 rows), `--slices 4` starts slices at MB 0, 2040, 4080 and 6120 (17 rows each). |
| `--qpmin` / `--qpmax` | int | 0 / 81 (printed `qpmax=69` in 8-bit) | `--qpmin 60` in 8-bit is accepted and effectively pins QP at 51. |
| `--psnr`, `--ssim` | flags | off | Per-type PSNR in the summary plus global SSIM/PSNR lines. Warns `x264 [warning]: --psnr used with psy on: results will be invalid!` and `x264 [warning]: --tune psnr should be used if attempting to benchmark psnr!` (`--ssim` gives the same two warnings worded for ssim). |
| `--quiet` | flag | off | Drops the `[info]` lines, but the progress line and the final `encoded …` line are still printed. |
| `--no-progress` | flag | off | Drops the progress line. |
| `-v, --verbose` | flag | off | Per-frame debug lines (§4). |
| `--log-level` | none, error, warning, info, debug | info | |
| `--aud` | flag | off | Writes an AUD NAL at the start of every access unit (04 §2). |
| `--sar w:h` | | from y4m | |
| `--output-csp` | i400, i420, i422, i444, rgb | i420 | |
| `--dump-yuv FILE` | | | Writes the reconstructed frames. Useful as a differential oracle for avocet's own reconstruction. |

Warnings for impossible levels go to stderr, and the encode still succeeds with exit 0.
Example with `--level 3 --ref 16` at 1280x720p60:

```
x264 [warning]: frame MB size (80x45) > level limit (1620)
x264 [warning]: DPB size (16 frames, 57600 mbs) > level limit (2 frames, 8100 mbs)
x264 [warning]: MB rate (216000) > level limit (40500)
x264 [info]: profile High, level 3.0, 4:2:0, 8-bit
```

Any unknown option: `x264: unrecognized option \`--bogus-option'` (exit 255). A missing input
file: `x264 [error]: could not open input file \`/nonexistent.y4m'` (exit 255).

## 3. Exit codes

| Situation | Exit status |
|---|---|
| Success, including warnings, impossible levels, a truncated input, and an input with 0 frames | 0 |
| Any `[error]` (bad option value, unknown option, no output, cannot open input, encoder open failure, unsupported container) | 255 |

## 4. Stderr format

Line order for a normal run (`--threads 8 --frames 60`, medium, 720p60):

```
y4m [info]: 1280x720p 0:0 @ 60/1 fps (cfr)
x264 [info]: using cpu capabilities: ARMv8 NEON DotProd I8MM
x264 [info]: profile High, level 3.2, 4:2:0, 8-bit
[1.7%] 1/60 frames, 7.13 fps, 28095.36 kb/s, eta 0:00:08     <- progress, rewritten with \r
                                                             <- a blank-padded line clears it
x264 [info]: frame I:1     Avg QP:25.54  size: 58532
x264 [info]: frame P:15    Avg QP:26.65  size:  5114
x264 [info]: frame B:44    Avg QP:29.43  size:   872
x264 [info]: consecutive B-frames:  1.7%  0.0%  5.0% 93.3%
x264 [info]: mb I  I16..4: 21.5% 52.4% 26.1%
x264 [info]: mb P  I16..4:  0.1%  0.7%  0.2%  P16..4: 16.1%  5.6%  3.6%  0.0%  0.0%    skip:73.8%
x264 [info]: mb B  I16..4:  0.0%  0.0%  0.0%  B16..8: 13.7%  0.6%  0.1%  direct: 0.2%  skip:85.4%  L0:28.7% L1:68.5% BI: 2.9%
x264 [info]: 8x8 transform intra:54.9% inter:74.6%
x264 [info]: coded y,uvDC,uvAC intra: 61.2% 60.0% 30.5% inter: 2.6% 1.9% 0.0%
x264 [info]: i16 v,h,dc,p: 27% 33%  6% 34%
x264 [info]: i8 v,h,dc,ddl,ddr,vr,hd,vl,hu: 26% 21% 13%  5%  6%  8%  7%  7%  8%
x264 [info]: i4 v,h,dc,ddl,ddr,vr,hd,vl,hu: 32% 21% 11%  5%  6%  9%  5%  6%  5%
x264 [info]: i8c dc,h,v,p: 50% 24% 20%  6%
x264 [info]: Weighted P-Frames: Y:0.0% UV:0.0%
x264 [info]: ref P L0: 68.6% 18.3% 11.0%  2.1%
x264 [info]: ref B L0: 88.1% 11.3%  0.6%
x264 [info]: ref B L1: 97.1%  2.9%
x264 [info]: kb/s:1388.82

encoded 60 frames, 223.75 fps, 1388.82 kb/s
```

Fields:
- **Progress line**: `[P%] n/N frames, F fps, R kb/s, eta H:MM:SS`, rewritten in place
  with `\r`. When the frame count is unknown (stdin) it becomes `n frames: F fps, R kb/s`.
  `--no-progress` suppresses it; `--quiet` does not.
- **Per-type lines**: `frame T:count Avg QP:qq.qq size:bytes`, where T is I, P or B and
  size is the average bytes per frame of that type. With `--psnr` the line gets
  `PSNR Mean Y:… U:… V:… Avg:… Global:…`.
- **Macroblock statistics** (`mb I/P/B`, `8x8 transform`, `coded y,uvDC,uvAC`, the intra
  mode histograms `i16`, `i8`, `i4`, `i8c`, `Weighted P-Frames`, `ref P/B L0/L1`): these are
  percentages. A line is omitted when it does not apply; for example ultrafast prints no
  i8/i4/ref lines.
- With `--ssim`: `x264 [info]: SSIM Mean Y:0.9704816 (15.299db)`.
- With `--psnr`: `x264 [info]: PSNR Mean Y:41.653 U:46.265 V:47.459 Avg:42.789 Global:42.648 kb/s:8250.29`.
  It replaces the bare `kb/s:` line.
- **Final line** (no `[info]` prefix, always printed): `encoded N frames, F fps, R kb/s`.
  F is the wall-clock encode rate including input reading. R is the output file size in
  bits ÷ 1000 ÷ (frames ÷ fps), headers and SEI included. Example: 60 frames at 60 fps
  wrote 173 602 bytes, i.e. 1388.82 kb/s.
- **Muxer lines**: e.g. `flv [info]: initial delay 33 ms`.

### Verbose per-frame line (`-v`)

```
x264 [debug]: frame=   0 QP=20.00 NAL=3 Slice:I Poc:0   I:3600 P:0    SKIP:0    size=134376 bytes PSNR Y:44.20 U:47.25 V:48.21 SSIM Y:0.98117
x264 [debug]: frame=   1 QP=28.00 NAL=2 Slice:P Poc:2   I:0    P:0    SKIP:3600 size=11 bytes ...
```

The fields are, in order:
- `frame=` the coded-order index.
- `QP=` the average QP of the frame.
- `NAL=` the nal_ref_idc: 3 for IDR, 2 for a reference P or B, 0 for a disposable B.
- `Slice:` the slice type (I/P/B).
- `Poc:` the picture order count, 2 per frame.
- Counts of I, P and skip macroblocks.
- `size=` the frame size in bytes.
- PSNR and SSIM, but only when `--psnr`/`--ssim` is on.

`-v` also prints `x264 [debug]: using mv_range_thread = 40`.

## 5. Containers (observed)

- `.264`: raw Annex B (04).
- `.mkv`: ffprobe reports `format_name=matroska,webm`, `codec_name=h264`, profile, level,
  `time_base=1/20000` (for 60 fps) and `has_b_frames=2`.
- `.flv`: `format_name=flv`.

Avocet MVP: raw `.264`, plus `.y4m`/raw input. Containers are out of scope; rely on
`ffmpeg -c copy`.

## 6. What avocet's CLI should accept for drop-in use

At minimum, the same spelling of these options:
`--preset --tune --profile --level --crf --qp --bitrate --vbv-maxrate --vbv-bufsize --keyint
--min-keyint --no-scenecut --bframes --ref --no-cabac --no-deblock --deblock --threads
--sliced-threads --slices --qpmin --qpmax --psnr --ssim --quiet --no-progress --verbose --frames
--seek --fps --input-res --input-csp --demuxer --muxer -o --aud --sar --dump-yuv`

It should also keep:
- the exit-status convention (0, or 255 on error);
- the "[error]" / "[warning]" / "[info]" tagged stderr lines;
- the `encoded N frames, F fps, R kb/s` final line, which scripts commonly scrape.
