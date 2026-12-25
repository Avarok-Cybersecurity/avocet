//! The kernels an `Isa` provides, as plain function pointers. `None` means the portable
//! code (in `avocet-core`) serves that kernel on this ISA.

use crate::isa::{Isa, IsaKind};

/// SAD of a block `h` rows high: `(a, stride_a, b, stride_b, h)`; the width is the kernel's.
pub type SadFn = fn(&[u8], usize, &[u8], usize, usize) -> u32;
/// SADs of one block against four reference blocks with a common stride:
/// `(a, stride_a, [b0, b1, b2, b3], stride_b, h)`.
pub type Sad4Fn = fn(&[u8], usize, [&[u8]; 4], usize, usize) -> [u32; 4];
/// SATD (halved 4x4 Hadamard) of a `w` x `h` block: `(a, stride_a, b, stride_b, w, h)`, `w`
/// 4, 8 or 16 and `h` a multiple of 4 up to 16.
pub type SatdFn = fn(&[u8], usize, &[u8], usize, usize, usize) -> u32;
/// SATD of one 4x4 block given source and prediction in raster order.
pub type Satd4x4Fn = fn(&[u8; 16], &[u8; 16]) -> u32;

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

/// The rounded-up average `(a + b + 1) >> 1` of two blocks into a third:
/// `(dst, stride_dst, a, stride_a, b, stride_b, w, h)`, `w` 16, 8 or 4.
pub type Avg2Fn = fn(&mut [u8], usize, &[u8], usize, &[u8], usize, usize, usize);
/// Chroma interpolation (8-270): each output sample the weighting of its four integer
/// neighbours by the eighth-sample fraction, `((8-x)(8-y) A + x(8-y) B + (8-x)y C + xy D
/// + 32) >> 6`: `(dst, stride_dst, src, stride_src, w, h, x_frac, y_frac)`, `src` at the
/// top-left integer sample, `w` 8 or 4, fractions 0..8. Reads (w + 1) x (h + 1) samples.
pub type ChromaMcFn = fn(&mut [u8], usize, &[u8], usize, usize, usize, u8, u8);

/// Decoder-side reconstruction of a 4x4 block (8.5.12.2, 8-354, 8-299): the inverse core
/// transform of the scaled coefficients `d` (raster), `(r + 32) >> 6`, plus the prediction,
/// clipped to 0..=255: `(dst, stride_dst, pred, stride_pred, d)`. `d` is any i32 a
/// conforming stream can scale to (|d| < 2^25, so that no stage overflows).
pub type IdctAddFn = fn(&mut [u8], usize, &[u8], usize, &[i32; 16]);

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
    pub satd: Option<SatdFn>,
    pub satd4x4: Option<Satd4x4Fn>,
    pub sub_quant8x8: Option<SubQuant8x8Fn>,
    pub avg2: Option<Avg2Fn>,
    pub chroma_mc: Option<ChromaMcFn>,
    pub idct4x4_add: Option<IdctAddFn>,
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
            #[cfg(target_arch = "x86_64")]
            IsaKind::Sse41 => crate::x86::sse41_table(),
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx2 => crate::x86::avx2_table(),
        }
    }
}
