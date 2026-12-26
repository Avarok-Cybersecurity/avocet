//! Sums over a source picture, taken once when the picture is made and read wherever they
//! are needed: by adaptive quantisation (each macroblock's luma energy) and by the weights of
//! explicit weighted prediction (each plane's mean and spread, of the picture and of its
//! reference's source). One line-major pass, so every line is loaded once.

use crate::frame::{Picture, Plane};
use alloc::vec;
use alloc::vec::Vec;

/// Sample count, sum and sum of squares of one plane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaneSums {
    pub n: u64,
    pub sum: u64,
    pub squares: u64,
}

/// Sum and sum of squares of each macroblock's 256 luma samples, in raster order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LumaSums {
    pub mbs: Vec<[u32; 2]>,
}

impl LumaSums {
    /// The sums of a luma plane of whole macroblocks.
    pub fn of(luma: &Plane) -> LumaSums {
        let mb_width = luma.width() / 16;
        let mut mbs = vec![[0u32; 2]; mb_width * (luma.height() / 16)];
        for (y, line) in luma.data().chunks_exact(luma.width()).enumerate() {
            add_line(&mut mbs[mb_width * (y / 16)..][..mb_width], line);
        }
        LumaSums { mbs }
    }

    /// The luma plane's sums, from its macroblocks'.
    fn plane(&self) -> PlaneSums {
        self.mbs.iter().fold(PlaneSums::default(), |p, &[s, q]| PlaneSums {
            n: p.n + 256,
            sum: p.sum + u64::from(s),
            squares: p.squares + u64::from(q),
        })
    }
}

/// Adds one line of luma to the sums of the macroblocks it crosses. u32 suffices: a macroblock
/// sums to at most 256 * 255^2.
///
/// Sixteen samples at a time in lanes that halve step by step. A plain sum of sixteen squares
/// is unrolled before the vectoriser sees it, and compiled to a scalar multiply per sample.
/// Not inlined, so that the module checks can find it.
#[inline(never)]
fn add_line(row: &mut [[u32; 2]], line: &[u8]) {
    for (acc, samples) in row.iter_mut().zip(line.as_chunks::<16>().0) {
        // 255^2 fits u16.
        let v = samples.map(u16::from);
        let squares = v.map(|v| v * v);
        let sum: [u16; 8] = core::array::from_fn(|k| v[k] + v[k + 8]);
        let sum: [u16; 4] = core::array::from_fn(|k| sum[k] + sum[k + 4]);
        let q: [u32; 8] = core::array::from_fn(|k| u32::from(squares[k]) + u32::from(squares[k + 8]));
        let q: [u32; 4] = core::array::from_fn(|k| q[k] + q[k + 4]);
        acc[0] += sum.iter().map(|&s| u32::from(s)).sum::<u32>();
        acc[1] += q.iter().sum::<u32>();
    }
}

/// The sums of one source picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSummary {
    pub luma: LumaSums,
    /// Y, Cb, Cr.
    pub planes: [PlaneSums; 3],
}

impl SourceSummary {
    pub fn of(pic: &Picture) -> SourceSummary {
        let luma = LumaSums::of(&pic.y);
        let planes = [luma.plane(), chroma(&pic.cb), chroma(&pic.cr)];
        SourceSummary { luma, planes }
    }
}

/// A plane's sums in runs short enough for u32 lanes (4096 · 255² < 2^32).
fn chroma(p: &Plane) -> PlaneSums {
    p.data().chunks(4096).fold(PlaneSums::default(), |acc, run| {
        let sum = run.iter().map(|&v| u32::from(v)).sum::<u32>();
        let squares = run.iter().map(|&v| u32::from(v) * u32::from(v)).sum::<u32>();
        PlaneSums {
            n: acc.n + run.len() as u64,
            sum: acc.sum + u64::from(sum),
            squares: acc.squares + u64::from(squares),
        }
    })
}
