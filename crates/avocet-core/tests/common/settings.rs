//! Settings shared by the `resolve` tests.

use avocet_core::input::Layout;
use avocet_core::params::{ConfigError, Fps, KeyintSetting, Preset, Resolved, Settings, TuneSet, resolve};

/// The configuration every package can build today: ultrafast (CAVLC), all IDR, CQP.
pub fn buildable(qp: i32) -> Settings {
    let mut s = Settings::new(Preset::Ultrafast, TuneSet::NONE, Fps { num: 30, den: 1 }, true);
    s.keyint = Some(KeyintSetting::Frames(1));
    s.qp = Some(qp);
    s
}

pub fn ok(s: &Settings) -> Resolved {
    resolve(s, 64, 48, Layout::I420, false).unwrap_or_else(|e| panic!("{s:?}: {e}"))
}

pub fn err(s: &Settings) -> ConfigError {
    resolve(s, 64, 48, Layout::I420, false).expect_err("must not resolve")
}
