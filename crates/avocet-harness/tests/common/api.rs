//! Encoding through the `avocet` crate (the x264 API) into the harness's `Encoded`, so the
//! decoders compare the same way as for the core-level cells.

use avocet::{Encoder, Image, Plane};
use avocet_harness::run::Encoded;

/// What an encoder handed to `encode` must have been built with.
const REQUESTED: &str = "the encoder was built with Setup::reconstruction(true)";

/// Frames in a caller layout: each plane's bytes and stride.
pub type Frame = Vec<(Vec<u8>, usize)>;

/// Frames come out in decoding order (`Data` is empty while frames wait for an anchor);
/// the reconstruction is put in output order by each frame's pts, its index.
pub fn encode(mut enc: Encoder, frames: &[Frame]) -> Encoded {
    let (w, h, encoding) = (enc.width(), enc.height(), enc.encoding());
    let mut out = Encoded::default();
    let mut recon: Vec<(i64, Vec<u8>)> = Vec::new();
    let mut keep = |out: &mut Encoded, bytes: &[u8], pts: i64, frame: avocet::ext::Frame<'_>| {
        if bytes.is_empty() {
            return;
        }
        let start = out.stream.len();
        out.stream.extend_from_slice(bytes);
        out.access_units.push(start..out.stream.len());
        recon.push((pts, frame.to_i420()));
    };
    for (pts, frame) in frames.iter().enumerate() {
        let planes: Vec<Plane<'_>> = frame
            .iter()
            .map(|(d, s)| Plane {
                stride: *s as i32,
                data: d,
            })
            .collect();
        let (data, pic) = enc
            .encode(pts as i64, Image::new(encoding, w, h, &planes))
            .expect("encode");
        let bytes = data.entirety().to_vec();
        if !bytes.is_empty() {
            keep(&mut out, &bytes, pic.pts(), enc.reconstruction().expect(REQUESTED));
        }
    }
    let mut flush = enc.flush();
    while let Some(r) = flush.next() {
        let (data, pic) = r.expect("flush");
        let bytes = data.entirety().to_vec();
        keep(&mut out, &bytes, pic.pts(), flush.reconstruction().expect(REQUESTED));
    }
    recon.sort_by_key(|(pts, _)| *pts);
    out.recon = recon.into_iter().flat_map(|(_, r)| r).collect();
    out
}

/// Re-lays an I420 frame (`w` x `h`) as `layout`'s planes: "i420", "yv12", "nv12", "nv21".
pub fn yuv_layout(i420: &[u8], w: usize, h: usize, layout: &str) -> Frame {
    let (y, rest) = i420.split_at(w * h);
    let (u, v) = rest.split_at(w * h / 4);
    let inter = |a: &[u8], b: &[u8]| -> Vec<u8> { a.iter().zip(b).flat_map(|(&x, &z)| [x, z]).collect() };
    match layout {
        "i420" => vec![(y.to_vec(), w), (u.to_vec(), w / 2), (v.to_vec(), w / 2)],
        "yv12" => vec![(y.to_vec(), w), (v.to_vec(), w / 2), (u.to_vec(), w / 2)],
        "nv12" => vec![(y.to_vec(), w), (inter(u, v), w)],
        "nv21" => vec![(y.to_vec(), w), (inter(v, u), w)],
        other => panic!("not a 4:2:0 layout: {other}"),
    }
}

/// A packed picture of `bpp` bytes per pixel with smooth colour gradients and edges.
pub fn packed(w: usize, h: usize, bpp: usize, seed: usize) -> Frame {
    let mut data = Vec::with_capacity(w * h * bpp);
    for y in 0..h {
        for x in 0..w {
            let edge = if (x / 7 + y / 5 + seed).is_multiple_of(3) {
                60
            } else {
                0
            };
            let px = [
                (x * 255 / w.max(1)) as u8,
                (y * 255 / h.max(1)) as u8,
                ((x + y + seed * 17) % 256) as u8,
            ];
            data.extend(px.iter().map(|&c| c.saturating_add(edge)));
            data.extend(std::iter::repeat_n(255u8, bpp - 3));
        }
    }
    vec![(data, w * bpp)]
}
