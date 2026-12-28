//! What later pictures copy (`ratecontrol::propagation`): weights follow the vectors by area,
//! shares fall with the residual, and QPs only ever go down for it.

use avocet_core::analysis::aq::MAX_OFFSET;
use avocet_core::ratecontrol::propagation::{Node, Parent, expected_error, inherited, lowered, own_weight, share};

/// A frame of 4x3 blocks that weigh 1, each predicted from `parents` with one vector and share.
fn frame(display: u64, parents: &[(u64, (i32, i32), f32)]) -> Node {
    let parent = |&(display, v, share): &(u64, (i32, i32), f32)| Parent {
        display,
        vectors: vec![v; 12],
        shares: vec![share; 12],
    };
    Node {
        display,
        across: 4,
        own: vec![1.0; 12],
        parents: parents.iter().map(parent).collect(),
    }
}

/// `n` as only block `at` predicts, with vector `v`.
fn only(mut n: Node, at: usize, v: (i32, i32)) -> Node {
    for p in &mut n.parents {
        p.shares = (0..12).map(|i| if i == at { p.shares[i] } else { 0.0 }).collect();
        p.vectors[at] = v;
    }
    n
}

#[test]
fn a_moved_block_gives_back_by_area() {
    let first = frame(0, &[]);
    let next = only(frame(1, &[(0, (0, 0), 0.5)]), 5, (2, -4));
    let got = inherited([&first, &next].into_iter());
    let mut want = [0.0f32; 12];
    // Block 5 is at (8, 8): moved to (10, 4) it lies over blocks 1, 2, 5 and 6.
    for (at, area) in [(1, 6 * 4), (2, 2 * 4), (5, 6 * 4), (6, 2 * 4)] {
        want[at] = 0.5 * area as f32 / 64.0;
    }
    assert_eq!(got, want);
}

#[test]
fn weights_add_up_along_a_chain() {
    let still = |d: u64| frame(d, &[(d - 1, (0, 0), 1.0)]);
    let chain = [frame(0, &[]), still(1), still(2), still(3)];
    assert_eq!(inherited(chain.iter()), [3.0; 12], "three pictures show the same block");
    let half = |d: u64| frame(d, &[(d - 1, (0, 0), 0.5)]);
    let fading = [frame(0, &[]), half(1), half(2)];
    assert_eq!(inherited(fading.iter()), [0.75; 12]);
}

#[test]
fn a_picture_between_two_gives_to_both_and_an_intra_picture_to_none() {
    // Coding order: 0, then 2 from 0, then 1 between them.
    let gop = [
        frame(0, &[]),
        frame(2, &[(0, (0, 0), 0.5)]),
        frame(1, &[(0, (0, 0), 0.25), (2, (0, 0), 0.25)]),
    ];
    assert_eq!(inherited(gop[1..].iter()), [0.25; 12]);
    assert_eq!(inherited(gop.iter()), [0.25 + 0.5 * 1.25; 12]);
    let cut = [frame(0, &[]), frame(1, &[]), frame(2, &[(1, (0, 0), 1.0)])];
    assert_eq!(inherited(cut.iter()), [0.0; 12], "nothing passes a cut");
}

#[test]
fn shares_fall_with_the_residual() {
    let error = expected_error(25.0);
    assert_eq!(share(1000, 0, error), 1.0, "an exact copy keeps everything");
    assert_eq!(share(1000, 1000, error), 0.0, "intra prediction does as well");
    assert_eq!(share(0, 0, error), 0.0, "flat: intra prediction does as well");
    let shares: Vec<f32> = (0..=20).map(|i| share(2000, 100 * i, error)).collect();
    assert!(shares.windows(2).all(|w| w[1] < w[0]), "{shares:?}");
    assert!(
        share(1000, 300, expected_error(31.0)) > share(1000, 300, error),
        "coarser pictures keep more"
    );
}

#[test]
fn copied_blocks_get_lower_qps() {
    for offset in [-MAX_OFFSET as i8, -3, 0, 7, MAX_OFFSET as i8] {
        let own = own_weight(offset);
        assert_eq!(lowered(offset, own, 0.0), offset, "nothing copies it");
        let mut last = offset;
        for copies in 1..200 {
            let q = lowered(offset, own, own * copies as f32);
            assert!(
                q <= last && i32::from(q) >= -MAX_OFFSET,
                "{offset}: {copies} copies give {q}"
            );
            last = q;
        }
    }
    assert_eq!(
        lowered(3, own_weight(3), own_weight(3)),
        1,
        "twice the weight: two steps"
    );
}
