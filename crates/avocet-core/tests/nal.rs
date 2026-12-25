//! NAL units and Annex B framing (7.3.1, 7.4.1, B.1): emulation prevention never leaves a
//! start-code prefix inside a NAL unit, and removing it restores the RBSP.

use avocet_core::bitstream::nal::write_nal;
use avocet_core::bitstream::{NalBuffer, NalUnitType};
use proptest::prelude::*;

/// The decoder's step of 7.4.1: drop each 0x03 that follows two zero bytes.
fn remove_epb(ebsp: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::new(), 0);
    for &b in ebsp {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        out.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    out
}

/// No 0x000000, 0x000001 or 0x000002 anywhere, and no 0x000003 followed by a byte > 3
/// (7.4.1).
fn violation(nal: &[u8]) -> Option<usize> {
    nal.windows(3)
        .position(|w| w[0] == 0 && w[1] == 0 && w[2] <= 2)
        .or_else(|| nal.windows(4).position(|w| w[..3] == [0, 0, 3] && w[3] > 3))
}

fn rbsp() -> impl Strategy<Value = Vec<u8>> {
    let byte = prop_oneof![4 => Just(0u8), 1 => Just(1u8), 1 => Just(2u8), 1 => Just(3u8), 2 => any::<u8>()];
    prop::collection::vec(byte, 0..200).prop_map(|mut v| {
        v.push(0x80); // an RBSP ends in rbsp_stop_one_bit, never in a zero byte
        v
    })
}

/// Emulation prevention as 7.4.1 states it, byte by byte.
fn reference_nal(ref_idc: u8, nal_type: NalUnitType, rbsp: &[u8]) -> Vec<u8> {
    let mut out = vec![(ref_idc << 5) | nal_type as u8];
    let mut zeros = 0u32;
    for &b in rbsp {
        if zeros >= 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        out.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    if rbsp.last() == Some(&0) {
        out.push(3);
    }
    out
}

/// Bytes with runs of zeros at every distance from the last one, ending in any byte.
fn sparse() -> impl Strategy<Value = Vec<u8>> {
    let run = (0usize..20, any::<u8>(), 0usize..6, 0u8..6).prop_map(|(n, fill, zeros, end)| {
        let mut v = vec![fill; n];
        v.resize(n + zeros, 0);
        v.push(end);
        v
    });
    prop::collection::vec(run, 0..12).prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// The pass over the finished RBSP gives the byte-by-byte rule's NAL unit, whatever is
    /// already in the buffer, for dense and for sparse zeros.
    #[test]
    fn write_nal_matches_the_byte_rule(
        payload in prop_oneof![sparse(), prop::collection::vec(0u8..5, 0..40), rbsp()],
        before in prop::collection::vec(0u8..2, 0..3),
    ) {
        let mut nal = before.clone();
        write_nal(&mut nal, 2, NalUnitType::NonIdrSlice, &payload);
        prop_assert_eq!(&nal[..before.len()], &before[..]);
        prop_assert_eq!(&nal[before.len()..], &reference_nal(2, NalUnitType::NonIdrSlice, &payload)[..]);
    }

    /// Stuffing a finished NAL unit gives the unit whose RBSP ends in the cabac_zero_words.
    #[test]
    fn zero_words_after_the_fact(payload in rbsp(), words in 0usize..5) {
        let mut got = NalBuffer::new();
        got.push(0, NalUnitType::Aud, &[0x10], true);
        got.push(2, NalUnitType::NonIdrSlice, &payload, false);
        got.append_zero_words(words);
        let mut stuffed = payload.clone();
        stuffed.resize(payload.len() + 2 * words, 0);
        let last = got.spans()[1];
        prop_assert_eq!(&got.bytes()[last.offset + 3..], &reference_nal(2, NalUnitType::NonIdrSlice, &stuffed)[..]);
        prop_assert_eq!(last.offset + last.len, got.bytes().len());
    }

    #[test]
    fn epb_never_emits_start_code(payload in rbsp()) {
        let mut nal = Vec::new();
        write_nal(&mut nal, 3, NalUnitType::IdrSlice, &payload);
        prop_assert_eq!(nal[0], 0x65);
        prop_assert_eq!(violation(&nal), None);
        prop_assert_eq!(remove_epb(&nal[1..]), payload);
    }
}

#[test]
fn epb_vectors() {
    let cases: [(&[u8], &[u8]); 6] = [
        (&[0, 0, 0, 0x80], &[0, 0, 3, 0, 0x80]),
        (&[0, 0, 1, 0x80], &[0, 0, 3, 1, 0x80]),
        (&[0, 0, 2, 0x80], &[0, 0, 3, 2, 0x80]),
        (&[0, 0, 3, 0x80], &[0, 0, 3, 3, 0x80]),
        (&[0, 0, 4, 0x80], &[0, 0, 4, 0x80]),
        (&[0, 0, 0, 0, 0, 0x80], &[0, 0, 3, 0, 0, 3, 0, 0x80]),
    ];
    for (rbsp, ebsp) in cases {
        let mut nal = Vec::new();
        write_nal(&mut nal, 0, NalUnitType::Sei, rbsp);
        assert_eq!(&nal[1..], ebsp, "rbsp {rbsp:02x?}");
        assert_eq!(nal[0], 0x06);
    }
}

#[test]
fn cabac_zero_words_end_in_three_bytes() {
    // 7.4.1 and 9.3.4.6: each cabac_zero_word becomes 0x000003, the last one by the final
    // 0x03 appended when the RBSP ends in 0x00.
    let mut nal = Vec::new();
    write_nal(&mut nal, 3, NalUnitType::IdrSlice, &[0x80, 0, 0, 0, 0, 0, 0]);
    assert_eq!(nal[1..], [0x80, 0, 0, 3, 0, 0, 3, 0, 0, 3]);
    assert_eq!(violation(&nal), None);
    assert_eq!(remove_epb(&nal[1..]), [0x80, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn detector_sees_an_unprotected_start_code() {
    // The check itself must be able to fail: a raw RBSP with 00 00 01 is a violation.
    assert_eq!(violation(&[0x65, 0, 0, 1, 0x80]), Some(1));
}

#[test]
fn annex_b_start_codes() {
    let mut buf = NalBuffer::new();
    buf.push(3, NalUnitType::Sps, &[0x80], true);
    buf.push(3, NalUnitType::Pps, &[0x80], false);
    buf.push(0, NalUnitType::Sei, &[0x80], false);
    buf.push(3, NalUnitType::IdrSlice, &[0x80], false);
    buf.push(3, NalUnitType::IdrSlice, &[0x80], true);
    let expected: &[u8] = &[
        0, 0, 0, 1, 0x67, 0x80, // SPS: four-byte start code
        0, 0, 0, 1, 0x68, 0x80, // PPS: four-byte start code
        0, 0, 1, 0x06, 0x80, // SEI: three bytes
        0, 0, 1, 0x65, 0x80, // a slice that does not start the access unit: three bytes
        0, 0, 0, 1, 0x65, 0x80, // the first NAL unit of an access unit: four bytes
    ];
    assert_eq!(buf.bytes(), expected);
    assert_eq!(buf.spans().len(), 5);
}
