//! Shared test helpers: command lines, in-memory y4m and raw inputs, and a run over
//! in-memory I/O with a scripted clock.

#![allow(dead_code)]

use avocet_cli::args::parse_args;
use avocet_cli::plan::{Action, CliPlan};
use avocet_cli::run::{Clock, Io, run};
use std::io::{self, Write};

/// The configuration the core builds today: CAVLC (ultrafast), all IDR, constant QP.
/// WP2/WP4 widen this; tests of their options assert today's documented refusal.
pub const OK: &str = "--preset ultrafast --keyint 1 --qp 26";

pub fn args(line: &str) -> Vec<String> {
    line.split_whitespace().map(String::from).collect()
}

pub fn plan(line: &str) -> CliPlan {
    match parse_args(&args(line)) {
        Ok(Action::Encode(p)) => *p,
        other => panic!("{line:?} did not parse to an encode: {other:?}"),
    }
}

/// The stderr line a command line that fails to parse produces.
pub fn parse_error(line: &str) -> String {
    match parse_args(&args(line)) {
        Err(e) => e.line(),
        other => panic!("{line:?} parsed: {other:?}"),
    }
}

/// A deterministic picture: luma ramps, chroma constant per frame.
pub fn picture(w: usize, h: usize, n: usize) -> Vec<u8> {
    let mut f: Vec<u8> = (0..w * h).map(|i| ((i % w) * 7 + (i / w) * 3 + n * 11) as u8).collect();
    f.extend(std::iter::repeat_n((100 + n) as u8, 2 * w.div_ceil(2) * h.div_ceil(2)));
    f
}

pub fn y4m_with(header: &str, w: usize, h: usize, frames: usize) -> Vec<u8> {
    let mut v = format!("{header}\n").into_bytes();
    for n in 0..frames {
        v.extend_from_slice(b"FRAME\n");
        v.extend(picture(w, h, n));
    }
    v
}

pub fn y4m(w: usize, h: usize, frames: usize) -> Vec<u8> {
    y4m_with(&format!("YUV4MPEG2 W{w} H{h} F25:1 Ip A0:0 C420jpeg"), w, h, frames)
}

/// Each reading advances 0.1 s. Time is I/O, so the real clock stays in main; this is the
/// only mock in these tests.
pub struct StepClock(pub f64);

impl Clock for StepClock {
    fn seconds(&mut self) -> f64 {
        self.0 += 0.1;
        self.0
    }
}

#[derive(Debug)]
pub struct Outcome {
    pub status: u8,
    pub out: Vec<u8>,
    pub err: String,
    pub dump: Vec<u8>,
}

impl Outcome {
    /// Stderr split at newlines and carriage returns, blank pieces dropped.
    pub fn lines(&self) -> Vec<String> {
        self.err
            .split(['\n', '\r'])
            .map(str::trim_end)
            .filter(|l| !l.trim().is_empty())
            .map(String::from)
            .collect()
    }

    pub fn tagged(&self, tag: &str) -> Vec<String> {
        self.lines().into_iter().filter(|l| l.contains(tag)).collect()
    }

    pub fn final_line(&self) -> Option<String> {
        self.lines().into_iter().find(|l| l.starts_with("encoded "))
    }

    /// nal_unit_type of every NAL unit in the Annex B output.
    pub fn nal_types(&self) -> Vec<u8> {
        let o = &self.out;
        (0..o.len().saturating_sub(3))
            .filter(|&i| o[i..i + 3] == [0, 0, 1])
            .map(|i| o[i + 3] & 31)
            .collect()
    }
}

/// Parses `line` and runs it over `input`, as a file of that length (`file`) or stdin.
pub fn run_with(line: &str, input: Vec<u8>, file: bool) -> Outcome {
    let plan = plan(line);
    let (mut out, mut dump, mut err) = (Vec::new(), Vec::new(), Vec::new());
    let len = file.then_some(input.len() as u64);
    let dumping = plan.dump_yuv.is_some();
    let status = run(
        &plan,
        Box::new(io::Cursor::new(input)),
        len,
        4,
        Io {
            out: &mut out,
            dump: dumping.then_some(&mut dump as &mut dyn Write),
            err: &mut err,
            clock: &mut StepClock(0.0),
        },
    );
    Outcome {
        status,
        out,
        err: String::from_utf8(err).expect("stderr is UTF-8"),
        dump,
    }
}

/// `OK` plus `extra`, on a 32x32 three-frame y4m file.
pub fn run_ok(extra: &str) -> Outcome {
    run_with(&format!("{OK} {extra} -o out.264 in.y4m"), y4m(32, 32, 3), true)
}

/// A writer that fails every write, like a closed pipe.
pub struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
