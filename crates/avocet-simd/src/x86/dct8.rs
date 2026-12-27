//! The 8x8 transform path (`crate::dct8`) compiled for each CPU feature.

use crate::{Quant8, Scale8, dct8};

macro_rules! instance {
    ($feature:literal, $quant:ident, $recon:ident) => {
        pub fn $quant(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
            #[target_feature(enable = $feature)]
            fn body(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
                dct8::quant(src, pred, q)
            }
            // SAFETY: reachable only through the table of an ISA with this feature, built for
            // a CPU that has it (`Isa::available`).
            unsafe { body(src, pred, q) }
        }

        pub fn $recon(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
            #[target_feature(enable = $feature)]
            fn body(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
                dct8::recon(pred, c, s)
            }
            // SAFETY: as the quantiser.
            unsafe { body(pred, c, s) }
        }
    };
}

instance!("sse4.1", quant_sse41, recon_sse41);
instance!("avx2", quant_avx2, recon_avx2);
