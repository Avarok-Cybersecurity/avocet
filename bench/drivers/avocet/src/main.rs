//! `avocet-bench-driver <clip.y4m> <frames> <preset> <qp | crfX> <out.264> [options]`
//!
//! Options (x264's meanings, applied over the preset row through `Settings`):
//! `--recon <file.yuv>`, `--subme <n>`, `--merange <n>`, `--partitions <i4x4>,<p8x8>`
//! (each 0 or 1), `--no-deblock`, `--aq-mode <n>`, `--keyint <n>`, `--bframes <n>`,
//! `--pbratio <x>`.
//!
//! Reads `frames` 4:2:0 frames of the clip into memory, then times only the calls to
//! `Encoder::encode` and the draining of `Flush` (design 5.3, crate drivers). Prints one
//! JSON object on stdout. The reconstruction, if asked for, is kept outside the timed span
//! and written in output order (by pts) at the end.

use avocet::ext::{DeblockSetting, KeyintSetting, Partitions, Settings, Threads};
use avocet::{Colorspace, Image, Plane, Preset, Setup, Tune};
use std::io::{BufRead, Read, Write};
use std::num::NonZeroU16;
use std::time::Instant;

fn fail(msg: &str) -> ! {
    eprintln!("avocet-bench-driver: {msg}");
    std::process::exit(2)
}

struct Clip {
    width: usize,
    height: usize,
    fps: (u32, u32),
    frames: Vec<Vec<u8>>,
}

