//! A test-only arithmetic encoder written line by line from 9.3.4 (InitEncoder, EncodeDecision,
//! RenormE, PutBit, EncodeBypass, EncodeTerminate, EncodeFlush): one bit at a time, with
//! bitsOutstanding. The encoder's engine must write exactly its bytes.

use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::cabac::CtxState;
use avocet_core::entropy::cabac::tables::{RANGE_LPS, TRANSITIONS};

#[derive(Debug)]
pub struct SpecEncoder {
    bits: BitWriter,
    low: u32,
    range: u32,
    first_bit: bool,
    outstanding: u32,
}

impl SpecEncoder {
    /// InitEncoder (9.3.4.1), continuing the byte-aligned `bits`.
    pub fn new(bits: BitWriter) -> SpecEncoder {
        SpecEncoder {
            bits,
            low: 0,
            range: 510,
            first_bit: true,
            outstanding: 0,
        }
    }

    /// EncodeDecision (9.3.4.2, Figure 9-7).
    pub fn decision(&mut self, ctx: &mut CtxState, bin: bool) {
        let (p_state_idx, val_mps) = (ctx.p_state_idx(), ctx.val_mps());
        let q = ((self.range >> 6) & 3) as usize;
        let lps = u32::from(RANGE_LPS[usize::from(p_state_idx)][q]);
        self.range -= lps;
        let (to_lps, to_mps) = TRANSITIONS[usize::from(p_state_idx)];
        *ctx = if bin != val_mps {
            self.low += self.range;
            self.range = lps;
            CtxState::new(to_lps, val_mps != (p_state_idx == 0))
        } else {
            CtxState::new(to_mps, val_mps)
        };
        self.renorm();
    }

    /// EncodeBypass (9.3.4.4, Figure 9-10).
    pub fn bypass(&mut self, bin: bool) {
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
    }

    /// EncodeTerminate (9.3.4.5, Figure 9-11) with EncodeFlush (Figure 9-12) for a 1.
    pub fn terminate(&mut self, bin: bool) {
        self.range -= 2;
        if bin {
            self.low += self.range;
            self.range = 2;
            self.renorm();
            self.put_bit((self.low >> 9) & 1 == 1);
            self.bits.put(2, ((self.low >> 7) & 3) | 1);
        } else {
            self.renorm();
        }
    }

    /// bitsOutstanding.
    pub fn outstanding(&self) -> u32 {
        self.outstanding
    }

    /// The bypass bin, if there is one, that adds an outstanding bit and leaves the interval
    /// across 512, so that later bins can still resolve the outstanding bits either way.
    pub fn undecided_bypass(&self) -> Option<bool> {
        [false, true].into_iter().find(|&bin| {
            let low = 2 * self.low + if bin { self.range } else { 0 };
            (512..1024).contains(&low) && low + self.range > 1024
        })
    }

    /// The bytes after the flush and rbsp_alignment_zero_bits.
    pub fn finish(mut self) -> Vec<u8> {
        let pad = (8 - self.bits.bit_len() % 8) % 8;
        self.bits.put(pad as u32, 0);
        self.bits.into_bytes()
    }

    /// RenormE (9.3.4.3, Figure 9-8).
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

    /// PutBit (9.3.4.3, Figure 9-9).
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
