//! R33-R36: images, their validation, packed RGB, and the unchecked constructor.

use super::{H, W, i420, image, setup};
use x264::{Colorspace, Encoding, Image, Modifier, Plane};

#[test]
#[should_panic]
fn r33_image_new_panics_on_plane_count() {
    let y = vec![0u8; (W * H) as usize];
    let _ = Image::new(Colorspace::I420, W, H, &[Plane { stride: W, data: &y }]);
}

#[test]
fn r33_image_new_panics() {
    let (y, c) = (vec![0u8; (W * H) as usize], vec![0u8; (W * H / 4) as usize]);
    let cases: [Vec<Plane<'_>>; 3] = [
        vec![
            Plane {
                stride: W - 1,
                data: &y,
            },
            Plane {
                stride: W / 2,
                data: &c,
            },
            Plane {
                stride: W / 2,
                data: &c,
            },
        ],
        vec![
            Plane {
                stride: W,
                data: &y[1..],
            },
            Plane {
                stride: W / 2,
                data: &c,
            },
            Plane {
                stride: W / 2,
                data: &c,
            },
        ],
        vec![
            Plane { stride: W, data: &y },
            Plane {
                stride: W / 2,
                data: &c[1..],
            },
            Plane {
                stride: W / 2,
                data: &c,
            },
        ],
    ];
    for (n, planes) in cases.iter().enumerate() {
        let r = std::panic::catch_unwind(|| Image::new(Colorspace::I420, W, H, planes).width());
        assert!(r.is_err(), "case {n} must panic");
    }
    let ok = [
        Plane { stride: W, data: &y },
        Plane {
            stride: W / 2,
            data: &c,
        },
        Plane {
            stride: W / 2,
            data: &c,
        },
    ];
    assert_eq!(Image::new(Colorspace::I420, W, H, &ok).width(), W);
    let too_short = vec![0u8; 10];
    assert!(std::panic::catch_unwind(|| Image::rgb(W, H, &too_short).width()).is_err());
}

#[test]
fn r34_rgb_converted() {
    let grey = vec![128u8; (3 * W * H) as usize];
    let mut enc = setup().build(Colorspace::RGB, W, H).expect("RGB builds");
    let (data, _) = enc.encode(0, Image::rgb(W, H, &grey)).expect("encode");
    let stream = data.entirety().to_vec();
    #[cfg(feature = "avocet")]
    {
        let rec = enc.reconstruction().expect("requested");
        let want = (16.0f64 + 219.0 * 128.0 / 255.0).round() as u8;
        assert!(
            rec.planes[0].0[..W as usize].iter().all(|&v| v.abs_diff(want) <= 1),
            "limited-range luma"
        );
        let t = super::stream::trace(&stream);
        let colour = ["colour_primaries", "transfer_characteristics", "matrix_coefficients"];
        assert_eq!(
            colour.map(|f| super::stream::first(&t, f)),
            [1, 1, 1],
            "Q10: BT.709 signalled"
        );
        assert_eq!(super::stream::first(&t, "video_full_range_flag"), 0);
    }
    for (csp, img) in [
        (Colorspace::BGR, Image::bgr(W, H, &grey)),
        (Colorspace::BGRA, Image::bgra(W, H, &vec![9u8; (4 * W * H) as usize])),
    ] {
        assert_eq!(img.encoding(), Encoding::from(csp));
        let mut e = setup().build(csp, W, H).expect("builds");
        assert!(e.encode(1, img).is_ok());
    }
}

#[test]
#[allow(unsafe_code)]
fn r35_unchecked_validated() {
    let y = vec![0u8; 8];
    // SAFETY: deliberately invalid planes; avocet validates them at encode.
    let bad = unsafe { Image::new_unchecked(Encoding::from(Colorspace::I420), W, H, &[Plane { stride: W, data: &y }]) };
    assert_eq!((bad.width(), bad.height()), (W, H));
    #[cfg(feature = "avocet")]
    {
        let mut enc = super::encoder();
        assert_eq!(
            enc.encode(0, bad).err(),
            Some(x264::Error),
            "Err, never an out-of-bounds read"
        );
    }
}

#[test]
fn r36_image_accessors() {
    let pic = i420(0);
    let img = image(&pic);
    assert_eq!(
        (img.width(), img.height(), img.encoding()),
        (W, H, Encoding::from(Colorspace::I420))
    );
    // x264 0.5 aborts here ("invalid enum value", found by the reference build); avocet
    // takes VerticalFlip (COMPAT R40).
    #[cfg(feature = "avocet")]
    {
        let flip = Encoding::from(Colorspace::I420).add_modifier(Modifier::VerticalFlip);
        let planes = [
            Plane {
                stride: W,
                data: &pic.0,
            },
            Plane {
                stride: W / 2,
                data: &pic.1,
            },
            Plane {
                stride: W / 2,
                data: &pic.2,
            },
        ];
        assert_eq!(Image::new(flip, W, H, &planes).encoding(), flip);
    }
}
