//! Conformance (proof plan 4.1) of I + P streams: every stream must decode in FFmpeg and in
//! OpenH264 to avocet's own reconstruction, byte for byte, and parse cleanly with
//! `trace_headers`. A short-cell matrix over sizes, references, slices, deblocking, IDR
//! periods, partitions and both entropy coders, and the three cabac_init_idc values. The
//! long runs are in conformance_p_long.rs.

mod common;

use avocet_core::params::{CabacInitIdc, Deblock, Entropy, Fps, Keyint};
use avocet_harness::pattern::Pattern;
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::ffmpeg;
use common::matrix_p::{Cell, ENTROPY, check_frames, keyint};

const SIZES: [(u32, u32); 6] = [(16, 16), (18, 34), (176, 144), (352, 288), (1280, 720), (1918, 1078)];
const DEBLOCK: [Deblock; 4] = [
    Deblock::Off,
    Deblock::On { alpha: 0, beta: 0 },
    Deblock::On { alpha: -6, beta: -6 },
    Deblock::On { alpha: 6, beta: 6 },
];
const REFS: [u8; 3] = [1, 2, 4];

const SAMPLE_CELLS: usize = 36;
const SAMPLE_FRAMES: usize = 10;

/// Sizes x deblocking rotate together over 24 cells (every pairing of the six sizes with the
/// four filters); references, slices, IDR periods and partitions rotate on coprime strides.
/// Every cell runs with both entropy coders.
fn sample() -> Vec<Cell> {
    (0..SAMPLE_CELLS)
        .flat_map(|k| {
            let size = SIZES[k % 6];
            let rows = size.1.div_ceil(16) as u16;
            let clips = if size.0 > 1280 { CLIPS_1080 } else { CLIPS_720 };
            let content = match k % 4 {
                0 | 2 => Content::Clip(clips[(k / 4) % 2]),
                1 => Content::Synthetic(Pattern::Gradient),
                _ => Content::Synthetic(if k % 8 == 3 {
                    Pattern::Noise { seed: k as u32 }
                } else {
                    Pattern::Checker { cell: 1 + k as u32 % 7 }
                }),
            };
            ENTROPY.map(|entropy| Cell {
                size,
                qp: 1 + ((29 * k) % 51) as u8,
                refs: REFS[k % 3],
                slices: [1u16, 4][(k / 6) % 2].min(rows),
                deblock: DEBLOCK[(k / 6 + k) % 4],
                keyint: [keyint(4), keyint(30), Keyint::Infinite, keyint(1)][(k / 3) % 4],
                partitions: k % 5 < 3,
                content,
                entropy,
            })
        })
        .collect()
}

#[test]
fn p_matrix_sample() {
    let bin = ffmpeg();
    let synthetic_fps = Fps { num: 30, den: 1 };
    let mut ran = 0;
    for cell in sample() {
        let Some((fps, frames)) = content::frames(cell.content, cell.size.0, cell.size.1, SAMPLE_FRAMES, synthetic_fps)
        else {
            continue;
        };
        check_frames(&cell, fps, &frames, bin.as_ref());
        ran += 1;
    }
    eprintln!("p_matrix_sample: {ran} of {} cells", 2 * SAMPLE_CELLS);
    assert!(ran >= SAMPLE_CELLS, "too few cells ran: {ran}");
}

#[test]
fn p_sample_covers_every_axis_value() {
    let all = sample();
    for entropy in ENTROPY {
        let cells: Vec<&Cell> = all.iter().filter(|c| c.entropy == entropy).collect();
        assert_eq!(cells.len(), SAMPLE_CELLS, "{entropy:?}");
        for size in SIZES {
            for deblock in DEBLOCK {
                assert!(
                    cells.iter().any(|c| c.size == size && c.deblock == deblock),
                    "{entropy:?} {size:?} {deblock:?}"
                );
            }
        }
        for refs in REFS {
            for partitions in [false, true] {
                assert!(
                    cells.iter().any(|c| c.refs == refs && c.partitions == partitions),
                    "{entropy:?} refs {refs} {partitions}"
                );
            }
        }
        assert!(cells.iter().any(|c| c.slices == 4) && cells.iter().any(|c| c.keyint == Keyint::Infinite));
        assert!(
            cells.iter().any(|c| c.keyint == keyint(4))
                && cells.iter().any(|c| c.qp > 45)
                && cells.iter().any(|c| c.qp < 8)
        );
    }
}

/// The presets code cabac_init_idc 0 only; 1 and 2 select the other initialisation sets
/// (Tables 9-12 to 9-33), which both decoders must follow from the slice header.
#[test]
fn p_cabac_init_idc_every_value() {
    let bin = ffmpeg();
    let content = Content::Synthetic(Pattern::Checker { cell: 3 });
    let fps = Fps { num: 30, den: 1 };
    let (_, frames) = content::frames(content, 64, 48, 6, fps).expect("synthetic content");
    for init_idc in [CabacInitIdc::Idc0, CabacInitIdc::Idc1, CabacInitIdc::Idc2] {
        let cell = Cell {
            size: (64, 48),
            qp: 24,
            refs: 2,
            slices: 2,
            deblock: DEBLOCK[1],
            keyint: keyint(4),
            partitions: true,
            content,
            entropy: Entropy::Cabac { init_idc },
        };
        check_frames(&cell, fps, &frames, bin.as_ref());
    }
}
