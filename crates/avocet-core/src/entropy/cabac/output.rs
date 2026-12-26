//! The bytes the arithmetic coder (`engine.rs`) has decided, up to a carry: a carry out of
//! the bits it still holds adds one to the bytes already here.

use alloc::vec::Vec;

/// Bits written at a time.
pub const WORD: u32 = 32;

/// The slice data written, after the slice header.
#[derive(Debug)]
pub struct Output {
    bytes: Vec<u8>,
    /// The first slice-data byte: carries stop before it.
    start: usize,
}

impl Output {
    /// Slice data continuing the bytes of `header`.
    pub fn after(header: Vec<u8>) -> Output {
        Output {
            start: header.len(),
            bytes: header,
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Writes the oldest 32 of the `above` bits over `low`'s window, with any carry into the
    /// bytes before, and returns the rest of `low`.
    #[cold]
    #[inline(never)]
    pub fn word(&mut self, low: u64, above: u32) -> u64 {
        let at = above - WORD + 10;
        let word = low >> at;
        if word >> WORD != 0 {
            self.carry();
        }
        self.bytes.extend_from_slice(&(word as u32).to_be_bytes());
        low & ((1 << at) - 1)
    }

    /// EncodeFlush: PutBit(bit 9 of the window), then its bits 8 and 7 with bit 7 set, and
    /// zeros up to a byte boundary.
    #[cold]
    #[inline(never)]
    pub fn flush(&mut self, low: u64, above: u32) {
        let n = above + 3;
        let pad = (8 - n % 8) % 8;
        let v = ((low >> 7) | 1) << pad;
        let total = n + pad;
        if v >> total != 0 {
            self.carry();
        }
        self.bytes
            .extend((0..total / 8).rev().map(|byte| (v >> (8 * byte)) as u8));
    }

    /// Adds one to the slice data written so far.
    fn carry(&mut self) {
        for b in self.bytes[self.start..].iter_mut().rev() {
            *b = b.wrapping_add(1);
            if *b != 0 {
                return;
            }
        }
        panic!("CABAC carry past the first slice-data bit, which 9.3.4 keeps 0");
    }
}
