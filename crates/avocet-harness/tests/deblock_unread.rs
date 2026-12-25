//! Pictures no other picture predicts from are deblocked only when the caller reads the
//! reconstruction (`Setup::reconstruction`, PSNR or SSIM). Through the `avocet` crate, at 1
//! to 16 threads (frame threads, and the in-picture pool where a VBV codes one picture at a
//! time): the stream without the request equals the stream with it, the reconstruction
//! read with the request is what both decoders output, and without it `reconstruction()`
//! is an error rather than an unfiltered picture. PSNR or SSIM alone read it too, so they
//! are of the filtered pictures.

mod common;

use avocet::ext::{KeyintSetting, Settings, TuneSet};
use avocet::{Colorspace, Encoder, Image, Plane, Setup};
use avocet_core::params::{Fps, Preset};
use common::api::{self, Frame, yuv_layout};
use common::content::{self, CLIPS_720, Content};
use common::decoders::ffmpeg;
use common::threads::{THREADS, assert_invariant};
use std::num::NonZeroU16;

const FRAMES: usize = 14;

/// The stream of an encoder built without the request; `reconstruction()` refused it.
fn unrequested(s: &Settings, threads: u16, (w, h): (u32, u32), input: &[Frame]) -> Vec<u8> {
    let n = NonZeroU16::new(threads).expect("threads > 0");
    let mut enc: Encoder = Setup::from_settings(s.clone())
        .threads(avocet::ext::Threads::Fixed(n))
        .build(Colorspace::I420, w as i32, h as i32)
        .expect("builds");
    let mut stream = Vec::new();
    for (pts, f) in input.iter().enumerate() {
        let planes: Vec<Plane<'_>> = f
            .iter()
            .map(|(d, st)| Plane {
                stride: *st as i32,
                data: d,
            })
            .collect();
        let (data, _) = enc
            .encode(
                pts as i64,
                Image::new(avocet::Encoding::from(Colorspace::I420), w as i32, h as i32, &planes),
            )
            .expect("encode");
        let bytes = data.entirety().to_vec();
        if !bytes.is_empty() {
            assert!(enc.reconstruction().is_err(), "a reconstruction nobody asked for");
        }
        stream.extend_from_slice(&bytes);
    }
    let mut flush = enc.flush();
    while let Some(r) = flush.next() {
        stream.extend_from_slice(r.expect("flush").0.entirety());
    }
    stream
}

#[test]
fn unread_pictures_keep_the_stream_and_read_ones_decode() {
    let bin = ffmpeg();
    let size = (320u32, 192u32);
    // (preset, B pictures, keyint, VBV): B pictures with frame threads and with the pool;
    // keyint 1, where no picture is a reference to any other.
    let cells = [
        (Preset::Medium, 2, 250, false),
        (Preset::Superfast, 1, 250, false),
        (Preset::Veryfast, 2, 7, true),
        (Preset::Superfast, 0, 1, false),
    ];
    for (i, (preset, bframes, keyint, vbv)) in cells.into_iter().enumerate() {
        let fps = Fps { num: 25, den: 1 };
        let Some((fps, frames)) = content::frames(Content::Clip(CLIPS_720[i % 2]), size.0, size.1, FRAMES, fps) else {
            continue;
        };
        let mut s = Settings::new(preset, TuneSet::NONE, fps, true);
        s.crf = Some(30.0);
        if vbv {
            (s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) = (Some(900), Some(450));
        }
        s.bframes = Some(bframes);
        s.keyint = Some(KeyintSetting::Frames(keyint));
        let what = format!("{preset:?} {s:?}");
        let read = assert_invariant(&what, &s, size, &frames, bin.as_ref());
        let input: Vec<Frame> = frames
            .iter()
            .map(|f| yuv_layout(f, size.0 as usize, size.1 as usize, "i420"))
            .collect();
        for &n in &THREADS {
            assert!(
                unrequested(&s, n, size, &input) == read.stream,
                "{what}: {n} threads without the reconstruction changed the stream"
            );
        }
        for (psnr, ssim) in [(true, false), (false, true)] {
            let mut t = s.clone();
            (t.psnr, t.ssim) = (psnr, ssim);
            let enc = Setup::from_settings(t)
                .threads(avocet::ext::Threads::Fixed(NonZeroU16::MIN))
                .build(Colorspace::I420, size.0 as i32, size.1 as i32)
                .expect("builds");
            assert!(
                api::encode(enc, &input).recon == read.recon,
                "{what}: PSNR {psnr}, SSIM {ssim}: not the filtered reconstruction"
            );
        }
    }
}
