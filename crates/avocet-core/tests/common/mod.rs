//! A reference bit reader written from 7.2 and 9.1, independent of the encoder's writer,
//! and the test-only CABAC decoder built on it.

#![allow(dead_code)]

pub mod bins;
pub mod cabac_decoder;
pub mod cabac_encoder;
pub mod cabac_tables;
pub mod clip;
pub mod def8;
pub mod gather;
pub mod input;
pub mod settings;
pub mod state;
pub mod strength;

#[derive(Debug)]
pub struct BitReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        BitReader { bytes, pos: 0 }
    }

    pub fn bit(&mut self) -> u32 {
        let byte = self.bytes.get(self.pos / 8).expect("read past the end of the RBSP");
        let b = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        u32::from(b)
    }

    /// u(n), most significant bit first.
    pub fn u(&mut self, n: u32) -> u64 {
        (0..n).fold(0u64, |acc, _| (acc << 1) | u64::from(self.bit()))
    }

    /// 9.1: leadingZeroBits, then codeNum = 2^leadingZeroBits - 1 + read_bits(leadingZeroBits).
    pub fn ue(&mut self) -> u64 {
        let mut zeros = 0;
        while self.bit() == 0 {
            zeros += 1;
            assert!(zeros <= 32, "ue(v) longer than 32 leading zeros");
        }
        (1u64 << zeros) - 1 + self.u(zeros)
    }

    /// 9.1.1, Table 9-3.
    pub fn se(&mut self) -> i64 {
        let k = self.ue() as i64;
        if k % 2 == 1 { (k + 1) / 2 } else { -(k / 2) }
    }

    /// te(v): for range 1 the inverted bit, otherwise ue(v).
    pub fn te(&mut self, max: u32) -> u64 {
        if max == 1 { u64::from(1 - self.bit()) } else { self.ue() }
    }

    /// Length of the data in bytes.
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// The bit before the current position.
    pub fn previous_bit(&self) -> u32 {
        let p = self.pos.checked_sub(1).expect("no bit read yet");
        u32::from((self.bytes[p / 8] >> (7 - p % 8)) & 1)
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    /// rbsp_trailing_bits(): a one, then zeros to the byte boundary, then the end.
    pub fn trailing_bits(&mut self) {
        assert_eq!(self.bit(), 1, "rbsp_stop_one_bit");
        while !self.pos.is_multiple_of(8) {
            assert_eq!(self.bit(), 0, "rbsp_alignment_zero_bit");
        }
        assert_eq!(self.pos / 8, self.bytes.len(), "bytes after rbsp_trailing_bits");
    }
}

/// "0000 0101" as written in the standard's tables, as (length, value).
pub fn bits(text: &str) -> (u8, u16) {
    let digits: Vec<u8> = text.bytes().filter(|b| *b != b' ').collect();
    assert!(
        digits.iter().all(|b| *b == b'0' || *b == b'1') && !digits.is_empty(),
        "bad code text {text:?}"
    );
    let value = digits.iter().fold(0u16, |acc, b| (acc << 1) | u16::from(b - b'0'));
    (digits.len() as u8, value)
}
