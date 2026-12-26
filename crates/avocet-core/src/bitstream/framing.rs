//! Annex B byte-stream framing. A start code is `00 00 01`; the extra zero_byte (B.1.2) is
//! written before SPS, PPS and the first NAL unit of each access unit, and nowhere else.

use super::nal::{NalUnitType, write_nal};
use alloc::vec::Vec;

/// Position of one NAL unit inside a [`NalBuffer`]; `offset` points at its start code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NalSpan {
    pub offset: usize,
    pub len: usize,
    pub nal_type: NalUnitType,
    pub ref_idc: u8,
}

/// The NAL units of one call (headers or one access unit), framed as an Annex B byte stream.
#[derive(Clone, Debug, Default)]
pub struct NalBuffer {
    bytes: Vec<u8>,
    spans: Vec<NalSpan>,
}

impl NalBuffer {
    pub fn new() -> Self {
        NalBuffer {
            bytes: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// Appends one NAL unit. `first_in_access_unit` selects the 4-byte start code.
    pub fn push(&mut self, ref_idc: u8, nal_type: NalUnitType, rbsp: &[u8], first_in_access_unit: bool) {
        let offset = self.bytes.len();
        let long = first_in_access_unit || matches!(nal_type, NalUnitType::Sps | NalUnitType::Pps);
        if long {
            self.bytes.push(0);
        }
        self.bytes.extend_from_slice(&[0, 0, 1]);
        write_nal(&mut self.bytes, ref_idc, nal_type, rbsp);
        self.spans.push(NalSpan {
            offset,
            len: self.bytes.len() - offset,
            nal_type,
            ref_idc,
        });
    }

    /// Appends `words` cabac_zero_words (7.3.2.10) to the last NAL unit, a coded slice: each
    /// 0x0000 takes its emulation_prevention_three_byte (7.4.1), so each is three bytes.
    pub fn append_zero_words(&mut self, words: usize) {
        let last = self.spans.last_mut().expect("a NAL unit to stuff");
        assert_ne!(self.bytes.last(), Some(&0), "a slice RBSP ends in its stop bit");
        for _ in 0..words {
            self.bytes.extend_from_slice(&[0, 0, 3]);
        }
        last.len += 3 * words;
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn spans(&self) -> &[NalSpan] {
        &self.spans
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// The same NAL units, each prefixed by its size as 4 bytes big-endian instead of a
    /// start code (the length-prefixed form MP4 and MOV store, ISO/IEC 14496-15).
    pub fn to_length_prefixed(&self) -> NalBuffer {
        let mut out = NalBuffer::new();
        for span in &self.spans {
            let unit = &self.bytes[span.offset..span.offset + span.len];
            let start_code = if unit.starts_with(&[0, 0, 0, 1]) { 4 } else { 3 };
            let nal = &unit[start_code..];
            let offset = out.bytes.len();
            out.bytes.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            out.bytes.extend_from_slice(nal);
            out.spans.push(NalSpan {
                offset,
                len: nal.len() + 4,
                ..*span
            });
        }
        out
    }
}
