//! The CABAC slice writer around the syntax elements: cabac_alignment_one_bits after the
//! slice header (7.3.4), and the mb_qp_delta context that follows the previous macroblock
//! of the slice, in I slices and after P_Skip (9.3.3.1.1.5), decoded by the test-only
//! decoder.

mod common;

use avocet_core::inter::weight::PredWeights;

use avocet_core::bitstream::{BitWriter, NalUnitType};
use avocet_core::encoder::{CoreEncoder, FrameKind};
use avocet_core::entropy::EntropyWriter;
use avocet_core::entropy::cabac::{Cabac, Contexts, InitSet};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::params::presets::lookup;
use avocet_core::params::{CabacInitIdc, Deblock, Fps, FrameSize, Params, Preset, RateControl};
use avocet_core::syntax::{PicParams, RefOps, SliceHeader, SliceType};
use common::BitReader;
use common::bins::syntax_ctx;
use common::cabac_decoder::CabacDecoder;

/// Drops each emulation_prevention_three_byte (7.4.1).
fn rbsp(ebsp: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::new(), 0);
    for &b in ebsp {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        out.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    out
}

#[test]
fn slice_data_starts_after_cabac_alignment_one_bits() {
    let size = FrameSize { width: 48, height: 32 };
    let mut params = Params::from_preset(
        Preset::Superfast,
        size,
        Fps { num: 25, den: 1 },
        RateControl::Cqp { qp: 33 },
    );
    // alpha 1 (se(1), three bits) leaves this header unaligned.
    params.deblock = Deblock::On { alpha: 1, beta: 0 };
    params.bframes = 0; // one frame, coded at once
    let mut enc = CoreEncoder::new(
        params.clone(),
        avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
        avocet_core::encoder::Recon::Every,
    )
    .expect("CABAC parameters");
    let geo = *enc.geometry();
    let luma: Vec<u8> = (0..48 * 32).map(|i| (i * 7 % 251) as u8).collect();
    let chroma = vec![128u8; 24 * 16];
    let planes = [
        PlaneRef {
            stride: 48,
            data: &luma,
        },
        PlaneRef {
            stride: 24,
            data: &chroma,
        },
        PlaneRef {
            stride: 24,
            data: &chroma,
        },
    ];
    let src = SourceFrame::from_i420(&geo, planes).expect("frame");
    let out = enc.encode_frame(&src);
    assert_eq!(out.kind, FrameKind::Idr, "the first frame is an IDR picture");
    assert_eq!(out.qp, 30, "33 - 6 log2(1.4), rounded");
    let span = out
        .nals
        .spans()
        .iter()
        .find(|s| s.nal_type == NalUnitType::IdrSlice)
        .expect("a slice");
    let nal = &out.nals.bytes()[span.offset..span.offset + span.len];
    let body = rbsp(&nal[nal.iter().position(|&b| b == 1).expect("start code") + 2..]);
    let header = SliceHeader {
        first_mb: 0,
        slice_type: SliceType::Idr { idr_pic_id: 0 },
        frame_num: 0,
        // CQP 33 is the P QP; the IDR picture is coded ipratio lower (spec 05 §1).
        poc_lsb: None,
        qp: out.qp,
        deblock: params.deblock,
        weights: PredWeights::NONE,
        ops: RefOps::NONE,
    };
    let mut bits = BitWriter::new();
    header.write(&mut bits, enc.seq_params(), &PicParams::derive(&params));
    let header_len = bits.bit_len();
    assert_ne!(header_len % 8, 0, "this header leaves alignment bits to check");
    bits.put((8 - header_len % 8) as u32, 0);
    let header_bytes = bits.into_bytes();
    let mut r = BitReader::new(&body);
    let mut want = BitReader::new(&header_bytes);
    for k in 0..header_len {
        assert_eq!(r.bit(), want.bit(), "slice header bit {k}");
    }
    while !r.position().is_multiple_of(8) {
        assert_eq!(r.bit(), 1, "cabac_alignment_one_bit");
    }
    assert_eq!(lookup(Preset::Superfast).entropy, params.entropy);
}

