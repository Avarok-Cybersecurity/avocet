//! The pool's lookahead gives the core's costs exactly. (Its other phases are held to the
//! sequential bytes by `conformance::thread_invariance`; the costs only move rate control
//! where they cross a QP step, so they are compared directly.)

use super::lookahead::Lookahead;
use avocet_core::frame::Plane;
use avocet_core::ratecontrol::{LowRes, frame_cost};

/// A textured 640x368 luma panned by (`3t`, `2t`) samples: the search finds vectors, and the
/// blocks start from their neighbours' ones.
fn frame(t: usize) -> LowRes {
    let mut p = Plane::new(640, 368);
    for y in 0..368 {
        for (x, v) in p.row_mut(y).iter_mut().enumerate() {
            let (u, w) = (x + 3 * t, y + 2 * t);
            let h = ((u * 2654435761) ^ (w * 40503)).wrapping_mul(2246822519) >> 13;
            *v = ((u * 7 + w * 3) % 160 + h % 64) as u8;
        }
    }
    LowRes::new(
        &p,
        true,
        &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    )
}

#[test]
fn lookahead_costs_match_the_core() {
    let frames: Vec<LowRes> = (0..3).map(frame).collect();
    for threads in [2, 4, 16] {
        let mut look = Lookahead::new();
        for t in 0..frames.len() {
            let prev = t.checked_sub(1).map(|p| &frames[p]);
            let want = frame_cost(
                &frames[t],
                prev,
                &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
            );
            assert_eq!(
                look.run(
                    &frames[t],
                    prev,
                    threads,
                    &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"))
                ),
                want,
                "frame {t}, {threads} threads"
            );
        }
    }
}
