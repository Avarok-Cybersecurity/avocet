//! Adding a block's residual where its prediction lies gives what constructing it from a
//! separate prediction gives, and touches no other sample.

use avocet_core::analysis::block::{add_dc, add16, reconstruct_dc, reconstruct16};
use avocet_core::kernels::{Isa, Kernels};
use proptest::prelude::*;

proptest! {
    #[test]
    fn in_place_equals_separate(
        pred in prop::collection::vec(any::<u8>(), 256),
        levels in prop::array::uniform16(-40i16..=40),
        qp in 0u8..=51,
        dc in prop::option::of(-20_000i32..=20_000),
        (bx, by) in (0usize..4, 0usize..4),
        n in prop::sample::select(vec![8usize, 16]),
    ) {
        let at = 4 * (by * n + bx % (n / 4));
        for isa in Isa::available() {
            let k = Kernels::new(isa);
            let (mut separate, mut in_place) = (pred.clone(), pred.clone());
            reconstruct16(&k, &mut separate[at..], &pred[at..], n, &levels, qp, dc);
            add16(&k, &mut in_place[at..], n, &levels, qp, dc);
            prop_assert_eq!(&in_place, &separate, "{:?} levels", isa);
        }
        let dc = dc.unwrap_or(0);
        let (mut separate, mut in_place) = (pred.clone(), pred.clone());
        reconstruct_dc(&mut separate[at..], &pred[at..], n, dc);
        add_dc(&mut in_place[at..], n, dc);
        prop_assert_eq!(in_place, separate, "DC only");
    }
}
