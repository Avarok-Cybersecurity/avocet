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
    fn add(self, o: Lanes) -> Lanes {
        Lanes(core::array::from_fn(|k| self.0[k] + o.0[k]))
    }
}

impl Sub for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn sub(self, o: Lanes) -> Lanes {
        Lanes(core::array::from_fn(|k| self.0[k] - o.0[k]))
    }
}

impl Mul<i32> for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn mul(self, c: i32) -> Lanes {
        Lanes(self.0.map(|v| v * c))
    }
}

impl Shr<i32> for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn shr(self, s: i32) -> Lanes {
        Lanes(self.0.map(|v| v >> s))
    }
}

/// The element type of a one-dimensional 8-point transform written once for scalars or lanes.
pub trait Elem:
    Copy + Add<Output = Self> + Sub<Output = Self> + Mul<i32, Output = Self> + Shr<i32, Output = Self>
{
}

impl Elem for Lanes {}

/// The rows of a raster 8x8 block as lanes.
#[inline(always)]
pub fn rows(x: &[i32; 64]) -> [Lanes; 8] {
    core::array::from_fn(|i| Lanes(core::array::from_fn(|j| x[8 * i + j])))
}

/// The transpose: lane j of row i becomes lane i of row j.
#[inline(always)]
pub fn transpose(v: [Lanes; 8]) -> [Lanes; 8] {
    core::array::from_fn(|j| Lanes(core::array::from_fn(|i| v[i].0[j])))
}

/// A raster 8x8 block from its rows.
#[inline(always)]
pub fn raster(v: [Lanes; 8]) -> [i32; 64] {
    core::array::from_fn(|k| v[k / 8].0[k % 8])
}
