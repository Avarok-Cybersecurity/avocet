//! Binarisations (9.3.2.1 to 9.3.2.4): U, TU, UEGk and FL, plus bin strings taken from a
//! table. Each bin goes to a `BinSink` with the context the caller assigns to its binIdx,
//! so binarisation and context selection stay separate from the arithmetic coder.

use crate::bitstream::Code;

/// How a bin is coded: with context variable ctxIdx (DecodeDecision), in bypass mode, or
/// with DecodeTerminate (ctxIdx 276).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinCtx {
    Ctx(u16),
    Bypass,
    Terminate,
}

/// Where bins go: the arithmetic coder in the slice writer.
pub trait BinSink {
    fn bin(&mut self, ctx: BinCtx, val: bool);

    /// The low `n` <= 32 bits of `bins` in bypass mode, most significant first.
    fn bypass(&mut self, bins: u32, n: u32) {
        for k in (0..n).rev() {
            self.bin(BinCtx::Bypass, bins >> k & 1 == 1);
        }
    }
}

/// U (9.3.2.1): `value` ones, then a zero.
#[inline(always)]
pub fn unary(out: &mut impl BinSink, value: u32, ctx: impl Fn(usize) -> BinCtx) {
    truncated_unary(out, value, u32::MAX, ctx);
}

/// TU (9.3.2.2): as U, without the zero when `value` equals `c_max`.
#[inline(always)]
pub fn truncated_unary(out: &mut impl BinSink, value: u32, c_max: u32, ctx: impl Fn(usize) -> BinCtx) {
    assert!(value <= c_max, "TU value {value} above cMax {c_max}");
    for i in 0..value as usize {
        out.bin(ctx(i), true);
    }
    if value < c_max {
        out.bin(ctx(value as usize), false);
    }
}

/// UEGk (9.3.2.3) of a value with magnitude `abs`: a TU prefix of Min(uCoff, abs) with
/// contexts from `prefix_ctx`, then, when abs >= uCoff, the k-th order Exp-Golomb suffix
/// (Equation 9-6), then `sign` (true for negative) where one is coded, both in bypass mode.
///
/// Equation 9-6 takes 2^k, 2^(k+1), ... off the suffix while it can, one 1 each: with
/// x = suffix + 2^k it ends at order m = Floor(Log2(x)), after m - k ones, with x - 2^m left
/// for the m bits that follow the 0.
#[inline(always)]
pub fn ueg_k(
    out: &mut impl BinSink,
    abs: u32,
    k: u32,
    sign: Option<bool>,
    u_coff: u32,
    prefix_ctx: impl Fn(usize) -> BinCtx,
) {
    truncated_unary(out, abs.min(u_coff), u_coff, prefix_ctx);
    let (mut bins, mut n) = (0, 0);
    if abs >= u_coff {
        let x = abs - u_coff + (1 << k);
        let m = x.ilog2();
        out.bypass(((1 << (m - k)) - 1) << 1, m - k + 1);
        (bins, n) = (x - (1 << m), m);
    }
    if let Some(negative) = sign {
        (bins, n) = (bins << 1 | u32::from(negative), n + 1);
    }
    out.bypass(bins, n);
}

/// FL (9.3.2.4): Ceil(Log2(cMax + 1)) bins, binIdx 0 the least significant bit.
#[inline(always)]
pub fn fixed_length(out: &mut impl BinSink, value: u32, c_max: u32, ctx: impl Fn(usize) -> BinCtx) {
    assert!(value <= c_max, "FL value {value} above cMax {c_max}");
    let len = (u32::BITS - c_max.leading_zeros()) as usize;
    for i in 0..len {
        out.bin(ctx(i), (value >> i) & 1 == 1);
    }
}

/// A bin string from Tables 9-36 to 9-38, binIdx 0 first. `ctx` sees binIdx and the bins
/// before it (b0 is bit 0 of the second argument), as 9.3.3.1.2 needs.
#[inline(always)]
pub fn table_bins(out: &mut impl BinSink, code: Code, ctx: impl Fn(usize, u32) -> BinCtx) {
    let mut prior = 0u32;
    for i in 0..usize::from(code.len) {
        let bit = (code.bits >> (usize::from(code.len) - 1 - i)) & 1 == 1;
        out.bin(ctx(i, prior), bit);
        prior |= u32::from(bit) << i;
    }
}
