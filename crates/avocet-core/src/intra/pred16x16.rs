//! Intra_16x16 luma prediction (8.3.3, Table 8-4).

use super::{Edges, plane_sample};

pub type Edge16 = Edges<16, 16>;

pub const VERTICAL: u8 = 0;
pub const HORIZONTAL: u8 = 1;
pub const DC: u8 = 2;
pub const PLANE: u8 = 3;

pub fn allowed(mode: u8, e: &Edge16) -> bool {
    match mode {
        VERTICAL => e.has_top,
        HORIZONTAL => e.has_left,
        DC => true,
        PLANE => e.has_top && e.has_left && e.has_corner,
        _ => false,
    }
}

/// The 256 prediction samples, row-major (`16 * y + x`). The mode must be `allowed`.
pub fn predict(mode: u8, e: &Edge16) -> [u8; 256] {
    assert!(allowed(mode, e), "Intra_16x16 mode {mode} used without its neighbours");
    match mode {
        VERTICAL => core::array::from_fn(|n| e.top[n % 16]),
        HORIZONTAL => core::array::from_fn(|n| e.left[n / 16]),
        DC => [dc(e); 256],
        _ => plane(e),
    }
}

fn dc(e: &Edge16) -> u8 {
    let top: u32 = e.top.iter().map(|&v| u32::from(v)).sum();
    let left: u32 = e.left.iter().map(|&v| u32::from(v)).sum();
    match (e.has_top, e.has_left) {
        (true, true) => ((top + left + 16) >> 5) as u8,
        (false, true) => ((left + 8) >> 4) as u8,
        (true, false) => ((top + 8) >> 4) as u8,
        (false, false) => 128,
    }
}

/// 8-122..8-127. p[-1, -1] enters H and V through p[6 - 7, -1] and p[-1, 6 - 7].
fn plane(e: &Edge16) -> [u8; 256] {
    let top = |x: i32| i32::from(if x < 0 { e.corner } else { e.top[x as usize] });
    let left = |y: i32| i32::from(if y < 0 { e.corner } else { e.left[y as usize] });
    let h: i32 = (0..8).map(|k| (k + 1) * (top(8 + k) - top(6 - k))).sum();
    let v: i32 = (0..8).map(|k| (k + 1) * (left(8 + k) - left(6 - k))).sum();
    let a = 16 * (left(15) + top(15));
    let (b, c) = ((5 * h + 32) >> 6, (5 * v + 32) >> 6);
    core::array::from_fn(|n| plane_sample(a, b, c, (n % 16) as i32 - 7, (n / 16) as i32 - 7))
}
