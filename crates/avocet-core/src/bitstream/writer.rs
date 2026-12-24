//! A big-endian bit writer with a 64-bit accumulator, producing RBSP bytes.

use alloc::vec::Vec;

/// A variable-length code: `len` bits, most significant first, right-aligned in `bits`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub len: u8,
    pub bits: u16,
}

/// Writes bits most-significant first. The accumulator holds up to 63 pending bits in its low
/// end (bits above them are stale and shifted out before use); a put that would reach 64 bits
/// spills eight bytes at once.
#[derive(Debug, Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    acc: u64,
    acc_bits: u32,
}

impl BitWriter {
    pub fn new() -> Self {
        BitWriter {
            bytes: Vec::new(),
            acc: 0,
            acc_bits: 0,
        }
    }

    /// Appends the low `n` bits of `value` (n <= 32), most significant first.
    #[inline(always)]
    pub fn put(&mut self, n: u32, value: u32) {
        assert!(
            n <= 32 && u64::from(value) >> n == 0,
            "BitWriter::put value {value} does not fit {n} bits"
        );
        self.put_fitted(n, value);
    }

    /// `put` for callers whose value is built to fit `n` <= 32 bits (the CAVLC writer's codes,
    /// checked by `tests/cavlc_identity.rs`); debug builds still check it.
    #[inline(always)]
    pub(crate) fn put_fitted(&mut self, n: u32, value: u32) {
        debug_assert!(
            n <= 32 && u64::from(value) >> n == 0,
            "put_fitted: {value} wider than {n} bits"
        );
        let total = self.acc_bits + n;
        if total < 64 {
            self.acc = (self.acc << n) | u64::from(value);
            self.acc_bits = total;
        } else {
            self.spill(n, value);
        }
    }

    /// Fills the accumulator to 64 bits from the top of `value`, writes it out and keeps the
    /// rest of `value`. Only reached with acc_bits >= 32, so `fill` is 1..=32.
    #[inline(never)]
    fn spill(&mut self, n: u32, value: u32) {
        let fill = 64 - self.acc_bits;
        let rest = n - fill;
        let top = u64::from(value) >> rest;
        self.bytes.extend_from_slice(&((self.acc << fill) | top).to_be_bytes());
        self.acc = u64::from(value);
        self.acc_bits = rest;
    }

    #[inline]
    pub fn flag(&mut self, on: bool) {
        self.put(1, u32::from(on));
    }

    #[inline]
    pub fn code(&mut self, c: Code) {
        self.put(u32::from(c.len), u32::from(c.bits));
    }

    /// `code` for a code from the standard's tables (built to fit by `tsv::Cursor::code`).
    #[inline(always)]
    pub(crate) fn code_fitted(&mut self, c: Code) {
        self.put_fitted(u32::from(c.len), u32::from(c.bits));
    }

    /// Number of bits written so far.
    pub fn bit_len(&self) -> usize {
        self.bytes.len() * 8 + self.acc_bits as usize
    }

    pub fn is_byte_aligned(&self) -> bool {
        self.acc_bits.is_multiple_of(8)
    }

    /// rbsp_trailing_bits (7.3.2.11): a one bit, then zero bits up to the byte boundary.
    pub fn trailing_bits(&mut self) {
        self.put(1, 1);
        let pad = (8 - self.acc_bits % 8) % 8;
        self.put(pad, 0);
    }

    /// The RBSP bytes. Fails fast if the writer is not byte aligned (trailing bits missing).
    pub fn into_bytes(self) -> Vec<u8> {
        assert!(
            self.is_byte_aligned(),
            "RBSP must end byte aligned (rbsp_trailing_bits)"
        );
        let mut bytes = self.bytes;
        let whole = (self.acc_bits / 8) as usize;
        if whole > 0 {
            bytes.extend_from_slice(&(self.acc << (64 - self.acc_bits)).to_be_bytes()[..whole]);
        }
        bytes
    }
}
