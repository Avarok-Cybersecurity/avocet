# 4. Proof plan

H.264 defines decoders, not encoders (spec 07 §3). Avocet's claims are therefore proved by
four kinds of evidence, each with a negative control that shows the check can fail.

x264 publishes **no black-box test suite** that could be run unmodified against another
encoder, and the `x264` crate 0.5.0 tarball (SHA-256 `bc93ffd2…dec92`, checked
2026-12-23) contains **no `tests/` directory and one example, `examples/fade.rs`**
(480x360 RGB fade, 300 frames, uses `Encoder::builder`, `fps`, `build(Colorspace::RGB, …)`,
`headers`, `encode`, `Image::rgb`, `Data::entirety`, `flush`/`Flush::next`). The drop-in
claim therefore rests on 4.1 (streams decode bit-exactly), 4.3 (every API item compiles and
behaves) and 4.4 (rate control behaves like x264 within stated tolerances).

## 4.1 Conformance: bit-exact against two independent decoders

For every cell of the matrix, avocet encodes a clip, writes its own in-loop reconstruction
(`Encoder::reconstruction`, CLI `--dump-yuv`), and two decoders must reproduce it
**byte for byte**:

- FFmpeg's native decoder, black-box CLI: `ffmpeg -v error -i x.264 -f rawvideo
  -pix_fmt yuv420p -` (ffmpeg 9.1), compared by SHA-256 per frame;
- OpenH264's decoder through the `openh264` crate (BSD-2, dev-dependency, bundled
  source build), in-process, frame by frame. OpenH264 does not decode High 4:4:4
  Predictive, so lossless cells use FFmpeg plus 4.1.3.

Every stream must also parse cleanly with `ffmpeg -c copy -bsf:v trace_headers -f null -`
(no error or warning lines) and `ffmpeg -v error -i x.264 -f null -` must print nothing.

### 4.1.1 Matrix

| Axis | Values |
|---|---|
| Profile / entropy | Constrained Baseline + CAVLC; Main + CABAC; Main + CAVLC; High (8x8 transform) + CAVLC; High + CABAC; High 4:4:4 Predictive (lossless) + CAVLC and + CABAC |
| Frame types | I only (`keyint 1`); I + P (`keyint 30`, refs 1, 2, 4) |
| Slices | 1, 4; plus `slice-max-mbs 37` (slice ends mid-row) |
| Deblocking | off; on 0:0; on −6:−6; on 6:6 |
| QP | CQP 0 (lossless), 1, 10, 26, 40, 51 and CRF 23 / ABR 2000 (QP varies per frame and per MB with AQ) |
| Sizes | 16x16; 18x34 (crop on both axes, less than one MB of each); 176x144; 1918x1078 (crop right and bottom); 1920x1080; 1280x720 |
| Input | I420, NV12, RGB (converted) |
| Threads | 1 and 8: the two streams must be **byte-identical** (decision D2) |

Odd luma sizes such as 17x33 cannot be coded in 4:2:0 (crop units are two samples); they
are a negative cell: `build` must return `Err(Error)`, as x264 does. Full matrix ≈ 2 400
cells on 8-frame crops; CI runs a fixed 120-cell sample per push and the full matrix
nightly. Clips are cut from spec 07's four clips with `ffmpeg -vf crop=…`, recorded with
their SHA-256 next to the test.

### 4.1.2 Test names

`conformance::matrix_sample` (CI), `conformance::matrix_full` (nightly),
`conformance::thread_invariance`, `conformance::trace_headers_clean`,
`conformance::odd_size_rejected`.

### 4.1.3 Lossless

`--qp 0`, `crf(0.5)` and `lossless()`: SHA-256 of the FFmpeg-decoded planes equals SHA-256
of the source planes, on all four clips (`conformance::lossless_source_exact`).

## 4.2 Unit, property, fuzz and model tests on the core

| Target | Test | Oracle |
|---|---|---|
| Exp-Golomb | `golomb::ue_se_te_roundtrip` (proptest over i32 range) | A reference reader in the test, written from 9.1 |
| Emulation prevention | `nal::epb_never_emits_start_code` (proptest over random RBSPs), `nal::epb_vectors` | Scan of the output: no `00 00 0x` with x ≤ 3 outside start codes; removal restores the RBSP |
| Transforms | `dct4::roundtrip_bounded`, `dct8::roundtrip_bounded`, `hadamard::dc_roundtrip` | Inverse per 8.5.12/8.5.13 written independently from the forward |
| Quant tables | `quant::tables_match_formula` | LevelScale4x4/8x8 computed in the test from normAdjust (8.5.9) |
| CAVLC tables | `cavlc::tables_match_standard` (Tables 9-5, 9-7, 9-8, 9-9, 9-10) | Tables extracted from `h264-202606.txt` by `scripts/extract-tables.py` into `crates/avocet-core/tests/data/*.tsv` (committed, with the source line range); plus 12 hand-copied anchor entries per table |
| CABAC init | `cabac::init_tables_match_standard` (Tables 9-12 … 9-33, all four init sets) | Same script; the generated `init_*.rs` files are regenerated in CI and diffed |
| CABAC engine | `cabac::engine_matches_decoder` | A test-only arithmetic *decoder* written from 9.3.3.2 decodes every bin the encoder wrote |
| Intra, inter, deblock | `intra::modes_vs_spec_vectors`, `interp::halfpel_vs_direct_6tap`, `deblock::bs_rules` | Direct per-sample evaluation of the clause formulas, against the fast paths |
| Level table | `level::table_a1_matches_standard`, `level::auto_choice_matches_spec04` | Table A-1 extracted by the script; the ten resolution/fps rows of spec 04 §6 |
| Presets | `presets::table_total_and_monotone` | |

Fuzzing (`cargo-fuzz`, `fuzz/`): `fuzz_encode` (arbitrary `Params` within and outside
valid ranges, sizes up to 256x256, 1–6 frames of arbitrary bytes, arbitrary colourspace):
`build` may return `Err`, nothing may panic, and every produced stream must decode in
OpenH264 to the reconstruction; `fuzz_y4m_header` (CLI parser never panics);
`fuzz_bitwriter`. Run 10 minutes per target nightly, corpus kept out of git.

Loom (`crates/avocet/tests/loom_wavefront.rs`, `--cfg loom`): two workers and the frame
thread over a 3-row, 3-column job grid; properties: no MB analysed before its top-right
neighbour is published, every job acknowledged exactly once, the frame call returns only
after all acknowledgements, no deadlock when a worker finds the queue empty.

## 4.3 API drop-in

`compat/x264-api/` is a test crate written from spec 01 alone. It depends on
`x264 = { package = "avocet", path = "../../crates/avocet" }` and uses **every** item of
the 43 COMPAT rows R1–R43 (types named in signatures, every method called, every enum
variant matched by value, trait bounds checked with `fn assert_traits<T: Copy + Eq + Hash>()`).
Its behaviour tests assert the COMPAT rows' "avocet" column.

`compat/x264-fade/` fetches `x264-0.5.0.crate` from crates.io at test time, checks its
SHA-256, extracts **only** `examples/fade.rs`, and builds it unmodified as an example of a
crate that depends on avocet under the name `x264`; the resulting `fade.h264` must decode
to 300 frames whose luma is within 1 of the fade value.

Reference build (negative control for the test crate itself): on a machine with libx264
installed, `compat/x264-api` builds with `--features reference` against the real `x264`
0.5.0 crate. Items must resolve identically; behaviour tests marked `#[cfg(feature =
"avocet")]` are the documented differences in COMPAT.md.

## 4.4 Differential behaviour against x264 (rate control)

On the four spec-07 clips, 300 frames, `--threads 1`, with x264's values from spec 05:

| Check | Tolerance | Test |
|---|---|---|
| CRF monotone and on scale | Bitrate strictly decreases from CRF 18 → 23 → 28 → 33; each +5 step divides it by 1.5–5× (x264: 1.63–4.64×); avocet CRF 23 VMAF ≥ 88 on clips A–C | `rc::crf_scale` |
| ABR accuracy | \|error\| ≤ max(3%, x264's \|error\| + 2 points) per cell of spec 05 §5 | `rc::abr_accuracy` |
| VBV (1 s buffer) | Never overflows the CPB (replayed with an Annex C model in the test); clip A error within −2%/+1%, clip C ≥ −10% | `rc::vbv_never_overflows`, `rc::vbv_accuracy` |
| Keyframes | `--no-scenecut`: IDR exactly every keyint frames; `idr_pic_id` alternates 0/1 | `rc::keyint_exact` |
| Level | Same level as x264 for the spec 04 §6 resolution, DPB and bitrate rows | `level::matches_x264_rows` |

## 4.5 Negative controls

Each check is shown to fail before it is trusted, by a test that applies a mutation and
expects failure (`#[should_panic]` or an explicit `assert!(check(...).is_err())`), and by
a CI job `controls` that applies each mutation via a feature flag, runs the check, and
requires it to go red:

| Check | Control |
|---|---|
| Bit-exact decode | Flip one bit in the reconstruction dump; and a build flag that perturbs the deblocking α table by +1 |
| trace_headers clean | Write `log2_max_frame_num_minus4` off by one |
| Thread invariance | A flag that lets the slice count follow the thread count |
| Lossless source-exact | Change one source byte after encoding |
| Table tests | Edit one extracted TSV entry; edit one generated init entry |
| Emulation prevention | Disable insertion: the scan must find a start-code pattern |
| CABAC engine | Swap MPS/LPS transition for one state |
| Loom | Downgrade the progress-counter store to `Relaxed`: loom must find the race |
| API crate | Rename one method in a scratch copy of the API: `compat/x264-api` must fail to compile |
| fade example | Corrupt the pinned SHA-256: the fetch step must refuse |
| ABR / VBV | Feed the check a ×1.1 bitrate log; disable the CPB clamp |
| Fuzz | A planted panic on width 250 is found within the nightly budget |
| Bench refusal | Run the harness with load forced above 4: it must refuse (chapter 5) |
