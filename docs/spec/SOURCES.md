# Sources

All accessed 2026-12-23.

## Documentation and interface declarations

| Source | Version / date | Used for |
|---|---|---|
| `x264 --help`, `--longhelp`, `--fullhelp` (installed binary) | 0.165.3222 b35605a | 02, 03 |
| `x264 --version` | same | README |
| `/opt/homebrew/include/x264.h` (declarations and comments only) | X264_BUILD 165 | 01 §4 |
| `/opt/homebrew/include/x264_config.h` | r3222 | README, 01 |
| `ffmpeg -h encoder=libx264`, `ffmpeg -version` | ffmpeg 9.1 | 01 §5 |
| https://docs.rs/x264/latest/x264/ and the item pages for Setup, Encoder, Image, Plane, Data, Unit, Picture, Flush, Encoding, Error, Colorspace, Modifier, Preset, Tune, Priority, and type.Result | x264 0.5.0 | 01 §2 |
| https://docs.rs/crate/x264/latest (crate page: versions, dependencies, owners) | 0.5.0 | 01 §1 |
| https://crates.io/api/v1/crates/x264 (metadata: licence, repository, downloads) | 0.5.0 | 01 §1 |
| https://docs.rs/x264-sys/latest/x264_sys/ | 0.2.3 | 01 §1 |
| https://www.itu.int/rec/T-REC-H.264/en and https://www.itu.int/rec/T-REC-H.264-202606-I/en | | 08 |
| Rec. ITU-T H.264 (V16) (06/2026), PDF: https://www.itu.int/rec/dologin_pub.asp?lang=e&id=T-REC-H.264-202606-I!!PDF-E&type=items (854 pp.). Text extracted with `pdftotext -layout` to look up clause and table numbers | V16, 06/2026 | 08 |
| https://www.itu.int/rec/T-REC-H.264.1/en | H.264.1 (02/2016) is the latest in force | 07, 08 |
| https://www.itu.int/wftp3/av-arch/jvt-site/draft_conformance/ (directory listings of AVCv1/, FRExt/, Professional_profiles/) | | 07 |
| https://media.xiph.org/video/derf/ (index page, licence and source notes), y4m/ReadMe_1080p.txt, y4m/ReadMe_720p.txt | | 07 |
| Web search "ITU-T H.264 recommendation latest edition" (to confirm V16 06/2026 is in force) | | 08 |

## Downloads

- Four byte ranges of Xiph y4m files (07 §1), about 2.7 GB in total, fetched with
  `curl -r`.
- The H.264 V16 PDF (15.5 MB).
- `cargo` fetched the `x264` 0.5.0 and `x264-sys` crates from crates.io to build the
  black-box probe. Their sources were compiled, not read.

These are kept in the spec author's working directory (not in the
repo).

## Black-box commands run (summary)

x264 (all with explicit `--threads` when timing):
- **Help and version.** `x264 --help`, `--longhelp`, `--fullhelp`, `--version`.
- **Default and verbose runs.** `x264 --threads 8 --frames 60 -o def.264 C.y4m`, the
  default stderr capture. `x264 -v --psnr --ssim --preset ultrafast --frames 10 …`, the
  per-frame lines. `--quiet` and `--no-progress` variants. A stdin run (`- --demuxer y4m`).
- **Error and edge cases.** A missing input. Raw input without a resolution. An odd width.
  `--preset turbo`. Two psy tunes. `--profile baseline --qp 0`. `--crf` at
  −12/−1/0/0.5/0.9/1/51/51.5/60. `--qp 90`. An unknown option. `--level 9.9/4.1/41/1b/3`.
  `.mp4` output. No output. `--vbv-maxrate` without bufsize and the reverse.
  `--bitrate` together with `--crf`. `--keyint 0/1/60/250/1000/infinite`. `--bframes 17`.
  `--ref 0/20`. `--threads 200`. `--deblock 7:0/-1:-1`. `--qpmin 60`. `--fps` override,
  `--seek`, `--frames` beyond the end. `.mkv`, `.flv` and `--muxer raw`.
- **Options strings.** `--frames 1 --threads 1` encodes with every preset, tune and
  profile; the options string was read with `strings -n 20 out.264`.
- **Profile selection.** `--no-8x8dct`, `--no-cabac`, `--weightp 1`, `--cabac`,
  `--cqm jvt`, `--qp 0`, each on medium and/or ultrafast.
- **Level selection.** 2-frame raw encodes at 176x144@15 … 3840x2160@60, on ultrafast and
  on medium. `--vbv-maxrate` at 10000 … 62500 and `--bitrate` at 10000 … 50000 for
  1080p30.
- **Bitstream structure.** `--threads 4 --frames 30 --keyint 12`, for each of ultrafast,
  superfast, veryfast and medium, on clip A. Variants: `--slices 4`, `--sliced-threads`,
  `--tune zerolatency`, `--aud`, `--qp 0` (ultrafast and medium), 720p veryfast, and
  `--nal-hrd cbr` / `--nal-hrd vbr`. Plus the slice count under sliced threads at
  1/4/8/16/auto threads.
- **Per-frame QP.** `-v` per-frame QP logs over 40 frames in CQP, CRF, ABR and VBV modes.
- **Benchmarks.** The harness (`bench.py`) runs one encode at a time, waits while the load
  is above 8, and records `os.getloadavg()`. Plans:
  - perf: 4 clips × {ultrafast … medium} × threads {0, 1} × {CRF 23, VBV-CBR 5000/2500},
    plus lossless.
  - crf: 4 clips × 4 presets × CRF {18, 23, 28, 33}.
  - abr: 4 clips × 3 presets × 2 rates × {ABR, CBR}.
  - cbrx: CBR threading variants.

ffmpeg and ffprobe:
- `ffprobe -show_streams out.264`; `ffprobe -show_frames -show_entries
  frame=pict_type,key_frame`.
- `ffmpeg -loglevel trace -i out.264 -c copy -bsf:v trace_headers -f null -`, summarised
  with a small parser.
- `ffmpeg -i enc.264 -i ref.y4m -lavfi "[0:v]setpts=PTS-STARTPTS[d];[1:v]setpts=PTS-STARTPTS[r];[d][r]libvmaf=feature=name=psnr|name=float_ssim:log_fmt=json:log_path=…:n_threads=16" -f null -`
- Lossless check: `ffmpeg -i out.264 -f rawvideo -pix_fmt yuv420p - | shasum -a 256`
  against the same for the source y4m.
- Thumbnails (`select`, `scale`, `tile`) to confirm clip content.

Other:
- A byte-level start-code scan of `.264` files with a small Python script (start-code
  length and nal_ref_idc per NAL).
- A Rust probe built against `x264 = "=0.5.0"`, calling only the documented API (01 §2.12).
- `shasum -a 256` of the clips. `uptime`, `sysctl hw.perflevel*`, `sw_vers`, `df -g ~`.
