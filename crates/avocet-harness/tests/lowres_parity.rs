//! The lookahead's intra costs reach a stream only through the QP, so a small error can leave
//! streams alone. Here each picture is coded with the encoder's costs and with costs computed
//! from their definition (the least of three SATDs), and the streams must be equal; with one
//! prediction left out of the definition, a picture that needs it must give another stream.

use avocet_core::analysis::MbRecord;
use avocet_core::encoder::{CodedSlice, PictureJob, Schedule, Sequential};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Crf, Fps, FrameSize, Params, Preset, RateControl};
use avocet_core::ratecontrol::{FrameCost, LowRes};
use avocet_harness::run;

const N: usize = 64;
const HALF: usize = N / 2;

/// The predictions of a block, in the order of `Literal::without`.
const DC: usize = 0;
const VERTICAL: usize = 1;
const HORIZONTAL: usize = 2;

fn half(luma: &[u8]) -> Vec<u8> {
    (0..HALF * HALF)
        .map(|i| {
            let at = 2 * (i / HALF) * N + 2 * (i % HALF);
            let s: u16 = [at, at + 1, at + N, at + N + 1]
                .iter()
                .map(|&a| u16::from(luma[a]))
                .sum();
            ((s + 2) >> 2) as u8
        })
        .collect()
}

/// The sum of |H d H^T| over the 4x4 blocks of an 8x8 residual, halved.
fn satd(d: &[i32]) -> u64 {
    let sign = |i: usize, j: usize| if (i & j).count_ones().is_multiple_of(2) { 1 } else { -1 };
    let mut sum = 0;
    for (block, coef) in (0..4).flat_map(|b| (0..16).map(move |c| (b, c))) {
        let at = |i: usize| 8 * (4 * (block / 2) + i / 4) + 4 * (block % 2) + i % 4;
        let c: i32 = (0..16)
            .map(|i| sign(coef / 4, i / 4) * d[at(i)] * sign(coef % 4, i % 4))
            .sum();
        sum += u64::from(c.unsigned_abs());
    }
    sum / 2
}

/// The picture's intra cost, leaving out prediction `without` where the block has another.
fn intra(luma: &[u8], without: Option<usize>) -> u64 {
    let px = half(luma);
    let mut total = 0;
    for (y, x) in (0..HALF / 8).flat_map(|y| (0..HALF / 8).map(move |x| (8 * y, 8 * x))) {
        let at = |r: usize, c: usize| i32::from(px[r * HALF + c]);
        let top: Option<Vec<i32>> = (y > 0).then(|| (0..8).map(|i| at(y - 1, x + i)).collect());
        let left: Option<Vec<i32>> = (x > 0).then(|| (0..8).map(|i| at(y + i, x - 1)).collect());
        let edges: Vec<i32> = top.iter().chain(&left).flatten().copied().collect();
        let n = edges.len() as i32;
        let dc = if n == 0 {
            128
        } else {
            (edges.iter().sum::<i32>() + n / 2) / n
        };
        let cost =
            |p: &dyn Fn(usize) -> i32| satd(&(0..64).map(|i| at(y + i / 8, x + i % 8) - p(i)).collect::<Vec<_>>());
        let costs = [
            Some(cost(&|_| dc)),
            top.as_ref().map(|t| cost(&|i| t[i % 8])),
            left.as_ref().map(|l| cost(&|i| l[i / 8])),
        ];
        let kept = (0..3).filter(|&k| Some(k) != without).filter_map(|k| costs[k]).min();
        total += kept.or(costs[DC]).expect("DC is always there");
    }
    total
}

/// `Sequential`, with the costs of `frames` from the definition.
struct Literal<'a> {
    frames: std::slice::Iter<'a, Vec<u8>>,
    without: Option<usize>,
}

impl Schedule for Literal<'_> {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, records: &mut [MbRecord]) -> Vec<CodedSlice> {
        Sequential.code(job, recon, records)
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>, k: &Kernels) {
        Sequential.half_planes(r, scratch, k);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, _k: &Kernels) -> FrameCost {
        assert!(prev.is_none(), "ultrafast at a CRF reads no inter cost");
        let frame = self.frames.next().expect("one call per frame");
        cur.costs(None, intra(&frame[..N * N], self.without), 0)
    }
}

/// An I420 picture whose half-resolution sample (x, y) is `f(x, y)`.
fn picture(f: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let luma = (0..N * N).map(|i| f(i % N / 2, i / N / 2));
    luma.chain(core::iter::repeat_n(128, N * N / 2)).collect()
}

/// Values without a pattern, 0..=30.
fn noise(i: usize) -> u8 {
    ((i as u32).wrapping_mul(2_654_435_761) >> 16) as u8 % 31
}

#[test]
fn streams_carry_the_defined_intra_costs() {
    let pictures = [
        (DC, "fine noise", picture(|x, y| 90 + noise(HALF * y + x))),
        (VERTICAL, "columns", picture(|x, _| 90 + 4 * noise(x))),
        (HORIZONTAL, "rows", picture(|_, y| 90 + 4 * noise(y))),
    ];
    let size = FrameSize {
        width: N as u32,
        height: N as u32,
    };
    let rate = RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: None,
    };
    for (needs, name, frame) in pictures {
        let frames = [frame];
        let params = || Params::from_preset(Preset::Ultrafast, size, Fps { num: 25, den: 1 }, rate);
        let literal = |without| {
            let mut sched = Literal {
                frames: frames.iter(),
                without,
            };
            let enc = run::encode_with(params(), &frames, &mut sched).expect("encodes");
            assert!(sched.frames.next().is_none(), "{name}: the costs were read");
            enc.stream
        };
        let encoder = run::encode_with(params(), &frames, &mut Sequential)
            .expect("encodes")
            .stream;
        assert!(
            encoder == literal(None),
            "{name}: another stream than with the defined costs"
        );
        assert!(
            encoder != literal(Some(needs)),
            "{name}: the stream does not depend on the costs"
        );
    }
}
