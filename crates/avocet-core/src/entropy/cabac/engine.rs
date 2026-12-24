//! The arithmetic encoding engine of 9.3.4: InitEncoder (9.3.4.1), EncodeDecision (9.3.4.2),
//! RenormE and PutBit (9.3.4.3), EncodeBypass (9.3.4.4), EncodeTerminate and EncodeFlush
//! (9.3.4.5). It writes the slice data that follows the byte-aligned slice header.

use super::contexts::CtxState;
use super::tables::{RANGE_LPS, TRANSITIONS};
use crate::bitstream::BitWriter;
use alloc::vec::Vec;

#[derive(Debug)]
pub struct Engine {
    bits: BitWriter,
    low: u32,
    range: u32,
    first_bit: bool,
    outstanding: u32,
    bins: u64,
    flushed: bool,
}

impl Engine {
    /// InitEncoder. `bits` holds the slice header and cabac_alignment_one_bits.
    pub fn new(bits: BitWriter) -> Engine {
        assert!(bits.is_byte_aligned(), "CABAC slice data starts byte aligned");
        Engine {
            bits,
            low: 0,
            range: 510,
            first_bit: true,
            outstanding: 0,
            bins: 0,
            flushed: false,
        }
    }

    /// Bins encoded so far (the slice's share of BinCountsInNALunits).
    pub fn bins(&self) -> u64 {
        self.bins
    }

    pub fn decision(&mut self, ctx: &mut CtxState, bin: bool) {
        assert!(!self.flushed, "bin after the end of the slice");
        let lps = u32::from(RANGE_LPS[usize::from(ctx.p_state_idx)][((self.range >> 6) & 3) as usize]);
        self.range -= lps;
        let (to_lps, to_mps) = TRANSITIONS[usize::from(ctx.p_state_idx)];
        if bin != ctx.val_mps {
            self.low += self.range;
            self.range = lps;
            if ctx.p_state_idx == 0 {
                ctx.val_mps = !ctx.val_mps;
            }
            ctx.p_state_idx = to_lps;
        } else {
            ctx.p_state_idx = to_mps;
        }
        self.renorm();
        self.bins += 1;
    }

    pub fn bypass(&mut self, bin: bool) {
        assert!(!self.flushed, "bin after the end of the slice");
        self.low <<= 1;
        if bin {
            self.low += self.range;
        }
        if self.low >= 1024 {
            self.put_bit(true);
            self.low -= 1024;
        } else if self.low < 512 {
            self.put_bit(false);
        } else {
            self.low -= 512;
            self.outstanding += 1;
        }
        self.bins += 1;
    }

    /// EncodeTerminate; a 1 ends the slice data with EncodeFlush, whose last bit is the
    /// rbsp_stop_one_bit.
    pub fn terminate(&mut self, bin: bool) {
        assert!(!self.flushed, "bin after the end of the slice");
        self.range -= 2;
        if bin {
            self.low += self.range;
            self.range = 2;
            self.renorm();
            self.put_bit((self.low >> 9) & 1 == 1);
            self.bits.put(2, ((self.low >> 7) & 3) | 1);
            self.flushed = true;
        } else {
            self.renorm();
        }
        self.bins += 1;
    }

    /// The slice RBSP: the flushed data, then rbsp_alignment_zero_bits.
    pub fn finish(mut self) -> Vec<u8> {
        assert!(self.flushed, "slice data must end with end_of_slice_flag = 1");
        let pad = (8 - self.bits.bit_len() % 8) % 8;
        self.bits.put(pad as u32, 0);
        self.bits.into_bytes()
    }

    fn renorm(&mut self) {
        while self.range < 256 {
            if self.low < 256 {
                self.put_bit(false);
            } else if self.low >= 512 {
                self.low -= 512;
                self.put_bit(true);
            } else {
                self.low -= 256;
                self.outstanding += 1;
            }
            self.range <<= 1;
            self.low <<= 1;
        }
    }

    fn put_bit(&mut self, b: bool) {
        if self.first_bit {
            self.first_bit = false;
        } else {
            self.bits.flag(b);
        }
        while self.outstanding > 0 {
            self.bits.flag(!b);
            self.outstanding -= 1;
        }
    }
}
