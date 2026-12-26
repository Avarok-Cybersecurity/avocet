//! WP9 round 4: the CAVLC writer and the bit writer are rewritten for speed and must keep every
//! bit. Each is checked against a plain reference written from the standard: bits appended one
//! at a time to a vector, residual_block_cavlc (7.3.5.3.2) element by element in the order of
//! the syntax table, levels by 9.2.2, the codes read from the Table 9-5/9-7..9-10 data.

mod common;

use avocet_core::bitstream::{BitWriter, Code};
use avocet_core::entropy::cavlc::writer::residual_block;
use avocet_core::entropy::cavlc::{MAX_LEVEL, coeff_token, runs, zeros};
use avocet_core::transform::bypass::COEFF_MAX;
use common::state::with_block;
use proptest::prelude::*;

#[derive(Default)]
struct Bits(Vec<bool>);

impl Bits {
    fn put(&mut self, n: u32, v: u64) {
        (0..n).rev().for_each(|i| self.0.push(v >> i & 1 == 1));
    }
    fn code(&mut self, c: Option<Code>) {
        let c = c.expect("a code exists for this value");
        self.put(u32::from(c.len), u64::from(c.bits));
    }
    /// rbsp_trailing_bits, then the bytes.
    fn bytes(mut self) -> Vec<u8> {
        self.0.push(true);
        while !self.0.len().is_multiple_of(8) {
            self.0.push(false);
        }
        self.0
            .chunks(8)
            .map(|b| b.iter().fold(0u8, |a, &x| a << 1 | u8::from(x)))
            .collect()
    }
}

fn reference_level(r: &mut Bits, code: u32, suffix_length: u32) {
    // 9.2.2.1: level_prefix and level_suffix such that the decoder's levelCode is `code`.
    let (prefix, suffix, size) = if suffix_length == 0 && code < 14 {
        (code, 0, 0)
    } else if suffix_length == 0 && code < 30 {
        (14, code - 14, 4)
    } else if suffix_length > 0 && code >> suffix_length < 15 {
        (code >> suffix_length, code & ((1 << suffix_length) - 1), suffix_length)
    } else {
        let rest = code - ((15 << suffix_length) + if suffix_length == 0 { 15 } else { 0 });
        let mut p = 15;
        loop {
            let size = p - 3;
            let offset = if p == 15 { 0 } else { (1 << size) - 4096 };
            if rest >= offset && rest - offset < 1 << size {
                break (p, rest - offset, size);
            }
            p += 1;
        }
    };
    r.put(prefix, 0);
    r.put(1, 1);
    r.put(size, u64::from(suffix));
}

fn reference_block(r: &mut Bits, nc: i32, coeffs: &[i32]) {
    let max = coeffs.len();
    let pos: Vec<usize> = (0..max).filter(|&k| coeffs[k] != 0).collect();
    let levels: Vec<i32> = pos.iter().rev().map(|&k| coeffs[k]).collect();
    let total = levels.len();
    let t1 = levels.iter().take(3).take_while(|l| l.abs() == 1).count();
    r.code(coeff_token::COEFF_TOKEN[coeff_token::column(nc)][t1][total]);
    if total == 0 {
        return;
    }
    for &l in &levels[..t1] {
        r.put(1, u64::from(l < 0));
    }
    let mut suffix_length = u32::from(total > 10 && t1 < 3);
    for (i, &l) in levels.iter().enumerate().skip(t1) {
        let mut code = if l > 0 {
            2 * l as u32 - 2
        } else {
            2 * l.unsigned_abs() - 1
        };
        if i == t1 && t1 < 3 {
            code -= 2;
        }
        reference_level(r, code, suffix_length);
        if suffix_length == 0 {
            suffix_length = 1;
        }
        if l.unsigned_abs() > 3 << (suffix_length - 1) && suffix_length < 6 {
            suffix_length += 1;
        }
    }
    let mut zeros_left = pos[total - 1] + 1 - total;
    if total < max {
        let table = if max == 4 {
            zeros::TOTAL_ZEROS_CHROMA_DC[total - 1][zeros_left]
        } else {
            zeros::TOTAL_ZEROS_4X4[total - 1][zeros_left]
        };
        r.code(table);
    }
    for i in (1..total).rev() {
        if zeros_left == 0 {
            break;
        }
        let run = pos[i] - pos[i - 1] - 1;
        r.code(runs::RUN_BEFORE[zeros_left.min(7) - 1][run]);
        zeros_left -= run;
    }
}

