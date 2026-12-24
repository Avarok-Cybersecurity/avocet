//! An Annex C hypothetical reference decoder for checking VBV streams, written from
//! C.1.1, C.1.2 and C.3 independently of the encoder's model (exact rational times):
//! tai(0) = 0; tai(n) = Max(taf(n − 1), tr,n(n) − D) for cbr_flag 0 (C-3, C-5);
//! taf(n) = tai(n) + b(n) / BitRate (C-6); tr,n(0) = D (C-7), tr,n(n) = D + n · tc (C-9)
//! with tc one frame period. Underflow: taf(n) > tr,n(n). Overflow: more than CpbSize bits
//! held at any time (the maximum is reached just before a removal). Also included from
//! avocet-harness's tests by path, so one oracle serves both crates.

#![allow(dead_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct T(i128); // time in units of 1 / SCALE seconds, exact for the inputs used

#[derive(Clone, Copy, Debug)]
pub struct Hrd {
    pub bit_rate: u64,
    pub cpb_size: u64,
    /// Initial fullness in bits: D = initial_bits / BitRate.
    pub initial_bits: u64,
    pub fps_num: u64,
    pub fps_den: u64,
}

impl Hrd {
    fn scale(&self) -> i128 {
        i128::from(self.bit_rate) * i128::from(self.fps_num)
    }

    fn secs(&self, num: i128, den: i128) -> T {
        assert_eq!((num * self.scale()) % den, 0, "times are exact in this unit");
        T(num * self.scale() / den)
    }

    /// Checks the access unit sizes `bits`; the error names the first violation.
    pub fn check(&self, bits: &[u64]) -> Result<(), String> {
        assert!(
            self.initial_bits <= self.cpb_size,
            "C.3: initial delay within CpbSize / BitRate"
        );
        let rate = i128::from(self.bit_rate);
        let d = self.secs(i128::from(self.initial_bits), rate);
        let tc = self.secs(i128::from(self.fps_den), i128::from(self.fps_num));
        let tr = |n: usize| T(d.0 + n as i128 * tc.0);
        let mut tai = Vec::with_capacity(bits.len());
        let mut taf_prev = T(0);
        for (n, &b) in bits.iter().enumerate() {
            let start = if n == 0 { T(0) } else { taf_prev.max(T(tr(n).0 - d.0)) };
            let taf = T(start.0 + self.secs(i128::from(b), rate).0);
            if taf > tr(n) {
                return Err(format!(
                    "CPB underflow at access unit {n}: {b} bits arrive {:.6} s after their removal",
                    (taf.0 - tr(n).0) as f64 / self.scale() as f64
                ));
            }
            tai.push(start);
            taf_prev = taf;
        }
        // Bits held just before each removal: what has arrived of units n, n + 1, ...
        for n in 0..bits.len() {
            let mut held: i128 = 0;
            for k in n..bits.len() {
                if tai[k] >= tr(n) {
                    break;
                }
                let arrived = (tr(n).0 - tai[k].0) * rate / self.scale();
                held += arrived.min(i128::from(bits[k]));
            }
            if held > i128::from(self.cpb_size) {
                return Err(format!("CPB overflow before removal {n}: {held} bits held"));
            }
        }
        Ok(())
    }
}
