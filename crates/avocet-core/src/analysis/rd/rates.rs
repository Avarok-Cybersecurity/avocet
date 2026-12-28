//! What the syntax of a residual block costs on contexts that stand still, by position and by
//! state of `trellis`: read off the contexts once, for all the blocks of a macroblock.

use core::cell::OnceCell;

use crate::entropy::BlockCat;
use crate::entropy::cabac::Meter;
use crate::entropy::cabac::ctxinc::{LEVEL_CTX, LevelCtx};
use crate::entropy::cabac::meter::BIT;
use crate::entropy::cabac::residual::{BlockCtxs, COEFF_ABS_LEVEL_MINUS1_8X8, flags8};

/// The UEG0 prefix's length (9.3.2.3).
const U_COFF: u32 = 14;

/// The bits of the levels of a block of `N`, and of the flags that place them.
#[derive(Clone, Debug)]
pub struct Rates<const N: usize> {
    /// Of the block's last level at a position, with the zeros before it.
    pub stops: [u32; N],
    /// Of another level at a position, less those of a zero there.
    pub goes_on: [i32; N],
    /// Of a level after each entry of `LEVEL_CTX`.
    pub levels: [LevelBits; LEVEL_CTX.len()],
}

impl<const N: usize> Rates<N> {
    /// `flags` gives the contexts of significant_coeff_flag and last_significant_coeff_flag by
    /// position; coeff_abs_level_minus1's start at `abs`.
    pub fn of(m: &Meter, flags: impl Fn(usize) -> (u16, u16), abs: u16) -> Rates<N> {
        let (mut stops, mut goes_on, mut zeros) = ([0; N], [0; N], 0);
        for i in 0..N - 1 {
            let (sig, last) = flags(i);
            let (zero, some) = (m.cost(sig, false), m.cost(sig, true));
            stops[i] = zeros + some + m.cost(last, true);
            goes_on[i] = (some + m.cost(last, false)) as i32 - zero as i32;
            zeros += zero;
        }
        // The block's last position has neither flag: a level there is inferred.
        stops[N - 1] = zeros;
        Rates {
            stops,
            goes_on,
            levels: LEVEL_CTX.map(|at| LevelBits::at(m, abs, at)),
        }
    }
}

/// The bits of coeff_abs_level_minus1 and coeff_sign_flag after one history.
#[derive(Clone, Copy, Debug)]
pub struct LevelBits {
    one: u32,
    /// Of magnitude 2, each one more up to `U_COFF`, and the prefix's end.
    more: u32,
    step: u32,
    end: u32,
}

impl LevelBits {
    fn at(m: &Meter, abs: u16, at: LevelCtx) -> LevelBits {
        let (first, rest) = (abs + u16::from(at.first), abs + u16::from(at.rest));
        LevelBits {
            one: m.cost(first, false) + BIT,
            more: m.cost(first, true) + BIT,
            step: m.cost(rest, true),
            end: m.cost(rest, false),
        }
    }

    #[inline(always)]
    pub fn of(&self, level: u32) -> u32 {
        let minus1 = level - 1;
        if minus1 == 0 {
            return self.one;
        }
        let tail = if minus1 < U_COFF {
            self.end
        } else {
            // Exp-Golomb of order 0 (Equation 9-6).
            BIT * (2 * (minus1 - U_COFF + 1).ilog2() + 1)
        };
        self.more + (minus1.min(U_COFF) - 1) * self.step + tail
    }
}

/// The rates of every kind of block, each read off the contexts when it is first asked for.
#[derive(Clone, Debug, Default)]
pub struct BlockRates {
    luma8: OnceCell<Rates<64>>,
    luma4: OnceCell<Rates<16>>,
    luma_dc: OnceCell<Rates<16>>,
    luma_ac: OnceCell<Rates<15>>,
    chroma_dc: OnceCell<Rates<4>>,
    chroma_ac: OnceCell<Rates<15>>,
}

fn rates<'a, const N: usize>(cell: &'a OnceCell<Rates<N>>, m: &Meter, cat: BlockCat) -> &'a Rates<N> {
    cell.get_or_init(|| {
        let ctxs = BlockCtxs::of(cat);
        Rates::of(m, |i| ctxs.flags(i), ctxs.abs)
    })
}

impl BlockRates {
    pub fn luma8(&self, m: &Meter) -> &Rates<64> {
        self.luma8
            .get_or_init(|| Rates::of(m, flags8, COEFF_ABS_LEVEL_MINUS1_8X8))
    }

    pub fn luma4(&self, m: &Meter) -> &Rates<16> {
        rates(&self.luma4, m, BlockCat::Luma4x4)
    }

    pub fn luma_dc(&self, m: &Meter) -> &Rates<16> {
        rates(&self.luma_dc, m, BlockCat::LumaDc)
    }

    pub fn luma_ac(&self, m: &Meter) -> &Rates<15> {
        rates(&self.luma_ac, m, BlockCat::LumaAc)
    }

    pub fn chroma_dc(&self, m: &Meter) -> &Rates<4> {
        rates(&self.chroma_dc, m, BlockCat::ChromaDc { comp: 0 })
    }

    pub fn chroma_ac(&self, m: &Meter) -> &Rates<15> {
        rates(&self.chroma_ac, m, BlockCat::ChromaAc { comp: 0 })
    }
}
