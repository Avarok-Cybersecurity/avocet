//! The co-located motion a B picture reads (`MbRecord::corners`, 8.4.1.2.1): list 0's motion
//! wherever the block has list-0 motion, list 1's only where it has none. A P picture's
//! records (list 0 only) give exactly their list-0 motion, as before reference B pictures; a
//! reference B picture's list-1-only blocks give their list-1 motion, and intra blocks stay
//! intra.

use avocet_core::analysis::MbRecord;
use avocet_core::inter::{BiMotion, BlockMotion, Mv};

fn m(ref_idx: i8, x: i16, y: i16) -> BlockMotion {
    BlockMotion {
        ref_idx,
        mv: Mv { x, y },
    }
}

#[test]
fn a_p_picture_gives_its_list_0_motion() {
    let mut r = MbRecord::BLANK;
    let l0 = [m(0, 3, -1), m(1, 0, 0), m(0, -7, 4), m(2, 5, 5)];
    r.motion = l0.map(|l0| BiMotion {
        l0,
        l1: BlockMotion::INTRA,
    });
    assert_eq!(r.corners(), l0);
}

#[test]
fn list_1_only_where_list_0_is_unused() {
    let mut r = MbRecord::BLANK;
    r.motion = [
        BiMotion {
            l0: m(0, 1, 1),
            l1: m(0, 9, 9),
        },
        BiMotion {
            l0: BlockMotion::INTRA,
            l1: m(0, -2, 3),
        },
        BiMotion::INTRA,
        BiMotion {
            l0: m(0, 4, 0),
            l1: BlockMotion::INTRA,
        },
    ];
    assert_eq!(r.corners(), [m(0, 1, 1), m(0, -2, 3), BlockMotion::INTRA, m(0, 4, 0)]);
}