/// Reads the header and the first `want` frames only (not the rest of the clip, whose read
/// would add page faults, and their noise, to the instruction counts of bench/instr.py).
fn read_y4m(path: &str, want: usize) -> Clip {
    let file = std::fs::File::open(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let mut r = std::io::BufReader::new(file);
    let mut line = Vec::new();
    r.read_until(b'\n', &mut line).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let header_bytes = line.strip_suffix(b"\n").unwrap_or_else(|| fail("no y4m header"));
    let header = std::str::from_utf8(header_bytes).unwrap_or_else(|_| fail("header not utf-8"));
    let field = |tag: char| {
        header
            .split(' ')
            .find_map(|t| t.strip_prefix(tag))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or_else(|| fail(&format!("y4m header lacks {tag}")))
    };
    let (width, height) = (field('W'), field('H'));
    let fps = header
        .split(' ')
        .find_map(|t| t.strip_prefix('F'))
        .and_then(|v| v.split_once(':'))
        .and_then(|(n, d)| Some((n.parse().ok()?, d.parse().ok()?)))
        .unwrap_or_else(|| fail("y4m header lacks F"));
    if header.split(' ').any(|t| t.starts_with('C') && !t.starts_with("C420")) {
        fail("only 4:2:0 clips are supported");
    }
    let size = width * height + 2 * (width / 2) * (height / 2);
    let mut frames = Vec::with_capacity(want);
    while frames.len() < want {
        line.clear();
        if r.read_until(b'\n', &mut line).unwrap_or_else(|e| fail(&format!("{path}: {e}"))) == 0 {
            break;
        }
        if !line.starts_with(b"FRAME") {
            fail("truncated FRAME");
        }
        let mut frame = vec![0; size];
        r.read_exact(&mut frame).unwrap_or_else(|_| fail("truncated frame"));
        frames.push(frame);
    }
    if frames.len() < want {
        fail(&format!("clip has {} frames, {want} asked", frames.len()));
    }
    Clip { width, height, fps, frames }
}

/// `AVOCET_TRACE=<file.tsv>`: the row trace (design 23a.2), one line per sample: index,
/// row (empty for whole-picture stages), stage, thread-CPU nanoseconds. Needs the `trace`
/// feature (`cargo build --release --features trace`); one thread only.
#[cfg(feature = "trace")]
fn write_trace(flush: &avocet::Flush) {
    let Ok(path) = std::env::var("AVOCET_TRACE") else { return };
    let mut tsv = String::from("index\trow\tstage\tcpu_ns\n");
    for s in flush.row_trace() {
        let row = s.row.map_or(String::new(), |r| r.to_string());
        tsv += &format!("{}\t{row}\t{}\t{}\n", s.index, s.stage.name(), s.cpu_ns);
    }
    std::fs::write(&path, tsv).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
}

#[cfg(not(feature = "trace"))]
fn write_trace(_: &avocet::Flush) {
    if std::env::var_os("AVOCET_TRACE").is_some() {
        fail("AVOCET_TRACE needs a driver built with --features trace");
    }
}

fn preset(name: &str) -> Preset {
    match name {
        "ultrafast" => Preset::Ultrafast,
        "superfast" => Preset::Superfast,
        "veryfast" => Preset::Veryfast,
        "faster" => Preset::Faster,
        "fast" => Preset::Fast,
        "medium" => Preset::Medium,
        _ => fail(&format!("unknown preset {name}")),
    }
}

fn options(mut s: Settings, rest: &[String]) -> (Settings, Option<String>) {
    let mut recon = None;
    let mut it = rest.iter();
    let num = |v: Option<&String>| -> i32 { v.and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("option value")) };
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--recon" => recon = Some(it.next().unwrap_or_else(|| fail("--recon file")).clone()),
            "--subme" => s.subme = Some(num(it.next())),
            "--merange" => s.merange = Some(num(it.next())),
            "--no-deblock" => s.deblock = Some(DeblockSetting::Off),
            "--aq-mode" => s.aq_mode = Some(num(it.next())),
            "--keyint" => s.keyint = Some(KeyintSetting::Frames(i64::from(num(it.next())))),
            "--bframes" => s.bframes = Some(num(it.next())),
            "--pbratio" => s.pbratio = Some(it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("--pbratio"))),
            "--partitions" => {
                let v = it.next().unwrap_or_else(|| fail("--partitions i4x4,p8x8"));
                let (i, p) = v.split_once(',').unwrap_or_else(|| fail("--partitions i4x4,p8x8"));
                s.partitions = Some(Partitions {
                    i4x4: i == "1",
                    i8x8: false,
                    p8x8: p == "1",
                    p4x4: false,
                    b8x8: false,
                });
            }
            other => fail(&format!("unknown option {other}")),
        }
    }
    (s, recon)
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
        Recon { file, next: 0, waiting: std::collections::BTreeMap::new() }
    }

    fn add(&mut self, pts: i64, pic: Vec<u8>) {
        self.waiting.insert(pts, pic);
        while let Some(pic) = self.waiting.remove(&self.next) {
            self.file.write_all(&pic).unwrap_or_else(|e| fail(&format!("recon: {e}")));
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

    let clip = read_y4m(&args[1], frames);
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
    let mut out = Vec::new();
    let mut recon = recon_path.map(|p| Recon::new(&p));
    let mut encode_s = 0.0f64;
    for (i, frame) in clip.frames.iter().enumerate() {
        let (y, rest) = frame.split_at(w * h);
        let (u, v) = rest.split_at((w / 2) * (h / 2));
        let planes = [
            Plane { stride: w as i32, data: y },
            Plane { stride: (w / 2) as i32, data: u },
            Plane { stride: (w / 2) as i32, data: v },
        ];
        let image = Image::new(Colorspace::I420, w as i32, h as i32, &planes);
        let t = Instant::now();
        let (data, pic) = encoder.encode(i as i64, image).unwrap_or_else(|e| fail(&format!("encode {i}: {e:?}")));
        encode_s += t.elapsed().as_secs_f64();
        out.extend_from_slice(data.entirety());
        if let Some(r) = recon.as_mut().filter(|_| data.len() > 0) {
            r.add(pic.pts(), encoder.reconstruction().expect("requested").to_i420());
        }
    }
    let t = Instant::now();
    let mut flush = encoder.flush();
    let mut tail = Vec::new();
    while let Some(r) = flush.next() {
        let (data, pic) = r.unwrap_or_else(|e| fail(&format!("flush: {e:?}")));
        out.extend_from_slice(data.entirety());
        tail.push((pic.pts(), recon.as_ref().map(|_| flush.reconstruction().expect("requested").to_i420())));
    }
    encode_s += t.elapsed().as_secs_f64();
    if let Some(r) = recon.as_mut() {
        tail.into_iter().for_each(|(pts, pic)| r.add(pts, pic.expect("kept")));
        assert!(r.waiting.is_empty(), "every frame's reconstruction was written");
    }
    write_trace(&flush);
    std::fs::write(&args[5], &out).unwrap_or_else(|e| fail(&format!("{}: {e}", args[5])));
    println!(
        "{{\"frames\":{frames},\"width\":{w},\"height\":{h},\"encode_s\":{encode_s:.6},\"fps\":{:.3},\"bytes\":{},\"clip_fps\":{:.6}}}",
        frames as f64 / encode_s,
        out.len(),
        f64::from(clip.fps.0) / f64::from(clip.fps.1)
    );
}
