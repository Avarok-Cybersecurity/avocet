//! `inter::weight::weigh` at the ends of its ranges, where its 16-bit steps are largest, and
//! outside them, where it must refuse.

use avocet_core::inter::weight::{Weight, weigh};

#[test]
fn every_sample_at_the_extremes_follows_equation_8_274() {
    let samples: Vec<u8> = (0..=255).collect();
    for log_wd in 0..=7u8 {
        for weight in [-128i16, -127, -1, 0, 1, 64, 126, 127, 128] {
            for offset in [-128i16, -127, 0, 126, 127] {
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
                    assert_eq!(g, want, "sample {p}, weight {weight}, offset {offset}, logWD {log_wd}");
                }
            }
        }
    }
}

#[test]
fn values_out_of_range_are_refused() {
    for (weight, offset, log_wd) in [(-129, 0, 6), (129, 0, 6), (64, -129, 6), (64, 128, 6), (64, 0, 8)] {
        let refused = std::panic::catch_unwind(|| weigh(&mut [0; 8], 8, 8, 1, log_wd, Weight { weight, offset }));
        assert!(refused.is_err(), "weight {weight}, offset {offset}, logWD {log_wd}");
    }
}
