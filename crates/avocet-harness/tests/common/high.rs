//! WP8's cells: High profile (the 8x8 transform and Intra_8x8, CAVLC or CABAC) must decode
//! bit-exactly in FFmpeg and OpenH264; lossless (High 4:4:4 Predictive, transform bypass)
//! must decode in FFmpeg to the source itself.

use super::content::{self, CLIPS_720, CLIPS_1080, Content};
use super::decoders::{assert_same, ffmpeg_decode, ffmpeg_headers_clean, openh264_decode};
use avocet_core::params::{Deblock, Entropy, Fps, FrameSize, Params, Preset, RateControl};
use avocet_harness::pattern::Pattern;
use avocet_harness::run::{self, Encoded};
use std::num::NonZeroU16;
use std::path::PathBuf;

const SIZES: [(u32, u32); 6] = [(16, 16), (176, 144), (18, 34), (1280, 720), (1918, 1078), (1920, 1080)];
const DEBLOCK: [Deblock; 3] = [
    Deblock::Off,
    Deblock::On { alpha: 0, beta: 0 },
    Deblock::On { alpha: 6, beta: 6 },
];
const FRAMES: usize = 2;

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub size: (u32, u32),
    pub qp: u8,
    pub slices: u16,
    pub deblock: Deblock,
    pub intra4x4: bool,
    pub intra8x8: bool,
    pub content: Content,
    pub entropy: Entropy,
}

fn content_for(k: usize, size: (u32, u32)) -> Content {
    let clips = if size.0 > 1280 { CLIPS_1080 } else { CLIPS_720 };
    match (k / 6 + k) % 4 {
        0 => Content::Clip(clips[(k / 4) % 2]),
        1 => Content::Synthetic(Pattern::Noise { seed: 7 * k as u32 }),
        2 => Content::Synthetic(Pattern::Gradient),
        _ => Content::Synthetic(Pattern::Checker {
            cell: 1 + (k as u32 % 7),
        }),
    }
}

/// 48 High cells: every size x deblocking pair with 1 and 4 slices; QP over 1..=51 (stride
/// 23, coprime with 51, so the first 48 cells hit 48 distinct QPs); Intra_4x4 off in every
/// third cell and Intra_8x8 off in every eighth, so that each of I16x16 + I8x8, I16x16 +
/// I4x4 + I8x8 and I16x16 + I4x4 under the 8x8 transform flag appears.
pub fn high_sample(entropy: Entropy) -> Vec<Cell> {
    (0..48)
        .map(|k| {
            let size = SIZES[k % 6];
            let rows = size.1.div_ceil(16) as u16;
            Cell {
                size,
                qp: 1 + ((23 * k) % 51) as u8,
                slices: [1u16, 4][(k / 18) % 2].min(rows),
                deblock: DEBLOCK[(k / 6) % 3],
                intra4x4: k % 3 != 2,
                intra8x8: k % 8 != 7,
                content: content_for(k, size),
                entropy,
            }
        })
        .collect()
}

pub fn params(cell: &Cell, fps: Fps, transform8x8: bool) -> Params {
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
    // The cell names the tool, so lossless macroblocks use it too (ultrafast's row has it off).
    p.lossless_intra4x4 = cell.intra4x4;
    p.intra8x8 = cell.intra8x8;
    // And so do the intra macroblocks of P pictures.
    p.intra_nxn_inter = true;
    p.transform8x8 = transform8x8;
    p.entropy = cell.entropy;
    p
}

/// The cell's source frames and the stream; `None` if its clip is unavailable (and allowed to be).
pub fn encode(cell: &Cell, transform8x8: bool) -> Option<(Vec<Vec<u8>>, Encoded)> {
    let fps = Fps { num: 25, den: 1 };
    let (fps, frames) = content::frames(cell.content, cell.size.0, cell.size.1, FRAMES, fps)?;
    let enc = run::encode(params(cell, fps, transform8x8), &frames).unwrap_or_else(|e| panic!("{cell:?}: {e}"));
    Some((frames, enc))
}

