//! The y4m reader over arbitrary bytes: the header parser on the first line, then the frame
//! reader over the whole input. Neither may panic, memory stays bounded by the input, and every
//! frame holds the bytes that follow its line.
#![no_main]

use avocet_cli::source::FrameSource;
use avocet_cli::y4m::{Y4mSource, parse_y4m_header};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let line = data.split(|&b| b == b'\n').next().unwrap_or(&[]);
    let _ = parse_y4m_header(line);
    if let Ok(mut source) = Y4mSource::new(data) {
        // 4:2:0, 8 bits: one byte a pixel, and two planes of half the width and height, rounded up.
        let (width, height) = (source.info().width as usize, source.info().height as usize);
        let frame = width * height + 2 * width.div_ceil(2) * height.div_ceil(2);
        let mut rest = &data[line.len() + 1..];
        let mut buf = Vec::new();
        while let Ok(true) = source.read_frame(&mut buf) {
            let end = rest.iter().position(|&b| b == b'\n').expect("a FRAME line") + 1;
            assert_eq!(buf, rest[end..end + frame]);
            rest = &rest[end + frame..];
        }
    }
});
