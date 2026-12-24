//! The only place with files, standard streams, the clock and the exit status (decision D12).

use avocet_cli::args::{log_level_of, parse_args};
use avocet_cli::help;
use avocet_cli::plan::{Action, CliError, LogLevel};
use avocet_cli::run::{Clock, Io, run};
use avocet_cli::{EXIT_ERROR, EXIT_OK};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::process::ExitCode;
use std::time::Instant;

struct WallClock(Instant);

impl Clock for WallClock {
    fn seconds(&mut self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

fn fail(args: &[String], e: &CliError) -> ExitCode {
    let gated = matches!(e, CliError::Error(_)) && log_level_of(args) == LogLevel::None;
    if !gated {
        eprintln!("{}", e.line());
    }
    ExitCode::from(EXIT_ERROR)
}

fn main() -> ExitCode {
    let clock = WallClock(Instant::now());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let plan = match parse_args(&args) {
        Ok(Action::Help(level)) => {
            print!("{}", help::help(level));
            return ExitCode::from(EXIT_OK);
        }
        Ok(Action::Version) => {
            print!("{}", help::version());
            return ExitCode::from(EXIT_OK);
        }
        Ok(Action::Encode(plan)) => plan,
        Err(e) => return fail(&args, &e),
    };
    let cannot = |what: &str, path: &str| CliError::Error(format!("could not open {what} `{path}'"));
    let (input, len): (Box<dyn Read>, Option<u64>) = if plan.input == "-" {
        (Box::new(io::stdin().lock()), None)
    } else {
        match File::open(&plan.input) {
            Ok(f) => {
                let len = f.metadata().map_or(0, |m| m.len());
                (Box::new(BufReader::new(f)), Some(len))
            }
            Err(_) => return fail(&args, &cannot("input file", &plan.input)),
        }
    };
    let mut out: Box<dyn Write> = if plan.output == "-" {
        Box::new(BufWriter::new(io::stdout().lock()))
    } else {
        match File::create(&plan.output) {
            Ok(f) => Box::new(BufWriter::new(f)),
            Err(_) => return fail(&args, &cannot("output file", &plan.output)),
        }
    };
    let mut dump = match plan.dump_yuv.as_deref().map(File::create).transpose() {
        Ok(d) => d.map(BufWriter::new),
        Err(_) => return fail(&args, &cannot("dump file", plan.dump_yuv.as_deref().unwrap_or(""))),
    };
    let available = std::thread::available_parallelism().map_or(1, |n| n.get().min(128) as u16);
    let mut clock = clock;
    let mut stderr = io::stderr().lock();
    let io = Io {
        out: &mut out,
        dump: dump.as_mut().map(|d| d as &mut dyn Write),
        err: &mut stderr,
        clock: &mut clock,
    };
    let status = run(&plan, input, len, available, io);
    if let Some(Err(e)) = dump.as_mut().map(Write::flush) {
        eprintln!("avocet [error]: could not write the reconstruction: {e}");
        return ExitCode::from(EXIT_ERROR);
    }
    ExitCode::from(status)
}
