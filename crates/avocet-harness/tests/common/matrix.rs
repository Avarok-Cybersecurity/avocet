//! The conformance matrix of proof plan 4.1 for I-only streams (I + P: `matrix_p`): the
//! fixed CI sample of cells, and the check every cell must pass (both decoders reproduce
//! avocet's reconstruction byte for byte; FFmpeg's trace_headers parses the stream cleanly).

use super::content::{self, CLIPS_720, CLIPS_1080, Content};
use super::decoders::{assert_same, ffmpeg_decode, ffmpeg_headers_clean, openh264_decode};
use avocet_core::params::{Deblock, Entropy, Fps, FrameSize, Keyint, Params, Preset, RateControl};
use avocet_harness::pattern::Pattern;
use avocet_harness::run::{self, Encoded, RunError};
use std::num::{NonZeroU16, NonZeroU32};

pub const SIZES: [(u32, u32); 6] = [(16, 16), (176, 144), (18, 34), (1280, 720), (1918, 1078), (1920, 1080)];
pub const DEBLOCK: [Deblock; 4] = [
    Deblock::Off,
    Deblock::On { alpha: 0, beta: 0 },
    Deblock::On { alpha: -6, beta: -6 },
    Deblock::On { alpha: 6, beta: 6 },
];
pub const SAMPLE_CELLS: usize = 120;
pub const FRAMES: usize = 2;

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub size: (u32, u32),
    pub qp: u8,
    pub slices: u16,
    pub deblock: Deblock,
    pub intra4x4: bool,
    pub content: Content,
    pub entropy: Entropy,
}

/// The fixed CI sample. Cells 0..48 cover every size x deblocking x slice-count
/// combination; QP runs through all of 1..=51 (37 is coprime with 51); content rotates
/// over clips and patterns; every fifth cell turns Intra_4x4 off. A slice count above the
/// picture's macroblock rows (16x16: 1 row, 18x34: 3) becomes the row count.
pub fn sample(entropy: Entropy) -> Vec<Cell> {
    (0..SAMPLE_CELLS)
        .map(|k| {
            let size = SIZES[k % 6];
            let rows = size.1.div_ceil(16) as u16;
            let clips = if size.0 > 1280 { CLIPS_1080 } else { CLIPS_720 };
            let content = match (k / 6 + k) % 4 {
                0 => Content::Clip(clips[(k / 4) % 2]),
                1 => Content::Synthetic(Pattern::Noise { seed: k as u32 }),
                2 => Content::Synthetic(Pattern::Gradient),
                _ => Content::Synthetic(Pattern::Checker {
                    cell: 1 + (k as u32 % 9),
                }),
            };
            Cell {
                size,
                qp: 1 + ((37 * k) % 51) as u8,
                slices: [1u16, 4][(k / 24) % 2].min(rows),
                deblock: DEBLOCK[(k / 6) % 4],
                intra4x4: k % 5 != 4,
                content,
                entropy,
            }
        })
        .collect()
}

pub fn params(cell: &Cell, fps: Fps) -> Params {
    let size = FrameSize {
        width: cell.size.0,
        height: cell.size.1,
    };
    let mut p = Params::from_preset(Preset::Ultrafast, size, fps, RateControl::Cqp { qp: cell.qp });
    p.slices = NonZeroU16::new(cell.slices).expect("slices > 0");
    p.deblock = cell.deblock;
    // I and P pictures only: conformance_b's matrix has the B cells.
    p.bframes = 0;
    p.intra4x4 = cell.intra4x4;
    p.entropy = cell.entropy;
    p.keyint = Keyint::Frames(NonZeroU32::MIN); // I only (4.1.1: keyint 1)
    p
}

/// Encodes and checks one cell; `false` if its clip is unavailable (and allowed to be).
pub fn check(cell: &Cell, ffmpeg_bin: Option<&std::path::PathBuf>) -> bool {
    let synthetic_fps = Fps { num: 30000, den: 1001 };
    let Some((fps, frames)) = content::frames(cell.content, cell.size.0, cell.size.1, FRAMES, synthetic_fps) else {
        return false;
    };
    let enc = run::encode(params(cell, fps), &frames).unwrap_or_else(|e| panic!("{cell:?}: {e}"));
    let (w, h) = (cell.size.0 as usize, cell.size.1 as usize);
    assert_eq!(enc.recon.len(), FRAMES * w * h * 3 / 2);
    if let Some(bin) = ffmpeg_bin {
        ffmpeg_headers_clean(bin, &enc.stream);
        assert_same(
            &format!("ffmpeg, {cell:?}"),
            &ffmpeg_decode(bin, &enc.stream),
            &enc.recon,
            w,
            h,
        );
    }
    assert_same(
        &format!("openh264, {cell:?}"),
        &openh264_decode(&enc, w, h),
        &enc.recon,
        w,
        h,
    );
    true
}

/// Runs `cells`; fails if fewer than three quarters of them could run (clips missing).
pub fn run_sample(cells: &[Cell], ffmpeg_bin: Option<&std::path::PathBuf>, what: &str) {
    let ran = cells.iter().filter(|c| check(c, ffmpeg_bin)).count();
    eprintln!(
        "{what}: {ran} of {} cells ran (ffmpeg: {})",
        cells.len(),
        if ffmpeg_bin.is_some() { "yes" } else { "skipped" }
    );
    assert!(ran >= cells.len() * 3 / 4, "too few cells ran: {ran}");
}

/// Every axis value of the sample appears in it.
pub fn assert_covers_every_axis_value(cells: &[Cell]) {
    for qp in 1..=51 {
        assert!(cells.iter().any(|c| c.qp == qp), "QP {qp} missing");
    }
    for size in SIZES {
        for deblock in DEBLOCK {
            for slices in [1, 4] {
                let rows = size.1.div_ceil(16) as u16;
                assert!(
                    cells
                        .iter()
                        .any(|c| c.size == size && c.deblock == deblock && c.slices == slices.min(rows)),
                    "{size:?} {deblock:?} slices {slices} missing"
                );
            }
        }
    }
    assert!(cells.iter().any(|c| !c.intra4x4) && cells.iter().any(|c| matches!(c.content, Content::Clip(_))));
}

pub fn encode_pattern(w: u32, h: u32, qp: u8, frames: usize, entropy: Entropy) -> Result<Encoded, RunError> {
    let cell = Cell {
        size: (w, h),
        qp,
        slices: 1,
        deblock: DEBLOCK[1],
        intra4x4: true,
        content: Content::Synthetic(Pattern::Gradient),
        entropy,
    };
    let fps = Fps { num: 25, den: 1 };
    let (_, f) = content::frames(cell.content, w, h, frames, fps).expect("synthetic content");
    run::encode(params(&cell, fps), &f)
}
