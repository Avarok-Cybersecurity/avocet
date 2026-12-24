# 2. Architecture

## 2.1 Workspace

| Crate | Kind | Rules | Role |
|---|---|---|---|
| `crates/avocet-core` | lib | `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no I/O, no threads, no clocks, no logging | Frames in, NAL bytes out. Everything that decides a bit lives here |
| `crates/avocet-simd` | lib | `#![no_std]`; `unsafe` only in its `neon` and `x86` modules, each block with a `// SAFETY:` note (DESIGN D13) | Native SIMD kernels and the ISA choice; a table of function pointers the core receives |
| `crates/avocet` | lib (std) | `#![deny(unsafe_code)]` (two `unsafe fn` markers allowed, chapter 1.1) | The x264-0.5 API, input validation glue, the thread pool and job scheduler |
| `crates/avocet-cli` | bin `avocet` | no codec logic | Argument parsing, y4m/raw readers, Annex B writer, stderr reporting |
| `crates/avocet-wasm` | cdylib | single-threaded, depends on `avocet-core` only | JS binding (chapter 1.4) |
| `compat/x264-api`, `compat/x264-fade` | test crates | not published | Drop-in proof (chapter 4) |
| `fuzz/` | cargo-fuzz | not in the workspace build | Fuzz targets |
| `bench/` | scripts + results | | Chapter 5 |

`avocet-wasm` cannot use `avocet` because `std::thread` does not exist on
`wasm32-unknown-unknown`. Everything both bindings need (preset lookup, input conversion,
parameter validation) is therefore in the core, so it exists once.

Toolchain pinned in `rust-toolchain.toml`. Builds use `CARGO_BUILD_JOBS=4`.

## 2.2 Data flow

```
Image (caller) ──validate/convert──▶ SourceFrame (4:2:0, padded)
        │
        ▼                 RateControl::plan_frame ─▶ FramePlan { kind, qp, slices, lambda }
CoreEncoder ──────────────────────────────┐
        │                                 ▼
        │   FrameJob: for each MB, in wavefront order
        │      analyse_mb(&MbCtx, &Neighbours, &SourceMb) ─▶ MbOutcome { decision, recon }
        │   for each slice:  entropy_slice::<Cavlc|Cabac>(decisions) ─▶ RBSP
        │   for each MB row: deblock_row(recon rows)            (lags one row)
        ▼
EncodedFrame { nals: NalBuffer, kind, qp_avg, stats } ─▶ Dpb::insert(RefPicture + half-pel planes)
```

Three seams make this both correct and parallel:

1. **Analysis never reads entropy state.** Mode decision uses static rate estimates
   (`cost` module) and the decision record `MbDecision` holds everything the syntax needs.
   Entropy coding is then a pure pass over decisions, so a picture's analysis can run as an
   MB wavefront while slices are entropy-coded independently.
2. **Neighbours are passed in, not looked up.** `analyse_mb` gets a `Neighbours<'_>` value
   (edge samples, intra modes, motion data, non-zero counts of A/B/C/D, availability per
   6.4.11). The sequential driver fills it from plain arrays; the threaded driver fills it
   from write-once per-MB cells. Same function, same bits.
3. **The bitstream is a function of `(Params, input)` only.** Thread count never changes a
   decision: slice layout comes from `Params::slices`, QP is fixed per frame before
   analysis starts, VBV uses only completed frames' sizes.

## 2.3 Core seams (signatures)

```rust
pub struct CoreEncoder { /* params, geometry, dpb, rc, scratch */ }
impl CoreEncoder {
    pub fn new(params: Params, geo: Geometry) -> Result<Self, ConfigError>;
    pub fn headers(&mut self, out: &mut NalBuffer);                 // SPS, PPS, SEI
    pub fn plan_frame(&mut self, src: &SourceFrame) -> FramePlan;    // keyint, scenecut, QP
    pub fn encode_frame(&mut self, src: &SourceFrame, kind: FrameKind) -> EncodedFrame; // sequential
    pub fn begin_frame<'a>(&'a mut self, src: &'a SourceFrame, plan: FramePlan) -> FrameJob<'a>;
    pub fn finish_frame(&mut self, job: FrameJob<'_>, parts: FrameParts) -> EncodedFrame;
}
pub enum FrameKind { Idr, I, P }
pub struct FrameJob<'a> { /* read-only: plan, source, reference list */ }
impl FrameJob<'_> {
    pub fn slices(&self) -> &[SliceSpan];                            // first_mb, mb_count
    pub fn mb_ctx(&self, addr: MbAddr) -> MbCtx;                     // qp, lambda, slice id, availability
    pub fn analyse_mb(&self, ctx: &MbCtx, nb: &Neighbours<'_>) -> MbOutcome;
    pub fn entropy_slice<W: EntropyWriter>(&self, s: SliceSpan, d: &[MbDecision], w: W) -> Rbsp;
    pub fn deblock_row(&self, row: u16, rows: DeblockRows<'_>, d: &[MbDecision]);
}
pub trait EntropyWriter {
    fn skip(&mut self, ctx: &SyntaxCtx, skipped: bool);              // mb_skip_run or mb_skip_flag
    fn mb_type(&mut self, ctx: &SyntaxCtx, t: MbType);
    fn transform_8x8_flag(&mut self, ctx: &SyntaxCtx, on: bool);
    fn intra_pred(&mut self, ctx: &SyntaxCtx, modes: &IntraModes);   // prev flag / rem, chroma mode
    fn ref_idx(&mut self, ctx: &SyntaxCtx, part: u8, idx: u8);
    fn mvd(&mut self, ctx: &SyntaxCtx, part: u8, mvd: Mv);
    fn cbp(&mut self, ctx: &SyntaxCtx, cbp: Cbp);
    fn qp_delta(&mut self, ctx: &SyntaxCtx, d: i8);
    fn residual(&mut self, ctx: &SyntaxCtx, cat: BlockCat, blk: u8, coeffs: &[i16]);
    fn end_mb(&mut self, last_in_slice: bool);
    fn finish(self) -> Rbsp;                                         // trailing bits / cabac flush
}
```

