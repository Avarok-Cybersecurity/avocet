//! avocet-harness: encodes a y4m file or a synthetic pattern to an Annex B `.264` file and
//! writes the encoder's reconstruction as raw I420 next to it.

use avocet_core::params::{Fps, FrameSize};
use avocet_harness::args::{self, Source};
use avocet_harness::{pattern, run, y4m};
use std::fs::File;
use std::io::BufReader;
use std::process::ExitCode;

fn frames_of(opts: &args::Options) -> Result<(FrameSize, Fps, Vec<Vec<u8>>), String> {
    match &opts.source {
        Source::Y4m(path) => {
            let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut reader =
                y4m::Y4mReader::new(BufReader::new(file)).map_err(|e| format!("{}: {e}", path.display()))?;
            let info = *reader.info();
            let mut frames = Vec::new();
            while frames.len() < opts.frames as usize {
                match reader.read_frame().map_err(|e| format!("{}: {e}", path.display()))? {
                    Some(f) => frames.push(f),
                    None => break,
                }
            }
            let size = FrameSize {
                width: info.width,
                height: info.height,
            };
            Ok((
                size,
                Fps {
                    num: info.fps_num,
                    den: info.fps_den,
                },
                frames,
            ))
        }
        Source::Pattern { pattern: p, size, fps } => {
            let frames = (0..opts.frames)
                .map(|i| pattern::render(*p, size.width, size.height, i))
                .collect();
            Ok((*size, *fps, frames))
        }
    }
}

fn main_inner() -> Result<(), String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let opts = args::parse(&argv)?;
    let (size, fps, frames) = frames_of(&opts)?;
    let encoded = run::encode(opts.params(size, fps), &frames).map_err(|e| e.to_string())?;
    std::fs::write(&opts.out, &encoded.stream).map_err(|e| format!("{}: {e}", opts.out.display()))?;
    std::fs::write(&opts.recon, &encoded.recon).map_err(|e| format!("{}: {e}", opts.recon.display()))?;
    eprintln!("{} frames, {} bytes", frames.len(), encoded.stream.len());
    Ok(())
}

fn main() -> ExitCode {
    match main_inner() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("avocet-harness: {e}");
            ExitCode::FAILURE
        }
    }
}
