//! The P-frame settings of `resolve`: IDR placement (keyint, min-keyint, scenecut), the
//! reference count and the motion search. Values clamp where x264 clamps (spec 02).

use super::params::{Keyint, MinKeyint, Params, SearchPattern};
use super::settings::{KeyintSetting, MeMethod, Settings};
use core::num::NonZeroU32;

/// x264's `--subme` 0..=11 onto avocet's sub-sample refinement levels (COMPAT C41): 0
/// integer only, 1 half-sample, 2 and 3 one half-then-quarter pass, 4 and up the repeated
/// passes (level 3).
pub fn subpel_of_subme(subme: u8) -> u8 {
    match subme {
        0 => 0,
        1 => 1,
        2 | 3 => 2,
        _ => 3,
    }
}

fn frames(n: i64) -> NonZeroU32 {
    NonZeroU32::new(n.clamp(1, i64::from(u32::MAX)) as u32).expect("clamped to at least 1")
}

/// Applies the explicit settings over the preset's values. The ranges were checked by
/// `check_ranges`; what remains are x264's clamps: keyint 0 → 1, ref 0..=16, merange 4..
pub fn apply(s: &Settings, p: &mut Params) {
    p.keyint = match s.keyint {
        None => p.keyint,
        Some(KeyintSetting::Frames(n)) => Keyint::Frames(frames(n)),
        Some(KeyintSetting::Infinite) => Keyint::Infinite,
    };
    p.min_keyint = match s.min_keyint {
        None | Some(0) => MinKeyint::Auto,
        Some(n) => MinKeyint::Frames(frames(i64::from(n))),
    };
    p.scenecut = s.scenecut.map_or(p.scenecut, |v| v as u32);
    p.refs = s.refs.map_or(p.refs, |r| r.clamp(1, 16) as u8);
    p.bframes = s.bframes.map_or(p.bframes, |b| b.clamp(0, 16) as u8);
    if !p.admits_bframes() {
        p.bframes = 0;
    }
    p.lookahead = match s.lookahead {
        _ if s.tune.zerolatency => 0,
        // A row that has none does not get one: its B pictures and AQ are not set for it.
        Some(n) if p.lookahead > 0 => n.clamp(0, 250) as u16,
        _ => p.lookahead,
    };
    let m = &mut p.motion;
    m.method = match s.me {
        None => m.method,
        Some(MeMethod::Dia) => SearchPattern::Diamond,
        Some(MeMethod::Hex | MeMethod::Umh | MeMethod::Esa | MeMethod::Tesa) => SearchPattern::Hexagon,
    };
    m.range = s.merange.map_or(m.range, |r| r.clamp(4, 512) as u16);
    m.subpel = s.subme.map_or(m.subpel, |v| subpel_of_subme(v as u8));
    m.subpel_ring = s.subpel_ring.unwrap_or(m.subpel_ring);
    m.subpel_metric = s.subpel_metric.unwrap_or(m.subpel_metric);
    m.partitions = s.partitions.map_or(m.partitions, |parts| parts.p8x8);
    m.early_skip = s.fast_pskip.unwrap_or(m.early_skip);
    p.weighted_pred = s.weighted_pred.unwrap_or(p.weighted_pred);
}
