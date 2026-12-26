//! The arithmetic encoder writes exactly the bytes of 9.3.4's bit-serial procedure
//! (`common::cabac_encoder`), counts its bins exactly, and codes a group of bypass bins as
//! it codes them one by one: for random bin sequences after any header length, for runs of
//! outstanding bits of every length resolved both ways, and for a slice end at every phase.

mod common;

use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::cabac::{CtxState, Engine};
use common::cabac_encoder::SpecEncoder;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Op {
    Decision {
        ctx: usize,
        bin: bool,
    },
    Bypass(bool),
    /// The low `.1` bits of `.0`, most significant first, as one group.
    Group(u32, u32),
    Terminate0,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (0..6usize, any::<bool>()).prop_map(|(ctx, bin)| Op::Decision { ctx, bin }),
        4 => any::<bool>().prop_map(Op::Bypass),
        2 => (any::<u32>(), 0..=32u32).prop_map(|(v, n)| Op::Group(low_bits(v, n), n)),
        1 => (0..=32u32).prop_map(|n| Op::Group(low_bits(u32::MAX, n), n)),
        1 => Just(Op::Terminate0),
    ]
}

fn low_bits(v: u32, n: u32) -> u32 {
    (u64::from(v) & ((1 << n) - 1)) as u32
}

fn state() -> impl Strategy<Value = CtxState> {
    (0..63u8, any::<bool>()).prop_map(|(p, mps)| CtxState::new(p, mps))
}

fn header(lead_bits: u32) -> BitWriter {
    let mut bits = BitWriter::new();
    for k in 0..lead_bits {
        bits.flag(k % 3 == 0);
    }
    bits.put((8 - lead_bits % 8) % 8, 0);
    bits
}

/// Codes `ops` after `lead_bits` header bits, ended by a terminate 1, with both encoders and
/// checks bytes, context states and the bin count.
fn check(states: &[CtxState], ops: &[Op], lead_bits: u32) {
    let (mut sa, mut sb) = (states.to_vec(), states.to_vec());
    let mut e = Engine::new(header(lead_bits));
    let mut r = SpecEncoder::new(header(lead_bits));
    let mut bins = 0;
    for o in ops {
        bins += match *o {
            Op::Decision { ctx, bin } => {
                e.decision(&mut sa[ctx], bin);
                r.decision(&mut sb[ctx], bin);
                1
            }
            Op::Bypass(b) => {
                e.bypass(u32::from(b), 1);
                r.bypass(b);
                1
            }
            Op::Group(v, n) => {
                e.bypass(v, n);
                (0..n).rev().for_each(|k| r.bypass(v >> k & 1 == 1));
                u64::from(n)
            }
            Op::Terminate0 => {
                e.terminate(false);
                r.terminate(false);
                1
            }
        };
        assert_eq!(e.bins(), bins, "bins after {o:?}");
    }
    e.terminate(true);
    r.terminate(true);
    assert_eq!(e.bins(), bins + 1, "the terminating bin counts");
    assert_eq!(sa, sb, "context states");
    assert!(
        e.finish() == r.finish(),
        "bytes differ: lead {lead_bits}, {} ops",
        ops.len()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]
    #[test]
    fn engine_writes_the_bit_serial_bytes(
        states in proptest::collection::vec(state(), 6),
        ops in proptest::collection::vec(op(), 0..600),
        lead in 0..40u32,
    ) {
        check(&states, &ops, lead);
    }
}

/// Runs that pile up outstanding bits (MPS at the most probable state, bypass ones at a
/// large range) and runs that carry into them (LPS from the extreme states).
#[test]
fn engine_writes_the_bit_serial_bytes_on_long_runs() {
    let states = [
        CtxState::new(62, true),
        CtxState::new(0, false),
        CtxState::new(30, true),
    ];
    let mut ops: Vec<Op> = (0..20000).map(|_| Op::Decision { ctx: 0, bin: true }).collect();
    ops.extend((0..3000).map(|k| Op::Decision {
        ctx: k % 3,
        bin: k % 3 == 0,
    }));
    ops.extend((0..4000).map(|k| Op::Bypass(k % 7 < 3)));
    ops.extend((0..4000).map(|_| Op::Bypass(true)));
    ops.extend((0..300).map(|k| Op::Decision {
        ctx: 1,
        bin: k % 2 == 0,
    }));
    for lead in [0, 5, 13] {
        check(&states, &ops, lead);
    }
    check(&states, &[], 0);
}

/// Bypass bins that leave `len` bits outstanding, their value undecided: 0xFF bytes that a
/// carry would turn into zeros.
fn outstanding(len: u32) -> Vec<Op> {
    let mut r = SpecEncoder::new(BitWriter::new());
    let mut ops = vec![Op::Bypass(true)];
    r.bypass(true);
    while r.outstanding() < len {
        let bin = r.undecided_bypass().expect("a bin that keeps the bits undecided");
        ops.push(Op::Bypass(bin));
        r.bypass(bin);
    }
    ops
}

/// Every run length up to five spilled words and one long one, resolved with a carry (the
/// bin's upper half) and without, then ended at once or some bins later: the slice end
/// meets every phase of the bytes and of the 32-bit words.
#[test]
fn carries_run_through_outstanding_bits_of_every_length() {
    let states = [CtxState::new(20, false)];
    for len in (0..170).chain([5000]) {
        let run = outstanding(len);
        for carry in [false, true] {
            for tail in [0, 1, 7, 30] {
                let mut ops = run.clone();
                ops.extend([Op::Bypass(carry); 3]);
                ops.extend((0..tail).map(|k| Op::Decision {
                    ctx: 0,
                    bin: k % 5 == 0,
                }));
                check(&states, &ops, 8);
            }
        }
    }
}

/// The largest group in one step, at every fill of the register and at the largest range.
#[test]
fn groups_of_every_length_fit_at_every_phase() {
    for before in 0..=40 {
        for n in 0..=32 {
            for v in [0, low_bits(0x5A5A_5A5A, n), low_bits(u32::MAX, n)] {
                let mut ops = vec![Op::Bypass(true); before];
                ops.extend([Op::Group(v, n), Op::Terminate0, Op::Group(v, n)]);
                check(&[], &ops, 8);
            }
        }
    }
}

/// Every transition and range quarter of Tables 9-44 and 9-45, both bins, both MPS values.
#[test]
fn every_state_codes_as_the_tables_say() {
    for p in 0..63 {
        for mps in [false, true] {
            for before in 0..64u32 {
                let ops = [
                    Op::Decision {
                        ctx: 1,
                        bin: before & 1 == 1,
                    },
                    Op::Decision {
                        ctx: 1,
                        bin: before & 2 == 2,
                    },
                    Op::Decision {
                        ctx: 2,
                        bin: before & 4 == 4,
                    },
                    Op::Decision {
                        ctx: 0,
                        bin: before & 8 == 8,
                    },
                    Op::Decision {
                        ctx: 0,
                        bin: before & 16 == 16,
                    },
                    Op::Decision {
                        ctx: 0,
                        bin: before & 32 == 32,
                    },
                ];
                let states = [CtxState::new(p, mps), CtxState::new(5, true), CtxState::new(40, false)];
                check(&states, &ops, 0);
            }
        }
    }
}

#[test]
#[should_panic(expected = "after the end of the slice")]
fn no_bin_follows_the_terminating_one() {
    let mut e = Engine::new(BitWriter::new());
    e.terminate(true);
    e.bypass(1, 1);
}
