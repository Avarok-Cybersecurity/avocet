//! The coded picture buffer of the VBV, modelled exactly as Annex C's hypothetical reference
//! decoder with cbr_flag 0 (C.1.1, C.1.2): access unit n starts to arrive at
//! tai(n) = Max(taf(n − 1), tr,n(n) − D) (C-3, C-5), arrives at BitRate (C-6), and is
//! removed at tr,n(n) = D + n / fps (C-7, C-9), where D = initial fullness / BitRate is the
//! initial_cpb_removal_delay. The CPB underflows if taf(n) > tr,n(n) and overflows if it
//! holds more than CpbSize bits (C.3); with D ≤ CpbSize / BitRate no access unit can
//! overflow it, so only the underflow has to be prevented. Arithmetic is exact: time is
//! counted in units of 1 / (BitRate · fps_num) seconds.

use crate::params::{Fps, Vbv, VbvInit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cpb {
    size_bits: u64,
    /// fps_num: the time one bit takes to arrive.
    bit_time: u128,
    /// BitRate · fps_den: the time between two removals.
    period: u128,
    /// D, in time units.
    delay: u128,
    /// Access units committed so far.
    n: u128,
    /// taf of the last committed access unit.
    last_final_arrival: u128,
}

impl Cpb {
    pub fn new(vbv: Vbv, init: VbvInit, fps: Fps) -> Cpb {
        let rate = u128::from(vbv.maxrate_kbps) * 1000;
        let size_bits = u64::from(vbv.bufsize_kbit) * 1000;
        let init_bits = match init {
            VbvInit::Permille(p) => size_bits * u64::from(p) / 1000,
            VbvInit::Kbit(k) => (u64::from(k) * 1000).min(size_bits),
        };
        let bit_time = u128::from(fps.num);
        Cpb {
            size_bits,
            bit_time,
            period: rate * u128::from(fps.den),
            delay: u128::from(init_bits) * bit_time,
            n: 0,
            last_final_arrival: 0,
        }
    }

    pub fn size_bits(&self) -> u64 {
        self.size_bits
    }

    /// The bits that arrive per frame period at the maximum rate.
    pub fn bits_per_frame(&self) -> u64 {
        (self.period / self.bit_time) as u64
    }

    /// The initial fullness, which is also the most the buffer can hold for one frame.
    pub fn initial_bits(&self) -> u64 {
        (self.delay / self.bit_time) as u64
    }

    fn removal(&self) -> u128 {
        self.delay + self.n * self.period
    }

    fn initial_arrival(&self) -> u128 {
        self.last_final_arrival.max(self.removal() - self.delay)
    }

    /// The most bits the next access unit may have without underflowing the CPB (0 once an
    /// earlier unit has underflowed it so far that this one is due before it can start).
    pub fn available_bits(&self) -> u64 {
        (self.removal().saturating_sub(self.initial_arrival()) / self.bit_time) as u64
    }

    /// Adds an access unit of `bits`; returns false if it underflowed the CPB.
    pub fn commit(&mut self, bits: u64) -> bool {
        let fits = bits <= self.available_bits();
        self.last_final_arrival = self.initial_arrival() + u128::from(bits) * self.bit_time;
        self.n += 1;
        fits
    }
}
