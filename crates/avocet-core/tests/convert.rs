//! Input layouts (design 1.1, decision D8): plane shapes and validation for every layout,
//! the four native 4:2:0 layouts agreeing sample for sample, padding, refused layouts.

mod common;

use avocet_core::input::{InputError, Layout, PlaneRef, SourceFrame, check_planes};
use common::input::{H, W, convert, geo, interleave, yuv};

#[test]
fn every_layout_has_its_plane_shapes() {
    let counts: Vec<usize> = [
        Layout::I420,
        Layout::Yv12,
        Layout::Nv12,
        Layout::Nv21,
        Layout::I422,
        Layout::Yv16,
        Layout::Nv16,
        Layout::Yuyv,
        Layout::Uyvy,
        Layout::V210,
        Layout::I444,
        Layout::Yv24,
        Layout::Bgr,
        Layout::Bgra,
        Layout::Rgb,
        Layout::Rgba,
    ]
    .iter()
    .map(|l| l.planes(6, 4, false).as_slice().len())
    .collect();
    assert_eq!(counts, [3, 3, 2, 2, 3, 3, 2, 1, 1, 1, 3, 3, 1, 1, 1, 1]);
    let rows = |l: Layout, hd| -> Vec<(usize, usize)> {
        l.planes(6, 4, hd)
            .as_slice()
            .iter()
            .map(|s| (s.row_bytes, s.rows))
            .collect()
    };
    assert_eq!(rows(Layout::I420, false), [(6, 4), (3, 2), (3, 2)]);
    assert_eq!(rows(Layout::I420, true), [(12, 4), (6, 2), (6, 2)]);
    assert_eq!(rows(Layout::Nv16, false), [(6, 4), (6, 4)]);
    assert_eq!(rows(Layout::Yuyv, false), [(12, 4)]);
    assert_eq!(
        rows(Layout::V210, true),
        [(16, 4)],
        "V210 is 10-bit packed by definition"
    );
    assert_eq!(rows(Layout::Bgra, false), [(24, 4)]);
    assert_eq!(rows(Layout::I420, false), rows(Layout::Yv12, false));
}

#[test]
fn check_planes_refuses_bad_planes() {
    let data = [0u8; 128];
    let ok = [PlaneRef { stride: 6, data: &data }, PlaneRef { stride: 3, data: &data }];
    assert_eq!(
        check_planes(Layout::I420, W, H, false, &ok),
        Err(InputError::PlaneCount { expected: 3, got: 2 })
    );
    let narrow = [PlaneRef { stride: 5, data: &data }];
    assert_eq!(
        check_planes(Layout::Rgb, W, H, false, &narrow),
        Err(InputError::StrideTooSmall {
            plane: 0,
            stride: 5,
            width: 18
        })
    );
    let short = [PlaneRef {
        stride: 18,
        data: &data[..18 * 3 + 17],
    }];
    assert_eq!(
        check_planes(Layout::Rgb, W, H, false, &short),
        Err(InputError::PlaneTooShort {
            plane: 0,
            len: 71,
            needed: 72
        })
    );
    let exact = [PlaneRef {
        stride: 18,
        data: &data[..18 * 3 + 18],
    }];
    assert_eq!(check_planes(Layout::Rgb, W, H, false, &exact), Ok(()));
    let empty = [PlaneRef { stride: 0, data: &[] }];
    assert_eq!(
        check_planes(Layout::Rgb, 0, 0, false, &empty),
        Ok(()),
        "a 0x0 picture needs no bytes"
    );
}

#[test]
fn native_420_layouts_agree() {
    let (y, u, v) = yuv();
    let reference = convert(Layout::I420, false, &[(&y, W), (&u, W / 2), (&v, W / 2)]);
    let yv12 = convert(Layout::Yv12, false, &[(&y, W), (&v, W / 2), (&u, W / 2)]);
    let nv12 = convert(Layout::Nv12, false, &[(&y, W), (&interleave(&u, &v), W)]);
    let nv21 = convert(Layout::Nv21, false, &[(&y, W), (&interleave(&v, &u), W)]);
    for (name, other) in [("yv12", yv12), ("nv12", nv12), ("nv21", nv21)] {
        assert_eq!(other.picture(), reference.picture(), "{name} differs from i420");
    }
    let strided: Vec<u8> = y.chunks(W).flat_map(|r| r.iter().copied().chain([9u8; 3])).collect();
    let wide = convert(Layout::I420, false, &[(&strided, W + 3), (&u, W / 2), (&v, W / 2)]);
    assert_eq!(
        wide.picture(),
        reference.picture(),
        "stride beyond the width is skipped"
    );
}

#[test]
fn padding_repeats_the_edge() {
    let (y, u, v) = yuv();
    let pic = convert(Layout::I420, false, &[(&y, W), (&u, W / 2), (&v, W / 2)])
        .picture()
        .clone();
    assert_eq!(pic.y.width(), 16, "padded to one macroblock");
    assert_eq!(pic.y.at(15, 0), y[W - 1]);
    assert_eq!(pic.y.at(3, 15), y[(H - 1) * W + 3]);
    assert_eq!(pic.cr.at(7, 7), v[v.len() - 1]);
}

#[test]
fn other_layouts_are_refused() {
    let data = [0u8; 4096];
    for layout in [
        Layout::I422,
        Layout::Yv16,
        Layout::Nv16,
        Layout::Yuyv,
        Layout::Uyvy,
        Layout::V210,
        Layout::I444,
        Layout::Yv24,
    ] {
        let planes: Vec<PlaneRef<'_>> = (0..layout.planes(W, H, false).as_slice().len())
            .map(|_| PlaneRef {
                stride: 64,
                data: &data,
            })
            .collect();
        assert!(!layout.encodable());
        assert_eq!(
            SourceFrame::convert(&geo(), layout, false, &planes).err(),
            Some(InputError::Unsupported(layout))
        );
    }
}
