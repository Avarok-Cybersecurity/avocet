//! The arithmetic encoder writes exactly the bytes of 9.3.4's bit-serial procedure
//! (`common::cabac_encoder`), for random bin sequences after any header length, including
//! long runs of outstanding bits and carries through runs of 0xFF bytes.

mod common;

use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::cabac::{CtxState, Engine};
use common::cabac_encoder::SpecEncoder;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Op {
    Decision { ctx: usize, bin: bool },
    Bypass(bool),
    Terminate0,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (0..6usize, any::<bool>()).prop_map(|(ctx, bin)| Op::Decision { ctx, bin }),
        4 => any::<bool>().prop_map(Op::Bypass),
        1 => Just(Op::Terminate0),
    ]
}

fn state() -> impl Strategy<Value = CtxState> {
    (0..63u8, any::<bool>()).prop_map(|(p_state_idx, val_mps)| CtxState { p_state_idx, val_mps })
}

fn header(lead_bits: u32) -> BitWriter {
    let mut bits = BitWriter::new();
    for k in 0..lead_bits {
        bits.flag(k % 3 == 0);
    }
    bits.put((8 - lead_bits % 8) % 8, 0);
    bits
}

/// Both encoders' bytes for `ops` after `lead_bits` header bits, ended by a terminate 1.
fn both(states: &[CtxState], ops: &[Op], lead_bits: u32) -> (Vec<u8>, Vec<u8>) {
    let (mut sa, mut sb) = (states.to_vec(), states.to_vec());
    let mut e = Engine::new(header(lead_bits));
    let mut r = SpecEncoder::new(header(lead_bits));
    for o in ops {
        match *o {
            Op::Decision { ctx, bin } => {
                e.decision(&mut sa[ctx], bin);
                r.decision(&mut sb[ctx], bin);
            }
            Op::Bypass(b) => {
                e.bypass(b);
                r.bypass(b);
            }
            Op::Terminate0 => {
                e.terminate(false);
                r.terminate(false);
            }
        }
    }
    e.terminate(true);
    r.terminate(true);
    assert_eq!(sa, sb, "context states");
    (e.finish(), r.finish())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]
    #[test]
    fn engine_writes_the_bit_serial_bytes(
        states in proptest::collection::vec(state(), 6),
        ops in proptest::collection::vec(op(), 0..600),
        lead in 0..40u32,
    ) {
        let (got, want) = both(&states, &ops, lead);
        prop_assert_eq!(got, want);
    }
}

/// Runs that pile up outstanding bits (MPS at the most probable state, bypass ones at a
/// large range) and runs that carry into them (LPS from the extreme states).
#[test]
fn engine_writes_the_bit_serial_bytes_on_long_runs() {
    let states = [
        CtxState {
            p_state_idx: 62,
            val_mps: true,
        },
        CtxState {
            p_state_idx: 0,
            val_mps: false,
        },
        CtxState {
            p_state_idx: 30,
            val_mps: true,
        },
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
        let (got, want) = both(&states, &ops, lead);
        assert_eq!(got, want, "lead {lead}");
    }
    let (got, want) = both(&states, &[], 0);
    assert_eq!(got, want, "empty slice data");
}
