//! Design 20: a picture's macroblock row r reads its reference only down to the macroblock
//! rows `ref_rows_needed` names, so a driver may analyse row r once the reference has that
//! many rows final, and the result cannot depend on when the rest arrives (decision D2).
//!
//! The check: content moving `MAX_DOWN_REACH` samples up between two frames, so the vectors
//! run into the limit; every macroblock of the P picture is analysed once with its reference
//! and once with the reference's rows from `ref_rows_needed` on overwritten (luma, the three
//! half-sample planes, chroma, and the bottom border), and the two must agree.

mod common;

use avocet_core::analysis::{MbHead, MbRecord, MbState};
use avocet_core::encoder::{CoreEncoder, FrameTask, Sequential};
use avocet_core::frame::{PaddedPlane, Picture, RefPicture};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::inter::{MAX_DOWN_REACH, ref_rows_needed};
use avocet_core::params::{Deblock, Fps, FrameSize, Params, Preset, RateControl};
use avocet_core::ratecontrol::FrameCost;
use common::state::Recorder;
use std::sync::Arc;

const W: usize = 320;
const H: usize = 320;
const QP: u8 = 26;

/// A vertical ramp (so the search follows it down to the limit) on a horizontal triangle
/// wave (which intra prediction cannot follow), shifted up by `shift` rows.
fn frame(shift: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let px = |x: usize, y: usize| ((y + shift) / 2 + 4 * (x % 24).abs_diff(12)) as u8;
    let y: Vec<u8> = (0..W * H).map(|i| px(i % W, i / W)).collect();
    let c = |o: usize| {
        (0..W * H / 4)
            .map(|i| px(2 * (i % (W / 2)) + o, 2 * (i / (W / 2))) / 2 + 40)
            .collect()
    };
    (y, c(1), c(3))
}

fn source(f: &(Vec<u8>, Vec<u8>, Vec<u8>), geo: &avocet_core::params::Geometry) -> Arc<SourceFrame> {
    let planes = [
        PlaneRef { stride: W, data: &f.0 },
        PlaneRef {
            stride: W / 2,
            data: &f.1,
        },
        PlaneRef {
            stride: W / 2,
            data: &f.2,
        },
    ];
    Arc::new(SourceFrame::from_i420(geo, planes).expect("planes"))
}

/// Overwrites the rows of a padded plane from picture row `from` down, border included.
fn poison(p: &mut PaddedPlane, from: usize) {
    let at = (p.pad() + from) * p.stride();
    p.data_mut()[at..]
        .iter_mut()
        .enumerate()
        .for_each(|(i, v)| *v = (i * 37 % 251) as u8);
}

#[test]
fn a_row_reads_no_reference_row_past_the_bound() {
    let mut p = Params::from_preset(
        Preset::Veryfast,
        FrameSize {
            width: W as u32,
            height: H as u32,
        },
        Fps { num: 30, den: 1 },
        RateControl::Cqp { qp: QP },
    );
    // Without deblocking the reconstruction is what the analysis reads; one slice, no B; a
    // search window that reaches the limit from a zero predictor.
    (p.bframes, p.deblock, p.motion.range) = (0, Deblock::Off, 128);
    // The ramp moved by the reach is also a brightness change, which weighted prediction
    // would model instead of the vectors this test needs.
    p.weighted_pred = false;
    let kernels = avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let mut enc = CoreEncoder::new(p, kernels, avocet_core::encoder::Recon::Every).expect("valid");
    let geo = *enc.geometry();
    let ctx = Arc::clone(enc.context());
    let mut tasks: Vec<FrameTask> = Vec::new();
    for shift in [0, MAX_DOWN_REACH as usize] {
        enc.admit(source(&frame(shift), &geo), FrameCost::UNREAD, &mut tasks);
    }
    let blank = || vec![MbRecord::BLANK; geo.mb_count()];
    let (mut recon0, mut d0) = (Picture::new(&geo), blank());
    let _ = ctx.code(
        &tasks[0],
        QP,
        None,
        (&[], &[]),
        &mut Sequential,
        &mut recon0,
        &mut d0,
        &mut None,
    );
    let meta = tasks[0].becomes.expect("the IDR picture is a reference");
    let reference = RefPicture::new(&recon0, meta.frame_num, meta.id);
    let mut coded = Recorder::default();
    let (mut recon1, mut d1) = (Picture::new(&geo), blank());
    let _ = ctx.code(
        &tasks[1],
        QP,
        None,
        (&[&reference], &[]),
        &mut coded,
        &mut recon1,
        &mut d1,
        &mut None,
    );

    let d1 = &coded.0[0];
    let lowest = d1.iter().filter_map(down_mv).max().expect("inter macroblocks");
    assert!(
        lowest >= 4 * (MAX_DOWN_REACH - 8),
        "vectors reach the bound: lowest {lowest}"
    );
    let (w, rows) = (geo.mb_width(), geo.mb_height());
    let mut checked = 0;
    for r in 0..rows {
        let k = ref_rows_needed(r, rows);
        if k == rows {
            continue;
        }
        let mut bad = reference.clone();
        for plane in [&mut bad.luma, &mut bad.half_h, &mut bad.half_v, &mut bad.half_c] {
            poison(plane, 16 * k);
        }
        poison(&mut bad.cb, 8 * k);
        poison(&mut bad.cr, 8 * k);
        let (good_list, bad_list) = ([&reference], [&bad]);
        let (clean, dirty) = (
            ctx.job(&tasks[1], QP, None, &good_list, &[], None),
            ctx.job(&tasks[1], QP, None, &bad_list, &[], None),
        );
        common::gather::walk(
            &d1[..(r + 1) * w],
            |i| clean.mb_ctx(0, i),
            false,
            |addr, mb, win| {
                if addr >= r * w {
                    let (mut want, mut got) = (MbState::new(), MbState::new());
                    clean.analyse(mb, &recon1, win, &mut want);
                    dirty.analyse(mb, &recon1, win, &mut got);
                    assert_eq!(
                        got, want,
                        "macroblock {addr} (row {r}) read a reference row from {k} on"
                    );
                }
            },
        );
        checked += 1;
    }
    assert!(checked >= rows - 6, "rows checked: {checked}");
}

/// The vertical vector of an inter macroblock's first partition, in quarter samples.
fn down_mv(d: &MbHead) -> Option<i16> {
    let m = common::state::bi_motion(d, 0, 0).l0;
    (m.ref_idx >= 0).then_some(m.mv.y)
}
