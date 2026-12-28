//! Stream signalling WP5 wires through: VUI aspect ratio, video signal type and chroma
//! location (E.1.1), a forced level including 1b (A.3.1, 7.4.2.1.1), the access unit
//! delimiter (7.3.2.4), and 4-byte length prefixes instead of start codes.

mod common;

use avocet_core::bitstream::{NalBuffer, NalUnitType};
use avocet_core::encoder::{CoreEncoder, FrameKind};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::params::{
    ColourDescription, Entropy, Fps, FrameSize, Level, LevelChoice, Params, Preset, RateControl, VideoSignal,
};
use common::BitReader;

/// Constrained Baseline, without B pictures: frames coded one at a time, POC type 2 (the B pictures' SPS:
/// tests/bframes.rs).
fn params() -> Params {
    let mut p = Params::from_preset(
        Preset::Ultrafast,
        FrameSize { width: 32, height: 32 },
        Fps { num: 30, den: 1 },
        RateControl::Cqp { qp: 30 },
    );
    (p.bframes, p.entropy) = (0, Entropy::Cavlc);
    p
}

#[derive(Debug, PartialEq, Eq)]
struct SpsHead {
    constraint_flags: u64,
    level_idc: u64,
}

/// Reads the SPS up to vui_parameters_present_flag (7.3.2.1.1) and returns its head.
fn sps_to_vui(r: &mut BitReader<'_>) -> SpsHead {
    let _profile = r.u(8);
    let constraint_flags = r.u(8) >> 2;
    let level_idc = r.u(8);
    let _sps_id = r.ue();
    let _log2_max_frame_num = r.ue();
    assert_eq!(r.ue(), 2, "pic_order_cnt_type");
    let _refs = r.ue();
    let _gaps = r.bit();
    let (_w, _h) = (r.ue(), r.ue());
    let _frame_mbs_only = r.bit();
    let _direct8x8 = r.bit();
    if r.bit() == 1 {
        (0..4).for_each(|_| _ = r.ue());
    }
    assert_eq!(r.bit(), 1, "vui_parameters_present_flag");
    SpsHead {
        constraint_flags,
        level_idc,
    }
}

fn sps_rbsp(p: Params) -> Vec<u8> {
    CoreEncoder::new(
        p,
        avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
        avocet_core::encoder::Recon::Every,
    )
    .expect("valid")
    .seq_params()
    .rbsp()
}

#[test]
fn vui_writes_sar_signal_type_and_chroma_location() {
    let mut p = params();
    p.signal = VideoSignal {
        sar: Some((8, 6)),
        video_format: Some(2),
        full_range: Some(true),
        colour: Some(ColourDescription {
            primaries: 9,
            transfer: 14,
            matrix: 9,
        }),
        chroma_loc: Some(2),
    };
    let rbsp = sps_rbsp(p);
    let mut r = BitReader::new(&rbsp);
    sps_to_vui(&mut r);
    assert_eq!(r.bit(), 1, "aspect_ratio_info_present_flag");
    assert_eq!(r.u(8), 255, "Extended_SAR");
    assert_eq!((r.u(16), r.u(16)), (4, 3), "the ratio is reduced");
    assert_eq!(r.bit(), 0, "overscan_info_present_flag");
    assert_eq!(r.bit(), 1, "video_signal_type_present_flag");
    assert_eq!((r.u(3), r.bit(), r.bit()), (2, 1, 1));
    assert_eq!((r.u(8), r.u(8), r.u(8)), (9, 14, 9));
    assert_eq!((r.bit(), r.ue(), r.ue()), (1, 2, 2), "chroma_loc_info");
    assert_eq!(r.bit(), 1, "timing_info_present_flag follows");
}

#[test]
fn square_sar_is_idc_1_and_colour_alone_is_unspecified_format() {
    let mut p = params();
    p.signal.sar = Some((1, 1));
    p.signal.colour = Some(ColourDescription {
        primaries: 1,
        transfer: 1,
        matrix: 1,
    });
    let rbsp = sps_rbsp(p);
    let mut r = BitReader::new(&rbsp);
    sps_to_vui(&mut r);
    assert_eq!((r.bit(), r.u(8)), (1, 1), "aspect_ratio_idc 1 (square)");
    assert_eq!((r.bit(), r.bit()), (0, 1));
    assert_eq!(
        (r.u(3), r.bit(), r.bit()),
        (5, 0, 1),
        "video_format 5, limited range, colour present"
    );
    assert_eq!((r.u(8), r.u(8), r.u(8)), (1, 1, 1));
    assert_eq!(r.bit(), 0, "no chroma location");
}

