//! VBV (proof 4.4 `rc::vbv_never_overflows`): on the synthetic encoder, every stream the
//! controller produces passes the Annex C replay in synth/hrd.rs, including adversarial
//! content and tiny buffers; the replay itself is shown to catch violations.

mod synth;

use avocet_core::params::{Crf, RateControl, Vbv, VbvInit};
use avocet_core::ratecontrol::{FrameCost, RateController};
use synth::hrd::Hrd;
use synth::{MBS, MODEL, content, gop30, i_only, kbps, params, run};

fn hrd(maxrate_kbps: u32, bufsize_kbit: u32, init_permille: u64, fps: u64) -> Hrd {
    let cpb_size = u64::from(bufsize_kbit) * 1000;
    Hrd {
        bit_rate: u64::from(maxrate_kbps) * 1000,
        cpb_size,
        initial_bits: cpb_size * init_permille / 1000,
        fps_num: fps,
        fps_den: 1,
    }
}

fn vbv(maxrate_kbps: u32, bufsize_kbit: u32) -> Option<Vbv> {
    Some(Vbv {
        maxrate_kbps,
        bufsize_kbit,
    })
}

#[test]
fn oracle_catches_underflow_and_overflow() {
    let h = hrd(1000, 1000, 900, 25);
    // 40 kbit per frame is exactly the rate: fine.
    assert!(h.check(&[40_000; 100]).is_ok());
    // A first frame above the initial fullness underflows.
    assert!(h.check(&[900_001]).unwrap_err().contains("underflow at access unit 0"));
    assert!(h.check(&[900_000]).is_ok());
    // Sustained overspend drains the buffer.
    assert!(h.check(&[44_000; 400]).unwrap_err().contains("underflow"));
    // A delay above CpbSize / BitRate is refused outright (C.3).
    let bad = Hrd {
        initial_bits: 1_000_001,
        ..h
    };
    assert!(std::panic::catch_unwind(|| bad.check(&[1])).is_err());
}

#[test]
fn vbv_never_overflows() {
    // Maxrates are feasible: at QP 51 the burst below costs about 540 kbit per frame.
    let cases: [(RateControl, u32, u32); 5] = [
        (
            RateControl::Abr {
                kbps: 16_000,
                vbv: vbv(16_000, 16_000),
            },
            16_000,
            16_000,
        ),
        (
            RateControl::Abr {
                kbps: 16_000,
                vbv: vbv(16_000, 4000),
            },
            16_000,
            4000,
        ),
        (
            RateControl::Crf {
                crf: Crf::from_hundredths(1800),
                vbv: vbv(20_000, 10_000),
            },
            20_000,
            10_000,
        ),
        (
            RateControl::Crf {
                crf: Crf::from_hundredths(3000),
                vbv: vbv(30_000, 30_000),
            },
            30_000,
            30_000,
        ),
        (
            RateControl::Abr {
                kbps: 12_000,
                vbv: vbv(24_000, 1500),
            },
            24_000,
            1500,
        ),
    ];
    for (seed, (rate, maxrate, bufsize)) in cases.into_iter().enumerate() {
        let mut frames = content(300, seed as u64);
        // Adversarial: a burst of frames 4x as complex.
        for f in &mut frames[100..130] {
            f.intra *= 4;
            f.inter = f.inter.map(|v| v * 4);
        }
        for (name, ty) in [("I only", i_only as fn(usize) -> _), ("GOP 30", gop30)] {
            let mut rc = RateController::new(&params(rate, 25));
            let out = run(&mut rc, &frames, ty, &MODEL);
            let bits: Vec<u64> = out.iter().map(|&(_, b)| b).collect();
            let h = hrd(maxrate, bufsize, 900, 25);
            h.check(&bits).unwrap_or_else(|e| panic!("{rate:?} {name}: {e}"));
            assert_eq!(rc.vbv_violations(), 0, "{rate:?} {name}");
            // What the buffer allows: maxrate over the duration plus the initial fullness.
            let allowed = f64::from(maxrate) + f64::from(bufsize) * 0.9 / (out.len() as f64 / 25.0);
            assert!(kbps(&out, 25) <= allowed, "{rate:?} {name}: above maxrate");
        }
    }
}

#[test]
fn vbv_init_in_kbit() {
    let rate = RateControl::Abr {
        kbps: 5000,
        vbv: vbv(5000, 5000),
    };
    let mut p = params(rate, 25);
    p.rc.vbv_init = VbvInit::Kbit(1000);
    let mut rc = RateController::new(&p);
    let out = run(&mut rc, &content(100, 3), i_only, &MODEL);
    let bits: Vec<u64> = out.iter().map(|&(_, b)| b).collect();
    let h = Hrd {
        initial_bits: 1_000_000,
        ..hrd(5000, 5000, 0, 25)
    };
    h.check(&bits).expect("init 1000 kbit");
    assert!(bits[0] <= 1_000_000, "the first frame fits the initial fullness");
}

#[test]
fn impossible_buffer_is_counted() {
    // A buffer smaller than any frame at QP 51: the controller retries up to QP 51, then
    // accepts and counts the violation instead of looping.
    let frames: Vec<FrameCost> = (0..5)
        .map(|_| FrameCost {
            intra: 5000 * u64::from(MBS),
            inter: None,
            histogram_change: None,
            mbs: MBS,
        })
        .collect();
    let mut rc = RateController::new(&params(
        RateControl::Abr {
            kbps: 100,
            vbv: vbv(100, 10),
        },
        25,
    ));
    let out = run(&mut rc, &frames, i_only, &MODEL);
    assert!(out.iter().all(|&(qp, _)| qp == 51));
    assert_eq!(rc.vbv_violations(), 5);
}
