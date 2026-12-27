//! Eight i32 lanes with element-wise arithmetic: a one-dimensional 8-point transform whose
//! operands are `Lanes`, each holding one row or column of an 8x8 block, transforms all eight
//! rows or columns at once (which LLVM keeps in vector registers). Exact: every operation is
//! the scalar one per lane.

use core::ops::{Add, Mul, Shr, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lanes(pub [i32; 8]);

impl Add for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn add(mut self, o: Lanes) -> Lanes {
        for k in 0..8 {
            self.0[k] += o.0[k];
        }
        self
    }
}

impl Sub for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn sub(mut self, o: Lanes) -> Lanes {
        for k in 0..8 {
            self.0[k] -= o.0[k];
        }
        self
    }
}

impl Mul<i32> for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn mul(mut self, c: i32) -> Lanes {
        for k in 0..8 {
            self.0[k] *= c;
        }
        self
    }
}

impl Shr<i32> for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn shr(mut self, s: i32) -> Lanes {
        for k in 0..8 {
            self.0[k] >>= s;
        }
        self
    }
}

/// The rows of a raster 8x8 block as lanes.
#[inline(always)]
pub fn rows(x: &[i32; 64]) -> [Lanes; 8] {
    let mut v = [Lanes([0; 8]); 8];
    for i in 0..8 {
        v[i].0.copy_from_slice(&x[8 * i..8 * i + 8]);
    }
    v
}

/// The transpose: lane j of row i becomes lane i of row j.
#[inline(always)]
pub fn transpose(v: [Lanes; 8]) -> [Lanes; 8] {
    let mut t = [Lanes([0; 8]); 8];
    for i in 0..8 {
        for j in 0..8 {
            t[j].0[i] = v[i].0[j];
        }
    }
    t
}

/// A raster 8x8 block from its rows.
#[inline(always)]
pub fn raster(v: [Lanes; 8]) -> [i32; 64] {
    let mut x = [0; 64];
    for i in 0..8 {
        x[8 * i..8 * i + 8].copy_from_slice(&v[i].0);
    }
    x
}
