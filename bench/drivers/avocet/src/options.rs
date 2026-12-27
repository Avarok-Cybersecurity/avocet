//! The command line: the preset and the options, applied over the preset row through `Settings`
//! (the list is in `main.rs`).

use crate::fail;
use avocet::Preset;
use avocet::ext::{DeblockSetting, KeyintSetting, MeMethod, Metric, Partitions, Settings, SubpelRing};

pub fn preset(name: &str) -> Preset {
    match name {
        "ultrafast" => Preset::Ultrafast,
        "superfast" => Preset::Superfast,
        "veryfast" => Preset::Veryfast,
        "faster" => Preset::Faster,
        "fast" => Preset::Fast,
        "medium" => Preset::Medium,
        _ => fail(&format!("unknown preset {name}")),
    }
}

fn metric(v: Option<&String>) -> Metric {
    match v.map(String::as_str) {
        Some("satd") => Metric::Satd,
        Some("sad") => Metric::Sad,
        _ => fail("a metric is satd or sad"),
    }
}

pub fn options(mut s: Settings, rest: &[String]) -> (Settings, Option<String>) {
    let mut recon = None;
    let mut it = rest.iter();
    let num = |v: Option<&String>| -> i32 { v.and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("option value")) };
    let real = |v: Option<&String>, flag: &str| -> f32 { v.and_then(|v| v.parse().ok()).unwrap_or_else(|| fail(flag)) };
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--recon" => recon = Some(it.next().unwrap_or_else(|| fail("--recon file")).clone()),
            "--subme" => s.subme = Some(num(it.next())),
            "--merange" => s.merange = Some(num(it.next())),
            "--no-deblock" => s.deblock = Some(DeblockSetting::Off),
            "--aq-mode" => s.aq_mode = Some(num(it.next())),
            "--keyint" => s.keyint = Some(KeyintSetting::Frames(i64::from(num(it.next())))),
            "--bframes" => s.bframes = Some(num(it.next())),
            "--subpel-ring" => {
                s.subpel_ring = Some(match it.next().map(String::as_str) {
                    Some("cross") => SubpelRing::Cross,
                    Some("square") => SubpelRing::Square,
                    _ => fail("--subpel-ring cross|square"),
                })
            }
            "--subpel-metric" => s.subpel_metric = Some(metric(it.next())),
            "--decision-metric" => s.decision_metric = Some(metric(it.next())),
            "--intra-nxn-inter" => {
                s.intra_nxn_inter = Some(match it.next().map(String::as_str) {
                    Some("1") => true,
                    Some("0") => false,
                    _ => fail("--intra-nxn-inter 0|1"),
                })
            }
            "--b-ref" => {
                s.b_reference = Some(match it.next().map(String::as_str) {
                    Some("1") => true,
                    Some("0") => false,
                    _ => fail("--b-ref 0|1"),
                })
            }
            "--b-ref-share" => s.b_ref_share = Some(real(it.next(), "--b-ref-share")),
            "--weightp" => s.weighted_pred = Some(num(it.next()) != 0),
            "--pbratio" => s.pbratio = Some(real(it.next(), "--pbratio")),
            "--aq-strength" => s.aq_strength = Some(real(it.next(), "--aq-strength")),
            "--deblock" => {
                let v = it.next().unwrap_or_else(|| fail("--deblock <alpha>:<beta>"));
                let (a, b) = v.split_once(':').unwrap_or_else(|| fail("--deblock <alpha>:<beta>"));
                s.deblock = Some(DeblockSetting::On {
                    alpha: num(Some(&a.to_string())),
                    beta: num(Some(&b.to_string())),
                });
            }
            "--cabac" => s.cabac = Some(true),
            "--no-cabac" => s.cabac = Some(false),
            "--8x8dct" => s.dct8x8 = Some(true),
            "--no-8x8dct" => s.dct8x8 = Some(false),
            "--ref" => s.refs = Some(num(it.next())),
            "--me" => {
                s.me = Some(match it.next().map(String::as_str) {
                    Some("dia") => MeMethod::Dia,
                    Some("hex") => MeMethod::Hex,
                    _ => fail("--me dia | hex"),
                })
            }
            "--scenecut" => s.scenecut = Some(num(it.next())),
            "--fast-pskip" => s.fast_pskip = Some(true),
            "--no-fast-pskip" => s.fast_pskip = Some(false),
            "--partitions" => {
                let v = it.next().unwrap_or_else(|| fail("--partitions i4x4,p8x8"));
                let (i, p) = v.split_once(',').unwrap_or_else(|| fail("--partitions i4x4,p8x8"));
                s.partitions = Some(Partitions {
                    i4x4: i == "1",
                    i8x8: false,
                    p8x8: p == "1",
                    p4x4: false,
                    b8x8: false,
                });
            }
            other => fail(&format!("unknown option {other}")),
        }
    }
    (s, recon)
}
