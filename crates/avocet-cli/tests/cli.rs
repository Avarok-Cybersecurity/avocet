//! `cli::` tests: one per COMPAT row that names one (C1-C79, Q19, Q27, Q28). They are pure
//! golden tests over `parse_args`/`run` with in-memory I/O, plus one process spawn per exit
//! status. The row files are included, not modules, so each test is `cli::<name>`.

mod common;

use avocet::Colorspace;
use avocet_cli::plan::{Action, Demuxer, HelpLevel};
use avocet_cli::{args::parse_args, report};
use avocet_core::params::{
    ColourDescription, Crf, Deblock, Fps, KeyintSetting, Preset, ProfileCap, RateControl, Settings, Tune, resolve,
};
use common::{OK, Outcome, args, parse_error, plan, run_ok, run_with, y4m, y4m_with};

include!("cli/input.rs");
include!("cli/rate.rs");
include!("cli/gop.rs");
include!("cli/tools.rs");
include!("cli/logging.rs");
include!("cli/ignored.rs");
include!("cli/exits.rs");

/// The core's resolution of a command line's settings for a 32x32 I420 picture.
fn resolved(line: &str) -> Result<avocet_core::params::Resolved, avocet_core::params::ConfigError> {
    let s: Settings = plan(line).settings;
    resolve(&s, 32, 32, avocet_core::input::Layout::I420, false)
}

/// The single `[error]` line of a run, asserting status 255.
fn run_error(o: &Outcome) -> String {
    assert_eq!(o.status, 255, "{}", o.err);
    let errors = o.tagged("[error]");
    assert_eq!(errors.len(), 1, "{:?}", o.lines());
    errors[0].clone()
}
