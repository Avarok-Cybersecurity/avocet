//! Macroblock states as fixtures: built from levels in coding order (7.3.5.3), which is how
//! the tests state them, and the states a coded picture went through.

use avocet_core::analysis::{LumaMode, MbHead, MbRecord, MbState, NbRow};
use avocet_core::encoder::{CodedSlice, PictureJob, Schedule, Sequential, split_slices};
use avocet_core::entropy::Block;
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::{BiMotion, BlockMotion};
use avocet_core::kernels::Kernels;
use avocet_core::ratecontrol::{FrameCost, LowRes};
use avocet_core::transform::scan::{ORDER4, ORDER8X4};

/// Levels in coding order. An Intra_16x16 or chroma AC list's entry 0 is not a level (its
/// DC is in the DC lists); with the 8x8 transform `luma[4 * b8 + k]` is list `k` of the
/// interleaved 4x4 lists of 8x8 block `b8` (7.3.5.3.1).
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub luma_dc: [i32; 16],
    pub luma: [[i32; 16]; 16],
    pub chroma_dc: [[i32; 4]; 2],
    pub chroma_ac: [[[i32; 16]; 4]; 2],
}

fn small(v: i32) -> i16 {
    v.try_into().expect("a level of 16 bits")
}

fn sig(list: &[i32]) -> u16 {
    list.iter().enumerate().fold(0, |m, (k, &v)| m | u16::from(v != 0) << k)
}

/// The state of a macroblock with these levels. What the map does not name holds 77: no
/// reader may look at it.
pub fn state(luma_mode: LumaMode, chroma_mode: u8, qp: u8, lists: &Lists) -> MbState {
    let mut s = MbState::new();
    s.head = MbHead::new(luma_mode, chroma_mode, qp);
    let (map, l) = (&mut s.head.map, &mut s.levels);
    let put = |to: &mut [i16], order: &[u8], list: &[i32]| {
        for (&at, &v) in order.iter().zip(list) {
            to[usize::from(at)] = if v == 0 { 77 } else { small(v) };
        }
        sig(list)
    };
    for (b, list) in lists.luma.iter().enumerate() {
        map.luma[b] = if matches!(luma_mode, LumaMode::I8x8 { .. }) {
            let at = 64 * (b / 4);
            put(&mut l.luma.as_flattened_mut()[at..at + 64], &ORDER8X4[b % 4], list)
        } else {
            put(&mut l.luma[b], &ORDER4, list)
        };
    }
    for (b, list) in lists.chroma_ac.as_flattened().iter().enumerate() {
        map.chroma[b] = put(&mut l.chroma[b], &ORDER4, list);
    }
    map.luma_dc = put(&mut l.luma_dc, &ORDER4, &lists.luma_dc);
    for (c, dc) in lists.chroma_dc.iter().enumerate() {
        map.chroma_dc[c] = put(&mut l.chroma_dc[c], &[0, 1, 2, 3], dc) as u8;
    }
    s
}

/// The motion of 4x4 block (bx, by) in both lists (list 1 unused outside B pictures).
pub fn bi_motion(d: &MbHead, bx: usize, by: usize) -> BiMotion {
    let l0 = |l0| BiMotion {
        l0,
        l1: BlockMotion::INTRA,
    };
    match &d.luma_mode {
        LumaMode::I16x16 { .. } | LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } => BiMotion::INTRA,
        LumaMode::PSkip { mv } => l0(BlockMotion { ref_idx: 0, mv: *mv }),
        LumaMode::Inter(p) => {
            let k = p.part.part_of(bx, by);
            l0(BlockMotion {
                ref_idx: p.ref_idx[k] as i8,
                mv: p.mv[k],
            })
        }
        LumaMode::BDirect { motion, .. } => motion[2 * (by / 2) + bx / 2],
        LumaMode::BInter(p) => p.motion,
    }
}

/// A macroblock without levels.
pub fn head(luma_mode: LumaMode) -> MbHead {
    MbHead::new(luma_mode, 0, 26)
}

/// The identity order of `n` levels.
const IDENTITY: [u8; 64] = {
    let mut out = [0; 64];
    let mut n = 0;
    while n < 64 {
        out[n] = n as u8;
        n += 1;
    }
    out
};

/// Hands `f` the residual block with levels `coeffs` in coding order, those it does not
/// name set to 77.
pub fn with_block<T>(coeffs: &[i32], f: impl FnOnce(Block) -> T) -> T {
    let levels: Vec<i16> = coeffs.iter().map(|&v| if v == 0 { 77 } else { small(v) }).collect();
    let sig = coeffs.iter().enumerate();
    f(Block {
        levels: &levels,
        order: &IDENTITY[..coeffs.len()],
        sig: sig.fold(0, |m, (k, &v)| m | u64::from(v != 0) << k),
    })
}

/// `Sequential`, keeping the head of every macroblock of every picture: each picture is
/// coded by `Sequential`, then once more macroblock by macroblock as `code_slice` does,
/// which must give the same slices, records and samples.
#[derive(Default)]
pub struct Recorder(pub Vec<Vec<MbHead>>);

impl Schedule for Recorder {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, records: &mut [MbRecord]) -> Vec<CodedSlice> {
        let coded = Sequential.code(job, recon, records);
        let (spans, mut heads) = (job.slices(), Vec::with_capacity(records.len()));
        let (mut again, mut mine, mut mb) = (Picture::new(job.geometry()), records.to_vec(), MbState::new());
        for (si, part) in split_slices(spans, &mut mine).into_iter().enumerate() {
            let (mut row, mut coder) = (NbRow::new(job.geometry().mb_width()), job.slice_coder(si));
            for (i, record) in part.iter_mut().enumerate() {
                let ctx = job.mb_ctx(si, spans[si].first_mb + i);
                job.analyse(&ctx, &again, &row.window(&ctx), &mut mb);
                job.store(&mut again, &ctx, &mb.recon);
                let entries = coder.code(&ctx, &row.window(&ctx), &mut mb);
                row.store(ctx.mb_x, &entries);
                *record = MbRecord::of(&mb.head);
                heads.push(mb.head);
            }
            assert_eq!(coder.finish(), coded[si], "slice {si}");
        }
        assert_eq!(&mine[..], &records[..], "records");
        job.deblock_picture(&mut again, records);
        assert!(again == *recon, "samples");
        self.0.push(heads);
        coded
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>, k: &Kernels) {
        Sequential.half_planes(r, scratch, k);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        Sequential.frame_cost(cur, prev, k)
    }
}