`mb_layer::write<W: EntropyWriter>(&MbDecision, &SyntaxCtx, &mut W)` encodes clause
7.3.5 once; `Cavlc` (9.2) and `Cabac` (9.3) implement the trait. `SyntaxCtx` carries the
neighbour syntax values both coders need (CAVLC nC per 9.2.1, CABAC ctxIdxInc per
9.3.3.1.1.x). `Params` has **no `Default` impl**; it is produced by `presets::lookup`
then mutated by explicit setters, then `Params::validate`.

## 2.4 Parameters (PCND)

`params/presets.rs` holds `PRESETS: [PresetRow; 10]` and `params/tunes.rs` holds
`TUNES: [TuneDelta; 9]` (7 psy + fastdecode + zerolatency). They are the **only** place a
parameter value originates. Every field of `Params` appears in every row; a unit test
asserts the table is total and monotone (each later preset is never cheaper in any search
knob). Rows are chosen by avocet's measurements (chapter 3), not copied from x264. Initial
shape: ultrafast = CAVLC + I16x16/I4x4 + deblock + P16x16 + quarter-pel 1-step refine + AQ +
early skip (still Constrained Baseline); superfast adds CABAC (Main); veryfast adds
hexagon search, P8x8 and 2 refine steps; faster→placebo add refs, wider search, then
RD-based mode decision; 8x8 transform enters at superfast when WP8 lands (High). The CLI's
and the Rust API's defaults are the `medium` row plus `crf = 23.0`, as in x264.

## 2.5 Core module map (files ≤ 250 lines each; owned data in brackets)

| Module | Files | Responsibility [owns] |
|---|---|---|
| `bitstream` | `writer.rs`, `golomb.rs`, `nal.rs`, `framing.rs` | 64-bit-accumulator bit writer; ue/se/te (9.1); NAL header, emulation prevention (7.3.1, 7.4.1); Annex B start codes with the B.1.2 zero_byte rule, or 4-byte lengths [`NalBuffer`: bytes + `NalSpan { offset, len, nal_type, ref_idc }`] |
| `syntax` | `sps.rs`, `pps.rs`, `vui.rs`, `slice_header.rs`, `sei.rs`, `aud.rs` | Writers for 7.3.2.1.1, 7.3.2.2, E.1.1, 7.3.3, 7.3.2.3/D.1.7, 7.3.2.4 [`SeqParams`, `PicParams`: derived once from `Params` + `Geometry`] |
| `params` | `params.rs`, `presets.rs`, `tunes.rs`, `validate.rs`, `profile.rs`, `level.rs` | Explicit parameter set; the preset/tune tables; validation; auto profile (A.2); auto level from Table A-1/A-2 [`Params`, `PRESETS`, `TUNES`, `LEVELS`] |
| `input` | `layout.rs`, `convert.rs` | Plane validation for every `Colorspace`; I420/YV12/NV12/NV21 copy, RGB→4:2:0 BT.709, vertical flip [`SourceFrame`] |
| `frame` | `plane.rs`, `picture.rs`, `dpb.rs` | Padded planes (32 luma px border, edge-replicated); reference pictures with half-pel planes; sliding-window marking (8.2.5.3), frame_num [`Dpb`, `RefPicture`] |
| `kernels` | `sad.rs`, `satd.rs`, `pixel.rs`, `avg.rs` | Fixed-size block kernels on `&[u8; N]` rows, written for autovectorisation (chapter 3) |
| `intra` | `pred4x4.rs`, `pred8x8.rs`, `pred16x16.rs`, `chroma.rs`, `modes.rs` | 8.3.1–8.3.4 predictors; most-probable-mode (8.3.1.1) |
| `transform` | `dct4.rs`, `dct8.rs`, `hadamard.rs`, `quant.rs`, `scan.rs`, `bypass.rs` | Forward/inverse integer transforms (8.5.12, 8.5.13), DC transforms (8.5.10, 8.5.11), quant/dequant from LevelScale (8.5.9), zig-zag (8.5.6–7), transform bypass and intra DPCM (8.5.15) [`QUANT_TABLES` derived at build from normAdjust] |
| `inter` | `interp.rs`, `chroma_mc.rs`, `mvpred.rs`, `skip.rs`, `search.rs`, `refine.rs` | Half-pel planes (8.4.2.2.1), quarter-pel averaging, chroma bilinear (8.4.2.2.2), mv prediction (8.4.1.3), P_Skip mv (8.4.1.1), integer search (diamond, hexagon), sub-pel refine |
| `analysis` | `ctx.rs`, `neighbours.rs`, `decide.rs`, `cost.rs`, `aq.rs` | `MbCtx`, `Neighbours` (6.4.11), mode decision, static rate tables and lambda, AQ offsets from source variance [`MbDecision`] |
| `entropy` | `writer.rs`, `mb_layer.rs`; `cavlc/{coeff_token,levels,zeros,runs,writer}.rs`; `cabac/{engine,contexts,init_i,init_0,init_1,init_2,binarize,ctxinc,writer}.rs` | Trait + generic mb-layer; CAVLC Tables 9-5…9-10; CABAC engine 9.3.4, init Tables 9-12…9-33 (generated, one file per init set), binarisation 9.3.2, ctxIdxInc 9.3.3.1 |
| `deblock` | `strength.rs`, `filter.rs`, `tables.rs`, `row.rs` | bS (8.7.2.1), thresholds Tables 8-16/8-17, luma/chroma filters (8.7.2.3–4), per-row driver honouring idc 0/1/2 |
| `ratecontrol` | `plan.rs`, `cqp.rs`, `crf.rs`, `abr.rs`, `vbv.rs`, `keyframe.rs` | Frame kind (keyint, min-keyint, scene cut on a 1/4-scale SAD), per-frame QP, CPB model per Annex C [`RcState`] |
| `encoder` | `core.rs`, `job.rs`, `slice.rs`, `stats.rs` | `CoreEncoder`, `FrameJob`, slice layout (whole MB rows, as even as possible), PSNR/SSIM |

