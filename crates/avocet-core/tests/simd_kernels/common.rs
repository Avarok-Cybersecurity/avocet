//! Shared strategies: sample buffers mixing random values with runs of 0 and 255, and the
//! kernels of every available ISA.

use avocet_core::kernels::{Isa, Kernels};
use proptest::prelude::*;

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

/// The kernels of every ISA this CPU supports, with the ISA's name.
pub fn every_isa() -> Vec<(&'static str, Kernels)> {
    Isa::available()
        .into_iter()
        .map(|i| (i.name(), Kernels::new(i)))
        .collect()
}

/// The portable kernels, the reference.
pub fn reference() -> Kernels {
    Kernels::portable()
}
