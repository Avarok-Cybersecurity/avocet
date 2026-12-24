//! Packed RGB converted with the BT.709 limited-range equations (E.2.1, Table E-5), the
//! packed byte orders agreeing, and vertical flip.

mod common;

use avocet_core::input::Layout;
use common::input::{H, W, convert, yuv};

/// E.2.1 with Table E-5 (Kr = 0.2126, Kb = 0.0722), 8-bit limited range, in floating point.
fn bt709(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (kr, kb) = (0.2126, 0.0722);
    let ey = kr * r + (1.0 - kr - kb) * g + kb * b;
    let (epb, epr) = ((b - ey) / (2.0 * (1.0 - kb)), (r - ey) / (2.0 * (1.0 - kr)));
    (
        16.0 + 219.0 * ey / 255.0,
        128.0 + 224.0 * epb / 255.0,
        128.0 + 224.0 * epr / 255.0,
    )
}

fn rgb_picture() -> Vec<u8> {
    (0..W * H)
        .flat_map(|i| [(i * 41 % 256) as u8, (255 - i * 23 % 256) as u8, (i * 97 % 256) as u8])
        .collect()
}

#[test]
fn rgb_converts_with_bt709_limited_range() {
    let rgb = rgb_picture();
    let src = convert(Layout::Rgb, false, &[(&rgb, 3 * W)]);
    let pic = src.picture();
    for (i, px) in rgb.chunks(3).enumerate() {
        let (ey, _, _) = bt709(f64::from(px[0]), f64::from(px[1]), f64::from(px[2]));
        assert_eq!(pic.y.at(i % W, i / W), ey.round() as u8, "luma of pixel {i}");
    }
    for cy in 0..H / 2 {
        for cx in 0..W / 2 {
            let (mut cb, mut cr) = (0.0, 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let px = &rgb[3 * ((2 * cy + dy) * W + 2 * cx + dx)..][..3];
                let (_, b, r) = bt709(f64::from(px[0]), f64::from(px[1]), f64::from(px[2]));
                (cb, cr) = (cb + b / 4.0, cr + r / 4.0);
            }
            let (got_b, got_r) = (f64::from(pic.cb.at(cx, cy)), f64::from(pic.cr.at(cx, cy)));
            assert!((got_b - cb).abs() <= 0.5 + 1e-9, "Cb ({cx}, {cy}): {got_b} vs {cb}");
            assert!((got_r - cr).abs() <= 0.5 + 1e-9, "Cr ({cx}, {cy}): {got_r} vs {cr}");
        }
    }
}

#[test]
fn grey_rgb_is_limited_range_grey() {
    for v in [0u8, 1, 128, 254, 255] {
        let rgb = vec![v; 3 * W * H];
        let pic = convert(Layout::Rgb, false, &[(&rgb, 3 * W)]).picture().clone();
        let want = (16.0 + 219.0 * f64::from(v) / 255.0).round() as u8;
        assert_eq!(pic.y.at(0, 0), want, "grey {v}");
        assert_eq!((pic.cb.at(0, 0), pic.cr.at(0, 0)), (128, 128), "grey {v} has no chroma");
    }
}

#[test]
fn packed_orders_agree() {
    let rgb = rgb_picture();
    let reference = convert(Layout::Rgb, false, &[(&rgb, 3 * W)]);
    let swap = |px: &[u8], alpha: Option<u8>, bgr: bool| -> Vec<u8> {
        let (r, g, b) = (px[0], px[1], px[2]);
        let mut out = if bgr { vec![b, g, r] } else { vec![r, g, b] };
        out.extend(alpha);
        out
    };
    let bgr: Vec<u8> = rgb.chunks(3).flat_map(|p| swap(p, None, true)).collect();
    let bgra: Vec<u8> = rgb.chunks(3).flat_map(|p| swap(p, Some(7), true)).collect();
    let rgba: Vec<u8> = rgb.chunks(3).flat_map(|p| swap(p, Some(200), false)).collect();
    let got = [
        convert(Layout::Bgr, false, &[(&bgr, 3 * W)]),
        convert(Layout::Bgra, false, &[(&bgra, 4 * W)]),
        convert(Layout::Rgba, false, &[(&rgba, 4 * W)]),
    ];
    for (name, g) in ["bgr", "bgra", "rgba"].iter().zip(got) {
        assert_eq!(g.picture(), reference.picture(), "{name} differs from rgb");
    }
}

#[test]
fn vertical_flip_reads_rows_bottom_up() {
    let (y, u, v) = yuv();
    let rev = |p: &[u8], w: usize| -> Vec<u8> { p.chunks(w).rev().flatten().copied().collect() };
    let upright = convert(Layout::I420, false, &[(&y, W), (&u, W / 2), (&v, W / 2)]);
    let (fy, fu, fv) = (rev(&y, W), rev(&u, W / 2), rev(&v, W / 2));
    let flipped = convert(Layout::I420, true, &[(&fy, W), (&fu, W / 2), (&fv, W / 2)]);
    assert_eq!(flipped.picture(), upright.picture());
    let rgb = rgb_picture();
    let flipped_rgb = convert(Layout::Rgb, true, &[(&rev(&rgb, 3 * W), 3 * W)]);
    assert_eq!(
        flipped_rgb.picture(),
        convert(Layout::Rgb, false, &[(&rgb, 3 * W)]).picture()
    );
}
