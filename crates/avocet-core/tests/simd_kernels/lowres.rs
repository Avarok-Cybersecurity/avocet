//! The lookahead's intra cost, with each edge there or missing.

use super::common::{buffer, every_isa, reference};
use proptest::prelude::*;

fn edges(e: &[u8], there: bool) -> Option<&[u8; 8]> {
    there.then(|| e.try_into().expect("eight samples"))
}

fn check(px: &[u8], dc: u8) {
    let src: &[u8; 64] = px[..64].try_into().expect("a block");
    for (t, l) in [(false, false), (true, false), (false, true), (true, true)] {
        let (top, left) = (edges(&px[64..72], t), edges(&px[72..80], l));
        let want = (reference().lowres_intra)(src, dc, top, left);
        for (name, k) in every_isa() {
            assert_eq!((k.lowres_intra)(src, dc, top, left), want, "{name}, edges {t} {l}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn lowres_intra_equals_portable(px in buffer(80), dc in any::<u8>()) {
        check(&px, dc);
    }

    /// Edges that continue the block, so that each prediction is at times the best one.
    #[test]
    fn lowres_intra_equals_portable_on_predictable_blocks(line in buffer(8), across: bool, noise in prop::collection::vec(0u8..4, 80), dc in any::<u8>()) {
        let px: Vec<u8> = (0..80)
            .map(|i| {
                let k = if i >= 64 || !across { i % 8 } else { i / 8 };
                line[k].saturating_add(noise[i])
            })
            .collect();
        check(&px, dc);
    }
}

/// The largest coefficients: a block of one extreme or a Hadamard pattern of both, against
/// edges and a DC of the other. Miri runs this one.
#[test]
fn exact_lowres_intra() {
    let patterns: [fn(usize) -> bool; 5] = [
        |_| true,
        |_| false,
        |i| (i + i / 8) % 2 == 0,
        |i| i % 2 == 0,
        |i| (i / 8) % 2 == 0,
    ];
    for block in patterns {
        for edge in patterns {
            let px: Vec<u8> = (0..80)
                .map(|i| {
                    if if i < 64 { block(i) } else { edge(i % 8) } {
                        255
                    } else {
                        0
                    }
                })
                .collect();
            check(&px, 0);
            check(&px, 255);
        }
    }
}
