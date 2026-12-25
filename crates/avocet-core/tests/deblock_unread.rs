//! Pictures no other picture predicts from (B pictures; every picture at keyint 1) are
//! deblocked only under `Recon::Every`: the stream is the same under `Recon::References`,
//! the reference pictures' reconstruction too, and the others' differs (the filter really
//! is skipped there). That the requested reconstruction is what both decoders output, at
//! every thread count, is the harness's `deblock_unread`.

use avocet_core::encoder::{CoreEncoder, FrameKind, Output, Recon};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Fps, FrameSize, Keyint, Params, Preset, RateControl};

const W: usize = 64;
const H: usize = 48;

/// Blocky moving content at a coarse QP, so that the loop filter changes samples.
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

/// Each frame's (kind, NAL bytes, reconstruction) in decoding order.
fn encode(p: &Params, recon: Recon) -> Vec<(FrameKind, Vec<u8>, Vec<u8>)> {
    let kernels = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let mut enc = CoreEncoder::new(p.clone(), kernels, recon).expect("valid");
    let geo = *enc.geometry();
    let mut out = Vec::new();
    let mut take = |o: Output<'_>| {
        let r = &o.recon;
        let samples = [r.y.data(), r.cb.data(), r.cr.data()].concat();
        out.push((o.frame.kind, o.frame.nals.bytes().to_vec(), samples));
    };
    for t in 0..12 {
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
    out
}

fn params(preset: Preset, bframes: u8, keyint: Option<Keyint>) -> Params {
    let size = FrameSize {
        width: W as u32,
        height: H as u32,
    };
    let mut p = Params::from_preset(preset, size, Fps { num: 25, den: 1 }, RateControl::Cqp { qp: 38 });
    p.bframes = bframes;
    if let Some(k) = keyint {
        p.keyint = k;
    }
    p
}

/// Same stream; the same reconstruction for every picture that becomes a reference; a
/// different one for at least one unreferenced picture (`unread`: which pictures those are).
fn check(what: &str, p: &Params, unread: impl Fn(FrameKind) -> bool) {
    let (every, refs) = (encode(p, Recon::Every), encode(p, Recon::References));
    assert_eq!(every.len(), refs.len(), "{what}");
    let mut skipped = 0;
    for (n, (e, r)) in every.iter().zip(&refs).enumerate() {
        assert_eq!((e.0, &e.1), (r.0, &r.1), "{what}: frame {n} coded differently");
        if unread(e.0) {
            skipped += usize::from(e.2 != r.2);
        } else {
            assert!(e.2 == r.2, "{what}: reference frame {n} reconstructed differently");
        }
    }
    assert!(skipped > 0, "{what}: no unreferenced picture left unfiltered");
}

#[test]
fn b_pictures_are_deblocked_only_when_read() {
    // Ultrafast has the loop filter off, as x264's.
    for preset in [Preset::Superfast, Preset::Veryfast, Preset::Medium] {
        check(&format!("{preset:?}"), &params(preset, 2, None), |k| k == FrameKind::B);
    }
}

#[test]
fn keyint_1_pictures_are_deblocked_only_when_read() {
    let p = params(Preset::Superfast, 0, Some(Keyint::Frames(core::num::NonZeroU32::MIN)));
    check("keyint 1", &p, |_| true);
}
