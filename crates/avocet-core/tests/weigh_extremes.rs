//! `inter::weight::weigh` on every input it accepts, against Equation 8-274 in 64 bits, and
//! outside its ranges, where it must refuse.

use avocet_core::inter::weight::{Weight, weigh};

/// Every legal input: each sample, weight (-128..=127, and 128, which a flag of 0 infers at
/// logWD 7), offset and logWD, against the equation in 64 bits.
#[test]
#[cfg_attr(miri, ignore = "134 million samples, too slow under Miri")]
fn every_legal_input_follows_equation_8_274() {
    let samples: Vec<u8> = (0..=255).collect();
    let mut wrong = 0u64;
    for log_wd in 0..=7u8 {
        for weight in -128i16..=128 {
            for offset in -128i16..=127 {
                let mut got = samples.clone();
                weigh(&mut got, 256, 256, 1, log_wd, Weight { weight, offset });
                for (&p, &g) in samples.iter().zip(&got) {
                    let product = i64::from(p) * i64::from(weight);
                    let scaled = if log_wd == 0 {
                        product
                    } else {
                        (product + (1 << (log_wd - 1))).div_euclid(1 << log_wd)
                    };
                    let want = (scaled + i64::from(offset)).clamp(0, 255) as u8;
                    if g != want {
                        if wrong == 0 {
                            eprintln!("first wrong: sample {p}, weight {weight}, offset {offset}, logWD {log_wd}");
                        }
                        wrong += 1;
                    }
                }
            }
        }
    }
    assert_eq!(wrong, 0, "samples weighted wrongly");
}

#[test]
fn values_out_of_range_are_refused() {
    for (weight, offset, log_wd) in [(-129, 0, 6), (129, 0, 6), (64, -129, 6), (64, 128, 6), (64, 0, 8)] {
        let refused = std::panic::catch_unwind(|| weigh(&mut [0; 8], 8, 8, 1, log_wd, Weight { weight, offset }));
        assert!(refused.is_err(), "weight {weight}, offset {offset}, logWD {log_wd}");
    }
}
