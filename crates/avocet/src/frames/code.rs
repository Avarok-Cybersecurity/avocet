//! What a picture is constructed in and what it gives back (design 23.3 mode c).

use super::shared::SharedRef;
use avocet_core::analysis::MbRecord;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::FrameSummary;
use avocet_core::frame::Picture;
use avocet_core::params::Geometry;
use std::sync::Arc;

/// The storage a picture is constructed in.
#[derive(Debug)]
pub(crate) struct Storage {
    /// The picture as a decoder outputs it.
    pub recon: Picture,
    /// One record per macroblock.
    pub records: Vec<MbRecord>,
}

impl Storage {
    /// New storage around the output picture `recon` (on the thread that first needs it).
    pub fn new(geo: &Geometry, recon: Picture) -> Storage {
        Storage {
            recon,
            records: vec![MbRecord::BLANK; geo.mb_count()],
        }
    }
}

/// A coded picture and the storage it used.
#[derive(Debug)]
pub(crate) struct Coded {
    pub nals: NalBuffer,
    pub summary: FrameSummary,
    pub storage: Storage,
}

/// The references of a picture, by list.
pub(crate) type Lists = (Vec<Arc<SharedRef>>, Vec<Arc<SharedRef>>);
