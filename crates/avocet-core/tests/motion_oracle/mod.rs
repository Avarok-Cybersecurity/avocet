//! A model picture of P-slice macroblocks and an oracle for motion vector prediction written
//! from the clauses in terms of luma locations: 6.4.11.7 (neighbouring partitions), 6.4.12
//! (neighbouring locations, frame macroblocks), 6.4.8 (availability), 6.4.13.4 (partition
//! index from a location), 8.4.1.3, 8.4.1.3.1, 8.4.1.3.2 and 8.4.1.1. It shares nothing with
//! the encoder's 4x4-block implementation but the model's types.

#![allow(dead_code)]

use avocet_core::analysis::LevelCounts;
use avocet_core::analysis::decision::{InterPred, LumaMode, MbDecision};
use avocet_core::analysis::{Avail, MbCtx};
use avocet_core::inter::{Mv, Partition};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Intra,
    Skip(Mv),
    P {
        part: Partition,
        refs: [i8; 4],
        mvs: [Mv; 4],
    },
}

/// A picture of `w` x `h` macroblocks; `slice_start[a]` is the first address of a's slice.
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub mbs: Vec<Model>,
    pub slice_start: Vec<usize>,
}

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// Vectors from a small set, so that equal vectors and equal references are common.
    pub fn mv(&mut self) -> Mv {
        const V: [i16; 5] = [0, 1, -3, 8, -17];
        Mv::new(V[self.below(5) as usize], V[self.below(5) as usize])
    }
}

const PARTS: [Partition; 4] = [Partition::P16x16, Partition::P16x8, Partition::P8x16, Partition::P8x8];

impl Pic {
    pub fn random(rng: &mut Rng, w: usize, h: usize, refs: u64) -> Pic {
        let mut slice_start = Vec::new();
        let mut start = 0;
        for a in 0..w * h {
            // Slices are whole macroblock rows (design 2.5), which the neighbour window
            // (context row, left struct) relies on.
            if a > 0 && a % w == 0 && rng.below(3) == 0 {
                start = a;
            }
            slice_start.push(start);
        }
        let mbs = (0..w * h)
            .map(|_| match rng.below(6) {
                0 => Model::Intra,
                1 => Model::Skip(rng.mv()),
                _ => Model::P {
                    part: PARTS[rng.below(4) as usize],
                    refs: core::array::from_fn(|_| rng.below(refs) as i8),
                    mvs: core::array::from_fn(|_| rng.mv()),
                },
            })
            .collect();
        Pic { w, h, mbs, slice_start }
    }

    /// 6.4.8 with 6.4.12's neighbour addresses: inside the picture, not after the current
    /// macroblock, and in the same slice.
    fn available(&self, cur: usize, n: Option<usize>) -> Option<usize> {
        n.filter(|&n| n <= cur && self.slice_start[n] == self.slice_start[cur])
    }

    /// 6.4.12 for luma locations of frame macroblocks: (mbAddrN, xW, yW).
    fn locate(&self, cur: usize, xn: i32, yn: i32) -> Option<(usize, i32, i32)> {
        let (x, w) = (cur % self.w, self.w);
        let n = match (xn, yn) {
            (..0, ..0) => (x > 0).then(|| cur.checked_sub(w + 1)).flatten(),
            (..0, 0..=15) => (x > 0).then(|| cur - 1),
            (0..=15, ..0) => cur.checked_sub(w),
            (0..=15, 0..=15) => Some(cur),
            (16.., ..0) => (x + 1 < w).then(|| cur.checked_sub(w - 1)).flatten(),
            _ => None,
        };
        let n = self.available(cur, n)?;
        Some((n, xn.rem_euclid(16), yn.rem_euclid(16)))
    }
}

/// MbPartWidth/MbPartHeight of a partitioning (Table 7-13); P_Skip is 16x16.
fn part_size(p: Partition) -> (i32, i32) {
    match p {
        Partition::P16x16 => (16, 16),
        Partition::P16x8 => (16, 8),
        Partition::P8x16 => (8, 16),
        Partition::P8x8 => (8, 8),
    }
}

/// The motion data (refIdxL0, mvL0) of the partition of `m` covering (xW, yW) (6.4.13.4), as
/// 8.4.1.3.2 reads it: intra gives (-1, 0).
fn motion_at(m: &Model, xw: i32, yw: i32) -> (usize, i8, Mv) {
    match m {
        Model::Intra => (0, -1, Mv::ZERO),
        Model::Skip(mv) => (0, 0, *mv),
        Model::P { part, refs, mvs } => {
            let (pw, ph) = part_size(*part);
            let idx = ((16 / pw) * (yw / ph) + xw / pw) as usize;
            (idx, refs[idx], mvs[idx])
        }
    }
}

/// One neighbouring partition: `None` when not available.
pub type Nb = Option<(i8, Mv)>;

