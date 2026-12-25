//! References leave the store as soon as no task still to run lists them and planning no
//! longer holds them (design 23b, step 1): pruning before each task of a batch, not once
//! after the batch, so no more reference storage is ever allocated than the pictures being
//! coded need. Storage is never freed, only reused, so `reference_pictures` after the
//! stream is the most ever alive at once. The streams are those of a pruning-free run
//! (`cavlc_identity`, `bframes` and the identity cells cover the bytes).

use avocet_core::encoder::{CoreEncoder, Output, Recon};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Fps, FrameSize, Keyint, Params, Preset, RateControl};
use core::num::NonZeroU32;

const W: usize = 64;
const H: usize = 48;

/// Moving blocky content, so that P and B pictures predict from their references.
fn frame(t: usize) -> [Vec<u8>; 3] {
    let y = (0..W * H)
        .map(|i| (((i % W + 3 * t) / 5 * 37 + (i / W) / 7 * 23) % 200 + 20) as u8)
        .collect();
    let c = |k: usize| {
        (0..W * H / 4)
            .map(|i| (((i % (W / 2) + t) / 3 * 11 + k) % 120 + 60) as u8)
            .collect()
    };
    [y, c(0), c(40)]
}

/// Reference storage held after coding `frames` frames: the peak, since none is freed.
fn reference_pictures(p: &Params, frames: usize) -> usize {
    let kernels = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let mut enc = CoreEncoder::new(p.clone(), kernels, Recon::References).expect("valid");
    let geo = *enc.geometry();
    let mut coded = 0;
    let mut take = |_: Output<'_>| coded += 1;
    for t in 0..frames {
        let [y, cb, cr] = frame(t);
        let planes = [
            PlaneRef { stride: W, data: &y },
            PlaneRef {
                stride: W / 2,
                data: &cb,
            },
            PlaneRef {
                stride: W / 2,
                data: &cr,
            },
        ];
        enc.push(SourceFrame::from_i420(&geo, planes).expect("planes"), &mut take);
    }
    enc.flush(&mut take);
    assert_eq!(coded, frames, "every frame coded");
    enc.reference_pictures()
}

fn params(bframes: u8, refs: u8, keyint: u32) -> Params {
    let size = FrameSize {
        width: W as u32,
        height: H as u32,
    };
    let mut p = Params::from_preset(
        Preset::Ultrafast,
        size,
        Fps { num: 25, den: 1 },
        RateControl::Cqp { qp: 30 },
    );
    (p.bframes, p.refs) = (bframes, refs);
    p.keyint = Keyint::Frames(NonZeroU32::new(keyint).expect("keyint > 0"));
    p
}

/// One B picture, one reference (ultrafast's row): a P picture reads one reference and
/// becomes another, and the B picture after it reads those two. Pruning once per batch kept
/// the reference before them as well, a third picture's storage.
#[test]
fn one_b_picture_keeps_two_references() {
    assert_eq!(reference_pictures(&params(1, 1, 250), 24), 2);
}

/// IDR pictures every 7 frames: the batch before an IDR picture codes the frames waiting
/// (a P picture), then the IDR picture, which needs nothing from the store.
#[test]
fn an_idr_batch_keeps_two_references() {
    assert_eq!(reference_pictures(&params(1, 1, 7), 24), 2);
}

/// Without B pictures each batch is one task: the reference it reads and the one it becomes.
#[test]
fn p_pictures_keep_their_reference_and_the_next() {
    assert_eq!(reference_pictures(&params(0, 1, 250), 16), 2);
    assert_eq!(reference_pictures(&params(0, 3, 250), 16), 4);
}
