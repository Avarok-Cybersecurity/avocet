//! The y4m reader (design 2.7): the pure header parser, and the fuzz target's property
//! (no panic, frames of exactly the declared size) over a fixed corpus of malformed input.

use avocet::Colorspace;
use avocet_cli::source::FrameSource;
use avocet_cli::y4m::{Y4mError, Y4mSource, parse_y4m_header};
use avocet_core::params::Fps;

#[test]
fn header_fields() {
    let info = parse_y4m_header(b"YUV4MPEG2 W1280 H720 F60000:1001 Ip A1:1 C420jpeg XYSCSS=420JPEG").unwrap();
    assert_eq!(
        (info.width, info.height, info.sar, info.csp),
        (1280, 720, (1, 1), Colorspace::I420)
    );
    assert_eq!(info.fps, Some(Fps { num: 60000, den: 1001 }));
    assert_eq!(parse_y4m_header(b"YUV4MPEG2 W2 H2").unwrap().fps, None, "F is optional");
}

#[test]
fn header_errors() {
    let err = |h: &[u8]| parse_y4m_header(h).unwrap_err();
    assert_eq!(err(b"YUV4MPEG W2 H2"), Y4mError::NotY4m);
    assert_eq!(err(b"YUV4MPEG2 H2"), Y4mError::Missing("W"));
    assert_eq!(err(b"YUV4MPEG2 W2"), Y4mError::Missing("H"));
    assert_eq!(err(b"YUV4MPEG2 W0 H2"), Y4mError::BadField("W0".into()));
    assert_eq!(err(b"YUV4MPEG2 W2 H2 F25:0"), Y4mError::BadField("F25:0".into()));
    assert_eq!(
        err(b"YUV4MPEG2 W2 H2 C444"),
        Y4mError::Unsupported("colourspace C444".into())
    );
    assert_eq!(
        err(b"YUV4MPEG2 W2 H2 It"),
        Y4mError::Unsupported("interlacing It".into())
    );
    assert_eq!(
        err(b"YUV4MPEG2 W65536 H65536"),
        Y4mError::Unsupported("size 65536x65536".into())
    );
}

/// What the fuzz target checks, over inputs chosen to hit each branch.
fn target(data: &[u8]) {
    let line = data.split(|&b| b == b'\n').next().unwrap_or(&[]);
    let _ = parse_y4m_header(line);
    if let Ok(mut source) = Y4mSource::new(data) {
        let mut buf = Vec::new();
        while let Ok(true) = source.read_frame(&mut buf) {
            assert_eq!(buf.len(), source.info().frame_bytes());
        }
    }
}

#[test]
fn malformed_corpus() {
    let long = [b"YUV4MPEG2 ".as_slice(), &[b'X'; 5000]].concat();
    let corpus: Vec<Vec<u8>> = vec![
        vec![],
        b"\n".to_vec(),
        b"YUV4MPEG2".to_vec(),
        b"YUV4MPEG2 W2 H2\n".to_vec(),
        b"YUV4MPEG2 W2 H2\nFRAME".to_vec(),
        b"YUV4MPEG2 W2 H2\nFRAME\n\x01\x02".to_vec(),
        b"YUV4MPEG2 W2 H2\nFRAME\n\x01\x02\x03\x04\x05\x06FRAME\n".to_vec(),
        b"YUV4MPEG2 W2 H2\nFROM\n\x01\x02\x03\x04\x05\x06".to_vec(),
        b"YUV4MPEG2 W16384 H16384\nFRAME\n".to_vec(),
        b"YUV4MPEG2 W\xff H2\n".to_vec(),
        b"YUV4MPEG2 W-2 H2 A:1 F:\n".to_vec(),
        b"YUV4MPEG2 W2 H2 A99999:1\n".to_vec(),
        "YUV4MPEG2 W2 H2 \u{e9}x\n".as_bytes().to_vec(),
        long,
    ];
    for input in &corpus {
        target(input);
    }
    let mut ok = Y4mSource::new(&corpus[6][..]).unwrap();
    let mut buf = Vec::new();
    assert!(ok.read_frame(&mut buf).unwrap());
    assert!(!ok.read_frame(&mut buf).unwrap(), "a frame cut short ends the stream");
}
