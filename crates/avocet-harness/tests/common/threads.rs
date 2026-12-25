//! Thread invariance (decision D2, COMPAT C35): the same settings and input give the same
//! stream and reconstruction at every thread count, and that stream decodes in both
//! decoders to the reconstruction. Encoding goes through the `avocet` crate, which owns the
//! threads; the core has none.

use super::api::{self, yuv_layout};
use super::decoders::verify;
use super::matrix;
use avocet::Colorspace;
use avocet::ext::{DeblockSetting, KeyintSetting, Partitions, Settings, Threads, TuneSet};
use avocet::{Encoder, Setup};
use avocet_core::params::{Deblock, Entropy, Fps, Preset};
use avocet_harness::run::Encoded;
use std::num::NonZeroU16;
use std::path::PathBuf;

/// The thread counts every cell is encoded with; 1 is the reference.
pub const THREADS: [u16; 5] = [1, 2, 4, 8, 16];

pub fn encoder(settings: &Settings, threads: u16, w: u32, h: u32) -> Encoder {
    let n = NonZeroU16::new(threads).expect("threads > 0");
    Setup::from_settings(settings.clone())
        .threads(Threads::Fixed(n))
        .reconstruction(true)
        .build(Colorspace::I420, w as i32, h as i32)
        .unwrap_or_else(|_| panic!("build {settings:?}"))
}

/// Encodes `frames` (I420) at every count of `THREADS`, asserts the outputs are identical,
/// and checks the stream in both decoders. Returns the stream.
pub fn assert_invariant(
    what: &str,
    settings: &Settings,
    size: (u32, u32),
    frames: &[Vec<u8>],
    bin: Option<&PathBuf>,
) -> Encoded {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let input: Vec<api::Frame> = frames.iter().map(|f| yuv_layout(f, w, h, "i420")).collect();
    let run = |threads: u16| -> Encoded { api::encode(encoder(settings, threads, size.0, size.1), &input) };
    let one = run(THREADS[0]);
    for &n in &THREADS[1..] {
        let got = run(n);
        assert!(
            got.stream == one.stream,
            "{what}: {n} threads changed the stream ({} bytes against {})",
            got.stream.len(),
            one.stream.len()
        );
        assert!(got.recon == one.recon, "{what}: {n} threads changed the reconstruction");
    }
    verify(what, &one, w, h, bin);
    one
}

/// The settings of one cell of the I-only matrix sample (common/matrix.rs), as the `avocet`
/// crate takes them.
pub fn matrix_settings(cell: &matrix::Cell, fps: Fps) -> Settings {
    let mut s = Settings::new(Preset::Ultrafast, TuneSet::NONE, fps, true);
    s.qp = Some(i32::from(cell.qp));
    s.slices = Some(i32::from(cell.slices));
    s.deblock = Some(deblock(cell.deblock));
    s.cabac = Some(matches!(cell.entropy, Entropy::Cabac { .. }));
    s.keyint = Some(KeyintSetting::Frames(1));
    s.partitions = Some(Partitions {
        i4x4: cell.intra4x4,
        i8x8: false,
        p8x8: false,
        p4x4: false,
        b8x8: false,
    });
    s
}

pub fn deblock(d: Deblock) -> DeblockSetting {
    match d {
        Deblock::Off => DeblockSetting::Off,
        Deblock::On { alpha, beta } => DeblockSetting::On {
            alpha: i32::from(alpha),
            beta: i32::from(beta),
        },
    }
}
