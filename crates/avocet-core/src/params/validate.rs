//! Parameter validation. Every rejection names the parameter and the range it violated.

use super::geometry::Geometry;
use super::params::{Deblock, Params};
use super::rate::{Crf, RateControl, RcKnobs, Vbv, VbvInit};

pub use super::error::ConfigError;

impl Params {
    /// Checks every field; returns the geometry the size implies.
    pub fn validate(&self) -> Result<Geometry, ConfigError> {
        let geo = Geometry::new(self.size.width, self.size.height)?;
        if self.fps.num == 0 || self.fps.den == 0 {
            return Err(ConfigError::ZeroFps {
                num: self.fps.num,
                den: self.fps.den,
            });
        }
        validate_rate(&self.rate)?;
        validate_knobs(&self.rc)?;
        if let Deblock::On { alpha, beta } = self.deblock
            && (!(-6..=6).contains(&alpha) || !(-6..=6).contains(&beta))
        {
            return Err(ConfigError::DeblockOffsetOutOfRange { alpha, beta });
        }
        if !(-12..=12).contains(&self.chroma_qp_offset) {
            return Err(ConfigError::ChromaQpOffsetOutOfRange {
                offset: self.chroma_qp_offset,
            });
        }
        self.validate_signal()?;
        if !(1..=16).contains(&self.refs) {
            return Err(ConfigError::RefsOutOfRange { refs: self.refs });
        }
        self.validate_bframes()?;
        if !(4..=512).contains(&self.motion.range) {
            return Err(ConfigError::MeRangeOutOfRange {
                range: self.motion.range,
            });
        }
        if self.motion.subpel > 3 {
            return Err(ConfigError::SubpelOutOfRange {
                subpel: self.motion.subpel,
            });
        }
        if usize::from(self.slices.get()) > geo.mb_height() {
            return Err(ConfigError::TooManySlices {
                slices: self.slices.get(),
                mb_rows: geo.mb_height(),
            });
        }
        Ok(geo)
    }
}

impl Params {
    /// 0..=16 B pictures, none where the stream admits none (x264 forces 0 there).
    fn validate_bframes(&self) -> Result<(), ConfigError> {
        let max = if self.admits_bframes() { 16 } else { 0 };
        if self.bframes > max {
            return Err(ConfigError::OutOfRange {
                what: "bframes",
                value: i64::from(self.bframes),
                min: 0,
                max: i64::from(max),
            });
        }
        if self.b_ref_share_x100 > 100 {
            return Err(ConfigError::OutOfRange {
                what: "b_ref_share (hundredths)",
                value: i64::from(self.b_ref_share_x100),
                min: 0,
                max: 100,
            });
        }
        if self.b_reference && !matches!(self.bframes, 0 | 3) {
            return Err(ConfigError::OutOfRange {
                what: "bframes with b_reference",
                value: i64::from(self.bframes),
                min: 3,
                max: 3,
            });
        }
        if self.rc.pb_ratio_x100 == 0 {
            return Err(ConfigError::OutOfRange {
                what: "pbratio",
                value: 0,
                min: 1,
                max: i64::from(u16::MAX),
            });
        }
        Ok(())
    }

    fn validate_signal(&self) -> Result<(), ConfigError> {
        let s = &self.signal;
        let range = |what, v: Option<u8>, max: i64| match v {
            Some(v) if i64::from(v) > max => Err(ConfigError::OutOfRange {
                what,
                value: i64::from(v),
                min: 0,
                max,
            }),
            _ => Ok(()),
        };
        range("video_format", s.video_format, 5)?;
        range("chroma_sample_loc_type", s.chroma_loc, 5)?;
        if let Some((w, h)) = s.sar
            && (w == 0 || h == 0)
        {
            return Err(ConfigError::OutOfRange {
                what: "sar",
                value: 0,
                min: 1,
                max: i64::from(u16::MAX),
            });
        }
        Ok(())
    }
}

/// The lossless routing hook: CQP 0 and CRF < 1 both mean lossless (spec 05 §1), which WP8
/// implements; until then both are refused with the same error.
fn validate_rate(rate: &RateControl) -> Result<(), ConfigError> {
    if let RateControl::Crf { crf, .. } = rate
        && !(Crf::MIN..=Crf::MAX).contains(&crf.hundredths())
    {
        return Err(ConfigError::CrfOutOfRange {
            hundredths: crf.hundredths(),
        });
    }
    match *rate {
        RateControl::Cqp { qp } if qp > 51 => return Err(ConfigError::QpOutOfRange { qp }),
        RateControl::Abr { kbps: 0, .. } => return Err(ConfigError::ZeroBitrate),
        _ => {}
    }
    match rate.vbv() {
        Some(Vbv {
            maxrate_kbps,
            bufsize_kbit,
        }) if maxrate_kbps == 0 || bufsize_kbit == 0 => Err(ConfigError::ZeroVbv {
            maxrate_kbps,
            bufsize_kbit,
        }),
        _ => Ok(()),
    }
}

fn validate_knobs(rc: &RcKnobs) -> Result<(), ConfigError> {
    if rc.qp_min > rc.qp_max || rc.qp_max > 81 {
        return Err(ConfigError::QpBoundsInvalid {
            qp_min: rc.qp_min,
            qp_max: rc.qp_max,
        });
    }
    if rc.qp_step == 0 {
        return Err(ConfigError::ZeroQpStep);
    }
    if rc.ip_ratio_x100 == 0 {
        return Err(ConfigError::IpRatioOutOfRange { x100: rc.ip_ratio_x100 });
    }
    if rc.ratetol_x100 == 0 {
        return Err(ConfigError::RatetolOutOfRange { x100: rc.ratetol_x100 });
    }
    match rc.vbv_init {
        VbvInit::Permille(p) if p == 0 || p > 1000 => return Err(ConfigError::VbvInitOutOfRange { permille: p }),
        VbvInit::Kbit(0) => return Err(ConfigError::VbvInitOutOfRange { permille: 0 }),
        _ => {}
    }
    Ok(())
}
