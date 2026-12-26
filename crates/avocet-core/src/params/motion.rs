//! How the encoder searches for motion and measures what it decides between.

/// The integer motion search pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchPattern {
    /// Small diamond (four neighbours, step 1) until the centre is best.
    Diamond,
    /// Hexagon (six neighbours, radius 2) until the centre is best, then one small diamond.
    Hexagon,
}

/// The neighbours each sub-sample refinement step tries around the current best vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubpelRing {
    /// The four horizontal and vertical neighbours.
    Cross,
    /// All eight neighbours.
    Square,
}

/// Motion estimation and inter mode decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub method: SearchPattern,
    /// Integer search range around the predicted vector, in luma samples.
    pub range: u16,
    /// Sub-sample refinement: 0 integer only, 1 half-sample, 2 half then quarter-sample,
    /// 3 like 2 with each step repeated until it stops improving.
    pub subpel: u8,
    /// The neighbours each refinement step tries.
    pub subpel_ring: SubpelRing,
    /// Whether P16x8, P8x16 and P8x8 are tried besides P16x16.
    pub partitions: bool,
    /// Whether a macroblock whose P_Skip prediction leaves no coded residual stops there.
    pub early_skip: bool,
}

/// How mode decision and sub-sample refinement measure a prediction's distortion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metric {
    /// Sum of absolute Hadamard-transformed differences.
    Satd,
    /// Sum of absolute differences.
    Sad,
}
