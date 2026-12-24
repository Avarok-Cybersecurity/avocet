//! The arithmetic encoding engine of 9.3.4: InitEncoder (9.3.4.1), EncodeDecision (9.3.4.2),
//! RenormE and PutBit (9.3.4.3), EncodeBypass (9.3.4.4), EncodeTerminate and EncodeFlush
//! (9.3.4.5). It writes the slice data that follows the byte-aligned slice header.
//!
//! The bits are those of 9.3.4's bit-serial procedure, produced a byte at a time: instead of
//! deciding each bit as it leaves the 10-bit window (bitsOutstanding when it cannot yet be
//! decided), `low` keeps the bits that have left it until a whole byte has, and a carry that
//! 9.3.4 would have resolved through outstanding bits is added to the bytes already written.
//! The first bit PutBit drops is always 0 (the code value stays below the initial range of
//! 510 out of 1024), so it is a carry position that nothing reaches.

use super::contexts::CtxState;
use super::tables::{RANGE_LPS, TRANSITIONS};
use crate::bitstream::BitWriter;
use alloc::vec::Vec;

#[derive(Debug)]
pub struct Engine {
    bytes: Vec<u8>,
    /// The first slice-data byte: carries stop before it.
    start: usize,
    /// codILow (its 10 bits at the bottom) with the bits that left it above.
    low: u32,
    range: u32,
    /// How many bits above the window `low` holds; -1 until the dropped first bit leaves it.
    queue: i32,
    bins: u64,
    flushed: bool,
}

impl Engine {
    /// InitEncoder. `bits` holds the slice header and cabac_alignment_one_bits.
    pub fn new(bits: BitWriter) -> Engine {
        assert!(bits.is_byte_aligned(), "CABAC slice data starts byte aligned");
        let bytes = bits.into_bytes();
        Engine {
            start: bytes.len(),
            bytes,
            low: 0,
            range: 510,
            queue: -1,
            bins: 0,
            flushed: false,
        }
    }

    /// Bins encoded so far (the slice's share of BinCountsInNALunits).
    pub fn bins(&self) -> u64 {
        self.bins
    }

    /// EncodeDecision without a branch on the bin: both outcomes are computed and one is
    /// selected (the bin is the least predictable value the encoder has).
    #[inline]
    pub fn decision(&mut self, ctx: &mut CtxState, bin: bool) {
        assert!(!self.flushed, "bin after the end of the slice");
        self.bins += 1;
        let state = usize::from(ctx.p_state_idx);
        let lps = u32::from(RANGE_LPS[state][((self.range >> 6) & 3) as usize]);
        let (to_lps, to_mps) = TRANSITIONS[state];
        let mps_range = self.range - lps;
        let is_lps = bin != ctx.val_mps;
        self.low += if is_lps { mps_range } else { 0 };
        self.range = if is_lps { lps } else { mps_range };
        ctx.val_mps ^= is_lps & (state == 0);
        ctx.p_state_idx = if is_lps { to_lps } else { to_mps };
        self.renorm();
    }

    #[inline]
    pub fn bypass(&mut self, bin: bool) {
        assert!(!self.flushed, "bin after the end of the slice");
        self.bins += 1;
        self.low = (self.low << 1) + if bin { self.range } else { 0 };
        self.queue += 1;
        if self.queue >= 8 {
            self.emit();
        }
    }

    /// EncodeTerminate; a 1 ends the slice data with EncodeFlush, whose last bit is the
    /// rbsp_stop_one_bit.
    pub fn terminate(&mut self, bin: bool) {
        assert!(!self.flushed, "bin after the end of the slice");
        self.bins += 1;
        self.range -= 2;
        if bin {
            self.low += self.range;
            self.range = 2;
            self.renorm();
            // PutBit(bit 9), then bits 8 and 7 with bit 7 set: every bit down to bit 7.
            let n = (self.queue + 3) as u32;
            let pad = (8 - n % 8) % 8;
            let v = u64::from((self.low >> 7) | 1) << pad;
            let total = n + pad;
            if v >> total != 0 {
                self.carry();
            }
            for k in (0..total / 8).rev() {
                self.bytes.push((v >> (8 * k)) as u8);
            }
            self.flushed = true;
        } else {
            self.renorm();
        }
    }

    /// The slice RBSP: the flushed data, then rbsp_alignment_zero_bits (already in the last
    /// byte).
    pub fn finish(self) -> Vec<u8> {
        assert!(self.flushed, "slice data must end with end_of_slice_flag = 1");
        self.bytes
    }

    /// RenormE: the shifts that bring codIRange back to 256 or more, all at once.
    #[inline(always)]
    fn renorm(&mut self) {
        // codIRange is below 512, so 23 leading zeros is no shift.
        let shift = self.range.leading_zeros() - 23;
        self.range <<= shift;
        self.low <<= shift;
        self.queue += shift as i32;
        if self.queue >= 8 {
            self.emit();
        }
    }

    /// Writes the oldest eight bits above the window (with any carry into the bytes before).
    #[inline(never)]
    fn emit(&mut self) {
        let at = (self.queue + 2) as u32;
        let byte = self.low >> at;
        self.low &= (1 << at) - 1;
        self.queue -= 8;
        if byte > 0xff {
            self.carry();
        }
        self.bytes.push(byte as u8);
    }

    /// Adds one to the slice data written so far.
    fn carry(&mut self) {
        for b in self.bytes[self.start..].iter_mut().rev() {
            *b = b.wrapping_add(1);
            if *b != 0 {
                return;
            }
        }
        panic!("CABAC carry past the first slice-data bit, which 9.3.4 keeps 0");
    }
}
