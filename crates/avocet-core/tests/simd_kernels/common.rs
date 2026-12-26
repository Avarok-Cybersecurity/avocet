//! Shared strategies: sample buffers mixing random values with runs of 0 and 255, and the
//! kernels of every available ISA.

use avocet_core::kernels::{Isa, Kernels};
use proptest::prelude::*;
use std::cell::Cell;
use std::io::Write;

/// A sample: random, or one of the extremes (often, so that whole rows of them occur).
pub fn sample() -> impl Strategy<Value = u8> {
    prop_oneof![4 => any::<u8>(), 1 => Just(0u8), 1 => Just(255u8)]
}

/// A buffer of `n` samples: mixed, all 0, or all 255.
pub fn buffer(n: usize) -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        6 => prop::collection::vec(sample(), n),
        1 => Just(vec![0u8; n]),
        1 => Just(vec![255u8; n]),
    ]
}

/// The kernels of every ISA this CPU supports, with the ISA's name. The first call on a
/// test's thread writes the names to standard error, past the harness's capture, so that a
/// passing run's log says what it covered.
pub fn every_isa() -> Vec<(&'static str, Kernels)> {
    thread_local!(static LOGGED: Cell<bool> = const { Cell::new(false) });
    let isas = Isa::available();
    if !LOGGED.replace(true) {
        let names: Vec<_> = isas.iter().map(|i| i.name()).collect();
        let test = std::thread::current();
        let line = format!("ISAs of {}: {}\n", test.name().unwrap_or("?"), names.join(", "));
        std::io::stderr().write_all(line.as_bytes()).expect("standard error");
    }
    isas.into_iter().map(|i| (i.name(), Kernels::new(i))).collect()
}

/// The portable kernels, the reference.
pub fn reference() -> Kernels {
    Kernels::portable()
}
