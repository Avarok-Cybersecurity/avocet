//! The kernels an `Isa` provides, as plain function pointers. `None` means the portable
//! code (in `avocet-core`) serves that kernel on this ISA.

use crate::isa::{Isa, IsaKind};

/// SAD of a block `h` rows high: `(a, stride_a, b, stride_b, h)`; the width is the kernel's.
pub type SadFn = fn(&[u8], usize, &[u8], usize, usize) -> u32;
/// SADs of one block against four reference blocks with a common stride:
/// `(a, stride_a, [b0, b1, b2, b3], stride_b, h)`.
pub type Sad4Fn = fn(&[u8], usize, [&[u8]; 4], usize, usize) -> [u32; 4];
/// SADs of one block against four predictions, each the rounded-up average `(p + q + 1) >> 1`
/// of two blocks, all with a common stride: `(a, stride_a, [[p0, q0], ..], stride_b, h)`, `h`
/// at most 16.
pub type SadAvg4Fn = fn(&[u8], usize, [[&[u8]; 2]; 4], usize, usize) -> [u32; 4];
/// SATD (halved 4x4 Hadamard) of a `w` x `h` block: `(a, stride_a, b, stride_b, w, h)`, `w`
/// 4, 8 or 16 and `h` a multiple of 4 up to 16.
pub type SatdFn = fn(&[u8], usize, &[u8], usize, usize, usize) -> u32;
/// SATD of one 4x4 block given source and prediction in raster order.
pub type Satd4x4Fn = fn(&[u8; 16], &[u8; 16]) -> u32;
/// `(s, v, taps)`: for each of the nine Intra_4x4 modes, the 4x4 SATD of `s` against the
/// prediction whose sample n is `v[taps[mode][n]]` (every index below 48).
pub type Intra4x4SatdFn = fn(&[u8; 16], &[u8; 48], &[[u8; 16]; 9]) -> [u32; 9];

/// The least SATD of an 8x8 block against its DC, vertical and horizontal predictions:
/// `(block, DC value, the row above, the column to the left)`, a prediction whose edge is
/// missing left out.
pub type LowresIntraFn = fn(&[u8; 64], u8, Option<&[u8; 8]>, Option<&[u8; 8]>) -> u32;

/// Sum and sum of squares of a 16x16 block: `(block, stride)`.
pub type MbSumsFn = fn(&[u8], usize) -> [u32; 2];

/// The quantiser of a 4x4 block: MF per raster position (at most 0xFFFF), the rounding
/// offset `f` (below 2^31), the shift and the largest magnitude. A level is
/// `min((|W| x MF + f) >> qbits, cap)` with W's sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quant4 {
    pub mf: [u32; 16],
    pub f: u32,
    pub qbits: u32,
    pub cap: u32,
}

/// The four 4x4 blocks of an 8x8 region in raster block order: each block's levels in
/// raster order, and its unquantised DC coefficient W00.
pub type Quant8x8Out = ([[i32; 16]; 4], [i32; 4]);
/// Residual (`src - pred`), forward 4x4 core transform and quantisation of the four 4x4
/// blocks of an 8x8 region: `(src, stride_src, pred, stride_pred, quantiser)`.
pub type SubQuant8x8Fn = fn(&[u8], usize, &[u8], usize, &Quant4) -> Quant8x8Out;

/// The 16-bit quantiser of a macroblock's 4x4 blocks: a level is `((|W| x MF + f) >> 16) >>
/// shift` with W's sign. `mf` holds the multipliers of rows 0 and 1 of a raster block, which
/// rows 2 and 3 repeat. |W| x MF + f stays below 2^32 for every |W| of an 8-bit residual
/// (at most 9180), the low 16 bits of `f` are not zero, and `shift` is below 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quant16 {
    pub mf: [u16; 8],
    pub f: u32,
    pub shift: u32,
}

/// What the levels of a macroblock's 4x4 blocks are, one bit per block: which blocks have a
/// level, and which have one of magnitude 2 or more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockMask {
    pub nonzero: u16,
    pub beyond_one: u16,
}

