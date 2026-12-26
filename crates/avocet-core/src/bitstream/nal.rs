//! NAL unit header and emulation prevention (7.3.1, 7.4.1, Table 7-1).

use alloc::vec::Vec;

/// The nal_unit_type values avocet writes (Table 7-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NalUnitType {
    NonIdrSlice = 1,
    IdrSlice = 5,
    Sei = 6,
    Sps = 7,
    Pps = 8,
    Aud = 9,
}

/// Appends the NAL unit (header byte, then the RBSP with emulation_prevention_three_byte
/// inserted after every 0x0000 that is followed by a byte <= 0x03, and appended when the
/// RBSP ends in 0x00, which only cabac_zero_words do) to `out`: one pass over the finished
/// RBSP, which copies the runs between insertions whole.
pub fn write_nal(out: &mut Vec<u8>, ref_idc: u8, nal_type: NalUnitType, rbsp: &[u8]) {
    assert!(ref_idc <= 3, "nal_ref_idc is two bits");
    out.reserve(rbsp.len() + rbsp.len() / 64 + 8);
    out.push((ref_idc << 5) | nal_type as u8);
    let mut from = 0;
    while let Some(at) = next_emulated(rbsp, from) {
        out.extend_from_slice(&rbsp[from..at]);
        out.push(3);
        from = at;
    }
    out.extend_from_slice(&rbsp[from..]);
    if rbsp.last() == Some(&0) {
        out.push(3);
    }
}

/// The first byte <= 0x03 after two zero bytes that are both at or after `from`.
fn next_emulated(rbsp: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        // Eight bytes without a zero byte start no 0x0000. The test is exact on whether
        // there is one (a borrow only spreads upwards from a zero byte).
        while let Some(word) = rbsp.get(at..at + 8) {
            let word = u64::from_le_bytes(word.try_into().expect("8 bytes"));
            if word.wrapping_sub(0x0101_0101_0101_0101) & !word & 0x8080_8080_8080_8080 != 0 {
                break;
            }
            at += 8;
        }
        // One of these eight is zero, or fewer than eight are left.
        let end = (at + 8).min(rbsp.len());
        let found = (at..end).find(|&i| matches!(rbsp[i..], [0, 0, 0..=3, ..]));
        if let Some(i) = found {
            return Some(i + 2);
        }
        if end == rbsp.len() {
            return None;
        }
        at = end;
    }
}
