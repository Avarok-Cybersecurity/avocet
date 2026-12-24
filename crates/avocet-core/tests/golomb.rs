//! Exp-Golomb (9.1): every ue/se/te value the writer emits reads back through the
//! reference reader, in arbitrary sequences.

mod common;

use avocet_core::bitstream::BitWriter;
use common::BitReader;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Elem {
    Ue(u32),
    Se(i32),
    Te(u32, u32),
}

fn elem() -> impl Strategy<Value = Elem> {
    prop_oneof![
        any::<u32>()
            .prop_filter("ue codeNum below 2^32 - 1", |k| *k < u32::MAX)
            .prop_map(Elem::Ue),
        (0u32..300).prop_map(Elem::Ue),
        (-(i32::MAX)..=i32::MAX).prop_map(Elem::Se),
        (-300i32..300).prop_map(Elem::Se),
        (1u32..20)
            .prop_flat_map(|max| (Just(max), 0..=max))
            .prop_map(|(m, k)| Elem::Te(m, k)),
    ]
}

proptest! {
    #[test]
    fn ue_se_te_roundtrip(elems in prop::collection::vec(elem(), 1..64)) {
        let mut w = BitWriter::new();
        for e in &elems {
            match *e {
                Elem::Ue(k) => w.ue(k),
                Elem::Se(v) => w.se(v),
                Elem::Te(m, k) => w.te(m, k),
            }
        }
        w.trailing_bits();
        let bytes = w.into_bytes();
        let mut r = BitReader::new(&bytes);
        for e in &elems {
            match *e {
                Elem::Ue(k) => prop_assert_eq!(r.ue(), u64::from(k)),
                Elem::Se(v) => prop_assert_eq!(r.se(), i64::from(v)),
                Elem::Te(m, k) => prop_assert_eq!(r.te(m), u64::from(k)),
            }
        }
        r.trailing_bits();
    }
}

#[test]
fn ue_vectors_from_table_9_2() {
    // Table 9-2: codeNum 0 = 1, 1 = 010, 2 = 011, 3..6 = 00100..00111, 7 = 0001000.
    let mut w = BitWriter::new();
    for k in [0, 1, 2, 3, 6, 7] {
        w.ue(k);
    }
    // 1 010 011 00100 00111 0001000 = 24 bits, then the stop bit and 7 zeros.
    w.trailing_bits();
    assert_eq!(w.into_bytes(), [0b1010_0110, 0b0100_0011, 0b1000_1000, 0b1000_0000]);
}

#[test]
fn se_mapping_matches_table_9_3() {
    for (v, k) in [(0, 0u64), (1, 1), (-1, 2), (2, 3), (-2, 4), (3, 5), (-3, 6)] {
        let mut w = BitWriter::new();
        w.se(v);
        w.trailing_bits();
        let bytes = w.into_bytes();
        assert_eq!(BitReader::new(&bytes).ue(), k, "se({v})");
    }
}

#[test]
#[should_panic(expected = "te(v) value")]
fn te_rejects_out_of_range() {
    BitWriter::new().te(3, 4);
}
