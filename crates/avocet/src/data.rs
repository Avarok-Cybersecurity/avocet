//! `Data` and `Unit`: the NAL units of one call, borrowed from the encoder (spec 01 §2.6).

use crate::Priority;
use crate::ext::NalType;
use avocet_core::bitstream::NalSpan;

#[derive(Clone, Copy, Debug)]
pub struct Data<'a> {
    bytes: &'a [u8],
    spans: &'a [NalSpan],
}

impl<'a> Data<'a> {
    pub(crate) fn new(bytes: &'a [u8], spans: &'a [NalSpan]) -> Self {
        Data { bytes, spans }
    }

    /// The number of NAL units (not bytes).
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    /// # Panics
    /// If `i >= len()`.
    pub fn unit(&self, i: usize) -> Unit<'a> {
        assert!(i < self.spans.len(), "unit {i} of {} requested", self.spans.len());
        let s = self.spans[i];
        Unit {
            bytes: &self.bytes[s.offset..s.offset + s.len],
            ref_idc: s.ref_idc,
            nal_type: s.nal_type,
        }
    }

    /// Every unit, start codes (or length prefixes) included, as one slice.
    pub fn entirety(&self) -> &[u8] {
        self.bytes
    }
}

/// One NAL unit, encapsulated: start code or 4-byte length, emulation prevention applied.
#[derive(Clone, Copy, Debug)]
pub struct Unit<'a> {
    bytes: &'a [u8],
    ref_idc: u8,
    nal_type: NalType,
}

impl Unit<'_> {
    pub fn priority(&self) -> Priority {
        Priority::from_ref_idc(self.ref_idc)
    }

    /// nal_unit_type (Table 7-1).
    pub fn nal_type(&self) -> NalType {
        self.nal_type
    }
}

impl AsRef<[u8]> for Unit<'_> {
    fn as_ref(&self) -> &[u8] {
        self.bytes
    }
}