/// 6.4.11.7 with 8.4.1.3.2: neighbours A, B, C (C replaced by D when not available) of
/// partition `idx` of the current macroblock coded as `part` (`None`: P_Skip).
pub fn neighbours(pic: &Pic, cur: usize, part: Option<Partition>, idx: usize) -> [Nb; 3] {
    let (x, y) = match part {
        None | Some(Partition::P16x16) => (0, 0),
        Some(Partition::P16x8) => (0, 8 * idx as i32),
        Some(Partition::P8x16) => (8 * idx as i32, 0),
        Some(Partition::P8x8) => (8 * (idx % 2) as i32, 8 * (idx / 2) as i32),
    };
    let pred_part_width = match part {
        None => 16,
        Some(Partition::P8x8) => 8,
        Some(p) => part_size(p).0,
    };
    let get = |xd: i32, yd: i32| -> Nb {
        let (n, xw, yw) = pic.locate(cur, x + xd, y + yd)?;
        let (pidx, r, mv) = motion_at(&pic.mbs[n], xw, yw);
        if n == cur && pidx >= idx {
            return None; // not yet decoded
        }
        Some((r, mv))
    };
    let (a, b) = (get(-1, 0), get(0, -1));
    let c = get(pred_part_width, -1).or_else(|| get(-1, -1));
    [a, b, c]
}

fn median(a: i16, b: i16, c: i16) -> i16 {
    let mut v = [a, b, c];
    v.sort();
    v[1]
}

/// 8.4.1.3 and 8.4.1.3.1.
pub fn mvp(pic: &Pic, cur: usize, part: Option<Partition>, idx: usize, ref_idx: i8) -> Mv {
    let n = neighbours(pic, cur, part, idx);
    let val = |k: usize| n[k].unwrap_or((-1, Mv::ZERO));
    let (a, mut b, mut c) = (val(0), val(1), val(2));
    match (part, idx) {
        (Some(Partition::P16x8), 0) if b.0 == ref_idx => return b.1,
        (Some(Partition::P16x8), 1) if a.0 == ref_idx => return a.1,
        (Some(Partition::P8x16), 0) if a.0 == ref_idx => return a.1,
        (Some(Partition::P8x16), 1) if c.0 == ref_idx => return c.1,
        _ => {}
    }
    if n[1].is_none() && n[2].is_none() && n[0].is_some() {
        b = a;
        c = a;
    }
    let equal: Vec<(i8, Mv)> = [a, b, c].into_iter().filter(|m| m.0 == ref_idx).collect();
    if equal.len() == 1 {
        return equal[0].1;
    }
    Mv::new(median(a.1.x, b.1.x, c.1.x), median(a.1.y, b.1.y, c.1.y))
}

/// 8.4.1.1: the P_Skip vector of macroblock `cur`.
pub fn skip_mv(pic: &Pic, cur: usize) -> Mv {
    let n = neighbours(pic, cur, None, 0);
    let zero_into_0 = |m: Nb| m == Some((0, Mv::ZERO));
    if n[0].is_none() || n[1].is_none() || zero_into_0(n[0]) || zero_into_0(n[1]) {
        return Mv::ZERO;
    }
    mvp(pic, cur, None, 0, 0)
}

/// The encoder's decision record for a model macroblock (residual all zero).
pub fn decision(m: &Model) -> MbDecision {
    let luma_mode = match *m {
        Model::Intra => LumaMode::I16x16 { mode: 2 },
        Model::Skip(mv) => LumaMode::PSkip { mv },
        Model::P { part, refs, mvs } => LumaMode::Inter(InterPred {
            part,
            ref_idx: refs.map(|r| r as u8),
            mv: mvs,
            mvd: [Mv::ZERO; 4],
        }),
    };
    MbDecision {
        luma_mode,
        chroma_mode: 0,
        qp: 26,
        luma_dc: [0; 16],
        luma: [[0; 16]; 16],
        chroma_dc: [[0; 4]; 2],
        chroma_ac: [[[0; 16]; 4]; 2],
        counts: LevelCounts::default(),
    }
}

/// The encoder's context of macroblock `cur` (availability as `MbCtx::new` derives it is
/// what is under test, so it is built here from the model's slices).
pub fn ctx(pic: &Pic, cur: usize) -> MbCtx {
    let w = pic.w;
    let ok = |n: Option<usize>| pic.available(cur, n).is_some();
    let x = cur % w;
    MbCtx {
        addr: cur,
        mb_x: x,
        mb_y: cur / w,
        mb_width: w,
        qp: 26,
        slice: 0,
        avail: Avail {
            a: x > 0 && ok(Some(cur - 1)),
            b: ok(cur.checked_sub(w)),
            c: x + 1 < w && ok(cur.checked_sub(w - 1)),
            d: x > 0 && ok(cur.checked_sub(w + 1)),
        },
    }
}
