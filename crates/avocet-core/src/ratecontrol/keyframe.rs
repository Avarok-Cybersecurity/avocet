//! Frame kinds (spec 05 §6, spec 04 §1): an IDR picture first and then exactly every keyint
//! frames; with scene-cut detection on, a cut becomes an IDR picture if at least min-keyint
//! frames have passed since the last one and a non-IDR I picture otherwise. Every other
//! frame is a P frame.

use super::types::FrameCost;
use crate::encoder::FrameKind;
use crate::params::{Keyint, MinKeyint, Params};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyframePlanner {
    /// None: infinite.
    keyint: Option<u32>,
    min_keyint: u32,
    scenecut: u8,
    /// Frames since the last IDR picture; None before the first frame.
    since_idr: Option<u32>,
}

impl KeyframePlanner {
    /// From `params.keyint`, `min_keyint` and `scenecut`; sensitivities above 100 act as 100.
    pub fn new(params: &Params) -> KeyframePlanner {
        let fps = params.fps;
        let keyint = match params.keyint {
            Keyint::Frames(k) => Some(k.get()),
            Keyint::Infinite => None,
        };
        let min_keyint = match (params.min_keyint, keyint) {
            (MinKeyint::Frames(m), _) => m.get(),
            (MinKeyint::Auto, Some(k)) => (k / 10).max(1),
            (MinKeyint::Auto, None) => fps.num.div_ceil(fps.den).max(1),
        };
        KeyframePlanner {
            keyint,
            min_keyint,
            scenecut: params.scenecut.min(100) as u8,
            since_idr: None,
        }
    }

    pub fn min_keyint(&self) -> u32 {
        self.min_keyint
    }

    /// Whether this planner looks for scene cuts at all (it needs inter costs then).
    pub fn detects_cuts(&self) -> bool {
        self.scenecut > 0 && self.keyint != Some(1)
    }

    /// The kind of the next frame.
    pub fn decide(&self, cost: &FrameCost) -> FrameKind {
        let Some(since) = self.since_idr else {
            return FrameKind::Idr;
        };
        let next = since + 1;
        if self.keyint.is_some_and(|k| next >= k) {
            return FrameKind::Idr;
        }
        if self.detects_cuts() && is_scene_cut(cost, self.scenecut) {
            return if next >= self.min_keyint {
                FrameKind::Idr
            } else {
                FrameKind::I
            };
        }
        FrameKind::P
    }

    pub fn commit(&mut self, kind: FrameKind) {
        self.since_idr = match (kind, self.since_idr) {
            (FrameKind::Idr, _) | (_, None) => Some(0),
            (_, Some(s)) => Some(s + 1),
        };
    }
}

/// avocet's scene-cut metric, with sensitivity s (0..=100; 0 never cuts). A cut needs both:
/// prediction from the previous frame saves little (inter / intra > 1 − s / 400; s = 40:
/// more than 90% of the intra cost remains), and the luma histogram changed
/// (histogram_change > 5 · (80 − s) thousandths; s = 40: 20%). The second test keeps fast
/// motion that the cheap search cannot follow, where the histogram stays put, from
/// counting as a cut (record 10.4).
pub fn is_scene_cut(cost: &FrameCost, scenecut: u8) -> bool {
    let s = u128::from(scenecut.min(100));
    match (cost.inter, cost.histogram_change) {
        (Some(inter), Some(change)) if s > 0 => {
            400 * u128::from(inter) > u128::from(cost.intra) * (400 - s)
                && u128::from(change) > 5 * 80u128.saturating_sub(s)
        }
        _ => false,
    }
}
