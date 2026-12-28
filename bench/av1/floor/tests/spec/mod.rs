//! The specification's decoding processes, written as it states them: plain loops over plain
//! integers, sharing only its tables with the crate under test. Each test file uses a part.
#![allow(dead_code, reason = "each test file uses a part")]
#![allow(
    clippy::needless_range_loop,
    clippy::precedence,
    reason = "written as the specification writes it"
)]

pub mod coeffs;
pub mod deblock;
pub mod interp;
pub mod symbol;
pub mod transform;

/// A repeatable stream of numbers (xorshift).
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self, below: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 32) % u64::from(below)) as u32
    }

    /// From -v to v.
    pub fn signed(&mut self, v: i32) -> i32 {
        self.next(2 * v as u32 + 1) as i32 - v
    }
}
