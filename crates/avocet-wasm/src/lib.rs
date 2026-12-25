//! avocet's WebAssembly binding (design 1.4), built for `wasm32-unknown-unknown` only.
//!
//! The exports here are the module's raw surface; the package's public API is the
//! JavaScript in `js/`, which checks argument types, wraps failures in `AvocetError` and
//! picks the simd128 or scalar module. Values are checked in Rust (`options`), once.

pub mod avcc;
pub mod failure;
pub mod options;
pub mod session;

use avocet_core::params::presets::lookup as preset_row;
use avocet_core::params::{Aq, Deblock, Entropy, Fps, Keyint as CoreKeyint, TuneSet};
use failure::Failure;
use options::{Keyint, Options, Tuning};
use session::Session;
use wasm_bindgen::prelude::wasm_bindgen;

/// A failure as the module throws it; `js/` turns it into an `AvocetError`.
#[wasm_bindgen]
#[derive(Debug)]
pub struct RawFailure {
    code: String,
    message: String,
}

#[wasm_bindgen]
impl RawFailure {
    #[wasm_bindgen(getter)]
    pub fn code(&self) -> String {
        self.code.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn message(&self) -> String {
        self.message.clone()
    }
}

impl From<Failure> for RawFailure {
    fn from(f: Failure) -> RawFailure {
        RawFailure {
            code: f.code.to_string(),
            message: f.message,
        }
    }
}

/// Every failure code, for the `.d.ts` consistency test.
#[wasm_bindgen(js_name = errorCodes)]
pub fn error_codes() -> Vec<String> {
    failure::CODES.iter().map(|c| c.to_string()).collect()
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct RawEncoder {
    session: Session,
}

fn u32_of(what: &str, v: f64) -> Result<u32, Failure> {
    options::integer(what, v, 0, i64::from(u32::MAX)).map(|v| v as u32)
}

#[wasm_bindgen]
impl RawEncoder {
    /// `rate_kind` is "crf", "qp" or "bitrate"; `keyint` `None` is "infinite"; `tune`,
    /// `aq_mode` and `aq_strength` `None` keep the preset's.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(constructor)]
    pub fn new(
        width: f64,
        height: f64,
        fps_num: f64,
        fps_den: f64,
        input: &str,
        preset: &str,
        rate_kind: &str,
        rate_value: f64,
        vbv_kbit: Option<f64>,
        keyint: Option<f64>,
        annexb: bool,
        tune: Option<String>,
        aq_mode: Option<f64>,
        aq_strength: Option<f64>,
    ) -> Result<RawEncoder, RawFailure> {
        let (aq_mode, aq_strength) = options::aq(aq_mode, aq_strength)?;
        let opts = Options {
            width: u32_of("width", width)?,
            height: u32_of("height", height)?,
            fps: Fps {
                num: u32_of("fps[0]", fps_num)?,
                den: u32_of("fps[1]", fps_den)?,
            },
            input: options::input(input)?,
            preset: options::preset(preset)?,
            rate: options::rate(rate_kind, rate_value, vbv_kbit)?,
            keyint: match keyint {
                Some(n) => Keyint::Frames(u32_of("keyint", n)?),
                None => Keyint::Infinite,
            },
            annexb,
            tuning: Tuning {
                tune: tune.as_deref().map(options::tune).transpose()?.unwrap_or(TuneSet::NONE),
                aq_mode,
                aq_strength,
            },
        };
        Ok(RawEncoder {
            session: Session::open(&opts)?,
        })
    }

    #[wasm_bindgen(js_name = frameLength)]
    pub fn frame_length(&self) -> usize {
        self.session.frame_len()
    }

    pub fn encode(&mut self, frame: &[u8]) -> Result<Vec<u8>, RawFailure> {
        Ok(self.session.encode(frame)?)
    }

    /// The frames still waiting, coded, one after another.
    pub fn flush(&mut self) -> Vec<u8> {
        self.session.flush()
    }

    pub fn headers(&self) -> Vec<u8> {
        self.session.headers()
    }

    #[wasm_bindgen(js_name = decoderConfig)]
    pub fn decoder_config(&self) -> Vec<u8> {
        self.session.decoder_config()
    }

    #[wasm_bindgen(js_name = hasLastFrame)]
    pub fn has_last_frame(&self) -> bool {
        self.session.last_frame().is_some()
    }

    #[wasm_bindgen(js_name = lastKeyframe)]
    pub fn last_keyframe(&self) -> bool {
        self.session.last_frame().is_some_and(|f| f.keyframe)
    }

    #[wasm_bindgen(js_name = lastType)]
    pub fn last_type(&self) -> String {
        self.session.last_frame().map_or("", |f| f.frame_type).to_string()
    }

    #[wasm_bindgen(js_name = lastQp)]
    pub fn last_qp(&self) -> u8 {
        self.session.last_frame().map_or(0, |f| f.qp)
    }

    /// (type, offset, length) for each NAL unit of the last frame, flattened.
    #[wasm_bindgen(js_name = lastNals)]
    pub fn last_nals(&self) -> Vec<u32> {
        let nals = self.session.last_frame().map(|f| f.nals.as_slice()).unwrap_or_default();
        nals.iter()
            .flat_map(|n| [u32::from(n.nal_type), n.offset as u32, n.length as u32])
            .collect()
    }
}

/// One row of the preset table, as `presetDefaults` returns it.
#[wasm_bindgen]
#[derive(Debug)]
pub struct RawPresetRow {
    pub cabac: bool,
    pub intra4x4: bool,
    pub deblock: bool,
    pub deblock_alpha: i32,
    pub deblock_beta: i32,
    pub slices: u32,
    pub chroma_qp_offset: i32,
    /// 0: infinite.
    pub keyint: u32,
    pub scenecut: u32,
    pub bframes: u32,
    /// Hundredths; 0: AQ off.
    pub aq_strength_x100: u32,
}

#[wasm_bindgen(js_name = presetRow)]
pub fn preset_row_of(name: &str) -> Result<RawPresetRow, RawFailure> {
    let row = preset_row(options::preset(name)?);
    let (deblock, deblock_alpha, deblock_beta) = match row.deblock {
        Deblock::Off => (false, 0, 0),
        Deblock::On { alpha, beta } => (true, i32::from(alpha), i32::from(beta)),
    };
    Ok(RawPresetRow {
        cabac: matches!(row.entropy, Entropy::Cabac { .. }),
        intra4x4: row.intra4x4,
        deblock,
        deblock_alpha,
        deblock_beta,
        slices: u32::from(row.slices.get()),
        chroma_qp_offset: i32::from(row.chroma_qp_offset),
        keyint: match row.keyint {
            CoreKeyint::Frames(k) => k.get(),
            CoreKeyint::Infinite => 0,
        },
        scenecut: row.scenecut,
        bframes: u32::from(row.bframes),
        aq_strength_x100: match row.rc.aq {
            Aq::Off => 0,
            Aq::Variance { strength_x100 } => u32::from(strength_x100),
        },
    })
}
