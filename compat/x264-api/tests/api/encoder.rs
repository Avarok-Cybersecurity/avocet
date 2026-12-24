//! R18-R32: encoding, headers, flushing, and the units and pictures that come back.

use super::{H, W, encode_units, encoder, i420, image, nal_type};
use x264::{Colorspace, Data, Encoder, Encoding, Flush, Picture, Plane, Priority};

#[test]
fn r18_encode_no_delay() {
    let mut enc = encoder();
    let (first, _) = encode_units(&mut enc, 0, 0);
    let types: Vec<u8> = first.iter().map(|u| nal_type(u, true)).collect();
    assert_eq!(types, [7, 8, 6, 5], "the first frame: SPS, PPS, SEI, IDR");
    for pts in 1..4 {
        let (units, _) = encode_units(&mut enc, pts, pts as u8);
        #[cfg(feature = "avocet")]
        assert!(
            units.iter().any(|u| nal_type(u, true) == 5),
            "frame {pts} comes out of its own call"
        );
        #[cfg(not(feature = "avocet"))]
        let _ = units;
    }
}

#[test]
#[should_panic]
fn r18_encode_panics_on_size_mismatch() {
    let mut enc = encoder();
    let (y, c) = (vec![0u8; 16 * 16], vec![0u8; 64]);
    let planes = [
        Plane { stride: 16, data: &y },
        Plane { stride: 8, data: &c },
        Plane { stride: 8, data: &c },
    ];
    let _ = enc.encode(0, x264::Image::new(Colorspace::I420, 16, 16, &planes));
}

#[test]
#[should_panic]
fn r18_encode_panics_on_format_mismatch() {
    let mut enc = encoder();
    let pic = i420(0);
    let (y, c) = (&pic.0, vec![0u8; (W * H / 2) as usize]);
    let planes = [Plane { stride: W, data: y }, Plane { stride: W, data: &c }];
    let _ = enc.encode(0, x264::Image::new(Colorspace::NV12, W, H, &planes));
}

#[test]
#[allow(unsafe_code)]
fn r19_unchecked_errs() {
    let mut enc = encoder();
    let pic = i420(0);
    // SAFETY: the image matches the encoder's size and format.
    assert!(unsafe { enc.encode_unchecked(0, image(&pic)) }.is_ok());
    #[cfg(feature = "avocet")]
    {
        // Planes large enough for the encoder's 32x32, so only the size check can refuse it.
        let (y, c) = (vec![0u8; (W * H) as usize], vec![0u8; (W * H / 4) as usize]);
        let planes = [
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
        let small = x264::Image::new(Colorspace::I420, 16, 16, &planes);
        // SAFETY: deliberately broken promise; avocet checks it and returns Err.
        assert_eq!(unsafe { enc.encode_unchecked(1, small) }.err(), Some(x264::Error));
    }
}

#[test]
fn r20_headers_shape() {
    let mut enc = encoder();
    let headers = enc.headers().expect("headers");
    assert_eq!(headers.len(), 3);
    let types: Vec<u8> = (0..3).map(|i| nal_type(headers.unit(i).as_ref(), true)).collect();
    assert_eq!(types, [7, 8, 6]);
    #[cfg(feature = "avocet")]
    {
        let sei = headers.unit(2).as_ref().to_vec();
        let text = String::from_utf8_lossy(&sei);
        assert!(
            text.contains("avocet 0.1.0 - options: "),
            "avocet's own SEI text: {text:?}"
        );
        assert_eq!(headers.unit(2).nal_type(), x264::ext::NalType::Sei);
    }
}

#[test]
fn r21_flush_empty() {
    let mut enc = encoder();
    let _ = encode_units(&mut enc, 0, 0);
    let mut flush: Flush = enc.flush();
    #[cfg(feature = "avocet")]
    assert!(flush.next().is_none(), "nothing is ever delayed");
    #[cfg(not(feature = "avocet"))]
    while flush.next().is_some() {}
}

#[test]
fn r22_echo() {
    #[cfg(feature = "avocet")]
    let flipped = Encoding::from(Colorspace::NV12).add_modifier(x264::Modifier::VerticalFlip);
    #[cfg(not(feature = "avocet"))]
    let flipped = Encoding::from(Colorspace::NV12);
    let enc = super::setup().build(flipped, 48, 32).expect("builds");
    assert_eq!((enc.width(), enc.height(), enc.encoding()), (48, 32, flipped));
}

#[test]
fn r23_drop() {
    assert!(std::mem::needs_drop::<Encoder>());
    drop(encoder());
}

#[test]
fn r24_flush_next() {
    fn next<'a>(f: &'a mut Flush) -> Option<x264::Result<(Data<'a>, Picture)>> {
        f.next()
    }
    let mut flush = encoder().flush();
    while let Some(r) = next(&mut flush) {
        let _ = r.expect("flushed frame");
    }
}

#[test]
fn r25_len_units() {
    let mut enc = encoder();
    let pic = i420(0);
    let (data, _) = enc.encode(0, image(&pic)).expect("encode");
    let bytes = data.entirety();
    let start_codes = (0..bytes.len() - 2).filter(|&i| bytes[i..i + 3] == [0, 0, 1]).count();
    assert_eq!(data.len(), start_codes, "len counts units, not bytes");
}

#[test]
#[should_panic]
fn r26_unit_panics() {
    let mut enc = encoder();
    let headers = enc.headers().expect("headers");
    let _ = headers.unit(headers.len());
}

#[test]
fn r27_entirety_contiguous() {
    let mut enc = encoder();
    let pic = i420(3);
    let (data, _) = enc.encode(0, image(&pic)).expect("encode");
    let joined: Vec<u8> = (0..data.len()).flat_map(|i| data.unit(i).as_ref().to_vec()).collect();
    assert_eq!(data.entirety(), &joined[..]);
}

#[test]
fn r28_priority() {
    let mut enc = encoder();
    let pic = i420(0);
    let (data, _) = enc.encode(0, image(&pic)).expect("encode");
    let p: Vec<Priority> = (0..data.len()).map(|i| data.unit(i).priority()).collect();
    assert_eq!(
        p,
        [
            Priority::Highest,
            Priority::Highest,
            Priority::Disposable,
            Priority::Highest
        ],
        "Q5"
    );
}

#[test]
fn r29_unit_bytes() {
    let mut enc = encoder();
    let pic = i420(0);
    let (data, _) = enc.encode(0, image(&pic)).expect("encode");
    let starts: Vec<usize> = (0..data.len())
        .map(|i| {
            if data.unit(i).as_ref().starts_with(&[0, 0, 0, 1]) {
                4
            } else {
                3
            }
        })
        .collect();
    assert_eq!(starts, [4, 4, 3, 3], "Q4: long start codes for SPS and PPS only");
}

#[test]
fn r30_keyframe() {
    assert!(encode_units(&mut encoder(), 0, 0).1.keyframe());
}

#[test]
fn r31_pts_echo() {
    let mut enc = encoder();
    for pts in [-5i64, 0, 7, i64::MAX] {
        assert_eq!(encode_units(&mut enc, pts, 1).1.pts(), pts);
    }
}

#[test]
fn r32_dts_equals_pts() {
    let mut enc = encoder();
    for pts in [0i64, 1, 2, 10] {
        let pic = encode_units(&mut enc, pts, 0).1;
        #[cfg(feature = "avocet")]
        assert_eq!(pic.dts(), pic.pts(), "no B-frames");
        #[cfg(not(feature = "avocet"))]
        let _ = pic.dts();
    }
}