fn level() -> impl Strategy<Value = i32> {
    prop_oneof![
        6 => Just(0),
        3 => prop_oneof![Just(1), Just(-1)],
        2 => -20i32..=20,
        1 => -MAX_LEVEL..=MAX_LEVEL,
        1 => prop_oneof![Just(MAX_LEVEL), Just(-MAX_LEVEL)],
        // The High profiles' levels, whose escapes have level_prefix 16 and more.
        1 => prop_oneof![-COEFF_MAX..=COEFF_MAX, Just(COEFF_MAX), Just(-COEFF_MAX)],
    ]
}

/// Several blocks in a row, so codes straddle the writer's accumulator boundaries.
fn blocks() -> impl Strategy<Value = Vec<(i32, Vec<i32>)>> {
    let nc = prop_oneof![Just(-1), 0i32..=16];
    let one = (nc, prop_oneof![Just(4usize), Just(15), Just(16)]).prop_flat_map(|(nc, max)| {
        let nc = if max == 4 { -1 } else { nc.max(0) };
        (Just(nc), prop::collection::vec(level(), max))
    });
    prop::collection::vec(one, 1..24)
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Put(u32, u32),
    Ue(u32),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u32..=32)
            .prop_flat_map(|n| (Just(n), any::<u32>()))
            .prop_map(|(n, v)| { Op::Put(n, if n == 32 { v } else { v & ((1u32 << n) - 1) }) }),
        (0u32..=3)
            .prop_flat_map(|n| (Just(n), 0u32..8))
            .prop_map(|(n, v)| Op::Put(n, v & ((1 << n) - 1))),
        (0u32..5000).prop_map(Op::Ue),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn residual_blocks_match_the_reference(blocks in blocks(), lead in 0u32..64) {
        let (mut w, mut r) = (BitWriter::new(), Bits::default());
        // A lead-in of 0..63 bits puts the first block at every accumulator phase.
        w.put(lead.min(32), 0);
        w.put(lead - lead.min(32), 0);
        r.put(lead, 0);
        for (nc, coeffs) in &blocks {
            with_block(coeffs, |b| residual_block(&mut w, *nc, b));
            reference_block(&mut r, *nc, coeffs);
        }
        prop_assert_eq!(w.bit_len(), r.0.len());
        w.trailing_bits();
        prop_assert_eq!(w.into_bytes(), r.bytes());
    }

    #[test]
    fn bit_writer_matches_the_reference(ops in prop::collection::vec(op(), 0..200)) {
        let (mut w, mut r) = (BitWriter::new(), Bits::default());
        for op in &ops {
            match *op {
                Op::Put(n, v) => {
                    w.put(n, v);
                    r.put(n, u64::from(v));
                }
                Op::Ue(k) => {
                    w.ue(k);
                    let v = u64::from(k) + 1;
                    let m = 63 - v.leading_zeros();
                    r.put(m, 0);
                    r.put(m + 1, v);
                }
            }
            prop_assert_eq!(w.bit_len(), r.0.len());
            prop_assert_eq!(w.is_byte_aligned(), r.0.len() % 8 == 0);
        }
        w.trailing_bits();
        prop_assert_eq!(w.into_bytes(), r.bytes());
    }
}

/// Every set of coded positions of every block length, whose zero runs come from a table.
#[test]
fn every_run_pattern_matches_the_reference() {
    for (max, nc) in [(4usize, -1), (15, 3), (16, 0)] {
        let (mut w, mut r) = (BitWriter::new(), Bits::default());
        for sig in 0u32..1 << max {
            let coeffs: Vec<i32> = (0..max).map(|k| (sig >> k & 1) as i32).collect();
            with_block(&coeffs, |b| residual_block(&mut w, nc, b));
            reference_block(&mut r, nc, &coeffs);
        }
        w.trailing_bits();
        assert!(w.into_bytes() == r.bytes(), "blocks of {max} levels");
    }
}

#[test]
#[should_panic(expected = "does not fit")]
fn put_rejects_a_value_wider_than_its_length() {
    BitWriter::new().put(3, 8);
}
