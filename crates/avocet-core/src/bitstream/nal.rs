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
/// RBSP ends in 0x00, which only cabac_zero_words do) to `out`.
pub fn write_nal(out: &mut Vec<u8>, ref_idc: u8, nal_type: NalUnitType, rbsp: &[u8]) {
    assert!(ref_idc <= 3, "nal_ref_idc is two bits");
    out.push((ref_idc << 5) | nal_type as u8);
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
}