SSOT notes: geometry (MB counts, crop offsets) is computed once in `Geometry::new`;
SPS/PPS field values are derived from `Params` in `syntax` and nowhere else; the level
table exists once and feeds both auto-selection and the VUI `max_dec_frame_buffering`.

## 2.6 The std crate: threads

`avocet::Encoder` owns a `CoreEncoder`. With `threads > 1`, each `encode` call runs the
frame's jobs inside one `std::thread::scope`, so workers borrow `&FrameJob` directly. Spawn
cost is about 10–20 µs per thread per frame; WP7 measures it, and if it exceeds 2% of frame
time at 720p ultrafast, WP9 replaces the per-frame scope with a persistent pool whose jobs
own their inputs through `Arc` (source frame and reference list are already immutable), so
neither variant needs `unsafe`.

Jobs per frame: `AnalyseRow(row)` (MB wavefront: MB (x, y) starts once row y−1 has
finished MB x+1, the top-right dependency of 6.4.11), `EntropySlice(s)` (once all rows of
slice s are analysed), `DeblockRow(row)` (once rows row and row+1 are analysed and
row−1 is deblocked), `HalfPel(row band)` for the new reference (after its deblock). The
queue is a fixed array of job slots plus one `AtomicU32` progress counter per MB row;
producers publish with `Release`, consumers read with `Acquire`; per-MB outcomes are in
`OnceLock` cells, so no `unsafe` is needed. The row-progress/acknowledge handshake is
written against a `sync` facade so `loom` can model it (chapter 4).

**Frame threads** (chapter 20) are the default for `threads > 1`: several pictures in
flight on a persistent pool (`pool/workers.rs`), an I or P picture's macroblock row r
starting once each reference has `inter::ref_rows_needed(r)` rows final (vertical vectors
reach at most `MAX_DOWN_REACH` samples down). Rows are published through a count stored
with `Release` and loaded with `Acquire` (`pool/progress.rs`, modelled in loom). Planning
and each QP stay on the caller's thread in coding order, and rate control's lag is fixed
by the rate mode (`ratecontrol/lag.rs`), so the stream does not depend on the threads.
With a VBV, whose QPs need the frame just before, and with zerolatency, which returns
every frame from its own call, the threads work inside each picture as above.

## 2.7 CLI I/O (SBIO)

`trait FrameSource { fn info(&self) -> &SourceInfo; fn read_frame(&mut self, buf: &mut
FrameBuf) -> io::Result<bool>; }` with `Y4mSource<R: Read>` and `RawSource<R: Read>`;
the y4m header parser is a pure `fn parse_y4m_header(&[u8]) -> Result<SourceInfo,
Y4mError>`. Output is any `W: Write`. Argument parsing (`fn parse_args(&[OsString]) ->
Result<CliPlan, CliError>`), clamping, warnings and the stderr summary
(`fn summary_lines(&RunStats) -> Vec<String>`) are pure functions; `main` is the only
place that opens files, reads the clock or writes to stderr.
