//! A test-only CABAC arithmetic decoder written from 9.3.1.2 and 9.3.3.2 (DecodeDecision,
//! RenormD, DecodeBypass, DecodeTerminate), independent of the encoder's engine. It shares
//! only the data of Tables 9-44 and 9-45, which `cabac::init_tables_match_standard` pins.

use super::BitReader;
use super::cabac_tables::{RANGE_LPS, TRANS_LPS, trans_mps};
use avocet_core::entropy::cabac::CtxState;

#[derive(Debug)]
pub struct CabacDecoder<'a> {
    r: BitReader<'a>,
    range: u32,
    offset: u32,
}

impl<'a> CabacDecoder<'a> {
    /// 9.3.1.2, starting at the first byte of `bytes`.
    pub fn new(bytes: &'a [u8]) -> Self {
        let mut r = BitReader::new(bytes);
        let offset = r.u(9) as u32;
        assert!(offset < 510, "codIOffset 510 or 511 is not allowed");
        CabacDecoder { r, range: 510, offset }
    }

    fn renorm(&mut self) {
        while self.range < 256 {
            self.range <<= 1;
            self.offset = (self.offset << 1) | self.r.bit();
        }
    }

    pub fn decision(&mut self, ctx: &mut CtxState) -> bool {
        let q = ((self.range >> 6) & 3) as usize;
        let lps = u32::from(RANGE_LPS[usize::from(ctx.p_state_idx)][q]);
        self.range -= lps;
        let (to_lps, to_mps) = (TRANS_LPS[usize::from(ctx.p_state_idx)], trans_mps(ctx.p_state_idx));
        let bin = if self.offset >= self.range {
            self.offset -= self.range;
            self.range = lps;
            let bin = !ctx.val_mps;
            if ctx.p_state_idx == 0 {
                ctx.val_mps = !ctx.val_mps;
            }
            ctx.p_state_idx = to_lps;
            bin
        } else {
            ctx.p_state_idx = to_mps;
            ctx.val_mps
        };
        self.renorm();
        bin
    }

    pub fn bypass(&mut self) -> bool {
        self.offset = (self.offset << 1) | self.r.bit();
        if self.offset >= self.range {
            self.offset -= self.range;
            true
        } else {
            false
        }
    }

    pub fn terminate(&mut self) -> bool {
        self.range -= 2;
        if self.offset >= self.range {
            true
        } else {
            self.renorm();
            false
        }
    }

    /// After a terminate that returned 1: the last bit read was the rbsp_stop_one_bit, and
    /// only rbsp_alignment_zero_bits follow, up to the end of the data.
    pub fn end_of_rbsp(mut self) {
        assert_eq!(self.r.previous_bit(), 1, "rbsp_stop_one_bit");
        while !self.r.position().is_multiple_of(8) {
            assert_eq!(self.r.bit(), 0, "rbsp_alignment_zero_bit");
        }
        assert_eq!(self.r.position() / 8, self.r.byte_len(), "bytes after the slice data");
    }
}
