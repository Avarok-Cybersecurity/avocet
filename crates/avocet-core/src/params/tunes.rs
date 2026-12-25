//! The tune table: what each x264 tune changes on top of a preset row (spec 03 §4). Like
//! the preset table it is the only source of the values it holds; the tools are avocet's.
//! The psy tunes' AQ is the `aq` column.

use super::params::Deblock;
use super::settings::TuneSet;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tune {
    Film,
    Animation,
    Grain,
    StillImage,
    Psnr,
    Ssim,
    FastDecode,
    ZeroLatency,
}

impl Tune {
    /// film .. ssim: at most one of these applies (spec 03 §1).
    pub fn is_psy(self) -> bool {
        !matches!(self, Tune::FastDecode | Tune::ZeroLatency)
    }

    pub fn name(self) -> &'static str {
        TUNES
            .iter()
            .find(|t| t.tune == self)
            .expect("TUNES has every tune")
            .name
    }

    pub fn from_name(name: &str) -> Option<Tune> {
        TUNES.iter().find(|t| t.name == name).map(|t| t.tune)
    }
}

/// x264's `--tune` value: names joined by any of `, . / - +`. Returns the set and the psy tunes
/// after the first (x264 ignores those with a warning), or the first unknown name.
pub fn parse_tunes(list: &str) -> Result<(TuneSet, Vec<&str>), &str> {
    let mut set = TuneSet::NONE;
    let mut ignored = Vec::new();
    for name in list.split([',', '.', '/', '-', '+']).filter(|t| !t.is_empty()) {
        match Tune::from_name(name).ok_or(name)? {
            Tune::FastDecode => set.fastdecode = true,
            Tune::ZeroLatency => set.zerolatency = true,
            psy if set.psy.is_none() => set.psy = Some(psy),
            _ => ignored.push(name),
        }
    }
    Ok((set, ignored))
}

/// One tune's changes; `None` keeps the preset row's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TuneDelta {
    pub tune: Tune,
    pub name: &'static str,
    pub deblock: Option<Deblock>,
    /// CAVLC instead of the row's entropy coder.
    pub cavlc: bool,
    pub bframes: TuneB,
    pub aq: TuneAq,
}

/// What a psy tune does to adaptive quantisation (spec 03 §4); --aq-mode and --aq-strength
/// still win.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuneAq {
    Keep,
    /// psnr: aq-mode 0.
    Off,
    /// ssim: aq-mode 2, coded as variance AQ (spec 05), at the row's strength.
    On,
    /// The strength, x100, wherever AQ is on.
    Strength(u16),
}

/// What a tune does to the row's B pictures (x264, black-box: `--bframes` still wins).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuneB {
    Keep,
    Add(u8),
    None,
}

const fn delta(tune: Tune, name: &'static str, deblock: Option<Deblock>, cavlc: bool) -> TuneDelta {
    TuneDelta {
        tune,
        name,
        deblock,
        cavlc,
        bframes: TuneB::Keep,
        aq: TuneAq::Keep,
    }
}

const fn on(alpha: i8, beta: i8) -> Option<Deblock> {
    Some(Deblock::On { alpha, beta })
}

/// zerolatency drops the B pictures, the only frames avocet delays (decision D3, design
/// 18), and adds no slices for threads (D2). animation adds two B pictures to the row's, as
/// x264 does (ultrafast 0 → 2, superfast 3 → 5; 18-bframes-record).
pub const TUNES: [TuneDelta; 8] = [
    delta(Tune::Film, "film", on(-1, -1), false),
    TuneDelta {
        bframes: TuneB::Add(2),
        aq: TuneAq::Strength(60),
        ..delta(Tune::Animation, "animation", on(1, 1), false)
    },
    TuneDelta {
        aq: TuneAq::Strength(50),
        ..delta(Tune::Grain, "grain", on(-2, -2), false)
    },
    TuneDelta {
        aq: TuneAq::Strength(120),
        ..delta(Tune::StillImage, "stillimage", on(-3, -3), false)
    },
    TuneDelta {
        aq: TuneAq::Off,
        ..delta(Tune::Psnr, "psnr", None, false)
    },
    TuneDelta {
        aq: TuneAq::On,
        ..delta(Tune::Ssim, "ssim", None, false)
    },
    delta(Tune::FastDecode, "fastdecode", Some(Deblock::Off), true),
    TuneDelta {
        bframes: TuneB::None,
        ..delta(Tune::ZeroLatency, "zerolatency", None, false)
    },
];

pub fn lookup(tune: Tune) -> &'static TuneDelta {
    TUNES
        .iter()
        .find(|t| t.tune == tune)
        .expect("TUNES has a row for every Tune")
}
