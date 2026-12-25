//! Motion vector prediction (8.4.1.3): the encoder's predictor, fed the neighbour motion its
//! window gives (the decisions' context entries), against the clause oracle over random
//! pictures of intra, P_Skip and partitioned macroblocks split into random whole-row slices.

mod common;
mod motion_oracle;

use avocet_core::inter::mvpred::{MotionNb, predict};
use avocet_core::inter::{BlockMotion, Partition};
use motion_oracle::{Model, Pic, Rng, ctx, decision, mvp};

#[test]
fn vs_clause_8_4_1_3() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let mut checked = 0;
    for _ in 0..300 {
        let pic = Pic::random(&mut rng, 5, 4, 3);
        let decisions: Vec<_> = pic.mbs.iter().map(decision).collect();
        let mut nbs = Vec::new();
        common::gather::walk(
            &decisions,
            |i| ctx(&pic, i),
            false,
            |_, _, win| {
                nbs.push(MotionNb::from_window(win, 0));
            },
        );
        for cur in 0..pic.mbs.len() {
            let Model::P { part, refs, mvs } = pic.mbs[cur] else {
                continue;
            };
            let nb = nbs[cur];
            let mut blocks = [BlockMotion::INTRA; 16];
            for idx in 0..part.count() {
                for ref_idx in 0..3 {
                    let got = predict(&nb, &blocks, part, idx, ref_idx);
                    let want = mvp(&pic, cur, Some(part), idx, ref_idx);
                    assert_eq!(got, want, "MB {cur} {part:?} partition {idx} ref {ref_idx}");
                    checked += 1;
                }
                let r = part.rect(idx);
                for by in r.y..r.y + r.h {
                    for bx in r.x..r.x + r.w {
                        blocks[4 * by + bx] = BlockMotion {
                            ref_idx: refs[idx],
                            mv: mvs[idx],
                        };
                    }
                }
            }
        }
    }
    assert!(checked > 20_000, "only {checked} predictions compared");
}

#[test]
fn directional_rules_are_exercised() {
    // A 16x8 lower partition whose left neighbour shares its reference takes A's vector
    // even when the median of A, B, C differs (8-204).
    let mut rng = Rng(7);
    let mut seen = 0;
    for _ in 0..400 {
        let pic = Pic::random(&mut rng, 3, 3, 2);
        let cur = 4;
        if let Model::P {
            part: Partition::P16x8,
            refs,
            ..
        } = pic.mbs[cur]
        {
            let n = motion_oracle::neighbours(&pic, cur, Some(Partition::P16x8), 1);
            if n[0].is_some_and(|a| a.0 == refs[1]) {
                seen += 1;
            }
        }
    }
    assert!(seen > 10, "the random pictures rarely hit 8-204: {seen}");
}
