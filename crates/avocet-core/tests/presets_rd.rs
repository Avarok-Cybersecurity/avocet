//! Which rows decide by rate and distortion, and how far each goes.

use avocet_core::params::presets::lookup;
use avocet_core::params::{PRESETS, Preset, SearchPattern, SubpelRing};

/// From superfast on: coding the candidates of a search without partitions was measured to need
/// 13 to 21 % fewer bits at equal quality than veryfast's partition search without it, for the
/// same instructions. ultrafast, which tries Intra_16x16 only, gains nothing for the time.
#[test]
fn the_rows_from_superfast_on_decide_by_rate_and_distortion() {
    let decides = PRESETS.map(|r| r.rd.is_some());
    assert_eq!(decides, [false, true, true, true, true, true, true, true, true, true]);
    let within = PRESETS.map(|r| r.rd.map_or(0, |rd| rd.within_percent));
    assert_eq!(within, [0, 100, 100, 100, 100, 100, 125, 200, 200, 200]);
}

/// A macroblock that needs no residual when skipped is compared with the motion beside it
/// where decisions use rates: 4 % fewer bits at medium, 3 % at slower. That motion is always
/// refined from slower on: 2 % fewer bits, for a tenth of medium's instructions. superfast does
/// not compare: that is what veryfast adds to it.
#[test]
fn a_skip_is_compared_with_the_motion_beside_it() {
    for r in &PRESETS {
        let slow = matches!(r.preset, Preset::Slower | Preset::Veryslow | Preset::Placebo);
        let rd =
            r.rd.map_or((None, false, false), |rd| (rd.still_bits, rd.still_refined, rd.vectors));
        let still = (r.rd.is_some() && r.preset != Preset::Superfast).then_some(20);
        assert_eq!(rd, (still, slow, slow), "{:?}", r.preset);
    }
}

/// superfast and veryfast code each candidate once, with the transform its estimate chooses:
/// 11 % fewer instructions for 2.5 % more bits. They share one search, refined over the cross.
#[test]
fn superfast_and_veryfast_code_each_candidate_with_one_transform() {
    for r in &PRESETS {
        let one = r.rd.is_some_and(|rd| rd.one_transform);
        let fast = matches!(r.preset, Preset::Superfast | Preset::Veryfast);
        assert_eq!(one, fast, "{:?}", r.preset);
    }
    let (fast, very) = (lookup(Preset::Superfast).motion, lookup(Preset::Veryfast).motion);
    assert_eq!(very, fast);
    assert_eq!((very.subpel_ring, very.partitions), (SubpelRing::Cross, false));
}

/// faster and fast are medium with one B picture and ten frames of lookahead: with decisions by
/// rate and distortion three B pictures are worth 3 % more bits than one, for less time, where
/// the lookahead is long.
#[test]
fn faster_and_fast_are_medium_with_one_b_picture() {
    let medium = lookup(Preset::Medium);
    for preset in [Preset::Faster, Preset::Fast] {
        let r = lookup(preset);
        assert_eq!(
            (r.motion, r.rd, r.refs),
            (medium.motion, medium.rd, medium.refs),
            "{preset:?}"
        );
        assert_eq!(r.motion.method, SearchPattern::Diamond);
        assert_eq!((r.bframes, r.lookahead), (1, 10), "{preset:?}");
    }
    for r in &PRESETS {
        assert_eq!(
            r.bframes,
            if r.lookahead >= 40 { 3 } else { 1 },
            "{:?}: B pictures",
            r.preset
        );
    }
}
