//! `inter_code::codes_nothing`, the early-skip test, is exactly whether `inter_code::code`
//! would code no level: for residuals around the quantiser's dead zone, where both answers
//! occur, at every QP and with every available kernel set.

use avocet_core::analysis::decision::MbPixels;
use avocet_core::analysis::{AnalysisParams, inter_code};
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::transform::scan::scan;
use proptest::prelude::*;

fn params(k: Kernels) -> AnalysisParams {
    AnalysisParams {
        intra4x4: true,
        intra8x8: false,
        chroma_qp_offset: 0,
        max_level: MAX_LEVEL,
        transform_bypass: false,
        kernels: k,
    }
}

/// A prediction off by sparse noise of at most `amp`.
fn near(src: &[u8], noise: &[(u16, i8)], amp: i8) -> Vec<u8> {
    let mut out = src.to_vec();
    for &(at, d) in noise {
        let at = usize::from(at) % out.len();
        out[at] = out[at].saturating_add_signed(d % (amp + 1));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn codes_nothing_is_code_is_empty(
        y in proptest::collection::vec(any::<u8>(), 256),
        c in proptest::collection::vec(any::<u8>(), 128),
        noise in proptest::collection::vec((any::<u16>(), any::<i8>()), 0..40),
        amp in 0i8..24,
        qp in 0u8..=51,
        qpc in 0u8..=39,
    ) {
        let src = MbPixels { y: y.clone().try_into().unwrap(), cb: c[..64].try_into().unwrap(), cr: c[64..].try_into().unwrap() };
        let all: Vec<u8> = [&y[..], &c[..]].concat();
        let p = near(&all, &noise, amp);
        let pred = MbPixels { y: p[..256].try_into().unwrap(), cb: p[256..320].try_into().unwrap(), cr: p[320..].try_into().unwrap() };
        for isa in Isa::available() {
            let ap = params(Kernels::new(isa));
            prop_assert_eq!(
                inter_code::codes_nothing(&src, &pred, qp, qpc, &ap),
                inter_code::code(&src, &pred, qp, qpc, &ap).is_empty(),
                "{:?} qp {} qpc {}", isa, qp, qpc
            );
        }
    }
}

/// A chroma component's AC levels are noise when the coefficient costs of its four blocks
/// (zig-zag order without the DC, `block_cost`) sum below 4.
fn noise_by_definition(ac: &[[i32; 16]; 4]) -> bool {
    let total: u32 = ac.iter().map(|b| inter_code::block_cost(&scan(b)[1..])).sum();
    total < 4
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn chroma_noise_is_the_cost_sum(levels in proptest::collection::vec((0usize..64, -2i32..=2), 0..6)) {
        let mut ac = [[0i32; 16]; 4];
        for (at, l) in levels {
            if at % 16 != 0 {
                ac[at / 16][at % 16] = l;
            }
        }
        prop_assert_eq!(inter_code::chroma_ac_is_noise(&ac), noise_by_definition(&ac), "{:?}", ac);
    }
}
