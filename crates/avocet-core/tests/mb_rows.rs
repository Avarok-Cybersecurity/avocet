//! WP9 round 4: the macroblock source reads and reconstruction stores copy fixed-size rows.
//! Each plane's reconstruction must stay close to its own source (a read or store from the
//! wrong plane or place would still decode consistently, so the decoders cannot see it).

use avocet_core::encoder::CoreEncoder;
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::params::{Fps, FrameSize, Params, Preset, RateControl};

const W: usize = 48;
const H: usize = 32;

fn mean_abs_error(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(&x, &y)| f64::from(x.abs_diff(y))).sum::<f64>() / a.len() as f64
}

#[test]
fn every_plane_reconstructs_its_own_source() {
    for preset in [Preset::Ultrafast, Preset::Medium] {
        let mut p = Params::from_preset(
            preset,
            FrameSize {
                width: W as u32,
                height: H as u32,
            },
            Fps { num: 30, den: 1 },
            RateControl::Cqp { qp: 12 },
        );
        p.bframes = 0; // frames coded one at a time, in order
        let mut enc = CoreEncoder::new(
            p,
            avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
            avocet_core::encoder::Recon::Every,
        )
        .expect("valid");
        let geo = *enc.geometry();
        for t in 0..3usize {
            // Distinct content per plane and column, moving from frame to frame.
            let y: Vec<u8> = (0..W * H).map(|i| (3 * (i % W + t) + 5 * (i / W)) as u8).collect();
            let cb: Vec<u8> = (0..W * H / 4).map(|i| (40 + 2 * (i % (W / 2)) + t) as u8).collect();
            let cr: Vec<u8> = (0..W * H / 4).map(|i| (220 - 3 * (i / (W / 2)) - t) as u8).collect();
            let planes = [
                PlaneRef { stride: W, data: &y },
                PlaneRef {
                    stride: W / 2,
                    data: &cb,
                },
                PlaneRef {
                    stride: W / 2,
                    data: &cr,
                },
            ];
            enc.encode_frame(&SourceFrame::from_i420(&geo, planes).expect("planes"));
            let r = enc.reconstruction();
            for (name, got, want) in [
                ("Y", r.y.data(), &y),
                ("Cb", r.cb.data(), &cb),
                ("Cr", r.cr.data(), &cr),
            ] {
                let e = mean_abs_error(got, want);
                assert!(e < 2.0, "{preset:?} frame {t} {name}: mean |error| {e:.2}");
            }
        }
    }
}
