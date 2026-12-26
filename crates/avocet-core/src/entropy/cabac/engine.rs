//! The arithmetic encoding engine of 9.3.4: InitEncoder (9.3.4.1), EncodeDecision (9.3.4.2),
//! RenormE and PutBit (9.3.4.3), EncodeBypass (9.3.4.4), EncodeTerminate and EncodeFlush
//! (9.3.4.5). It writes the slice data that follows the byte-aligned slice header.
//!
//! The bits are those of 9.3.4's bit-serial procedure, produced 32 at a time: instead of
//! deciding each bit as it leaves the 10-bit window (bitsOutstanding when it cannot yet be
//! decided), `Hot::low` keeps the bits that have left it until a word has, and a carry that
//! 9.3.4 would have resolved through outstanding bits is added to the bytes already written.
//! The first bit PutBit drops is always 0 (the code value stays below the initial range of
//! 510 out of 1024), so it is a carry position that nothing reaches.
//!
//! # Why `low` cannot overflow
//!
//! Let n be the bits above the window. A spill leaves n <= 31 and low < 2^(10 + n), so
//! low + codIRange < 2^(11 + n). Coding a bin only narrows [low, low + codIRange), and
//! shifting by s doubles both sides s times, so the bound holds with n + s in place of n
//! until the next spill. Every step shifts once and then spills if n >= 32: a decision by at
//! most 6 (the smallest rangeTabLPS entry of a coded state is 6), a terminate by at most 7
//! (codIRange 2), a group of bypass bins by at most `MAX_GROUP`, after which codIRange is
//! still 256 or more: no renormalisation is added to a group. The largest value is
//! therefore below 2^(11 + 31 + `MAX_GROUP`) = 2^58.

use super::contexts::CtxState;
use super::output::{Output, WORD};
use crate::bitstream::BitWriter;
use alloc::vec::Vec;

/// Bypass bins coded in one step; a longer group takes two.
const MAX_GROUP: u32 = 16;
const _: () = assert!(11 + 31 + MAX_GROUP <= u64::BITS);

/// One bin in `Hot::tally`. A multiple of 64, so that a shift by the tally's increment is a
/// shift by its bit count (shifts take their amount modulo the register's width).
const BIN: u32 = 256;

/// The coder's state between two bins, small enough for registers: a syntax element's bins
/// are coded on a copy of it held by value (`Bins`).
#[derive(Clone, Copy, Debug)]
pub struct Hot {
    /// codILow (its 10 bits at the bottom) with the bits that left it above.
    low: u64,
    /// codIRange; 0 once the slice data has ended.
    range: u32,
    /// `BIN` times the bins coded, plus n - 32 for the n bits above the window (-1 until the
    /// dropped first bit leaves it). n - 32 lies in -33..=15, so bit 7 is its sign.
    tally: i64,
}

#[derive(Debug)]
pub struct Engine {
    pub(super) out: Output,
    hot: Hot,
}

impl Engine {
    /// InitEncoder. `bits` holds the slice header and cabac_alignment_one_bits.
    pub fn new(bits: BitWriter) -> Engine {
        assert!(bits.is_byte_aligned(), "CABAC slice data starts byte aligned");
        Engine {
            out: Output::after(bits.into_bytes()),
            hot: Hot {
                low: 0,
                range: 510,
                tally: -1 - i64::from(WORD),
            },
        }
    }

    /// Bins encoded so far (the slice's share of BinCountsInNALunits).
    pub fn bins(&self) -> u64 {
        // The nearest multiple of `BIN`.
        ((self.hot.tally + i64::from(BIN / 2)) / i64::from(BIN)) as u64
    }

    /// The state to code the next bins on, which `resume` puts back.
    #[inline(always)]
    pub(super) fn hot(&self) -> Hot {
        assert!(self.hot.range != 0, "bin after the end of the slice");
        self.hot
    }

    #[inline(always)]
    pub(super) fn resume(&mut self, hot: Hot) {
        self.hot = hot;
    }

