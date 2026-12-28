//! The adaptive multi-symbol range coder: the encoder whose output the specification's symbol
//! decoder (8.2) reads back.

/// Probabilities as the specification stores them: `cdf[i]` is 32768 times the probability of a
/// symbol up to i, and the last entry counts the symbols coded so far, up to 32.
///
/// Adapts `cdf` after `symbol` was coded (8.2.6).
#[inline(always)]
pub fn adapt<const L: usize>(cdf: &mut [u16; L], symbol: usize) {
    let (n, count) = (L - 1, cdf[L - 1]);
    let rate = 3 + u32::from(count > 15) + u32::from(count > 31) + n.ilog2().min(2);
    for (i, p) in cdf[..n - 1].iter_mut().enumerate() {
        *p = if i >= symbol {
            *p + ((32768 - *p) >> rate)
        } else {
            *p - (*p >> rate)
        };
    }
    cdf[n] = count + u16::from(count < 32);
}

/// Writes symbols into a caller's buffer.
#[derive(Debug)]
pub struct RangeEncoder<'a> {
    out: &'a mut [u8],
    len: usize,
    /// The interval's low end: 15 bits plus `extra` bits not yet written, plus a carry.
    low: u64,
    range: u32,
    extra: u32,
}

impl<'a> RangeEncoder<'a> {
    pub fn new(out: &'a mut [u8]) -> RangeEncoder<'a> {
        RangeEncoder {
            out,
            len: 0,
            low: 0,
            range: 1 << 15,
            extra: 0,
        }
    }

    /// Narrows the interval to the part between `from` and `to`, both measured from its top as the
    /// decoder does (`cur` and `prev` in 8.2.6).
    #[inline(always)]
    fn narrow(&mut self, from: u32, to: u32) {
        let range = to - from;
        let shift = 15 - range.ilog2();
        self.low = (self.low + u64::from(self.range - to)) << shift;
        self.range = range << shift;
        self.extra += shift;
        if self.extra >= 32 {
            let bytes = self.extra / 8;
            self.extra -= 8 * bytes;
            self.write(bytes, 15 + self.extra);
        }
    }

    /// Moves `bytes` bytes (1 to 7) from above the lowest `below` bits to the output.
    fn write(&mut self, bytes: u32, below: u32) {
        let v = self.low >> below;
        self.low &= (1 << below) - 1;
        // The carry is up to 2, because the range takes one bit more than the window. It always ends
        // at an earlier byte: the coded value stays below 1.
        let mut carry = (v >> (8 * bytes)) as u16;
        for b in self.out[..self.len].iter_mut().rev() {
            if carry == 0 {
                break;
            }
            let sum = u16::from(*b) + carry;
            (*b, carry) = (sum as u8, sum >> 8);
        }
        let be = (v << (64 - 8 * bytes)).to_be_bytes();
        self.out[self.len..self.len + 8].copy_from_slice(&be);
        self.len += bytes as usize;
    }

    /// Codes `symbol` with `cdf` and adapts it.
    #[inline(always)]
    pub fn symbol<const L: usize>(&mut self, cdf: &mut [u16; L], symbol: usize) {
        let n = L - 1;
        let edge = |i: usize| {
            let f = u32::from(32768 - cdf[i]);
            (((self.range >> 8) * (f >> 6)) >> 1) + 4 * (n - i - 1) as u32
        };
        let to = if symbol == 0 { self.range } else { edge(symbol - 1) };
        let from = edge(symbol);
        self.narrow(from, to);
        adapt(cdf, symbol);
    }

    /// One bit of a literal (8.2.3).
    #[inline(always)]
    pub fn bit(&mut self, bit: bool) {
        let half = ((self.range >> 8) << 7) + 4;
        if bit {
            self.narrow(0, half)
        } else {
            self.narrow(half, self.range)
        }
    }

    /// The low `n` bits of `v`, highest first (8.2.5).
    #[inline(always)]
    pub fn literal(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.bit(v >> i & 1 == 1);
        }
    }

    /// Ends the data with the trailing bit 8.2.4 asks for and returns the number of bytes.
    pub fn finish(mut self) -> usize {
        // The one value in the interval whose 15-bit window is a 1 and then zeros.
        self.low = ((self.low + 0x3FFF) & !0x7FFF) | 0x4000;
        let bits = self.extra + 15;
        let bytes = bits.div_ceil(8);
        self.low <<= 8 * bytes - bits;
        self.write(bytes, 0);
        self.len
    }
}
