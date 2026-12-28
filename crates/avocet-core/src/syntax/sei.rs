//! sei_rbsp() with one user_data_unregistered message (7.3.2.3, D.1.7): avocet's UUID and
//! a NUL-terminated text naming the version and the options in use. Informative only.

use crate::bitstream::BitWriter;
use crate::params::{Aq, Deblock, Entropy, Keyint, MinKeyint, Params, RateControl, VbvInit};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// uuid_iso_iec_11578 of avocet's message: bdd04c8d-78ec-4a42-89f7-8b4cf423db1b.
pub const AVOCET_UUID: [u8; 16] = [
    0xbd, 0xd0, 0x4c, 0x8d, 0x78, 0xec, 0x4a, 0x42, 0x89, 0xf7, 0x8b, 0x4c, 0xf4, 0x23, 0xdb, 0x1b,
];

/// "avocet <version> - options: ..." listing every parameter that shapes the stream.
pub fn options_text(params: &Params) -> String {
    let deblock = match params.deblock {
        Deblock::Off => String::from("0:0:0"),
        Deblock::On { alpha, beta } => format!("1:{alpha}:{beta}"),
    };
    format!(
        "avocet {} - options: cabac={} {} i4x4={} deblock={} slices={} chroma_qp_offset={} fps={}/{}",
        env!("CARGO_PKG_VERSION"),
        u8::from(matches!(params.entropy, Entropy::Cabac { .. })),
        rate_text(params),
        u8::from(params.intra4x4),
        deblock,
        params.slices,
        params.chroma_qp_offset,
        params.fps.num,
        params.fps.den,
    )
}

fn rate_text(params: &Params) -> String {
    let hundredths = |v: i32| format!("{}.{:02}", v.div_euclid(100), v.rem_euclid(100));
    let mode = match params.rate {
        RateControl::Cqp { qp } => format!("rc=cqp qp={qp}"),
        RateControl::Crf { crf, .. } => format!("rc=crf crf={}", hundredths(i32::from(crf.hundredths()))),
        RateControl::Abr { kbps, .. } => format!("rc=abr bitrate={kbps}"),
    };
    let vbv = params.rate.vbv().map_or(String::new(), |v| {
        let init = match params.rc.vbv_init {
            VbvInit::Permille(p) => format!("{p}/1000"),
            VbvInit::Kbit(k) => format!("{k}kbit"),
        };
        format!(
            " vbv_maxrate={} vbv_bufsize={} vbv_init={init}",
            v.maxrate_kbps, v.bufsize_kbit
        )
    });
    let rc = &params.rc;
    let keyint = match params.keyint {
        Keyint::Frames(k) => format!("{k}"),
        Keyint::Infinite => String::from("infinite"),
    };
    let min_keyint = match params.min_keyint {
        MinKeyint::Auto => String::from("auto"),
        MinKeyint::Frames(m) => format!("{m}"),
    };
    let aq = match rc.aq {
        Aq::Off => String::from("0"),
        Aq::Variance { strength_x100 } => format!("1:{}", hundredths(i32::from(strength_x100))),
    };
    // Only a stream with B pictures names them, so streams without stay as they were.
    let ahead = match params.propagates() {
        true => format!(" lookahead={}", params.lookahead),
        false => String::new(),
    };
    let b = match params.bframes {
        0 => String::new(),
        n => format!(" bframes={n} pbratio={}", hundredths(i32::from(rc.pb_ratio_x100))),
    };
    format!(
        "{mode}{vbv} qpmin={} qpmax={} qpstep={} ipratio={}{b}{ahead} ratetol={} aq={aq} keyint={keyint} \
         min_keyint={min_keyint} scenecut={}",
        rc.qp_min,
        rc.qp_max,
        rc.qp_step,
        hundredths(i32::from(rc.ip_ratio_x100)),
        hundredths(i32::from(rc.ratetol_x100)),
        params.scenecut
    )
}

/// payloadType and payloadSize are runs of 0xFF followed by the remainder (7.3.2.3.1).
fn write_ff_coded(w: &mut BitWriter, mut v: usize) {
    while v >= 255 {
        w.put(8, 0xFF);
        v -= 255;
    }
    w.put(8, v as u32);
}

pub fn rbsp(params: &Params) -> Vec<u8> {
    let text = options_text(params);
    let mut w = BitWriter::new();
    write_ff_coded(&mut w, 5); // payloadType: user_data_unregistered
    write_ff_coded(&mut w, AVOCET_UUID.len() + text.len() + 1);
    for b in AVOCET_UUID.iter().chain(text.as_bytes()).chain(&[0u8]) {
        w.put(8, u32::from(*b));
    }
    w.trailing_bits();
    w.into_bytes()
}
