//! Prediction with AV1's regular 8-tap filter (7.11.3.4, one reference, 8 bit). Its outer two taps
//! are zero, so six are computed. One fraction zero: one pass; both: a copy.

use crate::generated::tables::SUBPEL_FILTERS;
use crate::lanes::{Taps, V16, filter_h, filter_v, filter_v16};

/// The regular filter's sixteen fractions.
pub struct Filters([Taps; 16]);

/// Where a block's prediction starts: the whole sample `at` in a plane, and the fractions in
/// sixteenths of a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub at: usize,
    pub x: usize,
    pub y: usize,
}

impl Default for Filters {
    fn default() -> Filters {
        Filters(SUBPEL_FILTERS[0].each_ref().map(Taps::new))
    }
}

/// Sixteen samples from `at`.
#[inline(always)]
fn row(p: &[u8], at: usize) -> &[u8; 16] {
    p[at..]
        .first_chunk()
        .expect("the border holds every sample a filter reads")
}

impl Filters {
    /// `H` rows of sixteen samples, columns 0..8 from `a` and 8..16 from `b` (two planes, or two
    /// halves of one), both starting at `s.at`.
    #[inline(always)]
    fn rows<const H: usize>(&self, a: &[u8], b: &[u8], stride: usize, s: Source) -> [V16; H] {
        let across = |at: usize| filter_h(row(a, at - 2), row(b, at - 2), &self.0[s.x]);
        match (s.x, s.y) {
            (0, 0) => core::array::from_fn(|y| V16::load_u8x2(row(a, s.at + y * stride), row(b, s.at + y * stride))),
            // Round2 by 3, then by 11 of 128 times it: by 4 of it.
            (_, 0) => core::array::from_fn(|y| across(s.at + y * stride).add(V16::splat(8)).shr::<4>()),
            (0, _) => core::array::from_fn(|y| {
                let r = core::array::from_fn(|t| {
                    let at = s.at + (y + t) * stride - 2 * stride;
                    (&row(a, at)[..], &row(b, at)[..])
                });
                filter_v(r, &self.0[s.y])
            }),
            _ => {
                // Rows -2..H + 3; the five more than H are why 16 is the most.
                let r: [V16; 21] = core::array::from_fn(|t| {
                    if t < H + 5 {
                        across(s.at + t * stride - 2 * stride)
                    } else {
                        V16::splat(0)
                    }
                });
                core::array::from_fn(|y| {
                    filter_v16([r[y], r[y + 1], r[y + 2], r[y + 3], r[y + 4], r[y + 5]], &self.0[s.y])
                })
            }
        }
    }

    /// A 16x16 luma block, rows 16 apart.
    pub fn luma16(&self, plane: &[u8], stride: usize, s: Source, out: &mut [u8; 256]) {
        let half = &plane[8..];
        for (v, d) in self
            .rows::<16>(plane, half, stride, s)
            .into_iter()
            .zip(out.as_chunks_mut::<16>().0)
        {
            v.store_u8(d);
        }
    }

    /// The 8x8 blocks of both chroma planes, rows 8 apart.
    pub fn chroma8(&self, cb: &[u8], cr: &[u8], stride: usize, s: Source, out: &mut [[u8; 64]; 2]) {
        let [u, v] = out;
        let rows = self.rows::<8>(cb, cr, stride, s).into_iter();
        for ((r, u), v) in rows.zip(u.as_chunks_mut::<8>().0).zip(v.as_chunks_mut::<8>().0) {
            r.store_u8x2(u, v);
        }
    }
}
