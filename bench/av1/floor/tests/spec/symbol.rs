//! 8.2: the symbol decoder, bit by bit.

pub struct SymbolDecoder<'a> {
    data: &'a [u8],
    position: usize,
    value: i64,
    range: i64,
    max_bits: i64,
}

impl<'a> SymbolDecoder<'a> {
    pub fn new(data: &'a [u8]) -> SymbolDecoder<'a> {
        let mut d = SymbolDecoder {
            data,
            position: 0,
            value: 0,
            range: 1 << 15,
            max_bits: 8 * data.len() as i64 - 15,
        };
        let bits = (8 * data.len()).min(15) as u32;
        d.value = ((1 << 15) - 1) ^ (d.f(bits) << (15 - bits));
        d
    }

    fn f(&mut self, n: u32) -> i64 {
        (0..n).fold(0, |x, _| {
            let bit = self.data[self.position / 8] >> (7 - self.position % 8) & 1;
            self.position += 1;
            2 * x + i64::from(bit)
        })
    }

    pub fn symbol(&mut self, cdf: &mut [u16]) -> usize {
        let n = cdf.len() - 1;
        let (mut cur, mut symbol) = (self.range, 0);
        let mut prev;
        loop {
            prev = cur;
            let f = (1 << 15) - i64::from(cdf[symbol]);
            cur = (((self.range >> 8) * (f >> 6)) >> 1) + 4 * (n - symbol - 1) as i64;
            if self.value >= cur {
                break;
            }
            symbol += 1;
        }
        self.range = prev - cur;
        self.value -= cur;
        let bits = 15 - self.range.ilog2();
        self.range <<= bits;
        let have = i64::from(bits).min(self.max_bits.max(0)) as u32;
        let new = self.f(have) << (bits - have);
        self.value = new ^ (((self.value + 1) << bits) - 1);
        self.max_bits -= i64::from(bits);
        let rate = 3 + u32::from(cdf[n] > 15) + u32::from(cdf[n] > 31) + n.ilog2().min(2);
        for (i, p) in cdf[..n - 1].iter_mut().enumerate() {
            let target = if i >= symbol { 1 << 15 } else { 0 };
            let (v, t) = (i32::from(*p), target);
            *p = if t < v {
                v - ((v - t) >> rate)
            } else {
                v + ((t - v) >> rate)
            } as u16;
        }
        cdf[n] += u16::from(cdf[n] < 32);
        symbol
    }

    pub fn literal(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |x, _| 2 * x + self.symbol(&mut [1 << 14, 1 << 15, 0]) as u32)
    }

    /// 8.2.4, with its conformance requirements asserted.
    pub fn exit(self) {
        assert!(self.max_bits >= -14, "read {} bits past the end", -self.max_bits);
        let trailing = self.position as i64 - (self.max_bits + 15).min(15);
        let end = self.position as i64 + self.max_bits.max(0);
        let bit = |p: i64| self.data[p as usize / 8] >> (7 - p % 8) & 1;
        assert_eq!(bit(trailing), 1, "trailing bit");
        assert!((trailing + 1..end).all(|p| bit(p) == 0), "bits after the trailing bit");
        assert_eq!(end, 8 * self.data.len() as i64);
    }
}