#[test]
fn absent_signal_writes_four_zero_flags() {
    let rbsp = sps_rbsp(params());
    let mut r = BitReader::new(&rbsp);
    sps_to_vui(&mut r);
    assert_eq!([r.bit(), r.bit(), r.bit(), r.bit()], [0, 0, 0, 0]);
    assert_eq!(r.bit(), 1, "timing_info_present_flag");
}

#[test]
fn forced_levels_reach_the_sps() {
    let mut p = params();
    let auto = sps_to_vui(&mut BitReader::new(&sps_rbsp(p.clone())));
    assert_eq!(
        auto,
        SpsHead {
            constraint_flags: 0b110000,
            level_idc: 10
        },
        "auto: level 1, cs0 cs1"
    );
    p.level = LevelChoice::Forced(Level::from_name("4.1").expect("4.1"));
    assert_eq!(sps_to_vui(&mut BitReader::new(&sps_rbsp(p.clone()))).level_idc, 41);
    p.level = LevelChoice::Forced(Level::from_name("1b").expect("1b"));
    let b = sps_to_vui(&mut BitReader::new(&sps_rbsp(p)));
    assert_eq!(
        b,
        SpsHead {
            constraint_flags: 0b110100,
            level_idc: 11
        },
        "1b: level_idc 11 + cs3"
    );
}

fn one_frame(p: Params) -> NalBuffer {
    let mut enc = CoreEncoder::new(
        p,
        avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
        avocet_core::encoder::Recon::Every,
    )
    .expect("valid");
    let geo = *enc.geometry();
    let y = [128u8; 32 * 32];
    let c = [128u8; 16 * 16];
    let planes = [
        PlaneRef { stride: 32, data: &y },
        PlaneRef { stride: 16, data: &c },
        PlaneRef { stride: 16, data: &c },
    ];
    let src = SourceFrame::from_i420(&geo, planes).expect("planes");
    let out = enc.encode_frame(&src);
    assert_eq!(out.kind, FrameKind::Idr, "the first frame is an IDR picture");
    out.nals
}

#[test]
fn aud_starts_every_access_unit() {
    let mut p = params();
    let plain = one_frame(p.clone());
    assert_eq!(plain.spans()[0].nal_type, NalUnitType::Sps);
    p.aud = true;
    let nals = one_frame(p);
    let first = nals.spans()[0];
    assert_eq!((first.nal_type, first.ref_idc, first.offset), (NalUnitType::Aud, 0, 0));
    assert_eq!(
        &nals.bytes()[..6],
        &[0, 0, 0, 1, 0x09, 0x10],
        "AUD, primary_pic_type 0 (I), stop bit"
    );
    let types: Vec<NalUnitType> = nals.spans().iter().map(|s| s.nal_type).collect();
    assert_eq!(types[1..4], [NalUnitType::Sps, NalUnitType::Pps, NalUnitType::Sei]);
}

#[test]
fn length_prefixes_replace_start_codes() {
    let annexb = one_frame(params());
    let prefixed = annexb.to_length_prefixed();
    assert_eq!(prefixed.spans().len(), annexb.spans().len());
    let mut at = 0;
    for (a, b) in annexb.spans().iter().zip(prefixed.spans()) {
        assert_eq!(b.offset, at, "units are contiguous");
        let bytes = &prefixed.bytes()[b.offset..b.offset + b.len];
        let len = u32::from_be_bytes(bytes[..4].try_into().expect("4 bytes")) as usize;
        assert_eq!(len, b.len - 4);
        let unit = &annexb.bytes()[a.offset..a.offset + a.len];
        let start = if unit.starts_with(&[0, 0, 0, 1]) { 4 } else { 3 };
        assert_eq!(&bytes[4..], &unit[start..], "same NAL bytes");
        assert_eq!((a.nal_type, a.ref_idc), (b.nal_type, b.ref_idc));
        at += b.len;
    }
    assert_eq!(at, prefixed.bytes().len());
}
