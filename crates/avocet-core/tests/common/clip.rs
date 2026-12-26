//! A short synthetic clip coded by a given schedule.

use avocet_core::encoder::{CoreEncoder, Output, Recon, Schedule};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Geometry, Params};

/// Moving blocks over a gradient, with a patch of noise: skips, vectors, intra.
fn frame(w: usize, h: usize, t: usize) -> [Vec<u8>; 3] {
    let px = |x: usize, y: usize| {
        let noise = (x * 7919 + y * 104_729 + t * 31) % 97;
        let block = ((x + 3 * t) / 6 + (y + t) / 5) % 3 * 50;
        (if x < w / 3 && y > h / 2 { noise * 2 } else { block + y }) as u8
    };
    let y = (0..w * h).map(|i| px(i % w, i / w)).collect();
    let c = |o: usize| {
        (0..w * h / 4)
            .map(|i| px(2 * (i % (w / 2)) + o, 2 * (i / (w / 2))) / 2 + 30)
            .collect()
    };
    [y, c(1), c(5)]
}

/// Codes seven frames of it at the size of `p` with `schedule`.
pub fn encode(p: Params, schedule: &mut impl Schedule) -> Geometry {
    let (w, h) = (p.size.width as usize, p.size.height as usize);
    let kernels = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let mut enc = CoreEncoder::new(p, kernels, Recon::References).expect("valid");
    let geo = *enc.geometry();
    for t in 0..7 {
        let [y, cb, cr] = frame(w, h, t);
        let planes = [(w, &y), (w / 2, &cb), (w / 2, &cr)].map(|(stride, data)| PlaneRef { stride, data });
        let src = SourceFrame::from_i420(&geo, planes).expect("planes");
        enc.push_with(src, schedule, &mut |_: Output<'_>| {});
    }
    enc.flush_with(schedule, &mut |_: Output<'_>| {});
    geo
}
