//! The deblocking of a picture that is being coded: which slices are filtered, and how.

use super::job::PictureJob;
use crate::analysis::MbRecord;
use crate::deblock::{self, SliceFilter};
use crate::frame::Picture;
use crate::params::Deblock;
use alloc::vec::Vec;

impl PictureJob<'_> {
    /// Whether the picture is deblocked: the loop filter is on (disable_deblocking_filter_idc
    /// != 1) and the picture is `filtered`.
    pub fn deblocks(&self) -> bool {
        self.filtered && self.deblock != Deblock::Off
    }

    /// The deblocking controls of the slices, in address order: the filter off in every slice
    /// of a picture that is not `filtered` (every schedule deblocks through these).
    pub fn filters(&self) -> Vec<SliceFilter<'_>> {
        let deblock = if self.filtered { self.deblock } else { Deblock::Off };
        self.slices
            .iter()
            .map(|s| SliceFilter::new(s.first_mb, deblock, &self.ref_ids).with_list1(&self.ref_ids1))
            .collect()
    }

    /// Deblocks macroblock `addr` of a picture or strip (`deblock::deblock_mb`); `records`
    /// cover every macroblock of the picture.
    pub fn deblock_mb(&self, pic: &mut Picture, y0: usize, filters: &[SliceFilter], records: &[MbRecord], addr: usize) {
        let k = &self.analysis.kernels;
        deblock::deblock_mb(pic, y0, self.geo, records, filters, self.chroma_qp_offset, addr, k);
    }

    /// Deblocks the whole picture in macroblock order.
    pub fn deblock_picture(&self, pic: &mut Picture, records: &[MbRecord]) {
        let (k, filters) = (&self.analysis.kernels, self.filters());
        deblock::deblock_picture(pic, self.geo, records, &filters, self.chroma_qp_offset, k);
    }
}
