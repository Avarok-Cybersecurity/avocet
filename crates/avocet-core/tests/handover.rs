//! The row hand-over (`RowSyntax`, `RowCoder`): a slice coded from rows analysed ahead of it
//! and handed over in buffers used before is the slice coded in one pass, for every picture
//! kind, both entropy coders, the 8x8 transform, lossless coding and several slices.

mod common;

use avocet_core::analysis::{LumaMode, MbEntries, MbHead, MbRecord, MbState, NbRow};
use avocet_core::encoder::{CodedSlice, PictureJob, RowCoder, RowSyntax, Schedule, Sequential};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::kernels::Kernels;
use avocet_core::params::{CabacInitIdc, Entropy, Fps, FrameSize, Params, Preset, RateControl};
use avocet_core::ratecontrol::{FrameCost, LowRes};
use std::num::NonZeroU16;

/// Codes every picture by `Sequential`, then from rows handed over, and compares.
#[derive(Default)]
struct RowWise {
    /// Buffers of earlier pictures, full of their rows.
    spare: Vec<RowSyntax>,
    /// Macroblocks with levels: of 8x8 and of other blocks.
    coded: [usize; 2],
}

impl RowWise {
    fn count(&mut self, h: &MbHead) {
        if !h.map.is_empty() {
            self.coded[usize::from(!matches!(h.luma_mode, LumaMode::I8x8 { .. }))] += 1;
        }
    }
}

impl Schedule for RowWise {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, records: &mut [MbRecord]) -> Vec<CodedSlice> {
        let want = Sequential.code(job, recon, records);
        let w = job.geometry().mb_width();
        let mut again = Picture::new(job.geometry());
        for (si, span) in job.slices().iter().enumerate() {
            let (mut nb, mut mb, mut rows, mut mine) = (NbRow::new(w), MbState::new(), Vec::new(), Vec::new());
            for first in (span.first_mb..span.first_mb + span.mb_count).step_by(w) {
                let mut row = self.spare.pop().unwrap_or_default();
                row.clear();
                for addr in first..first + w {
                    let ctx = job.mb_ctx(si, addr);
                    job.analyse(&ctx, &again, &nb.window(&ctx), &mut mb);
                    job.store(&mut again, &ctx, &mb.recon);
                    nb.store(ctx.mb_x, &MbEntries::of(&mb.head));
                    row.push(&mb);
                    self.count(&mb.head);
                }
                mine.extend(row.heads().iter().map(|h| job.record(h)));
                rows.push(row);
            }
            let mut coder = RowCoder::new(job, si);
            rows.iter().for_each(|row| coder.code(job, row));
            assert_eq!(coder.finish(), want[si], "slice {si}");
            job.settle_after(&mut mine, None);
            assert_eq!(
                &mine[..],
                &records[span.first_mb..span.first_mb + span.mb_count],
                "records"
            );
            // The last row coded comes back first: rows of every length take every buffer.
            self.spare.extend(rows);
        }
        want
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>, k: &Kernels) {
        Sequential.half_planes(r, scratch, k);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        Sequential.frame_cost(cur, prev, k)
    }
}

#[test]
fn rows_handed_over_code_the_same_slices() {
    let cabac = Entropy::Cabac {
        init_idc: CabacInitIdc::Idc0,
    };
    for entropy in [Entropy::Cavlc, cabac] {
        let mut coded = [0; 2];
        for (qp, slices, bframes) in [(24u8, 1u16, 0u8), (12, 3, 2), (0, 2, 0), (40, 1, 0)] {
            let size = FrameSize {
                width: 176,
                height: 144,
            };
            let fps = Fps { num: 25, den: 1 };
            // Decisions by estimates, which a second analysis repeats, with partitions.
            let mut p = Params::from_preset(Preset::Superfast, size, fps, RateControl::Cqp { qp });
            (p.entropy, p.bframes, p.motion.partitions, p.rd) = (entropy, bframes, true, None);
            (p.transform8x8, p.intra8x8, p.intra4x4) = (true, true, qp == 12);
            p.slices = NonZeroU16::new(slices).expect("slices");
            let mut s = RowWise::default();
            common::clip::encode(p, &mut s);
            (0..2).for_each(|k| coded[k] += s.coded[k]);
        }
        assert!(
            coded.iter().all(|&n| n > 100),
            "{entropy:?}: coded (8x8, other) {coded:?}"
        );
    }
}