    pub fn decision(&mut self, ctx: &mut CtxState, bin: bool) {
        let mut hot = self.hot();
        hot.decision(&mut self.out, ctx, bin);
        self.resume(hot);
    }

    /// The low `n` bits of `bins` in bypass mode, most significant first.
    pub fn bypass(&mut self, bins: u32, n: u32) {
        let mut hot = self.hot();
        hot.bypass(&mut self.out, bins, n);
        self.resume(hot);
    }

    pub fn terminate(&mut self, bin: bool) {
        let mut hot = self.hot();
        hot.terminate(&mut self.out, bin);
        self.resume(hot);
    }

    /// The slice RBSP: the flushed data, then rbsp_alignment_zero_bits (already in the last
    /// byte).
    pub fn finish(self) -> Vec<u8> {
        assert!(self.hot.range == 0, "slice data must end with end_of_slice_flag = 1");
        self.out.into_bytes()
    }
}

impl Hot {
    /// EncodeDecision without a branch on the bin: both outcomes are computed and one is
    /// selected (the bin is the least predictable value the encoder has).
    #[inline(always)]
    pub fn decision(&mut self, out: &mut Output, ctx: &mut CtxState, bin: bool) {
        let row = ctx.row();
        let lps = row.range_lps(self.range);
        let mps_range = self.range - lps;
        let is_lps = bin != ctx.val_mps();
        *ctx = row.next(is_lps);
        self.low += u64::from(if is_lps { mps_range } else { 0 });
        self.range = if is_lps { lps } else { mps_range };
        self.renorm(out);
    }

    /// EncodeBypass for the low `n` <= 32 bits of `bins`, most significant first: n rounds of
    /// low = 2 * low + bin * codIRange are one of low = 2^n * low + bins * codIRange.
    #[inline(always)]
    pub fn bypass(&mut self, out: &mut Output, bins: u32, n: u32) {
        debug_assert!(
            n <= 32 && u64::from(bins) >> n == 0,
            "{bins} does not fit {n} bypass bins"
        );
        if n > MAX_GROUP {
            self.group(out, bins >> MAX_GROUP, n - MAX_GROUP);
            self.group(out, bins & ((1 << MAX_GROUP) - 1), MAX_GROUP);
        } else {
            self.group(out, bins, n);
        }
    }

    #[inline(always)]
    fn group(&mut self, out: &mut Output, bins: u32, n: u32) {
        self.low = (self.low << n) + u64::from(bins * self.range);
        self.tally += i64::from(n * (BIN + 1));
        self.spill(out);
    }

    /// EncodeTerminate; a 1 ends the slice data with EncodeFlush, whose last bit is the
    /// rbsp_stop_one_bit.
    #[inline(always)]
    pub fn terminate(&mut self, out: &mut Output, bin: bool) {
        self.range -= 2;
        if bin {
            self.low += u64::from(self.range);
            self.range = 2;
        }
        self.renorm(out);
        if bin {
            out.flush(self.low, self.above());
            self.range = 0;
        }
    }

    /// RenormE for the bin just coded: the shifts that bring codIRange back to 256 or more,
    /// all at once, and the bin's count.
    #[inline(always)]
    fn renorm(&mut self, out: &mut Output) {
        // codIRange is below 512, so 23 leading zeros is no shift.
        let step = self.range.leading_zeros() + (BIN - 23);
        self.range = self.range.wrapping_shl(step);
        self.low = self.low.wrapping_shl(step);
        self.tally += i64::from(step);
        self.spill(out);
    }

    /// The bits above the window.
    #[inline(always)]
    fn above(&self) -> u32 {
        (i32::from(self.tally as i8) + WORD as i32) as u32
    }

    /// Writes the oldest word above the window once there is one.
    #[inline(always)]
    fn spill(&mut self, out: &mut Output) {
        if self.tally & 0x80 == 0 {
            self.low = out.word(self.low, self.above());
            self.tally -= i64::from(WORD);
        }
    }
}
