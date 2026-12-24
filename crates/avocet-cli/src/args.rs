//! `parse_args`: the command line into an `Action`, as pure function. Options may come as
//! `--name value`, `--name=value`, `-x value` or `-xvalue`; the one other word is the input.

use crate::apply::apply;
use crate::options::{Kind, Opt, by_name, by_short};
use crate::plan::{Action, CliError, CliPlan, Demuxer, HelpLevel, LogLevel};
use avocet::Colorspace;
use avocet::ext::{Settings, TuneSet};
use avocet_core::params::{X264_DEFAULT_ANNEXB, X264_DEFAULT_FPS, X264_DEFAULT_PRESET};

/// One option occurrence: its table entry, the spelling used, and its value.
struct Occurrence {
    opt: &'static Opt,
    spelled: String,
    value: Option<String>,
}

enum Word {
    Opt(Occurrence),
    Positional(String),
}

fn words(args: &[String]) -> Result<Vec<Word>, CliError> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (opt, spelled, inline) = if let Some(long) = a.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let opt = by_name(name).ok_or_else(|| CliError::Unrecognized(format!("--{name}")))?;
            (opt, format!("--{name}"), inline)
        } else if a.len() >= 2 && a.starts_with('-') {
            let c = a[1..].chars().next().expect("at least one char after '-'");
            let opt = by_short(c).ok_or_else(|| CliError::Unrecognized(a.clone()))?;
            let rest = &a[1 + c.len_utf8()..];
            if !opt.takes_value && !rest.is_empty() {
                return Err(CliError::Unrecognized(a.clone()));
            }
            (
                opt,
                format!("--{}", opt.name),
                (!rest.is_empty()).then(|| rest.to_string()),
            )
        } else {
            out.push(Word::Positional(a.clone()));
            continue;
        };
        let value = match (opt.takes_value, inline) {
            (true, Some(v)) => Some(v),
            (true, None) => Some(
                it.next()
                    .ok_or_else(|| CliError::MissingValue(spelled.clone()))?
                    .clone(),
            ),
            (false, _) => None,
        };
        out.push(Word::Opt(Occurrence { opt, spelled, value }));
    }
    Ok(out)
}

/// The log level the arguments ask for (`--quiet`, `--log-level`, `-v`), read before
/// anything else so that parse errors already honour it.
pub fn log_level_of(args: &[String]) -> LogLevel {
    let mut level = LogLevel::Info;
    let Ok(ws) = words(args) else { return level };
    for w in ws {
        if let Word::Opt(o) = w {
            match (o.opt.name, o.value.as_deref()) {
                ("quiet", _) => level = LogLevel::None,
                ("verbose", _) => level = LogLevel::Debug,
                ("log-level", Some(v)) => level = log_level_name(v).unwrap_or(level),
                _ => {}
            }
        }
    }
    level
}

pub fn log_level_name(s: &str) -> Option<LogLevel> {
    Some(match s {
        "none" => LogLevel::None,
        "error" => LogLevel::Error,
        "warning" => LogLevel::Warning,
        "info" => LogLevel::Info,
        "debug" => LogLevel::Debug,
        _ => return None,
    })
}

fn fresh_plan(args: &[String]) -> CliPlan {
    CliPlan {
        settings: Settings::new(
            X264_DEFAULT_PRESET,
            TuneSet::NONE,
            X264_DEFAULT_FPS,
            X264_DEFAULT_ANNEXB,
        ),
        threads: 0,
        sliced_threads: false,
        input: String::new(),
        demuxer: Demuxer::Auto,
        input_res: None,
        input_csp: Colorspace::I420,
        fps: None,
        sar: None,
        output: String::new(),
        muxer_raw: false,
        dump_yuv: None,
        frames: None,
        seek: 0,
        log_level: log_level_of(args),
        progress: true,
        warnings: Vec::new(),
    }
}

pub fn parse_args(args: &[String]) -> Result<Action, CliError> {
    let mut plan = fresh_plan(args);
    let mut input = None;
    for w in words(args)? {
        let o = match w {
            Word::Positional(p) if input.is_none() => {
                input = Some(p);
                continue;
            }
            Word::Positional(p) => return Err(CliError::Error(format!("only one input file is accepted, got `{p}'"))),
            Word::Opt(o) => o,
        };
        match (o.opt.kind, o.opt.name) {
            (_, "help") => return Ok(Action::Help(HelpLevel::Help)),
            (_, "longhelp") => return Ok(Action::Help(HelpLevel::Long)),
            (_, "fullhelp") => return Ok(Action::Help(HelpLevel::Full)),
            (_, "version") => return Ok(Action::Version),
            (Kind::Rejected, _) => return Err(CliError::Error(format!("{} is not supported", o.spelled))),
            (Kind::Ignored, _) => plan
                .warnings
                .push(format!("{} has no effect in avocet, ignored", o.spelled)),
            (Kind::Supported, name) => apply(&mut plan, name, o.value.as_deref())?,
        }
    }
    finish(plan, input).map(|p| Action::Encode(Box::new(p)))
}

fn finish(mut plan: CliPlan, input: Option<String>) -> Result<CliPlan, CliError> {
    if plan.output.is_empty() {
        return Err(CliError::Error(
            "No output file. Run avocet --help for a list of options.".into(),
        ));
    }
    plan.input =
        input.ok_or_else(|| CliError::Error("No input file. Run avocet --help for a list of options.".into()))?;
    let lower = plan.output.to_ascii_lowercase();
    let container = [".mkv", ".flv", ".mp4"].into_iter().find(|e| lower.ends_with(e));
    if let Some(ext) = container.filter(|_| !plan.muxer_raw) {
        return Err(CliError::Error(format!(
            "output extension {ext} is not supported: write raw .264 and remux with ffmpeg -c copy"
        )));
    }
    if let Some(c) = plan.settings.signal.colour
        && [c.primaries, c.transfer, c.matrix] == [crate::names::UNSPECIFIED; 3]
    {
        plan.settings.signal.colour = None;
    }
    Ok(plan)
}
