//! The preset table's rate-control columns (`presets`): x264's documented values where avocet has
//! not measured better ones.

use super::lookahead::lookahead;
use super::presets::Preset;
use super::rate::{Aq, RcKnobs, VbvInit};

/// x264's documented AQ strength (spec 05 §1), also what `--aq-mode` 1 starts from on a
/// row without AQ.
pub const AQ_STRENGTH_X100: u16 = 100;

/// x264's documented rate-control values, the same in every row, but for pbratio: 1.60
/// against x264's 1.30, measured with one B picture (18-bframes-record): 0.1-0.2 dB more
/// PSNR-Y on parkrun at the same bitrate, the other clips level.
const RC: RcKnobs = RcKnobs {
    qp_min: 0,
    qp_max: 81,
    qp_step: 4,
    ip_ratio_x100: 140,
    pb_ratio_x100: 160,
    ratetol_x100: 100,
    vbv_init: VbvInit::Permille(900),
    aq: Aq::Variance {
        strength_x100: AQ_STRENGTH_X100,
    },
};

/// ultrafast's: AQ off. At x264 ultrafast's bitrate AQ cost 2.4-2.9 VMAF on
/// pedestrian_area and sintel and helped no clip (14-wp9-record, round 2); x264 ultrafast
/// has it off too (spec 03).
const RC_ULTRAFAST: RcKnobs = RcKnobs { aq: Aq::Off, ..RC };

/// The rows' that follow what later pictures copy: anchors already get the lower QPs they
/// deserve, so B pictures need less of a distance to them (measured; x264's documented value).
const RC_PROPAGATED: RcKnobs = RcKnobs {
    pb_ratio_x100: 130,
    ..RC
};

pub(super) const fn row_rc(preset: Preset) -> RcKnobs {
    match preset {
        Preset::Ultrafast => RC_ULTRAFAST,
        _ if lookahead(preset) > 0 => RC_PROPAGATED,
        _ => RC,
    }
}
