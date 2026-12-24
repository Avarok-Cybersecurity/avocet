//! access_unit_delimiter_rbsp() (7.3.2.4). primary_pic_type (Table 7-5) names the slice
//! types the picture may contain: 0 for I only, 1 for I and P.

use crate::bitstream::BitWriter;
use alloc::vec::Vec;

pub const PRIMARY_PIC_TYPE_I: u8 = 0;
pub const PRIMARY_PIC_TYPE_P: u8 = 1;
/// I, P and B slices (Table 7-5).
pub const PRIMARY_PIC_TYPE_B: u8 = 2;

pub fn rbsp(primary_pic_type: u8) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.put(3, u32::from(primary_pic_type));
    w.trailing_bits();
    w.into_bytes()
}
