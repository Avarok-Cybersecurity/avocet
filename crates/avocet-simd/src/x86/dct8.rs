//! The 8x8 transform path (`crate::dct8`) compiled for SSE4.1.

use crate::{Quant8, Scale8, dct8};

pub fn quant_sse41(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
    #[target_feature(enable = "sse4.1")]
    fn body(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
        dct8::quant(src, pred, q)
    }
    // SAFETY: reachable only through the table of an ISA with this feature, built for a CPU
    // that has it (`Isa::available`).
    unsafe { body(src, pred, q) }
}

pub fn recon_sse41(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
    #[target_feature(enable = "sse4.1")]
    fn body(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
        dct8::recon(pred, c, s)
    }
    // SAFETY: as the quantiser.
    unsafe { body(pred, c, s) }
}
