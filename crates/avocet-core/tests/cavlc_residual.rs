//! residual_block_cavlc (7.3.5.3.2) round trip: blocks written by the encoder are parsed by
//! a decoder written from 9.2 (level parsing 9.2.2 steps 1-11, runs 9.2.3), which also
//! enforces the Baseline limit level_prefix <= 15.

mod common;

use avocet_core::bitstream::{BitWriter, Code};
use avocet_core::entropy::cavlc::writer::residual_block;
use avocet_core::entropy::cavlc::{MAX_LEVEL, coeff_token, runs, zeros};
use common::BitReader;
use common::state::with_block;
use proptest::prelude::*;

/// Reads one codeword of `table` (entries are (code, value)) bit by bit.
fn read_vlc<T: Copy>(r: &mut BitReader, table: &[(Code, T)]) -> T {
    let (mut len, mut bits) = (0u8, 0u16);
    loop {
        bits = (bits << 1) | r.bit() as u16;
        len += 1;
        if let Some((_, v)) = table.iter().find(|(c, _)| c.len == len && c.bits == bits) {
            return *v;
        }
        assert!(len < 17, "no codeword matches");
    }
}

fn decode_block(r: &mut BitReader, nc: i32, max: usize) -> Vec<i32> {
    let col = &coeff_token::COEFF_TOKEN[coeff_token::column(nc)];
    let entries: Vec<(Code, (usize, usize))> = (0..4)
        .flat_map(|t1| (0..17).filter_map(move |tc| col[t1][tc].map(|c| (c, (t1, tc)))))
        .collect();
    let (t1, total) = read_vlc(r, &entries);
    let mut coeffs = vec![0; max];
    if total == 0 {
        return coeffs;
    }
    let mut level = Vec::with_capacity(total);
    for _ in 0..t1 {
        level.push(if r.bit() == 0 { 1 } else { -1 });
    }
    let mut suffix_length = u32::from(total > 10 && t1 < 3);
    for i in t1..total {
        let mut prefix = 0u32;
        while r.bit() == 0 {
            prefix += 1;
        }
        assert!(prefix <= 15, "level_prefix {prefix} exceeds the Baseline/Main limit");
        let size = if prefix == 14 && suffix_length == 0 {
            4
        } else if prefix >= 15 {
            prefix - 3
        } else {
            suffix_length
        };
        let suffix = r.u(size) as i64;
        let mut code = (i64::from(prefix.min(15)) << suffix_length) + suffix;
        if prefix >= 15 && suffix_length == 0 {
            code += 15;
        }
        if prefix >= 16 {
            code += (1 << (prefix - 3)) - 4096;
        }
        if i == t1 && t1 < 3 {
            code += 2;
        }
        let v = if code % 2 == 0 {
            (code + 2) >> 1
        } else {
            (-code - 1) >> 1
        } as i32;
        level.push(v);
        if suffix_length == 0 {
            suffix_length = 1;
        }
        if v.unsigned_abs() > 3 << (suffix_length - 1) && suffix_length < 6 {
            suffix_length += 1;
        }
    }
    let mut zeros_left = if total < max {
        // tzVlcIndex = TotalCoeff; maxNumCoeff 4 selects Table 9-9 (a).
        let table: &[Option<Code>] = if max == 4 {
            &zeros::TOTAL_ZEROS_CHROMA_DC[total - 1]
        } else {
            &zeros::TOTAL_ZEROS_4X4[total - 1]
        };
        let entries: Vec<(Code, usize)> = table
            .iter()
            .enumerate()
            .filter_map(|(z, c)| c.map(|c| (c, z)))
            .collect();
        read_vlc(r, &entries)
    } else {
        0
    };
    let mut run = vec![0usize; total];
    for slot in run.iter_mut().take(total - 1) {
        if zeros_left > 0 {
            let column = &runs::RUN_BEFORE[zeros_left.min(7) - 1];
            let entries: Vec<(Code, usize)> = column
                .iter()
                .enumerate()
                .filter_map(|(v, c)| c.map(|c| (c, v)))
                .collect();
            *slot = read_vlc(r, &entries);
            assert!(*slot <= zeros_left, "run_before exceeds zerosLeft");
            zeros_left -= *slot;
        }
    }
    run[total - 1] = zeros_left;
    // 7.3.5.3.2: coefficients from the lowest frequency up.
    let mut pos: isize = -1;
    for i in (0..total).rev() {
        pos += run[i] as isize + 1;
        coeffs[pos as usize] = level[i];
    }
    coeffs
}

fn block(max: usize) -> impl Strategy<Value = Vec<i32>> {
    let level = prop_oneof![
        6 => Just(0),
        3 => prop_oneof![Just(1), Just(-1)],
        2 => -20i32..=20,
        1 => -MAX_LEVEL..=MAX_LEVEL,
        1 => prop_oneof![Just(MAX_LEVEL), Just(-MAX_LEVEL)],
    ];
    prop::collection::vec(level, max)
}

fn roundtrip(nc: i32, coeffs: &[i32]) -> Vec<i32> {
    let mut w = BitWriter::new();
    with_block(coeffs, |b| residual_block(&mut w, nc, b));
    w.trailing_bits();
    let bytes = w.into_bytes();
    let mut r = BitReader::new(&bytes);
    let out = decode_block(&mut r, nc, coeffs.len());
    r.trailing_bits();
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn luma_blocks_roundtrip(nc in 0i32..20, coeffs in block(16)) {
        prop_assert_eq!(roundtrip(nc, &coeffs), coeffs);
    }

    #[test]
    fn ac_blocks_roundtrip(nc in 0i32..20, coeffs in block(15)) {
        prop_assert_eq!(roundtrip(nc, &coeffs), coeffs);
    }

    #[test]
    fn chroma_dc_roundtrip(coeffs in block(4)) {
        prop_assert_eq!(roundtrip(-1, &coeffs), coeffs);
    }
}

#[test]
fn extreme_levels_roundtrip() {
    for nc in [0, 2, 4, 8] {
        for coeffs in [
            [MAX_LEVEL; 16],
            [-MAX_LEVEL; 16],
            core::array::from_fn(|k| if k % 2 == 0 { MAX_LEVEL } else { -1 }),
        ] {
            assert_eq!(roundtrip(nc, &coeffs), coeffs, "nC {nc}");
        }
    }
}

/// 9.2.1 step 7: the rounded mean of both counts, the available one, or 0.
#[test]
fn nc_follows_the_neighbours_that_are_available() {
    let absent = avocet_core::analysis::window::COUNT_UNAVAILABLE;
    assert_eq!(avocet_core::entropy::ctx::combine((absent, absent)), 0);
    for a in 0..=16 {
        assert_eq!(avocet_core::entropy::ctx::combine((a, absent)), a);
        assert_eq!(avocet_core::entropy::ctx::combine((absent, a)), a);
        for b in 0..=16 {
            assert_eq!(avocet_core::entropy::ctx::combine((a, b)), (a + b).div_ceil(2));
        }
    }
}
