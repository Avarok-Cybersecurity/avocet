//! `AVOCET_SIMD`: every value it accepts, and the errors for the rest.

use avocet_simd::{Isa, IsaKind, SelectError};

#[test]
fn unset_and_auto_pick_the_best_available() {
    let best = Isa::available()[0];
    assert_eq!(Isa::select(None), Ok(best));
    assert_eq!(Isa::select(Some("auto")), Ok(best));
    assert_eq!(Isa::select(Some(" auto ")), Ok(best));
    assert_eq!(best, Isa::detect());
}

#[test]
fn off_is_portable_and_last() {
    assert_eq!(Isa::select(Some("off")), Ok(Isa::portable()));
    assert_eq!(Isa::available().last(), Some(&Isa::portable()));
}

#[test]
fn force_is_the_best_simd_isa_or_an_error() {
    let simd = Isa::available().into_iter().find(|i| i.kind() != IsaKind::Portable);
    assert_eq!(Isa::select(Some("force")), simd.ok_or(SelectError::NoSimd));
}

#[test]
fn a_name_selects_that_isa_where_available() {
    for name in ["neon", "neon-dot", "sse4.1", "avx2", "avx512"] {
        let have = Isa::available().into_iter().find(|i| i.name() == name);
        let got = Isa::select(Some(name));
        match have {
            Some(isa) => assert_eq!(got, Ok(isa), "{name}"),
            None => assert_eq!(got, Err(SelectError::Unavailable(name)), "{name}"),
        }
    }
}

#[cfg(target_arch = "aarch64")]
#[test]
fn aarch64_has_neon_and_no_x86_isa() {
    assert_eq!(Isa::select(Some("neon")), Ok(Isa::neon()));
    assert_eq!(Isa::select(Some("avx2")), Err(SelectError::Unavailable("avx2")));
    assert_eq!(Isa::select(Some("avx512")), Err(SelectError::Unavailable("avx512")));
}

#[cfg(target_arch = "x86_64")]
#[test]
fn x86_64_has_no_arm_isa() {
    assert_eq!(Isa::select(Some("neon")), Err(SelectError::Unavailable("neon")));
    assert_eq!(Isa::select(Some("neon-dot")), Err(SelectError::Unavailable("neon-dot")));
}

/// The tiers of a target, best first: each one the CPU has implies every tier after it.
#[test]
fn available_tiers_come_best_first_and_imply_the_lower_ones() {
    let names: Vec<_> = Isa::available().iter().map(|i| i.name()).collect();
    let order: &[&str] = if cfg!(target_arch = "aarch64") {
        &["neon-dot", "neon", "off"]
    } else if cfg!(target_arch = "x86_64") {
        &["avx512", "avx2", "sse4.1", "off"]
    } else {
        &["off"]
    };
    let first = order
        .iter()
        .position(|n| *n == names[0])
        .expect("best tier is a known one");
    assert_eq!(
        names,
        order[first..],
        "every tier below the best one is available, in order"
    );
}

/// A tier never loses a kernel the tier below it has: it starts from that tier's table and
/// only replaces slots.
#[test]
fn a_higher_tier_keeps_every_kernel_of_the_tier_below() {
    let tiers = Isa::available();
    for pair in tiers.windows(2) {
        let (hi, lo) = (slots(pair[0]), slots(pair[1]));
        for (k, (h, l)) in hi.iter().zip(lo.iter()).enumerate() {
            assert!(
                *h || !*l,
                "{} lacks slot {k} that {} has",
                pair[0].name(),
                pair[1].name()
            );
        }
    }
}

fn slots(isa: Isa) -> [bool; 19] {
    let t = isa.table();
    [
        t.sad16.is_some(),
        t.sad8.is_some(),
        t.sad16_x4.is_some(),
        t.sad8_x4.is_some(),
        t.sad_avg16_x4.is_some(),
        t.sad_avg8_x4.is_some(),
        t.satd.is_some(),
        t.satd4x4.is_some(),
        t.lowres_intra.is_some(),
        t.sub_quant8x8.is_some(),
        t.quant_luma.is_some(),
        t.quant_chroma.is_some(),
        t.avg2.is_some(),
        t.chroma_mc.is_some(),
        t.idct4x4_add.is_some(),
        t.deblock_luma_h.is_some(),
        t.deblock_luma_v.is_some(),
        t.deblock_chroma_h.is_some(),
        t.deblock_chroma_v.is_some(),
    ]
}

#[test]
fn anything_else_is_unknown() {
    for v in [
        "", "on", "NEON", "sse4", "avx-512", "avx512f", "dotprod", "neon_dot", "portable",
    ] {
        assert_eq!(Isa::select(Some(v)), Err(SelectError::Unknown), "{v:?}");
    }
}

#[test]
fn every_isa_has_a_distinct_name() {
    let names: Vec<_> = Isa::available().iter().map(|i| i.name()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len());
}

/// The optional tiers are offered exactly when the CPU reports their features.
#[test]
fn the_optional_tiers_follow_the_cpu_features() {
    let has = |name: &str| Isa::available().iter().any(|i| i.name() == name);
    #[cfg(target_arch = "aarch64")]
    assert_eq!(has("neon-dot"), std::arch::is_aarch64_feature_detected!("dotprod"));
    #[cfg(target_arch = "x86_64")]
    {
        let v4 = std::is_x86_feature_detected!("avx512f")
            && std::is_x86_feature_detected!("avx512bw")
            && std::is_x86_feature_detected!("avx512cd")
            && std::is_x86_feature_detected!("avx512dq")
            && std::is_x86_feature_detected!("avx512vl")
            && std::is_x86_feature_detected!("avx2");
        assert_eq!(has("avx512"), v4);
    }
    let _ = has;
}
