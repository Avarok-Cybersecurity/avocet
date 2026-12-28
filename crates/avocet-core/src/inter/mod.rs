//! Inter prediction: half-sample planes and quarter-sample luma prediction (8.4.2.2.1),
//! chroma prediction (8.4.2.2.2), motion vector prediction (8.4.1.3), the P_Skip motion
//! vector (8.4.1.1), and the motion search that chooses vectors.

pub mod chroma_mc;
pub mod direct;
pub mod interp;
pub mod mvpred;
pub mod refine;
pub mod search;
pub mod skip;
pub mod weight;

/// A luma motion vector in quarter samples (mvL0[0], mvL0[1]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mv {
    pub x: i16,
    pub y: i16,
}

impl Mv {
    pub const ZERO: Mv = Mv { x: 0, y: 0 };

    pub const fn new(x: i16, y: i16) -> Mv {
        Mv { x, y }
    }
}

impl core::ops::Sub for Mv {
    type Output = Mv;

    fn sub(self, o: Mv) -> Mv {
        Mv::new(self.x - o.x, self.y - o.y)
    }
}

/// A block of a picture: top-left sample (x, y) and size, in samples of its plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: isize,
    pub y: isize,
    pub w: usize,
    pub h: usize,
}

/// The list-0 motion of one 4x4 luma block: refIdxL0 (-1 when the block is not inter
/// predicted, predFlagL0 0) and mvL0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockMotion {
    pub ref_idx: i8,
    pub mv: Mv,
}

impl BlockMotion {
    /// The motion data of 8.4.1.3.2 for an intra block: refIdx -1 and a zero vector.
    pub const INTRA: BlockMotion = BlockMotion {
        ref_idx: -1,
        mv: Mv::ZERO,
    };
}

/// The motion of a block of a B macroblock in both lists (refIdx -1: the list is not used,
/// predFlagLX 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BiMotion {
    pub l0: BlockMotion,
    pub l1: BlockMotion,
}

impl BiMotion {
    pub const INTRA: BiMotion = BiMotion {
        l0: BlockMotion::INTRA,
        l1: BlockMotion::INTRA,
    };

    /// The motion of list `list` (0 or 1).
    pub fn list(&self, list: usize) -> BlockMotion {
        if list == 0 { self.l0 } else { self.l1 }
    }
}

/// The P macroblock partitionings coded here (Table 7-13; P8x8 uses P_L0_8x8 only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Partition {
    P16x16,
    P16x8,
    P8x16,
    P8x8,
}

/// A rectangle of a macroblock in 4x4-block units: column, row, width, height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Partition {
    pub const fn count(self) -> usize {
        match self {
            Partition::P16x16 => 1,
            Partition::P16x8 | Partition::P8x16 => 2,
            Partition::P8x8 => 4,
        }
    }

    /// The rectangle of partition `idx` (mbPartIdx; 6.4.2.1).
    pub const fn rect(self, idx: usize) -> PartRect {
        let (x, y, w, h) = match self {
            Partition::P16x16 => (0, 0, 4, 4),
            Partition::P16x8 => (0, 2 * idx, 4, 2),
            Partition::P8x16 => (2 * idx, 0, 2, 4),
            Partition::P8x8 => (2 * (idx % 2), 2 * (idx / 2), 2, 2),
        };
        PartRect { x, y, w, h }
    }

    /// The partition covering 4x4 block (bx, by).
    pub const fn part_of(self, bx: usize, by: usize) -> usize {
        match self {
            Partition::P16x16 => 0,
            Partition::P16x8 => by / 2,
            Partition::P8x16 => bx / 2,
            Partition::P8x8 => 2 * (by / 2) + bx / 2,
        }
    }
}

/// The vector range a stream may use: horizontal [-2048, 2047.75] samples (A.3.1) and
/// vertical [-MaxVmvR, MaxVmvR - 0.25] (Table A-1), in quarter samples, inclusive; and no
/// further down than `MAX_DOWN_REACH` samples (design 20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MvLimits {
    pub x: (i16, i16),
    pub y: (i16, i16),
}

/// The furthest down a vector points, in whole samples (it is at most this minus a quarter).
/// A picture's macroblock row r then reads its references only down to a row fixed by the
/// parameters (`ref_rows_needed`), so pictures can be coded while their references are still
/// being constructed, and the stream does not depend on how many are (decision D2). Upwards
/// the level's limit holds. Chosen so that it binds on none of the four test clips (design 20).
pub const MAX_DOWN_REACH: i16 = 64;

impl MvLimits {
    pub fn for_level(max_vmvr: u32) -> MvLimits {
        // Level 6 and up: -32768, whose opposite does not fit.
        let v = 4 * max_vmvr as i32;
        MvLimits {
            x: (-8192, 8191),
            y: (
                i16::try_from(-v).expect("MaxVmvR fits i16 quarter samples"),
                (v - 1).min(4 * i32::from(MAX_DOWN_REACH) - 1) as i16,
            ),
        }
    }

    pub fn contains(&self, mv: Mv) -> bool {
        (self.x.0..=self.x.1).contains(&mv.x) && (self.y.0..=self.y.1).contains(&mv.y)
    }
}

/// How many macroblock rows of a reference picture (of `mb_rows`) must be final, with their
/// half-sample planes and chroma, before macroblock row `r` of a picture predicting from it
/// can be analysed; `mb_rows` means the whole picture, borders included. The lowest luma
/// sample read is in row 16r + 15 + (MAX_DOWN_REACH - 1) + 1 (the second tap of a quarter
/// position), the lowest chroma sample in row 8r + 7 + floor((4 MAX_DOWN_REACH - 1) / 8) + 1.
pub fn ref_rows_needed(r: usize, mb_rows: usize) -> usize {
    let reach = MAX_DOWN_REACH as usize;
    let luma = (16 * r + 15 + reach) / 16 + 1;
    let chroma = (8 * r + 8 + (4 * reach - 1) / 8) / 8 + 1;
    luma.max(chroma).min(mb_rows)
}