/// Residual (`src - pred`), forward 4x4 core transform and quantisation of a macroblock's
/// luma, in 16 bits: `(coef, src, pred, quantiser, keep_dc)`. `coef` is by luma4x4BlkIdx,
/// each block in raster order. With `keep_dc` entry 0 of every block is left the unquantised
/// W00 and does not count in the mask.
pub type QuantLumaFn = fn(&mut [[i16; 16]; 16], &[u8; 256], &[u8; 256], &Quant16, bool) -> BlockMask;
/// The same of both chroma components, always keeping W00: `(coef, [cb, cr], [cb, cr],
/// quantiser)`, `coef` and the mask Cb's four blocks (chroma4x4BlkIdx) and then Cr's.
pub type QuantChromaFn = fn(&mut [[i16; 16]; 8], [&[u8; 64]; 2], [&[u8; 64]; 2], &Quant16) -> BlockMask;

/// The rounded-up average `(a + b + 1) >> 1` of two blocks into a third:
/// `(dst, stride_dst, a, stride_a, b, stride_b, w, h)`, `w` 16, 8 or 4.
pub type Avg2Fn = fn(&mut [u8], usize, &[u8], usize, &[u8], usize, usize, usize);
/// Chroma interpolation (8-270): each output sample the weighting of its four integer
/// neighbours by the eighth-sample fraction, `((8-x)(8-y) A + x(8-y) B + (8-x)y C + xy D
/// + 32) >> 6`: `(dst, stride_dst, src, stride_src, w, h, x_frac, y_frac)`, `src` at the
/// top-left integer sample, `w` 8 or 4, fractions 0..8. Reads (w + 1) x (h + 1) samples.
pub type ChromaMcFn = fn(&mut [u8], usize, &[u8], usize, usize, usize, u8, u8);
/// One row of the three half-sample planes (8.4.2.2.1), from rows -2..=3 of the full samples
/// around it: `(h, v, c, mid, rows)`, every slice `n >= 37` long. `mid` receives the row's
/// vertical 6-tap sums (h1, 8-242) and `v` those rounded and clipped; `h` (b) and `c` (j, the
/// horizontal 6 taps over `mid`, 8-247) are written for the columns whose six taps lie inside
/// the row, 2..n - 3; the caller writes the other five.
pub type HalfRowFn = fn(&mut [u8], &mut [u8], &mut [u8], &mut [i16], [&[u8]; 6]);
/// The 2x2 box average `(a + b + c + d + 2) >> 2`, a picture at half the resolution:
/// `(dst, stride_dst, src, stride_src, w, h)`. Output (x, y) averages the samples at columns
/// 2x and 2x + 1 of rows 2y and 2y + 1 of `src`; `w` at least `HALVE_MIN_WIDTH`, any `h`, and
/// a call of one row (`h` 1) gives what a call of many gives. Reads 2h rows of 2w samples.
pub type HalveFn = fn(&mut [u8], usize, &[u8], usize, usize, usize);
/// The narrowest row a native `HalveFn` takes: one 16-wide vector step.
pub const HALVE_MIN_WIDTH: usize = 16;

/// Decoder-side reconstruction of a 4x4 block (8.5.12.2, 8-354, 8-299): the inverse core
/// transform of the scaled coefficients `d` (raster), `(r + 32) >> 6`, plus the prediction,
/// clipped to 0..=255: `(dst, stride_dst, pred, stride_pred, d)`. `d` is any i32 a
/// conforming stream can scale to (|d| < 2^25, so that no stage overflows).
pub type IdctAddFn = fn(&mut [u8], usize, &[u8], usize, &[i32; 16]);

/// The quantiser of an 8x8 block, as `Quant4` in 64-bit products: MF per raster position, the
/// rounding offset, the shift and the largest magnitude.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quant8 {
    pub mf: &'static [u32; 64],
    pub f: u64,
    pub qbits: u32,
    pub cap: i32,
}

/// The scaling of an 8x8 block (8.5.13.1): LevelScale8x8 per raster position for qP % 6, and
/// qP / 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale8 {
    pub ls: &'static [i32; 64],
    pub e: i32,
}

