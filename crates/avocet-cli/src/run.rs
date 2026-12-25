//! The encode loop over abstract I/O: frames from a `Read`, the stream to a `Write`, stderr
//! lines to another `Write`, time from a `Clock`. `main` supplies the real ones.

use crate::plan::{CliPlan, LogLevel, tagged};
use crate::raw::RawSource;
use crate::report::{self, CLEAR_LINE, RunTotals};
use crate::sink::{Coded, Reorder, Sink};
use crate::source::{FrameSource, SourceInfo, layout_of};
use crate::y4m::{MAX_PIXELS, Y4mSource};
use crate::{EXIT_ERROR, EXIT_OK};
use avocet::{Image, Plane, Setup};
use avocet_core::params::{Fps, X264_DEFAULT_FPS, resolve};
use std::io::{Read, Write};

/// Seconds since the run started. Time is I/O, so tests pass a scripted clock.
pub trait Clock {
    fn seconds(&mut self) -> f64;
}

/// Seconds between progress lines.
pub const PROGRESS_INTERVAL_S: f64 = 0.25;

pub struct Io<'a> {
    pub out: &'a mut dyn Write,
    pub dump: Option<&'a mut dyn Write>,
    pub err: &'a mut dyn Write,
    pub clock: &'a mut dyn Clock,
}

impl std::fmt::Debug for Io<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Io")
            .field("dump", &self.dump.is_some())
            .finish_non_exhaustive()
    }
}

/// Writes a tagged line when `level` is enabled. A failing stderr cannot be reported.
pub(crate) fn log(err: &mut dyn Write, plan: &CliPlan, level: LogLevel, tag: &str, text: &str) {
    if level <= plan.log_level {
        let _ = writeln!(err, "{}", tagged(tag, level, text));
    }
}

fn open<'r>(plan: &CliPlan, input: Box<dyn Read + 'r>, err: &mut dyn Write) -> Option<Box<dyn FrameSource + 'r>> {
    let cannot = format!("could not open input file `{}'", plan.input);
    let source: Box<dyn FrameSource> = if plan.is_y4m() {
        match Y4mSource::new(input) {
            Ok(s) => Box::new(s),
            Err(e) => {
                log(err, plan, LogLevel::Error, "y4m", &e.to_string());
                log(err, plan, LogLevel::Error, "avocet", &cannot);
                return None;
            }
        }
    } else {
        let Some((width, height)) = plan
            .input_res
            .filter(|(w, h)| u64::from(*w) * u64::from(*h) <= MAX_PIXELS)
        else {
            log(err, plan, LogLevel::Error, "raw", "raw input requires a resolution.");
            log(err, plan, LogLevel::Error, "avocet", &cannot);
            return None;
        };
        let info = SourceInfo {
            width,
            height,
            fps: None,
            sar: (0, 0),
            csp: plan.input_csp,
        };
        Box::new(RawSource::new(input, info))
    };
    Some(source)
}

