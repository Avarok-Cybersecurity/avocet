//! Exp-Golomb codes ue(v), se(v) and te(v) (9.1, 9.1.1).

use super::writer::BitWriter;

impl BitWriter {
    /// ue(v): codeNum k is written as M leading zeros, a one, and M info bits, where
    /// M = floor(log2(k + 1)) (9.1).
    pub fn ue(&mut self, k: u32) {
        let v = u64::from(k) + 1;
        let m = 63 - v.leading_zeros();
        // The M zeros are the high bits of a 2M + 1 bit write of v.
        if 2 * m < 32 {
            self.put(2 * m + 1, v as u32);
        } else {
            self.put(m, 0);
            self.put(1, 1);
            self.put(m, (v & ((1u64 << m) - 1)) as u32);
        }
    }

    /// se(v): positive values map to odd codeNums, the others to even (Table 9-3).
    pub fn se(&mut self, v: i32) {
        let k = if v > 0 {
            2 * v.unsigned_abs() - 1
        } else {
            2 * v.unsigned_abs()
        };
        self.ue(k);
    }

    /// te(v) with range `max` (9.1): one inverted bit when max is 1, else ue(v).
    pub fn te(&mut self, max: u32, k: u32) {
        assert!(max >= 1 && k <= max, "te(v) value {k} outside range 0..={max}");
        if max == 1 { self.flag(k == 0) } else { self.ue(k) }
    }
}
