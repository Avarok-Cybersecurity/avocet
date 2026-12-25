//! The four deblocking kernels of every ISA against the portable ones: edges of 16 (luma)
//! and 2 x 8 (chroma) sample sets with every bS per segment (mixed, all 4, all 0), alpha,
//! beta and tC0 from the tables and across their whole ranges, smooth samples (so that the
//! filters engage) and extremes, at varied strides and buffer offsets.

use super::common::{every_isa, reference};
use avocet_core::deblock::filter::Thresholds;
use avocet_core::kernels::Kernels;
use avocet_simd::EdgeFilter;
use proptest::prelude::*;

/// Parameters: from Tables 8-16 and 8-17 at an index, or anything in the contract.
fn filter() -> impl Strategy<Value = EdgeFilter> {
    let bs = prop_oneof![
        4 => prop::array::uniform4(0u8..=4),
        1 => Just([4u8; 4]),
        1 => prop::array::uniform4(1u8..=3),
    ];
    let table = (0u8..=51, 0u8..=51, -12i32..=12, -12i32..=12, bs.clone())
        .prop_filter_map("an edge that can filter", |(p, q, a, b, bs)| {
            Thresholds::new(p, q, a, b).edge(bs)
        });
    let any = (any::<u8>(), any::<u8>(), bs, prop::array::uniform4(0u8..=25))
        .prop_map(|(alpha, beta, bs, tc0)| EdgeFilter { alpha, beta, bs, tc0 });
    prop_oneof![3 => table, 1 => any]
}

/// `n` samples near a level with small steps (filters engage), or anywhere, or extremes.
fn samples(n: usize) -> impl Strategy<Value = Vec<u8>> {
    let smooth = (any::<u8>(), 0u8..12, any::<u64>()).prop_map(move |(base, amp, seed)| {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let d = (x % (2 * u64::from(amp) + 1)) as i32 - i32::from(amp);
                (i32::from(base) + d).clamp(0, 255) as u8
            })
            .collect()
    });
    prop_oneof![
        5 => smooth,
        1 => prop::collection::vec(any::<u8>(), n),
        1 => prop::collection::vec(prop_oneof![Just(0u8), Just(255u8), Just(1u8), Just(254u8)], n),
    ]
}

type Luma = fn(&Kernels) -> avocet_simd::DeblockLumaFn;
type Chroma = fn(&Kernels) -> avocet_simd::DeblockChromaFn;

const LUMA: [(&str, Luma, usize, usize); 2] = [
    ("luma_h", |k| k.deblock_luma_h, 16, 8),
    ("luma_v", |k| k.deblock_luma_v, 8, 16),
];
const CHROMA: [(&str, Chroma, usize, usize); 2] = [
    ("chroma_h", |k| k.deblock_chroma_h, 8, 4),
    ("chroma_v", |k| k.deblock_chroma_v, 4, 8),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]
    #[test]
    fn deblock_kernels_equal_portable(
        f in filter(),
        buf in samples(40 * 16 + 64),
        buf2 in samples(40 * 16 + 64),
        pad in 0usize..24,
        off in 0usize..32,
    ) {
        let r = reference();
        for (name, k) in every_isa() {
            for (kernel, slot, w, _) in LUMA {
                let stride = w + pad;
                let (mut got, mut want) = (buf.clone(), buf.clone());
                slot(&k)(&mut got[off..], stride, &f);
                slot(&r)(&mut want[off..], stride, &f);
                prop_assert_eq!(&got, &want, "{} {} stride {} {:?}", name, kernel, stride, f);
            }
            for (kernel, slot, w, _) in CHROMA {
                let stride = w + pad;
                let (mut gb, mut gr, mut wb, mut wr) = (buf.clone(), buf2.clone(), buf.clone(), buf2.clone());
                slot(&k)(&mut gb[off..], &mut gr[off..], stride, &f);
                slot(&r)(&mut wb[off..], &mut wr[off..], stride, &f);
                prop_assert_eq!((&gb, &gr), (&wb, &wr), "{} {} stride {} {:?}", name, kernel, stride, f);
            }
        }
    }
}

/// `rows` rows of `w` samples at stride `s`, ending at the last byte, smooth enough that
/// every filter path engages somewhere.
fn exact(w: usize, s: usize, rows: usize, seed: u32) -> Vec<u8> {
    let n = (rows - 1) * s + w;
    (0..n as u32)
        .map(|i| 100 + ((i.wrapping_mul(2_654_435_761) ^ seed) >> 29) as u8)
        .collect()
}

/// Every kernel on windows that end exactly at the slice's last byte (small enough for
/// Miri, which checks the unsafe accesses), each bS pattern.
#[test]
fn exact_deblock_kernels() {
    let r = reference();
    let patterns = [[1, 2, 3, 0], [4; 4], [0, 4, 2, 4], [3; 4]];
    for (name, k) in every_isa() {
        for bs in patterns {
            let f = EdgeFilter {
                alpha: 40,
                beta: 9,
                bs,
                tc0: [1, 4, 9, 25],
            };
            for (kernel, slot, w, h) in LUMA {
                let (mut got, mut want) = (exact(w, w + 3, h, 1), exact(w, w + 3, h, 1));
                slot(&k)(&mut got, w + 3, &f);
                slot(&r)(&mut want, w + 3, &f);
                assert_eq!(got, want, "{name} {kernel} {bs:?}");
            }
            for (kernel, slot, w, h) in CHROMA {
                let (mut gb, mut gr) = (exact(w, w + 1, h, 2), exact(w, w + 1, h, 3));
                let (mut wb, mut wr) = (gb.clone(), gr.clone());
                slot(&k)(&mut gb, &mut gr, w + 1, &f);
                slot(&r)(&mut wb, &mut wr, w + 1, &f);
                assert_eq!((gb, gr), (wb, wr), "{name} {kernel} {bs:?}");
            }
        }
    }
}

/// Every kernel refuses a window one byte short, of either chroma plane too.
#[test]
fn deblock_kernels_refuse_short_buffers_bounds() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let f = EdgeFilter {
        alpha: 40,
        beta: 9,
        bs: [4, 2, 1, 0],
        tc0: [0, 1, 2, 0],
    };
    for (name, k) in every_isa() {
        for (kernel, slot, w, h) in LUMA {
            let mut short = vec![128u8; (h - 1) * (w + 2) + w - 1];
            let run = AssertUnwindSafe(|| slot(&k)(&mut short, w + 2, &f));
            assert!(catch_unwind(run).is_err(), "{name} {kernel} accepted a short buffer");
        }
        for (kernel, slot, w, h) in CHROMA {
            for which in 0..2 {
                let n = (h - 1) * (w + 2) + w;
                let (mut a, mut b) = (vec![128u8; n - usize::from(which == 0)], vec![128u8; n - which]);
                let run = AssertUnwindSafe(|| slot(&k)(&mut a, &mut b, w + 2, &f));
                assert!(
                    catch_unwind(run).is_err(),
                    "{name} {kernel} accepted a short plane {which}"
                );
            }
        }
    }
}
