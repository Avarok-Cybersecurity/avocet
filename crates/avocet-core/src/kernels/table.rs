//! `Kernels`: the block kernels the encoder calls, chosen once from an `avocet_simd::Isa`
//! and passed down by value (read only; one table serves every thread). Each slot is the
//! ISA's kernel where it has one, else the portable code of this module, which is also the
//! reference every SIMD kernel is tested against.

use super::{mc, sad, satd};
use avocet_simd::{Avg2Fn, ChromaMcFn, IdctAddFn, Isa, Sad4Fn, SadFn, Satd4x4Fn, SatdFn, SubQuant8x8Fn};

/// Equal when built for the same ISA (the slots are a function of it).
#[derive(Clone, Copy, Debug)]
pub struct Kernels {
    isa: Isa,
    pub sad16: SadFn,
    pub sad8: SadFn,
    pub sad16_x4: Sad4Fn,
    pub sad8_x4: Sad4Fn,
    pub satd: SatdFn,
    pub satd4x4: Satd4x4Fn,
    pub sub_quant8x8: SubQuant8x8Fn,
    pub avg2: Avg2Fn,
    /// Widths 8 and 4 (`chroma_mc` takes 2 as well, and is called for it directly).
    pub chroma_mc: ChromaMcFn,
    pub idct4x4_add: IdctAddFn,
}

impl PartialEq for Kernels {
    fn eq(&self, other: &Kernels) -> bool {
        self.isa == other.isa
    }
}

impl Eq for Kernels {}

impl Kernels {
    /// The kernels of `isa`, the portable ones where it has none.
    pub fn new(isa: Isa) -> Kernels {
        let t = isa.table();
        Kernels {
            isa,
            sad16: t.sad16.unwrap_or(sad::sad::<16>),
            sad8: t.sad8.unwrap_or(sad::sad::<8>),
            sad16_x4: t.sad16_x4.unwrap_or(sad::sad_x4::<16>),
            sad8_x4: t.sad8_x4.unwrap_or(sad::sad_x4::<8>),
            satd: t.satd.unwrap_or(satd::satd),
            satd4x4: t.satd4x4.unwrap_or(crate::analysis::cost::satd4x4_of),
            sub_quant8x8: t.sub_quant8x8.unwrap_or(crate::transform::quant::sub_quant8x8_portable),
            avg2: t.avg2.unwrap_or(mc::avg2),
            chroma_mc: t.chroma_mc.unwrap_or(mc::chroma_mc),
            idct4x4_add: t.idct4x4_add.unwrap_or(crate::analysis::block::idct4x4_add),
        }
    }

    /// The portable kernels (what `Kernels::new(Isa::portable())` gives).
    pub fn portable() -> Kernels {
        Kernels::new(Isa::portable())
    }

    pub fn isa(&self) -> Isa {
        self.isa
    }

    /// SAD of a block of width 16 or 8.
    #[inline]
    pub fn sad_wh(&self, w: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
        match w {
            16 => (self.sad16)(a, sa, b, sb, h),
            8 => (self.sad8)(a, sa, b, sb, h),
            _ => panic!("SAD block width {w}"),
        }
    }

    /// SADs of a block of width 16 or 8 against four reference blocks.
    #[inline]
    pub fn sad_wh_x4(&self, w: usize, a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
        match w {
            16 => (self.sad16_x4)(a, sa, b, sb, h),
            8 => (self.sad8_x4)(a, sa, b, sb, h),
            _ => panic!("SAD block width {w}"),
        }
    }

    /// SATD of an n x n region given row-major source and prediction.
    #[inline]
    pub fn satd_n(&self, src: &[u8], pred: &[u8], n: usize) -> u32 {
        (self.satd)(src, n, pred, n, n, n)
    }
}
