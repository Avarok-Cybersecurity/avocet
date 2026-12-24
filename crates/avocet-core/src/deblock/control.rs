//! The deblocking controls of the slices of a picture (7.4.3: disable_deblocking_filter_idc
//! and the filter offsets) and the reference lists bS compares pictures through (8.7.2.1).

use crate::params::Deblock;

/// The deblocking controls of one slice, and its reference lists as picture identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceFilter<'a> {
    pub first_mb: usize,
    /// disable_deblocking_filter_idc: 0 on, 1 off, 2 on except across slice edges.
    pub idc: u8,
    /// FilterOffsetA and FilterOffsetB (twice the _div2 syntax values).
    pub offset_a: i32,
    pub offset_b: i32,
    pub refs: &'a [u32],
    /// RefPicList1 as picture identities (B slices; empty elsewhere).
    pub refs1: &'a [u32],
}

impl<'a> SliceFilter<'a> {
    pub fn new(first_mb: usize, deblock: Deblock, refs: &'a [u32]) -> SliceFilter<'a> {
        let (idc, offset_a, offset_b) = match deblock {
            Deblock::Off => (1, 0, 0),
            Deblock::On { alpha, beta } => (0, 2 * i32::from(alpha), 2 * i32::from(beta)),
        };
        SliceFilter {
            first_mb,
            idc,
            offset_a,
            offset_b,
            refs,
            refs1: &[],
        }
    }

    /// The same for a B slice with RefPicList1 `refs1`.
    pub fn with_list1(self, refs1: &'a [u32]) -> SliceFilter<'a> {
        SliceFilter { refs1, ..self }
    }
}

/// Whether the picture's slices are B slices: bS then reads both lists of every block.
pub fn bi(slices: &[SliceFilter]) -> bool {
    slices.iter().any(|s| !s.refs1.is_empty())
}
