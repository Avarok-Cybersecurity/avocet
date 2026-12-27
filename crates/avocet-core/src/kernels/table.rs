//! `Kernels`: the block kernels the encoder calls, chosen once from an `avocet_simd::Isa`
//! and passed down by value (read only; one table serves every thread). Each slot is the
//! ISA's kernel where it has one, else the portable code of this module, which is also the
//! reference every SIMD kernel is tested against.

use super::{halve, mc, sad, satd};
use crate::deblock::edge;
use crate::params::Metric;
use avocet_simd::{
    Avg2Fn, BlockMask, ChromaMcFn, Dct8QuantFn, Dct8ReconFn, DeblockChromaFn, DeblockLumaFn, EdgeFilter,
    Hadamard8SumFn, HalfRowFn, HalveFn, IdctAddFn, Intra4x4SatdFn, Isa, LowresIntraFn, MbSumsFn, Quant4, Quant8,
    Quant8x8Out, Quant16, QuantChromaFn, QuantLumaFn, Sad4Fn, SadAvg4Fn, SadFn, Satd4x4Fn, SatdFn, Scale8,
    SubQuant8x8Fn,
};

/// Whether this target can have native kernels. Where it cannot (wasm32), every call goes
/// straight to the portable kernel, which the compiler then inlines (and the wasm32 simd128
/// paths inside it stay reachable); an indirect call there cost the wasm build 8-11 %.
const NATIVE: bool = cfg!(any(target_arch = "aarch64", target_arch = "x86_64"));

