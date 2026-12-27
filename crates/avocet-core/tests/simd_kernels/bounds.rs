//! Every kernel of every ISA refuses a block that does not fit its slice (a panic, never a
//! read or write past the end).

use super::common::every_isa;
use avocet_core::transform::quant::{DeadZone, quant4};
use std::panic::{AssertUnwindSafe, catch_unwind};

fn refuses<R>(what: &str, f: impl FnOnce() -> R) {
    assert!(
        catch_unwind(AssertUnwindSafe(f)).is_err(),
        "{what} accepted a short buffer"
    );
}

#[test]
fn every_kernel_refuses_a_short_buffer() {
    let (short, full) = (vec![0u8; 16 * 16 - 1], vec![0u8; 16 * 16]);
    let q = quant4(26, DeadZone::Inter, 2063);
    for (name, k) in every_isa() {
        refuses(&format!("{name} sad16"), || (k.sad16)(&short, 16, &full, 16, 16));
        // 16 rows of 8 at stride 16 end at 15 x 16 + 8.
        let short8 = &full[..15 * 16 + 7];
        refuses(&format!("{name} sad8"), || (k.sad8)(&full, 16, short8, 16, 16));
        let four = [&full[..], &full[..], &full[..], &short[..]];
        refuses(&format!("{name} sad16_x4"), || (k.sad16_x4)(&full, 16, four, 16, 16));
        let four8 = [&full[..], short8, &full[..], &full[..]];
        refuses(&format!("{name} sad8_x4"), || (k.sad8_x4)(&full, 16, four8, 16, 16));
        let pairs = [[&full[..]; 2], [&full[..], &short[..]], [&full[..]; 2], [&full[..]; 2]];
        refuses(&format!("{name} sad_avg16_x4"), || {
            (k.sad_avg16_x4)(&full, 16, pairs, 16, 16)
        });
        let pairs8 = [[&full[..]; 2], [&full[..]; 2], [&full[..]; 2], [short8, &full[..]]];
        refuses(&format!("{name} sad_avg8_x4"), || {
            (k.sad_avg8_x4)(&full, 16, pairs8, 16, 16)
        });
        refuses(&format!("{name} satd"), || (k.satd)(&short, 16, &full, 16, 16, 16));
        refuses(&format!("{name} mb_sums"), || (k.mb_sums)(&short, 16));
        let (s8, f8) = (&full[..8 * 7 + 7], &full[..64]);
        refuses(&format!("{name} sub_quant8x8"), || (k.sub_quant8x8)(s8, 8, f8, 8, &q));
        let mut dst = vec![0u8; 16 * 16 - 1];
        refuses(&format!("{name} avg2 dst"), || {
            (k.avg2)(&mut dst, 16, &full, 16, &full, 16, 16, 16)
        });
        let mut dst = vec![0u8; 16 * 16];
        refuses(&format!("{name} avg2 src"), || {
            (k.avg2)(&mut dst, 16, &full, 16, &short, 16, 16, 16)
        });
        // An 8x8 chroma block reads 9 rows of 9 samples.
        let src = vec![0u8; 16 * 8 + 8];
        refuses(&format!("{name} chroma_mc"), || {
            (k.chroma_mc)(&mut dst, 16, &src, 16, 8, 8, 3, 5)
        });
        let line = [0u8; 80];
        for at in 0..5 {
            // One of h, c, the sums, the first and the last row a sample short.
            let n = |i: usize| if i == at { 79 } else { 80 };
            let (mut h, mut v, mut c, mut mid) = (vec![0; n(0)], vec![0; 80], vec![0; n(1)], vec![0; n(2)]);
            let mut rows = [&line[..]; 6];
            (rows[0], rows[5]) = (&line[..n(3)], &line[..n(4)]);
            refuses(&format!("{name} half_row {at}"), || {
                (k.half_row)(&mut h, &mut v, &mut c, &mut mid, rows)
            });
        }
        // 3 rows of 40 outputs at stride 48 from 6 rows of 80 samples at stride 96.
        let (src, mut out) = (vec![0u8; 5 * 96 + 80], vec![0u8; 2 * 48 + 40]);
        let mut short_out = vec![0u8; 2 * 48 + 39];
        refuses(&format!("{name} halve dst"), || {
            (k.halve)(&mut short_out, 48, &src, 96, 40, 3)
        });
        refuses(&format!("{name} halve src"), || {
            (k.halve)(&mut out, 48, &src[..5 * 96 + 79], 96, 40, 3)
        });
        if k.isa() != avocet_core::kernels::Isa::portable() {
            // A native form refuses a row narrower than it takes, on buffers that would fit it.
            let w = avocet_simd::HALVE_MIN_WIDTH - 1;
            refuses(&format!("{name} halve width {w}"), || {
                (k.halve)(&mut out, 48, &src, 96, w, 3)
            });
        }
        let mut dst = vec![0u8; 16 * 3 + 3];
        refuses(&format!("{name} idct4x4_add"), || {
            (k.idct4x4_add)(&mut dst, 16, &full, 16, &[0; 16])
        });
    }
}
