//! The P_Skip motion vector (8.4.1.1): the encoder's derivation against the clause oracle.

mod motion_oracle;

use avocet_core::inter::Mv;
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::inter::skip::skip_mv;
use motion_oracle::{Pic, Rng, ctx, decision};

#[test]
fn vs_clause_8_4_1_1() {
    let mut rng = Rng(0xdead_beef_cafe_f00d);
    let (mut checked, mut nonzero) = (0, 0);
    for _ in 0..400 {
        let pic = Pic::random(&mut rng, 5, 4, 2);
        let decisions: Vec<_> = pic.mbs.iter().map(decision).collect();
        for cur in 0..pic.mbs.len() {
            let nb = MotionNb::gather(&decisions[..cur], &ctx(&pic, cur));
            let want = motion_oracle::skip_mv(&pic, cur);
            assert_eq!(skip_mv(&nb), want, "MB {cur}");
            checked += 1;
            nonzero += usize::from(want != Mv::ZERO);
        }
    }
    assert!(
        checked == 8000 && nonzero > 1000,
        "{checked} checked, {nonzero} non-zero"
    );
}
