//! `Picture`: what was coded for one input frame (spec 01 §2.7).

use crate::ext::{FrameStats, FrameType, MbCounts};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub(crate) pts: i64,
    pub(crate) dts: i64,
    pub(crate) frame_type: FrameType,
    pub(crate) stats: Option<FrameStats>,
    pub(crate) mbs: MbCounts,
    pub(crate) qp: u8,
}

impl Picture {
    /// What `encode` returns with empty `Data` while frames wait for an anchor (spec 01
    /// §2.4: x264 returns an undefined one; any value is compatible).
    pub(crate) fn waiting(pts: i64) -> Picture {
        Picture {
            pts,
            dts: pts,
            frame_type: FrameType::B,
            stats: None,
            mbs: MbCounts {
                intra: 0,
                inter: 0,
                skip: 0,
            },
            qp: 0,
        }
    }

    /// An IDR picture.
    pub fn keyframe(&self) -> bool {
        self.frame_type == FrameType::Idr
    }

    /// The caller's timestamp.
    pub fn pts(&self) -> i64 {
        self.pts
    }

    /// The decoding timestamp: `pts` without B pictures. With them, the pts of the frame
    /// before this one in output order, so the first frame's dts is `pts - 1` (spec 01:
    /// initial dts values may be negative).
    pub fn dts(&self) -> i64 {
        self.dts
    }

    pub fn frame_type(&self) -> FrameType {
        self.frame_type
    }

    /// How many macroblocks were coded intra, inter and as P_Skip (additive, design 1.2).
    pub fn mb_counts(&self) -> MbCounts {
        self.mbs
    }

    /// The slice QP rate control chose for the picture (macroblocks vary around it with AQ).
    pub fn qp(&self) -> u8 {
        self.qp
    }

    /// PSNR and SSIM when `Setup::stats` asked for them.
    pub fn stats(&self) -> Option<FrameStats> {
        self.stats
    }
}