/// Residual, forward 8x8 transform and quantisation: `(src, pred, quantiser)` to levels.
pub type Dct8QuantFn = fn(&[u8; 64], &[u8; 64], &Quant8) -> [i32; 64];
/// Scaling, inverse 8x8 transform and construction: `(pred, levels, scaling)` to samples.
/// The levels are ones a conforming stream can hold, so that no stage overflows.
pub type Dct8ReconFn = fn(&[u8; 64], &[i32; 64], &Scale8) -> [u8; 64];
/// The sum of absolute 8x8 Hadamard coefficients of a macroblock's residual, over its four 8x8
/// blocks: `(src, pred)`, both 16x16.
pub type Hadamard8SumFn = fn(&[u8; 256], &[u8; 256]) -> u32;

/// One edge's filter (8.7.2.3, 8.7.2.4, bit depth 8): alpha and beta (8-456..8-459), and per
/// segment of the edge (4 luma sample sets, or 2 of each chroma plane) its bS (0..=4) and
/// tC0 (Table 8-17 at indexA for that bS; read only where bS is 1..=3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeFilter {
    pub alpha: u8,
    pub beta: u8,
    pub bs: [u8; 4],
    pub tc0: [u8; 4],
}

/// Filters one luma edge of 16 sample sets in place: `(pix, stride, filter)`. Horizontal
/// edge: `pix` starts at p3 of set 0, 8 rows (p3..q3) of 16 samples. Vertical edge: `pix`
/// starts at p3 of set 0 (four samples left of the edge), 16 rows of 8 samples.
pub type DeblockLumaFn = fn(&mut [u8], usize, &EdgeFilter);
/// Filters the same edge of both chroma planes, 8 sample sets each, in place: `(cb, cr,
/// stride, filter)`, set k of either plane in segment k / 2. Horizontal edge: each plane
/// starts at p1 of set 0, 4 rows (p1..q1) of 8 samples. Vertical edge: each starts at p1 of
/// set 0 (two samples left of the edge), 8 rows of 4 samples.
pub type DeblockChromaFn = fn(&mut [u8], &mut [u8], usize, &EdgeFilter);

/// Every kernel slot; see the type aliases for their contracts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Table {
    pub sad16: Option<SadFn>,
    pub sad8: Option<SadFn>,
    pub sad16_x4: Option<Sad4Fn>,
    pub sad8_x4: Option<Sad4Fn>,
    pub sad_avg16_x4: Option<SadAvg4Fn>,
    pub sad_avg8_x4: Option<SadAvg4Fn>,
    pub satd: Option<SatdFn>,
    pub satd4x4: Option<Satd4x4Fn>,
    pub lowres_intra: Option<LowresIntraFn>,
    pub mb_sums: Option<MbSumsFn>,
    pub intra4x4_satd: Option<Intra4x4SatdFn>,
    pub sub_quant8x8: Option<SubQuant8x8Fn>,
    pub quant_luma: Option<QuantLumaFn>,
    pub quant_chroma: Option<QuantChromaFn>,
    pub avg2: Option<Avg2Fn>,
    pub chroma_mc: Option<ChromaMcFn>,
    pub half_row: Option<HalfRowFn>,
    pub halve: Option<HalveFn>,
    pub idct4x4_add: Option<IdctAddFn>,
    pub dct8_quant: Option<Dct8QuantFn>,
    pub dct8_recon: Option<Dct8ReconFn>,
    pub hadamard8_sum: Option<Hadamard8SumFn>,
    pub deblock_luma_h: Option<DeblockLumaFn>,
    pub deblock_luma_v: Option<DeblockLumaFn>,
    pub deblock_chroma_h: Option<DeblockChromaFn>,
    pub deblock_chroma_v: Option<DeblockChromaFn>,
}

impl Isa {
    /// The kernels of this ISA.
    pub fn table(self) -> Table {
        match self.kind() {
            IsaKind::Portable => Table::default(),
            #[cfg(target_arch = "aarch64")]
            IsaKind::Neon => crate::neon::table(),
            #[cfg(target_arch = "aarch64")]
            IsaKind::NeonDot => crate::neon::dot_table(),
            #[cfg(target_arch = "x86_64")]
            IsaKind::Sse41 => crate::x86::sse41_table(),
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx2 => crate::x86::avx2_table(),
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx512 => crate::x86::avx512_table(),
        }
    }
}
