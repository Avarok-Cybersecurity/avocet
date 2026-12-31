//! Pools (design 23b, step 3): source frames converted into recycled storage, and the
//! half-sample planes computed in bands with kept intermediate rows, change no byte. Recycled
//! storage holds an earlier frame's samples, kept rows an earlier picture's: both must be
//! overwritten before they are read.

use avocet_core::encoder::{CoreEncoder, Output, Recon};
use avocet_core::frame::{PaddedPlane, RefPicture};
use avocet_core::input::{Layout, PlaneRef, SourceFrame};
use avocet_core::inter::interp::{half_planes, half_planes_band_with};
use avocet_core::kernels::Kernels;
use avocet_core::params::presets::lookup;
use avocet_core::params::{Crf, Fps, FrameSize, Params, Preset, RateControl};
use std::collections::HashSet;

// Not whole macroblocks, so the sources carry padding rows and columns.
const W: usize = 72;
const H: usize = 40;

fn frame(t: usize) -> [Vec<u8>; 3] {
    let y = (0..W * H)
        .map(|i| (((i % W + 3 * t) / 5 * 37 + (i / W + 2 * t) / 7 * 23) % 200 + 20) as u8)
        .collect();
    let c = |k: usize| {
        (0..W * H / 4)
            .map(|i| (((i % (W / 2) + t) / 3 * 11 + k) % 120 + 60) as u8)
            .collect()
    };
    [y, c(0), c(40)]
}

/// The stream, and how many distinct source buffers it was converted into (`pooled`) or 0.
/// Fewer frames than the preset's, so that held frames leave some to recycle.
const LOOKAHEAD: u16 = 3;

fn encode(preset: Preset, pooled: bool) -> (Vec<u8>, usize) {
    let size = FrameSize {
        width: W as u32,
        height: H as u32,
    };
    let rate = RateControl::Crf {
        crf: Crf::from_hundredths(2600),
        vbv: None,
    };
    let mut p = Params::from_preset(preset, size, Fps { num: 25, den: 1 }, rate);
    p.lookahead = p.lookahead.min(LOOKAHEAD);
    let kernels = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let mut enc = CoreEncoder::new(p, kernels, Recon::References).expect("valid");
    let geo = *enc.geometry();
    let mut stream = Vec::new();
    let mut buffers = HashSet::new();
    for t in 0..16 {
        let [y, cb, cr] = frame(t);
        let planes = [(&y, W), (&cb, W / 2), (&cr, W / 2)].map(|(data, stride)| PlaneRef { stride, data });
        let src = if pooled {
            let storage = enc.source_storage();
            buffers.insert(storage.y.data().as_ptr() as usize);
            SourceFrame::convert_into(storage, &geo, Layout::I420, false, &planes, &kernels)
        } else {
            SourceFrame::convert(&geo, Layout::I420, false, &planes)
        };
        enc.push(src.expect("planes"), &mut |o: Output<'_>| {
            stream.extend_from_slice(o.frame.nals.bytes())
        });
    }
    enc.flush(&mut |o: Output<'_>| stream.extend_from_slice(o.frame.nals.bytes()));
    (stream, buffers.len())
}

#[test]
fn recycled_sources_code_the_same_stream() {
    for preset in [Preset::Ultrafast, Preset::Superfast, Preset::Medium] {
        let ((fresh, _), (pooled, buffers)) = (encode(preset, false), encode(preset, true));
        assert!(
            fresh == pooled,
            "{preset:?}: recycled source storage changed the stream"
        );
        // The frames waiting for an anchor (the B pictures), in flight and kept for weights: a
        // handful, not 16, and those the lookahead holds.
        let held = if preset == Preset::Medium {
            usize::from(LOOKAHEAD)
        } else {
            0
        };
        assert!(
            buffers <= 3 + usize::from(lookup(preset).bframes) + held,
            "{preset:?}: {buffers} source buffers for 16 frames"
        );
    }
}

fn luma(seed: u32) -> PaddedPlane {
    let mut p = PaddedPlane::new(48, 40, 32);
    let mut x = seed;
    for v in p.data_mut() {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        *v = (x >> 24) as u8;
    }
    p
}

/// The banded computation with dirty kept rows gives the planes of one band over the whole
/// padded picture with fresh rows (how they were computed before the pool).
#[test]
fn kept_rows_give_the_planes_of_fresh_ones() {
    let fresh = RefPicture::blank(48, 40);
    let k = Kernels::portable();
    // Large enough that a stale entry read in place of a computed one changes h and j.
    let mut dirty_scratch = vec![9000i16; 1 << 16];
    for seed in [1, 2, 3] {
        let l = luma(seed);
        let (mut a, mut b) = (fresh.clone(), fresh.clone());
        let rows = l.data().len() / l.stride();
        half_planes_band_with(
            &l,
            0..rows,
            (a.half_h.data_mut(), a.half_v.data_mut(), a.half_c.data_mut()),
            &mut Vec::new(),
            &k,
        );
        half_planes(
            &l,
            (&mut b.half_h, &mut b.half_v, &mut b.half_c),
            &mut dirty_scratch,
            &k,
        );
        assert_eq!(
            (a.half_h, a.half_v, a.half_c),
            (b.half_h, b.half_v, b.half_c),
            "seed {seed}"
        );
    }
}
