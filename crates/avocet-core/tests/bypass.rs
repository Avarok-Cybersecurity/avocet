//! The intra residual transform-bypass process (8.5.15): the decoder's accumulation
//! (8-411..8-413) evaluated from the equations, and the encoder's differencing as its inverse.

use avocet_core::transform::bypass;
use proptest::prelude::*;

/// r_ij = sum_{k<=i} f_kj (vertical, horPredFlag 0) or sum_{k<=j} f_ik (horizontal).
fn accumulate_by_equations(f: &[i32], n: usize, horizontal: bool) -> Vec<i32> {
    (0..n * n)
        .map(|at| {
            let (i, j) = (at / n, at % n);
            if horizontal {
                (0..=j).map(|k| f[i * n + k]).sum()
            } else {
                (0..=i).map(|k| f[k * n + j]).sum()
            }
        })
        .collect()
}

proptest! {
    #[test]
    fn accumulate_matches_equations(
        n in prop::sample::select(vec![4usize, 8, 16]),
        horizontal in any::<bool>(),
        seed in prop::collection::vec(-510i32..=510, 256),
    ) {
        let f = &seed[..n * n];
        let mut r = f.to_vec();
        bypass::accumulate(&mut r, n, horizontal);
        prop_assert_eq!(r, accumulate_by_equations(f, n, horizontal));
    }

    #[test]
    fn difference_inverts_accumulate(
        n in prop::sample::select(vec![4usize, 8, 16]),
        horizontal in any::<bool>(),
        seed in prop::collection::vec(-255i32..=255, 256),
    ) {
        let residual = &seed[..n * n];
        let mut coded = residual.to_vec();
        bypass::difference(&mut coded, n, horizontal);
        prop_assert_eq!(accumulate_by_equations(&coded, n, horizontal), residual.to_vec());
    }
}

#[test]
fn difference_of_a_ramp_is_its_step() {
    let ramp: Vec<i32> = (0..16).map(|k| (k % 4) * 3).collect();
    let mut h = ramp.clone();
    bypass::difference(&mut h, 4, true);
    assert_eq!(h, [0, 3, 3, 3].repeat(4));
    let mut v = ramp;
    bypass::difference(&mut v, 4, false);
    assert_eq!(&v[..4], &[0, 3, 6, 9]);
    assert!(v[4..].iter().all(|&x| x == 0));
}