/// A High cell: both decoders reproduce the reconstruction, and the headers parse cleanly.
pub fn check_high(cell: &Cell, ffmpeg_bin: Option<&PathBuf>) -> bool {
    let Some((_, enc)) = encode(cell, true) else {
        return false;
    };
    let (w, h) = (cell.size.0 as usize, cell.size.1 as usize);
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

/// Lossless cells: the four clips at full size (two frames each), and small synthetic
/// pictures under every luma tool set, with and without the 8x8 transform.
pub fn lossless_cells(entropy: Entropy) -> Vec<(Cell, bool)> {
    let clip = |name, size: (u32, u32), k: usize| Cell {
        size,
        qp: 0,
        slices: 1 + (k % 2) as u16,
        deblock: DEBLOCK[1 + k % 2],
        intra4x4: true,
        intra8x8: true,
        content: Content::Clip(name),
        entropy,
    };
    let mut cells = vec![
        (clip(CLIPS_720[0], (1280, 720), 0), false),
        (clip(CLIPS_720[1], (1280, 720), 1), true),
        (clip(CLIPS_1080[0], (1920, 1080), 2), false),
        (clip(CLIPS_1080[1], (1920, 1080), 3), true),
    ];
    for k in 0..12 {
        let size = [(18, 34), (176, 144), (48, 32)][k % 3];
        let cell = Cell {
            size,
            qp: 0,
            slices: 1,
            deblock: DEBLOCK[k % 3],
            intra4x4: k % 4 < 2,
            intra8x8: k % 2 == 0,
            content: [
                Content::Synthetic(Pattern::Noise { seed: k as u32 }),
                Content::Synthetic(Pattern::Gradient),
                Content::Synthetic(Pattern::Checker { cell: 3 }),
            ][(k / 3) % 3],
            entropy,
        };
        cells.push((cell, k % 3 != 1));
    }
    cells
}

/// A lossless cell: the reconstruction and FFmpeg's decode both equal the source.
pub fn check_lossless(cell: &Cell, transform8x8: bool, ffmpeg_bin: &PathBuf) -> bool {
    let Some((frames, enc)) = encode(cell, transform8x8) else {
        return false;
    };
    let (w, h) = (cell.size.0 as usize, cell.size.1 as usize);
    let source: Vec<u8> = frames.concat();
    assert_same(&format!("reconstruction, {cell:?}"), &enc.recon, &source, w, h);
    ffmpeg_headers_clean(ffmpeg_bin, &enc.stream);
    assert_same(
        &format!("ffmpeg, {cell:?}"),
        &ffmpeg_decode(ffmpeg_bin, &enc.stream),
        &source,
        w,
        h,
    );
    true
}

/// OpenH264 (2.x through the `openh264` crate) does not take High 4:4:4 Predictive: it drops
/// the SPS and fails every access unit with dsNoParamSets (16). A tripwire: when a release
/// starts decoding these streams, this fails and the lossless cells should add OpenH264.
pub fn openh264_refuses(enc: &Encoded) {
    let mut decoder = openh264::decoder::Decoder::new().expect("OpenH264 decoder");
    for au in &enc.access_units {
        let err = decoder
            .decode(&enc.stream[au.clone()])
            .expect_err("OpenH264 decoded High 4:4:4 Predictive");
        assert!(format!("{err:?}").contains("native: 16"), "not dsNoParamSets: {err:?}");
    }
}

/// Runs the High sample with `entropy`; at least three quarters of its cells must run.
pub fn run_high(entropy: Entropy, ffmpeg_bin: Option<&PathBuf>, what: &str) {
    let cells = high_sample(entropy);
    let ran = cells.iter().filter(|c| check_high(c, ffmpeg_bin)).count();
    eprintln!("{what}: {ran} of {} cells ran", cells.len());
    assert!(ran >= cells.len() * 3 / 4, "too few cells ran: {ran}");
}

/// Runs the lossless cells with `entropy`, then the OpenH264 tripwire on the last one.
pub fn run_lossless(entropy: Entropy, ffmpeg_bin: &PathBuf, what: &str) {
    let cells = lossless_cells(entropy);
    let ran = cells
        .iter()
        .filter(|(c, t8)| check_lossless(c, *t8, ffmpeg_bin))
        .count();
    eprintln!("{what}: {ran} of {} cells ran", cells.len());
    assert!(ran >= cells.len() * 3 / 4, "too few cells ran: {ran}");
    let (cell, t8) = cells[cells.len() - 1];
    let (_, enc) = encode(&cell, t8).expect("a synthetic cell");
    openh264_refuses(&enc);
}
