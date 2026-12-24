//! A coded frame between the core encoder and the caller: its `Picture` (kind, timestamps,
//! statistics against its own source) and reconstruction, queued until returned.

use crate::ext::{FrameType, MbCounts};
use crate::picture::Picture;
use crate::stats;
use crate::times::Times;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::{FrameKind, Output};

/// A coded frame waiting to be returned: its NAL units, its `Picture` and reconstruction.
#[derive(Debug)]
pub(crate) struct Ready {
    pub nals: NalBuffer,
    pub picture: Picture,
    pub recon: avocet_core::frame::Picture,
}

/// A coded frame as it waits to be returned: kind, timestamps, statistics against its own
/// source (`stats_of`: geometry, PSNR, SSIM) and reconstruction.
pub(crate) fn ready_of(
    o: Output<'_>,
    times: &mut Times,
    stats_of: (avocet_core::params::Geometry, bool, bool),
) -> Ready {
    let (geo, psnr, ssim) = stats_of;
    let frame_type = match o.frame.kind {
        FrameKind::Idr => FrameType::Idr,
        FrameKind::I => FrameType::I,
        FrameKind::P => FrameType::P,
        FrameKind::B => FrameType::B,
    };
    let stats = (psnr || ssim).then(|| stats::frame(&geo, o.src.picture(), &o.recon, psnr, ssim));
    let s = o.frame.summary;
    let (pts, dts) = times.coded(o.display);
    let picture = Picture {
        pts,
        dts,
        frame_type,
        stats,
        mbs: MbCounts {
            intra: s.intra_mbs,
            inter: s.inter_mbs,
            skip: s.skip_mbs,
        },
        qp: o.frame.qp,
    };
    Ready {
        nals: o.frame.nals,
        picture,
        recon: o.recon,
    }
}
