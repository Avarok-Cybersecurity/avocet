//! The AVCDecoderConfigurationRecord (ISO/IEC 14496-15 5.3.3.1): what an MP4 muxer stores
//! as `avcC`. NAL units are length-prefixed with 4 bytes (lengthSizeMinusOne = 3), as
//! `annexb: false` writes them.

use avocet_core::bitstream::{NalBuffer, NalUnitType};

/// avocet codes 4:2:0 at 8 bits only (decision D8).
const CHROMA_FORMAT_420: u8 = 1;
const BIT_DEPTH_MINUS8: u8 = 0;
const LENGTH_SIZE_MINUS_ONE: u8 = 3;

/// The record for one SPS and one PPS, each a NAL unit without start code or length prefix.
pub fn record(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    assert!(
        sps.len() >= 4,
        "an SPS NAL unit has a header byte and three fixed bytes"
    );
    let (profile_idc, compat, level_idc) = (sps[1], sps[2], sps[3]);
    let mut out = vec![
        1,
        profile_idc,
        compat,
        level_idc,
        0xfc | LENGTH_SIZE_MINUS_ONE,
        0xe0 | 1,
    ];
    push_sized(&mut out, sps);
    out.push(1);
    push_sized(&mut out, pps);
    if !matches!(profile_idc, 66 | 77 | 88) {
        out.extend_from_slice(&[
            0xfc | CHROMA_FORMAT_420,
            0xf8 | BIT_DEPTH_MINUS8,
            0xf8 | BIT_DEPTH_MINUS8,
            0,
        ]);
    }
    out
}

/// The record for the parameter sets in Annex B framed `headers`.
pub fn from_headers(headers: &NalBuffer) -> Vec<u8> {
    let unit = |t: NalUnitType| -> &[u8] {
        let span = headers
            .spans()
            .iter()
            .find(|s| s.nal_type == t)
            .expect("the headers hold one SPS and one PPS");
        let framed = &headers.bytes()[span.offset..span.offset + span.len];
        let start_code = framed.iter().position(|&b| b == 1).expect("Annex B framing") + 1;
        &framed[start_code..]
    };
    record(unit(NalUnitType::Sps), unit(NalUnitType::Pps))
}

fn push_sized(out: &mut Vec<u8>, nal: &[u8]) {
    let len = u16::try_from(nal.len()).expect("a parameter set is far below 64 KiB");
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(nal);
}
