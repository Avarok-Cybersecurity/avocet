//! WP8's mode decision: Intra_8x8 is chosen on natural content (see common/high.rs for the
//! High and lossless cells, which run in conformance.rs).

mod common;

use avocet_core::params::presets::lookup;
use avocet_core::params::{Deblock, Entropy, Preset};
use common::content::{CLIPS_720, Content};
use common::high::{Cell, encode};

/// Mode decision takes Intra_8x8: on natural content the stream changes when Intra_8x8 is
/// allowed, at a mid QP and losslessly, and at the mid QP it is smaller. Losslessly the
/// absolute-residual proxy picks it where it costs 0.06 % more (13.4). Both entropy coders.
#[test]
fn intra8x8_is_chosen() {
    let cabac = lookup(Preset::Superfast).entropy;
    for (qp, entropy) in [(26u8, Entropy::Cavlc), (0, Entropy::Cavlc), (26, cabac), (0, cabac)] {
        let cell = Cell {
            size: (1280, 720),
            qp,
            slices: 1,
            deblock: Deblock::On { alpha: 0, beta: 0 },
            intra4x4: true,
            intra8x8: true,
            content: Content::Clip(CLIPS_720[0]),
            entropy,
        };
        let off = Cell {
            intra8x8: false,
            ..cell
        };
        let (Some((_, with)), Some((_, without))) = (encode(&cell, true), encode(&off, true)) else {
            continue;
        };
        let (a, b) = (with.stream.len(), without.stream.len());
        eprintln!("qp {qp}, {entropy:?}: {a} bytes with Intra_8x8, {b} without");
        assert_ne!(with.stream, without.stream, "qp {qp}: Intra_8x8 never chosen");
        assert!(
            qp == 0 || a < b,
            "qp {qp}: Intra_8x8 allowed gives {a} bytes against {b}"
        );
    }
}
