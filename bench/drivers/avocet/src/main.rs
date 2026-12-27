//! `avocet-bench-driver <clip.y4m> <frames> <preset> <qp | crfX> <out.264> [options]`
//!
//! Options (x264's meanings, applied over the preset row through `Settings`):
//! `--recon <file.yuv>`, `--subme <n>`, `--merange <n>`, `--partitions <i4x4>,<p8x8>`
//! (each 0 or 1), `--no-deblock`, `--deblock <alpha>:<beta>`, `--aq-mode <n>`, `--aq-strength <x>`,
//! `--keyint <n>`, `--bframes <n>`, `--pbratio <x>`, `--cabac`, `--no-cabac`, `--8x8dct`,
//! `--no-8x8dct`, `--ref <n>`, `--me <dia | hex>`, `--scenecut <n>`, `--fast-pskip`,
//! `--no-fast-pskip`, `--weightp <n>` (0 off, else on); and avocet's own `--subpel-ring
//! <cross|square>`, `--subpel-metric <satd|sad>`, `--decision-metric <satd|sad>`,
//! `--intra-nxn-inter <0|1>`. Each sets one `Settings` field; an option not given leaves the
//! row's value.
//!
//! Streams `frames` 4:2:0 frames of the clip, as x264 does: each frame is read into one reused
//! buffer, encoded, and its NAL units written to the output at once (design 22.3). `fps` times
//! only the calls to `Encoder::encode` and the draining of `Flush` (design 5.3, crate drivers);
//! a benchmark that times the whole process sees the input and output handling too. Prints one
//! JSON object on stdout. The reconstruction, if asked for, is kept outside the timed span
//! and written in output order (by pts) as frames complete.

use avocet::ext::Threads;
use avocet::{Colorspace, Image, Plane, Setup, Tune};
mod options;
use options::{options, preset};
mod trace_out;
mod y4m;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::NonZeroU16;
use std::time::Instant;
use y4m::Y4m;

pub(crate) fn fail(msg: &str) -> ! {
    eprintln!("avocet-bench-driver: {msg}");
    std::process::exit(2)
}

/// The reconstruction file, written in output order: frames that arrive early (decoding
/// order with B pictures) wait until the frames before them have been written.
struct Recon {
    file: std::fs::File,
    next: i64,
    waiting: std::collections::BTreeMap<i64, Vec<u8>>,
}

impl Recon {
    fn new(path: &str) -> Recon {
        let file = std::fs::File::create(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        Recon {
            file,
            next: 0,
            waiting: std::collections::BTreeMap::new(),
        }
    }

    fn add(&mut self, pts: i64, pic: Vec<u8>) {
        self.waiting.insert(pts, pic);
        while let Some(pic) = self.waiting.remove(&self.next) {
            self.file
                .write_all(&pic)
                .unwrap_or_else(|e| fail(&format!("recon: {e}")));
            self.next += 1;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 6 {
        fail("usage: <clip.y4m> <frames> <preset> <qp | crfX> <out.264> [options]");
    }
    let frames: usize = args[2].parse().unwrap_or_else(|_| fail("frames"));

    let mut clip = Y4m::open(&args[1]);
    let (w, h) = (clip.width, clip.height);
    // `AVOCET_THREADS=<n>` or `auto` (the multi-thread rows); one thread otherwise.
    let one = match std::env::var("AVOCET_THREADS").as_deref() {
        Ok("auto") => Threads::Auto,
        Ok(n) => Threads::Fixed(n.parse::<NonZeroU16>().unwrap_or_else(|_| fail("AVOCET_THREADS"))),
        Err(_) => Threads::Fixed(NonZeroU16::MIN),
    };
    let base = Setup::preset(preset(&args[3]), Tune::None, false, false)
        .fps(clip.fps.0, clip.fps.1)
        .threads(one);
    let base = match args[4].strip_prefix("crf") {
        Some(crf) => base.crf(crf.parse().unwrap_or_else(|_| fail("crf"))),
        None => base.qp(args[4].parse().unwrap_or_else(|_| fail("qp"))),
    };
    let (settings, recon_path) = options(base.settings().clone(), &args[6..]);
    let mut encoder = Setup::from_settings(settings)
        .threads(one)
        .reconstruction(recon_path.is_some())
        .build(Colorspace::I420, w as i32, h as i32)
        .unwrap_or_else(|e| fail(&format!("build: {e:?}")));
    let file = File::create(&args[5]).unwrap_or_else(|e| fail(&format!("{}: {e}", args[5])));
    let mut out = BufWriter::with_capacity(1 << 20, file);
    let mut bytes = 0usize;
    let mut put = |data: &[u8]| {
        out.write_all(data).unwrap_or_else(|e| fail(&format!("write: {e}")));
        bytes += data.len();
    };
    let mut recon = recon_path.map(|p| Recon::new(&p));
    let mut encode_s = 0.0f64;
    let mut read_s = 0.0f64;
    let mut frame = vec![0u8; clip.frame_size()];
    for i in 0..frames {
        let t = Instant::now();
        clip.read_frame(i, &mut frame);
        read_s += t.elapsed().as_secs_f64();
        let (y, rest) = frame.split_at(w * h);
        let (u, v) = rest.split_at((w / 2) * (h / 2));
        let planes = [
            Plane {
                stride: w as i32,
                data: y,
            },
            Plane {
                stride: (w / 2) as i32,
                data: u,
            },
            Plane {
                stride: (w / 2) as i32,
                data: v,
            },
        ];
        let image = Image::new(Colorspace::I420, w as i32, h as i32, &planes);
        let t = Instant::now();
        let (data, pic) = encoder
            .encode(i as i64, image)
            .unwrap_or_else(|e| fail(&format!("encode {i}: {e:?}")));
        encode_s += t.elapsed().as_secs_f64();
        put(data.entirety());
        if let Some(r) = recon.as_mut().filter(|_| data.len() > 0) {
            r.add(pic.pts(), encoder.reconstruction().expect("requested").to_i420());
        }
    }
    let t = Instant::now();
    let mut flush = encoder.flush();
    let mut tail = Vec::new();
    while let Some(r) = flush.next() {
        let (data, pic) = r.unwrap_or_else(|e| fail(&format!("flush: {e:?}")));
        put(data.entirety());
        tail.push((
            pic.pts(),
            recon
                .as_ref()
                .map(|_| flush.reconstruction().expect("requested").to_i420()),
        ));
    }
    encode_s += t.elapsed().as_secs_f64();
    trace_out::write_trace(&flush);
    if let Some(r) = recon.as_mut() {
        tail.into_iter().for_each(|(pts, pic)| r.add(pts, pic.expect("kept")));
        assert!(r.waiting.is_empty(), "every frame's reconstruction was written");
    }
    drop(put);
    eprintln!("read_s {read_s:.6}");
    out.flush().unwrap_or_else(|e| fail(&format!("{}: {e}", args[5])));
    println!(
        "{{\"frames\":{frames},\"width\":{w},\"height\":{h},\"encode_s\":{encode_s:.6},\"fps\":{:.3},\"bytes\":{},\"clip_fps\":{:.6}}}",
        frames as f64 / encode_s,
        bytes,
        f64::from(clip.fps.0) / f64::from(clip.fps.1)
    );
}
