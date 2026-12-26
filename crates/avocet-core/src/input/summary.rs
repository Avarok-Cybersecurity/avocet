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
        let (width, mb_width) = (luma.width(), luma.width() / 16);
        let mut mbs = Vec::with_capacity(mb_width * (luma.height() / 16));
        // Per column over the 16 lines of a macroblock row, then per macroblock: element-wise
        // work on whole lines, which vectorises, and one reduction per macroblock.
        let (mut sum, mut squares) = (vec![0u32; width], vec![0u32; width]);
        for band in luma.data().chunks_exact(16 * width) {
            sum.fill(0);
            squares.fill(0);
            for line in band.chunks_exact(width) {
                add_line(&mut sum, &mut squares, line);
            }
            let columns = |v: &[u32]| {
                v.as_chunks::<16>()
                    .0
                    .iter()
                    .map(|c| c.iter().sum::<u32>())
                    .collect::<Vec<_>>()
            };
            mbs.extend(columns(&sum).into_iter().zip(columns(&squares)).map(|(s, q)| [s, q]));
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

/// Adds one line of luma to the column sums. u32 suffices: a macroblock sums to at most
/// 256 * 255^2. Not inlined, so that the module checks can find it.
#[inline(never)]
fn add_line(sum: &mut [u32], squares: &mut [u32], line: &[u8]) {
    for ((s, q), &v) in sum.iter_mut().zip(squares.iter_mut()).zip(line) {
        // 255^2 fits u16, so the multiply is a 16-bit one.
        let v = u16::from(v);
        *s += u32::from(v);
        *q += u32::from(v * v);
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
