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
        let width = luma.width();
        let mbs = luma
            .data()
            .chunks_exact(16 * width)
            .flat_map(|band| (0..width / 16).map(move |mx| mb_sums(band, width, 16 * mx)))
            .collect();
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

/// Sum and sum of squares of the macroblock at column `x` of a band of 16 lines of `width`.
/// The sixteen columns stay in lanes over the lines and are added up once: sums in u16 (at
/// most 16 * 255), squares two columns per u32 lane (at most 32 * 255^2), each a pair of
/// products that fit 16 bits added, which is one multiply-add instruction where there is one.
/// Not inlined, so that the module checks can find it.
#[inline(never)]
#[allow(clippy::needless_range_loop, reason = "lanes by index, which vectorise")]
fn mb_sums(band: &[u8], width: usize, x: usize) -> [u32; 2] {
    let (mut sum, mut squares) = ([0u16; 16], [0i32; 8]);
    for line in band.chunks_exact(width) {
        let v: &[u8; 16] = line[x..x + 16].try_into().expect("16 samples");
        for k in 0..16 {
            sum[k] += u16::from(v[k]);
        }
        for k in 0..8 {
            let (a, b) = (i32::from(v[2 * k]), i32::from(v[2 * k + 1]));
            squares[k] += a * a + b * b;
        }
    }
    [
        sum.iter().map(|&s| u32::from(s)).sum(),
        squares.iter().sum::<i32>() as u32,
    ]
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
