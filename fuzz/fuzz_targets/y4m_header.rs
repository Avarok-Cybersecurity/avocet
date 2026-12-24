//! The y4m reader over arbitrary bytes: the header parser on the first line, then the frame
//! reader over the whole input. Neither may panic, and memory stays bounded by the input.
#![no_main]

use avocet_cli::source::FrameSource;
use avocet_cli::y4m::{Y4mSource, parse_y4m_header};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let line = data.split(|&b| b == b'\n').next().unwrap_or(&[]);
    let _ = parse_y4m_header(line);
    if let Ok(mut source) = Y4mSource::new(data) {
        let mut buf = Vec::new();
        while let Ok(true) = source.read_frame(&mut buf) {
            assert_eq!(buf.len(), source.info().frame_bytes());
        }
    }
});
