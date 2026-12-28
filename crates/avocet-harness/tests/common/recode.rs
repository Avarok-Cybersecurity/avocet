//! A schedule that codes two in three inter macroblocks again with the 8x8 transform
//! (inter_transform8.rs), as no decision of the encoder does yet.

use avocet_core::analysis::{
    AnalysisParams, LumaMode, MbHead, MbPixels, MbRecord, MbState, NbRow, TransformSize, inter_code,
};
use avocet_core::encoder::{CodedSlice, PictureJob, Schedule, Sequential, split_slices};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::chroma_mc::predict_chroma;
use avocet_core::inter::interp::predict_luma;
use avocet_core::inter::{Area, BlockMotion};
use avocet_core::kernels::Kernels;
use avocet_core::params::Metric;
use avocet_core::ratecontrol::{FrameCost, LowRes};
use avocet_core::transform::bypass::COEFF_MAX;
use avocet_core::transform::scale::chroma_qp;

/// What the streams held, so that a cell that codes nothing with 8x8 cannot pass as proof.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    pub p16x16: usize,
    pub p_parts: usize,
    pub b: usize,
    pub direct: usize,
    pub skips: usize,
}

pub struct Recode {
    kernels: Kernels,
    /// The last two pictures that references are made of, the older first.
    refs: [Option<RefPicture>; 2],
    pub seen: Seen,
}

fn is_b(h: &MbHead) -> bool {
    matches!(h.luma_mode, LumaMode::BInter(_) | LumaMode::BDirect { .. })
}

/// The prediction of 8x8 quadrant `q` of the macroblock at (x0, y0) from one list.
fn quadrant(r: &RefPicture, m: BlockMotion, (x0, y0): (usize, usize), q: usize, k: &Kernels, out: &mut MbPixels) {
    let (qx, qy) = (q % 2, q / 2);
    let area = |s: usize| Area {
        x: ((x0 + 8 * qx) / s) as isize,
        y: ((y0 + 8 * qy) / s) as isize,
        w: 8 / s,
        h: 8 / s,
    };
    predict_luma(r, area(1), m.mv, &mut out.y[128 * qy + 8 * qx..], 16, k);
    predict_chroma(&r.cb, area(2), m.mv, &mut out.cb[32 * qy + 4 * qx..], 8, k);
    predict_chroma(&r.cr, area(2), m.mv, &mut out.cr[32 * qy + 4 * qx..], 8, k);
}

impl Recode {
    pub fn new() -> Recode {
        Recode {
            kernels: Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
            refs: [None, None],
            seen: Seen::default(),
        }
    }

    /// The prediction of inter macroblock `h` (8.4.2; no weights): the lists' average where
    /// a quadrant uses both.
    fn predict(&self, h: &MbHead, at: (usize, usize)) -> MbPixels {
        let newest = self.refs[1].as_ref().expect("a P or B picture has a reference");
        let l0 = if is_b(h) {
            self.refs[0].as_ref().expect("a B picture has two")
        } else {
            newest
        };
        let mut by_list = [MbPixels::ZERO, MbPixels::ZERO];
        for (q, m) in MbRecord::of(h, true).motion.into_iter().enumerate() {
            let used = [(l0, m.l0), (newest, m.l1)].map(|(r, m)| (m.ref_idx >= 0).then_some((r, m)));
            for (l, out) in by_list.iter_mut().enumerate() {
                // A list the quadrant does not use repeats the other: their average is it.
                let (r, m) = used[l].or(used[1 - l]).expect("an inter quadrant uses a list");
                quadrant(r, m, at, q, &self.kernels, out);
            }
        }
        let avg = |a: &mut [u8], b: &[u8]| {
            for (a, &b) in a.iter_mut().zip(b) {
                *a = ((u16::from(*a) + u16::from(b) + 1) >> 1) as u8;
            }
        };
        let [mut out, other] = by_list;
        avg(&mut out.y, &other.y);
        avg(&mut out.cb, &other.cb);
        avg(&mut out.cr, &other.cr);
        out
    }

    /// Codes the macroblock again with the 8x8 transform. The samples it had stand in for the
    /// source: they differ from the prediction by a residual of the same size.
    fn recode(&mut self, mb: &mut MbState, at: (usize, usize)) {
        let ap = AnalysisParams {
            intra4x4: false,
            transform_8x8_mode: true,
            intra8x8: false,
            inter8x8: false,
            intra_nxn_inter: false,
            metric: Metric::Satd,
            rd: None,
            chroma_qp_offset: 0,
            max_level: COEFF_MAX,
            transform_bypass: false,
            kernels: self.kernels,
        };
        assert!(TransformSize::may_be_8x8(&mb.head.luma_mode, &ap));
        let src = core::mem::replace(&mut mb.recon, self.predict(&mb.head, at));
        let qp = mb.head.qp;
        inter_code::code(&src, qp, chroma_qp(qp, 0), &ap, TransformSize::T8x8, mb);
        let n = usize::from(mb.head.inter_8x8);
        match &mb.head.luma_mode {
            LumaMode::Inter(p) if p.part.count() == 1 => self.seen.p16x16 += n,
            LumaMode::Inter(_) => self.seen.p_parts += n,
            LumaMode::BInter(_) => self.seen.b += n,
            _ => self.seen.direct += n,
        }
    }
}

impl Schedule for Recode {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, records: &mut [MbRecord]) -> Vec<CodedSlice> {
        let (spans, mut coded, mut b) = (job.slices(), Vec::new(), false);
        for (si, part) in split_slices(spans, records).into_iter().enumerate() {
            let (mut row, mut mb) = (NbRow::new(job.geometry().mb_width()), MbState::new());
            let mut coder = job.slice_coder(si);
            for (i, record) in part.iter_mut().enumerate() {
                let ctx = job.mb_ctx(si, spans[si].first_mb + i);
                job.analyse(&ctx, recon, &row.window(&ctx), &mut mb);
                b |= is_b(&mb.head);
                if !mb.head.is_intra() && !mb.head.is_skip() && !ctx.addr.is_multiple_of(3) {
                    self.recode(&mut mb, (16 * ctx.mb_x, 16 * ctx.mb_y));
                }
                self.seen.skips += usize::from(mb.head.is_skip());
                // 7.3.5 has the flag only where luma levels follow.
                let coded = !mb.head.is_skip() && mb.head.cbp_luma() != 0;
                assert!(coded || !mb.head.inter_8x8, "{:?}", mb.head);
                job.store(recon, &ctx, &mb.recon);
                let entries = coder.code(&ctx, &row.window(&ctx), &mut mb);
                row.store(ctx.mb_x, &entries);
                *record = job.record(&mb.head);
            }
            coded.push(coder.finish());
        }
        job.deblock_picture(recon, records);
        if !b {
            self.refs.swap(0, 1);
            self.refs[1] = Some(RefPicture::new(recon, 0, 0));
        }
        coded
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>, k: &Kernels) {
        Sequential.half_planes(r, scratch, k);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        Sequential.frame_cost(cur, prev, k)
    }
}