/// The slots: each a field (the ISA's kernel or the portable one) and a method that calls
/// it, with the portable kernel named once.
macro_rules! slots {
    ($($(#[$doc:meta])* $name:ident: $ty:ident = $portable:expr, fn($($arg:ident: $at:ty),*) $(-> $ret:ty)?;)*) => {
        /// Equal when built for the same ISA (the slots are a function of it).
        #[derive(Clone, Copy, Debug)]
        pub struct Kernels {
            isa: Isa,
            $($(#[$doc])* pub $name: $ty,)*
        }

        impl Kernels {
            /// The kernels of `isa`, the portable ones where it has none.
            pub fn new(isa: Isa) -> Kernels {
                let t = isa.table();
                Kernels { isa, $($name: t.$name.unwrap_or($portable),)* }
            }

            $(
                #[inline(always)]
                #[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
                pub fn $name(&self, $($arg: $at),*) $(-> $ret)? {
                    if NATIVE { (self.$name)($($arg),*) } else { ($portable)($($arg),*) }
                }
            )*
        }
    };
}

slots! {
    sad16: SadFn = sad::sad::<16>, fn(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32;
    sad8: SadFn = sad::sad::<8>, fn(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32;
    sad16_x4: Sad4Fn = sad::sad_x4::<16>, fn(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4];
    sad8_x4: Sad4Fn = sad::sad_x4::<8>, fn(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4];
    /// The refinement's quarter-sample candidates: one block against four averages of two.
    sad_avg16_x4: SadAvg4Fn = sad::sad_avg_x4::<16>,
        fn(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4];
    sad_avg8_x4: SadAvg4Fn = sad::sad_avg_x4::<8>,
        fn(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4];
    satd: SatdFn = satd::satd, fn(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32;
    satd4x4: Satd4x4Fn = crate::analysis::cost::satd4x4_of, fn(s: &[u8; 16], p: &[u8; 16]) -> u32;
    /// The lookahead's intra cost of a block: the least SATD of DC, vertical and horizontal.
    lowres_intra: LowresIntraFn = crate::ratecontrol::lowres::least_satd,
        fn(src: &[u8; 64], dc: u8, top: Option<&[u8; 8]>, left: Option<&[u8; 8]>) -> u32;
    /// Sum and sum of squares of a macroblock's samples.
    mb_sums: MbSumsFn = crate::input::summary::mb_sums, fn(p: &[u8], stride: usize) -> [u32; 2];
    intra4x4_satd: Intra4x4SatdFn = crate::intra::pred4x4::satd_all,
        fn(s: &[u8; 16], v: &[u8; 48], taps: &[[u8; 16]; 9]) -> [u32; 9];
    sub_quant8x8: SubQuant8x8Fn = crate::transform::quant::sub_quant8x8_portable,
        fn(src: &[u8], ss: usize, pred: &[u8], ps: usize, q: &Quant4) -> Quant8x8Out;
    quant_luma: QuantLumaFn = crate::transform::quant16::quant_luma,
        fn(coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16, keep_dc: bool) -> BlockMask;
    quant_chroma: QuantChromaFn = crate::transform::quant16::quant_chroma,
        fn(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask;
    avg2: Avg2Fn = mc::avg2,
        fn(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize);
    /// Widths 8 and 4 (`mc::chroma_mc` takes 2 as well, and is called for it directly).
    chroma_mc: ChromaMcFn = mc::chroma_mc,
        fn(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize, xf: u8, yf: u8);
    half_row: HalfRowFn = mc::half_row,
        fn(h: &mut [u8], v: &mut [u8], c: &mut [u8], mid: &mut [i16], rows: [&[u8]; 6]);
    /// Widths of `HALVE_MIN_WIDTH` and up (`halve::halve` takes any, and is called for
    /// narrower directly).
    halve: HalveFn = halve::halve, fn(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize);
    idct4x4_add: IdctAddFn = crate::analysis::block::idct4x4_add,
        fn(dst: &mut [u8], ds: usize, pred: &[u8], ps: usize, d: &[i32; 16]);
    dct8_quant: Dct8QuantFn = avocet_simd::dct8::quant, fn(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64];
    dct8_recon: Dct8ReconFn = avocet_simd::dct8::recon, fn(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64];
    hadamard8_sum: Hadamard8SumFn = crate::analysis::hadamard8_sum, fn(src: &[u8; 256], pred: &[u8; 256]) -> u32;
    deblock_luma_h: DeblockLumaFn = edge::luma_h, fn(pix: &mut [u8], stride: usize, f: &EdgeFilter);
    deblock_luma_v: DeblockLumaFn = edge::luma_v, fn(pix: &mut [u8], stride: usize, f: &EdgeFilter);
    deblock_chroma_h: DeblockChromaFn = edge::chroma_h,
        fn(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter);
    deblock_chroma_v: DeblockChromaFn = edge::chroma_v,
        fn(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter);
}

impl PartialEq for Kernels {
    fn eq(&self, other: &Kernels) -> bool {
        self.isa == other.isa
    }
}

impl Eq for Kernels {}

impl Kernels {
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
            16 => self.sad16(a, sa, b, sb, h),
            8 => self.sad8(a, sa, b, sb, h),
            _ => panic!("SAD block width {w}"),
        }
    }

    /// SADs of a block of width 16 or 8 against four reference blocks.
    #[inline]
    pub fn sad_wh_x4(&self, w: usize, a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
        match w {
            16 => self.sad16_x4(a, sa, b, sb, h),
            8 => self.sad8_x4(a, sa, b, sb, h),
            _ => panic!("SAD block width {w}"),
        }
    }

    /// SADs of a block of width 16 or 8 against four averages of two reference blocks.
    #[inline]
    pub fn sad_avg_wh_x4(&self, w: usize, a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4] {
        match w {
            16 => self.sad_avg16_x4(a, sa, b, sb, h),
            8 => self.sad_avg8_x4(a, sa, b, sb, h),
            _ => panic!("SAD block width {w}"),
        }
    }

    /// SATD of an n x n region given row-major source and prediction.
    #[inline]
    pub fn satd_n(&self, src: &[u8], pred: &[u8], n: usize) -> u32 {
        self.satd(src, n, pred, n, n, n)
    }

    /// The distortion of a `w` x `h` block (width 16, 8 or 4) by `m`.
    #[inline]
    #[allow(clippy::too_many_arguments, reason = "a block kernel's operands and the metric")]
    pub fn distortion(&self, m: Metric, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
        match (m, w) {
            (Metric::Satd, _) => self.satd(a, sa, b, sb, w, h),
            (Metric::Sad, 4) => sad::sad::<4>(a, sa, b, sb, h),
            (Metric::Sad, _) => self.sad_wh(w, a, sa, b, sb, h),
        }
    }

    /// The distortion of an n x n region given row-major source and prediction.
    #[inline]
    pub fn distortion_n(&self, m: Metric, src: &[u8], pred: &[u8], n: usize) -> u32 {
        self.distortion(m, src, n, pred, n, n, n)
    }

    /// The distortion of a 4x4 block.
    #[inline]
    pub fn distortion4x4(&self, m: Metric, s: &[u8; 16], p: &[u8; 16]) -> u32 {
        match m {
            Metric::Satd => self.satd4x4(s, p),
            Metric::Sad => sad::sad::<4>(s, 4, p, 4, 4),
        }
    }
}
