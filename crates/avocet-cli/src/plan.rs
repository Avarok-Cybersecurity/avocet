//! What a command line asks for: `Action` and the encode `CliPlan`, plus the errors that end
//! parsing. Rendering of every message lives here so tests can match exact lines.

use avocet::Colorspace;
use avocet::ext::{Settings, Threads};
use avocet_core::params::Fps;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    None,
    Error,
    Warning,
    Info,
    Debug,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demuxer {
    Auto,
    Raw,
    Y4m,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpLevel {
    Help,
    Long,
    Full,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Help(HelpLevel),
    Version,
    Encode(Box<CliPlan>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CliPlan {
    /// Everything the encoder sees; `fps` and the SAR are completed from the input.
    pub settings: Settings,
    /// `--threads`: 0 is automatic; clamped to 1..=128 (spec 02).
    pub threads: u32,
    pub sliced_threads: bool,
    pub input: String,
    pub demuxer: Demuxer,
    pub input_res: Option<(u32, u32)>,
    pub input_csp: Colorspace,
    pub fps: Option<Fps>,
    pub sar: Option<(u16, u16)>,
    pub output: String,
    /// `--muxer raw`: the output extension does not choose a container.
    pub muxer_raw: bool,
    pub dump_yuv: Option<String>,
    pub frames: Option<u64>,
    pub seek: u64,
    pub log_level: LogLevel,
    pub progress: bool,
    /// `[warning]` lines produced while parsing, without the tag.
    pub warnings: Vec<String>,
}

impl CliPlan {
    /// The worker threads for `--threads`, given the machine's hardware threads for
    /// "automatic" (`Threads::count`).
    pub fn threads(&self, available: u16) -> Threads {
        let n = if self.threads == 0 {
            Threads::Auto.count(usize::from(available)) as u32
        } else {
            self.threads
        };
        let n = std::num::NonZeroU16::new(n.clamp(1, 128) as u16).expect("clamped to 1..=128");
        Threads::Fixed(n)
    }

    /// Whether the input is read as y4m: by `--demuxer`, else by the `.y4m` extension.
    /// Standard input is raw unless `--demuxer y4m` (spec 02 §1).
    pub fn is_y4m(&self) -> bool {
        match self.demuxer {
            Demuxer::Y4m => true,
            Demuxer::Raw => false,
            Demuxer::Auto => self.input != "-" && self.input.to_ascii_lowercase().ends_with(".y4m"),
        }
    }
}

/// Why the command line cannot run; each renders to the exact stderr line(s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    /// `avocet: unrecognized option `--x'`
    Unrecognized(String),
    /// `avocet: option `--x' requires an argument`
    MissingValue(String),
    /// `avocet [error]: <text>`
    Error(String),
}

impl CliError {
    pub fn line(&self) -> String {
        match self {
            CliError::Unrecognized(opt) => format!("avocet: unrecognized option `{opt}'"),
            CliError::MissingValue(opt) => format!("avocet: option `{opt}' requires an argument"),
            CliError::Error(text) => format!("avocet [error]: {text}"),
        }
    }
}

/// `tag [level]: text`, the tagged line every message uses.
pub fn tagged(tag: &str, level: LogLevel, text: &str) -> String {
    let name = match level {
        LogLevel::None => "none",
        LogLevel::Error => "error",
        LogLevel::Warning => "warning",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
    };
    format!("{tag} [{name}]: {text}")
}
