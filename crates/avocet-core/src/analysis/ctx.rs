//! Per-macroblock context: address, position, QP and neighbour availability (6.4.8, 6.4.9).

use crate::params::Geometry;

/// Availability of the neighbouring macroblocks A (left), B (above), C (above right) and
/// D (above left): inside the picture and in the current slice, which in raster order means
/// at or after the slice's first macroblock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Avail {
    pub a: bool,
    pub b: bool,
    pub c: bool,
    pub d: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbCtx {
    pub addr: usize,
    pub mb_x: usize,
    pub mb_y: usize,
    pub mb_width: usize,
    pub qp: u8,
    pub slice: usize,
    pub avail: Avail,
}

impl MbCtx {
    pub fn new(geo: &Geometry, addr: usize, slice_first_mb: usize, slice: usize, qp: u8) -> MbCtx {
        let w = geo.mb_width();
        let (mb_x, mb_y) = (addr % w, addr / w);
        let ok = |n: Option<usize>| n.is_some_and(|n| n >= slice_first_mb);
        let above = addr.checked_sub(w);
        let avail = Avail {
            a: mb_x > 0 && ok(addr.checked_sub(1)),
            b: ok(above),
            c: mb_x + 1 < w && ok(above.map(|n| n + 1)),
            d: mb_x > 0 && ok(above.and_then(|n| n.checked_sub(1))),
        };
        MbCtx {
            addr,
            mb_x,
            mb_y,
            mb_width: w,
            qp,
            slice,
            avail,
        }
    }
}
