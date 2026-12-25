//! The per-edge early exit and kernel parameters (`Thresholds::edge`): `None` only where no
//! sample of the edge can change, and otherwise parameters with which the portable kernel
//! filters exactly as `filter_lanes` (the reference, tested against the equations in
//! `deblock.rs`) does with the thresholds themselves.

use avocet_core::deblock::edge;
use avocet_core::deblock::filter::{Thresholds, filter_lanes};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]
    #[test]
    fn edge_parameters_filter_as_the_reference(
        (qp_p, qp_q) in (0u8..=51, 0u8..=51),
        (a, b) in (-12i32..=12, -12i32..=12),
        bs in prop::array::uniform4(0u8..=4),
        base in any::<u8>(),
        noise in prop::collection::vec(0u8..4, 128),
    ) {
        let t = Thresholds::new(qp_p, qp_q, a, b);
        let rows: Vec<u8> = noise.iter().map(|&n| base.saturating_add(n)).collect();
        let mut sets = [[0u8; 16]; 8];
        for (n, row) in sets.iter_mut().enumerate() {
            row.copy_from_slice(&rows[16 * n..16 * n + 16]);
        }
        let lanes: [u8; 16] = core::array::from_fn(|k| bs[k / 4]);
        let mut want = sets;
        filter_lanes(&mut want, &lanes, false, &t);
        match t.edge(bs) {
            None => prop_assert_eq!(want, sets, "an edge skipped although it filters"),
            Some(f) => {
                let mut got = rows.clone();
                edge::luma_h(&mut got, 16, &f);
                let flat: Vec<u8> = want.iter().flatten().copied().collect();
                prop_assert_eq!(got, flat);
            }
        }
    }
}
