//! R1, R2, R37-R43 and Q40: the value types, their traits and discriminants.

use std::hash::Hash;
use x264::{
    Colorspace, Data, Encoder, Encoding, Error, Flush, Image, Modifier, Picture, Plane, Preset, Priority, Setup, Tune,
    Unit,
};

fn value_traits<T: Clone + Copy + std::fmt::Debug + Eq + Hash + PartialEq>() {}

#[test]
fn r01_result_alias() {
    fn fails() -> x264::Result<u8> {
        Err(Error)
    }
    let r: std::result::Result<u8, Error> = fails();
    assert_eq!(r, Err(Error));
}

#[test]
fn r02_error_traits() {
    value_traits::<Error>();
    let Error = Error;
    #[cfg(feature = "avocet")]
    {
        assert_eq!(Error.to_string(), "avocet: encoder error");
        let boxed: Box<dyn std::error::Error> = Box::new(Error);
        assert_eq!(boxed.to_string(), "avocet: encoder error");
    }
}

#[test]
fn r37_plane_fields() {
    let data = [1u8, 2, 3];
    let p = Plane { stride: 3, data: &data };
    let Plane { stride, data: d } = p;
    assert_eq!((stride, d), (3, &data[..]));
}

#[test]
fn r38_encoding_bits() {
    value_traits::<Encoding>();
    let e = Encoding::from(Colorspace::NV12);
    assert_eq!(e.colorspace(), Colorspace::NV12);
    let flipped = e.add_modifier(Modifier::VerticalFlip);
    assert!(flipped.has_modifier(Modifier::VerticalFlip) && !flipped.has_modifier(Modifier::HighDepth));
    // x264 0.5 returns a wrong variant or aborts here (found by the reference build);
    // avocet masks the flags off.
    #[cfg(feature = "avocet")]
    assert_eq!(
        flipped.colorspace(),
        Colorspace::NV12,
        "flags leave the colourspace alone"
    );
    assert_eq!(flipped.remove_modifier(Modifier::VerticalFlip), e);
    assert_ne!(flipped, e);
    let both = flipped.add_modifier(Modifier::HighDepth);
    assert_eq!(both.remove_modifier(Modifier::HighDepth), flipped);
}

#[test]
fn r39_colorspace_values() {
    value_traits::<Colorspace>();
    let all = [
        (Colorspace::I420, 2),
        (Colorspace::YV12, 3),
        (Colorspace::NV12, 4),
        (Colorspace::NV21, 5),
        (Colorspace::I422, 6),
        (Colorspace::YV16, 7),
        (Colorspace::NV16, 8),
        (Colorspace::YUYV, 9),
        (Colorspace::UYVY, 10),
        (Colorspace::V210, 11),
        (Colorspace::I444, 12),
        (Colorspace::YV24, 13),
        (Colorspace::BGR, 14),
        (Colorspace::BGRA, 15),
        (Colorspace::RGB, 16),
    ];
    for (c, v) in all {
        assert_eq!(c as u32, v, "{c:?}");
    }
    #[cfg(feature = "avocet")]
    for (c, _) in all {
        let encodes = matches!(
            c,
            Colorspace::I420
                | Colorspace::YV12
                | Colorspace::NV12
                | Colorspace::NV21
                | Colorspace::RGB
                | Colorspace::BGR
                | Colorspace::BGRA
        );
        assert_eq!(super::setup().build(c, 32, 32).is_ok(), encodes, "{c:?}");
    }
}

#[test]
fn r40_modifier() {
    // x264 0.5's Modifier derives nothing (found by the reference build); avocet's derives
    // are additive.
    #[cfg(feature = "avocet")]
    value_traits::<Modifier>();
    assert_eq!(
        (Modifier::HighDepth as i32, Modifier::VerticalFlip as i32),
        (0x2000, 0x1000)
    );
    #[cfg(feature = "avocet")]
    {
        let deep = Encoding::from(Colorspace::I420).add_modifier(Modifier::HighDepth);
        assert!(super::setup().build(deep, 32, 32).is_err(), "no high bit depth");
        let flip = Encoding::from(Colorspace::I420).add_modifier(Modifier::VerticalFlip);
        let mut flipped = super::setup().build(flip, 32, 32).expect("VerticalFlip encodes");
        let mut upright = super::encoder();
        // Rows that differ, so reading them bottom-up shows (super::i420 varies along x only).
        let mut pic = super::i420(5);
        pic.0
            .iter_mut()
            .enumerate()
            .for_each(|(i, y)| *y = y.wrapping_add((i / 32 * 9) as u8));
        let rev = |p: &[u8], w: usize| -> Vec<u8> { p.chunks(w).rev().flatten().copied().collect() };
        let (y, u, v) = (rev(&pic.0, 32), rev(&pic.1, 16), rev(&pic.2, 16));
        let planes = [
            Plane { stride: 32, data: &y },
            Plane { stride: 16, data: &u },
            Plane { stride: 16, data: &v },
        ];
        flipped.encode(0, Image::new(flip, 32, 32, &planes)).expect("encode");
        upright.encode(0, super::image(&pic)).expect("encode");
        assert_eq!(
            flipped.reconstruction().expect("requested").to_i420(),
            upright.reconstruction().expect("requested").to_i420(),
            "rows read bottom-up"
        );
    }
}

#[test]
fn r41_preset_order() {
    value_traits::<Preset>();
    let order = [
        Preset::Ultrafast,
        Preset::Superfast,
        Preset::Veryfast,
        Preset::Faster,
        Preset::Fast,
        Preset::Medium,
        Preset::Slow,
        Preset::Slower,
        Preset::Veryslow,
        Preset::Placebo,
    ];
    for (i, p) in order.into_iter().enumerate() {
        assert_eq!(p as usize, i, "{p:?}");
    }
}

#[test]
fn r42_tune_variants() {
    value_traits::<Tune>();
    let order = [
        Tune::None,
        Tune::Film,
        Tune::Animation,
        Tune::Grain,
        Tune::StillImage,
        Tune::Psnr,
        Tune::Ssim,
    ];
    for (i, t) in order.into_iter().enumerate() {
        assert_eq!(t as usize, i, "{t:?}");
    }
}

#[test]
fn r43_priority_values() {
    value_traits::<Priority>();
    let all = [
        (Priority::Disposable, 0),
        (Priority::Low, 1),
        (Priority::High, 2),
        (Priority::Highest, 3),
    ];
    for (p, v) in all {
        assert_eq!(p as i32, v);
    }
}

#[test]
#[cfg(feature = "avocet")]
fn auto_traits() {
    fn send<T: Send>() {}
    fn sync<T: Sync>() {}
    send::<Encoder>();
    send::<Setup>();
    send::<Flush>();
    send::<Picture>();
    send::<Image<'static>>();
    send::<Data<'static>>();
    send::<Unit<'static>>();
    sync::<Image<'static>>();
    sync::<Data<'static>>();
    sync::<Unit<'static>>();
}