/// Runs one encode; returns the exit status (0 or 255). `input_len` is the input file's
/// size, `None` for standard input.
pub fn run(
    plan: &CliPlan,
    input: Box<dyn Read + '_>,
    input_len: Option<u64>,
    available_threads: u16,
    io: Io<'_>,
) -> u8 {
    let Io { out, dump, err, clock } = io;
    for w in &plan.warnings {
        log(err, plan, LogLevel::Warning, "avocet", w);
    }
    let Some(mut source) = open(plan, input, err) else {
        return EXIT_ERROR;
    };
    let info = *source.info();
    let tag = source.tag();
    let error = |err: &mut dyn Write, text: &str| {
        log(err, plan, LogLevel::Error, "avocet", text);
        EXIT_ERROR
    };
    let mut buf = Vec::new();
    for _ in 0..plan.seek {
        match source.read_frame(&mut buf) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => return error(err, &format!("could not read input: {e}")),
        }
    }
    let mut pending = match source.read_frame(&mut buf) {
        Ok(more) => more,
        Err(e) => return error(err, &format!("could not read input: {e}")),
    };
    if !pending && input_len.is_some() && plan.seek == 0 {
        log(err, plan, LogLevel::Error, tag, "empty input file");
        return error(err, &format!("could not open input file `{}'", plan.input));
    }
    let fps = plan.fps.or(info.fps).unwrap_or(X264_DEFAULT_FPS);
    let mut settings = plan.settings.clone();
    settings.fps = fps;
    settings.signal.sar = plan.sar.or(Some(info.sar).filter(|(w, h)| *w > 0 && *h > 0));
    let threads = plan.threads(available_threads);
    let avocet::ext::Threads::Fixed(n) = threads else {
        unreachable!("CliPlan::threads is Fixed")
    };
    // One slice per thread, over --slices; with one thread sliced threading is dropped
    // (spec 04, "Slices and threads").
    if plan.sliced_threads && n.get() > 1 {
        settings.slices = Some(i32::from(n.get()));
    }
    let shown_fps = info.fps.unwrap_or(fps);
    log(
        err,
        plan,
        LogLevel::Info,
        tag,
        &report::source_text(info.width, info.height, info.sar, shown_fps),
    );
    let (w, h) = (info.width as i32, info.height as i32);
    let setup = Setup::from_settings(settings.clone())
        .threads(threads)
        .reconstruction(plan.dump_yuv.is_some());
    if let Err(e) = setup.validate(info.csp, w, h) {
        return error(err, &e.to_string());
    }
    let resolved = resolve(&settings, info.width, info.height, layout_of(info.csp), false)
        .expect("validate accepted these settings");
    for warning in &resolved.warnings {
        log(err, plan, LogLevel::Warning, "avocet", &warning.to_string());
    }
    if let Some((sw, sh)) = settings.signal.sar {
        log(err, plan, LogLevel::Info, "avocet", &format!("using SAR={sw}/{sh}"));
    }
    let Ok(mut encoder) = setup.build(info.csp, w, h) else {
        return error(err, "encoder open failed");
    };
    let shapes = info.plane_shapes();
    let in_file = input_len.map(|len| source.frames_in(len).saturating_sub(plan.seek));
    let total = match (plan.frames, in_file) {
        (Some(n), Some(f)) => Some(n.min(f)),
        (n, f) => n.or(f),
    };
    let mut sink = Sink {
        out,
        dump,
        reorder: Reorder::default(),
        run: RunTotals::default(),
    };
    let mut last_progress = None;
    let mut given = 0u64;
    while pending && plan.frames.is_none_or(|n| given < n) {
        let mut planes = Vec::with_capacity(shapes.len());
        let mut rest = &buf[..];
        for &(row, rows) in &shapes {
            let (p, r) = rest.split_at(row * rows);
            planes.push(Plane {
                stride: row as i32,
                data: p,
            });
            rest = r;
        }
        let image = Image::new(info.csp, w, h, &planes);
        let Ok((coded, pic)) = encoder.encode(given as i64, image).map(|(d, p)| (Coded::of(&d), p)) else {
            return error(err, &format!("encoding frame {given} failed"));
        };
        given += 1;
        if !coded.bytes.is_empty() {
            let recon = match read(sink.dump.is_some(), || encoder.reconstruction().map(|r| r.to_i420())) {
                Ok(r) => r,
                Err(e) => return error(err, &e.to_string()),
            };
            if let Err(e) = sink.emit(plan, err, &coded, &pic, recon) {
                return error(err, &e);
            }
        }
        let now = clock.seconds();
        if plan.progress && last_progress.is_none_or(|t: f64| now - t >= PROGRESS_INTERVAL_S) {
            let _ = write!(err, "{}\r", report::progress_line(&sink.run.all, total, now, fps));
            last_progress = Some(now);
        }
        pending = match source.read_frame(&mut buf) {
            Ok(more) => more,
            Err(e) => return error(err, &format!("could not read input: {e}")),
        };
    }
    let mut flush = encoder.flush();
    while let Some(next) = flush.next() {
        let Ok((coded, pic)) = next.map(|(d, p)| (Coded::of(&d), p)) else {
            return error(err, "flushing the delayed frames failed");
        };
        let recon = match read(sink.dump.is_some(), || flush.reconstruction().map(|r| r.to_i420())) {
            Ok(r) => r,
            Err(e) => return error(err, &e.to_string()),
        };
        if let Err(e) = sink.emit(plan, err, &coded, &pic, recon) {
            return error(err, &e);
        }
    }
    let (out, run) = (sink.out, sink.run);
    if let Err(e) = out.flush() {
        return error(err, &format!("could not write the output: {e}"));
    }
    finish(plan, err, &run, clock.seconds(), fps)
}

fn finish(plan: &CliPlan, err: &mut dyn Write, run: &RunTotals, elapsed: f64, fps: Fps) -> u8 {
    let t = &run.all;
    if plan.progress {
        let _ = write!(err, "{CLEAR_LINE}");
    }
    if t.frames > 0 {
        let s = &plan.settings;
        for line in run.frame_type_lines(s.psnr) {
            log(err, plan, LogLevel::Info, "avocet", &line);
        }
        if s.ssim {
            log(err, plan, LogLevel::Info, "avocet", &report::ssim_text(t));
        }
        log(err, plan, LogLevel::Info, "avocet", &report::rate_text(t, fps, s.psnr));
    }
    if plan.progress || plan.log_level > LogLevel::None {
        let _ = writeln!(err);
    }
    if t.frames > 0 {
        let _ = writeln!(err, "{}", report::final_line(t, elapsed, fps));
    }
    EXIT_OK
}

/// The reconstruction when it is written (`--dump-yuv`), which `Setup::reconstruction` asked for.
fn read<T, E>(wanted: bool, recon: impl FnOnce() -> Result<T, E>) -> Result<Option<T>, E> {
    wanted.then(recon).transpose()
}
