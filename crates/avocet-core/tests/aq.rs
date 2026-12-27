//! Adaptive quantisation offsets (COMPAT C37/C38): lower QP in flat areas, higher in
//! textured ones, zero mean, scaled by the strength.

use avocet_core::analysis::aq::{MAX_OFFSET, log2_q8, offsets};
use avocet_core::frame::Plane;
use avocet_core::input::summary::LumaSums;
use avocet_core::kernels::Kernels;
use avocet_core::params::Geometry;

#[test]
fn log2_q8_is_accurate() {
    for x in [1u64, 2, 3, 5, 255, 256, 1000, 65_536, 65_537, 1 << 40, u64::MAX / 3] {
        let want = (x as f64).log2() * 256.0;
        let got = f64::from(log2_q8(x));
        assert!(
            got <= want + 1e-9 && want - got < 1.0 + 1e-9,
            "log2_q8({x}) = {got}, exact {want}"
        );
    }
}

/// Left half flat grey, right half noise of the given amplitude.
fn half_flat(w: usize, h: usize, amp: u32) -> Plane {
    let mut p = Plane::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let n = ((x as u32).wrapping_mul(2_654_435_761) ^ (y as u32).wrapping_mul(40_503)) >> 13;
            let v = if x < w / 2 { 120 } else { 120 - amp / 2 + n % (amp + 1) };
            p.set(x, y, v as u8);
        }
    }
    p
}

#[test]
fn flat_gets_lower_qp_than_texture() {
    let geo = Geometry::new(128, 64).expect("size");
    let off = offsets(&LumaSums::of(&half_flat(128, 64, 60), &Kernels::portable()), &geo, 100);
    assert_eq!(off.len(), geo.mb_count());
    for (a, &o) in off.iter().enumerate() {
        let flat = a % geo.mb_width() < geo.mb_width() / 2;
        if flat {
            assert!(o < 0, "flat MB {a}: offset {o}");
        } else {
            assert!(o > 0, "textured MB {a}: offset {o}");
        }
        assert!(i32::from(o).abs() <= MAX_OFFSET);
    }
    let sum: i32 = off.iter().map(|&o| i32::from(o)).sum();
    assert!(sum.abs() <= off.len() as i32 / 2, "offsets have about zero mean: {sum}");
}

#[test]
fn strength_scales_the_offsets() {
    let geo = Geometry::new(128, 64).expect("size");
    let pic = half_flat(128, 64, 30);
    assert!(
        offsets(&LumaSums::of(&pic, &Kernels::portable()), &geo, 0)
            .iter()
            .all(|&o| o == 0),
        "strength 0: no AQ"
    );
    let one = offsets(&LumaSums::of(&pic, &Kernels::portable()), &geo, 100);
    let two = offsets(&LumaSums::of(&pic, &Kernels::portable()), &geo, 200);
    for (a, b) in one.iter().zip(&two) {
        let want = (2 * i32::from(*a)).clamp(-MAX_OFFSET, MAX_OFFSET);
        assert!((i32::from(*b) - want).abs() <= 1, "strength 1: {a}, strength 2: {b}");
    }
    let uniform = offsets(&LumaSums::of(&half_flat(128, 64, 0), &Kernels::portable()), &geo, 300);
    assert!(uniform.iter().all(|&o| o == 0), "a uniform picture has no offsets");
}