#[test]
fn mb_qp_delta_context_follows_the_previous_macroblock() {
    // (mb_qp_delta coded?, value) per macroblock; a macroblock without one resets the context.
    let mbs = [
        (true, 3i8),
        (true, 0),
        (true, -2),
        (false, 0),
        (true, 5),
        (true, 1),
        (true, -1),
        (true, 0),
        (true, 4),
    ];
    let ctx = syntax_ctx(None, None);
    let mut w = Cabac::new(BitWriter::new(), InitSet::I, 26);
    for (k, &(coded, delta)) in mbs.iter().enumerate() {
        if coded {
            w.qp_delta(&ctx, delta);
        }
        w.end_mb(k + 1 == mbs.len());
    }
    let data = w.finish();
    let mut d = CabacDecoder::new(&data);
    let mut ctxs = Contexts::new(InitSet::I, 26);
    let mut prev_nonzero = false;
    for (k, &(coded, delta)) in mbs.iter().enumerate() {
        if coded {
            assert_eq!(
                decode_qp_delta(&mut d, &mut ctxs, prev_nonzero),
                delta,
                "macroblock {k}"
            );
        }
        prev_nonzero = coded && delta != 0;
        assert_eq!(d.terminate(), k + 1 == mbs.len(), "end_of_slice_flag {k}");
    }
    d.end_of_rbsp();
}

/// mb_qp_delta (U binarisation of the mapped value, Table 9-3; ctxIdxOffset 60).
fn decode_qp_delta(d: &mut CabacDecoder, ctxs: &mut Contexts, prev_nonzero: bool) -> i8 {
    let mut mapped = 0;
    while d.decision(ctxs.state_mut(
        60 + if mapped == 0 {
            u16::from(prev_nonzero)
        } else {
            mapped.min(2) + 1
        },
    )) {
        mapped += 1;
    }
    if mapped % 2 == 1 {
        (mapped as i8 + 1) / 2
    } else {
        -(mapped as i8 / 2)
    }
}

/// In a P slice a skipped macroblock codes mb_skip_flag and end_of_slice_flag only, and
/// the next mb_qp_delta's context sees it as P_Skip: ctxIdxInc 0 (9.3.3.1.1.5).
#[test]
fn mb_qp_delta_context_after_a_skipped_macroblock() {
    // None: P_Skip; Some(delta): a macroblock that codes mb_qp_delta.
    let mbs = [
        Some(3i8),
        None,
        Some(-2),
        Some(1),
        None,
        None,
        Some(4),
        Some(0),
        None,
        Some(2),
    ];
    let ctx = syntax_ctx(None, None);
    let set = InitSet::Inter(CabacInitIdc::Idc0);
    let mut w = Cabac::new(BitWriter::new(), set, 26);
    for (k, &mb) in mbs.iter().enumerate() {
        w.skip(&ctx, mb.is_none());
        if let Some(delta) = mb {
            w.qp_delta(&ctx, delta);
        }
        w.end_mb(k + 1 == mbs.len());
    }
    let data = w.finish();
    let mut d = CabacDecoder::new(&data);
    let mut ctxs = Contexts::new(set, 26);
    let mut prev_nonzero = false;
    for (k, &mb) in mbs.iter().enumerate() {
        // mb_skip_flag, ctxIdxOffset 11; A and B unavailable: ctxIdxInc 0.
        assert_eq!(d.decision(ctxs.state_mut(11)), mb.is_none(), "mb_skip_flag {k}");
        if let Some(delta) = mb {
            assert_eq!(
                decode_qp_delta(&mut d, &mut ctxs, prev_nonzero),
                delta,
                "macroblock {k}"
            );
        }
        prev_nonzero = mb.is_some_and(|delta| delta != 0);
        assert_eq!(d.terminate(), k + 1 == mbs.len(), "end_of_slice_flag {k}");
    }
    d.end_of_rbsp();
}
