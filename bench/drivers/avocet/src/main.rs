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

use avocet::ext::{DeblockSetting, KeyintSetting, MeMethod, Metric, Partitions, Settings, SubpelRing, Threads};
use avocet::{Colorspace, Image, Plane, Preset, Setup, Tune};
mod trace_out;
mod y4m;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::NonZeroU16;
use std::time::Instant;
use y4m::Y4m;

fn fail(msg: &str) -> ! {
    eprintln!("avocet-bench-driver: {msg}");
    std::process::exit(2)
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

fn metric(v: Option<&String>) -> Metric {
    match v.map(String::as_str) {
        Some("satd") => Metric::Satd,
        Some("sad") => Metric::Sad,
        _ => fail("a metric is satd or sad"),
    }
}

fn options(mut s: Settings, rest: &[String]) -> (Settings, Option<String>) {
    let mut recon = None;
    let mut it = rest.iter();
    let num = |v: Option<&String>| -> i32 { v.and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("option value")) };
    let real = |v: Option<&String>, flag: &str| -> f32 { v.and_then(|v| v.parse().ok()).unwrap_or_else(|| fail(flag)) };
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--recon" => recon = Some(it.next().unwrap_or_else(|| fail("--recon file")).clone()),
            "--subme" => s.subme = Some(num(it.next())),
            "--merange" => s.merange = Some(num(it.next())),
            "--no-deblock" => s.deblock = Some(DeblockSetting::Off),
            "--aq-mode" => s.aq_mode = Some(num(it.next())),
            "--keyint" => s.keyint = Some(KeyintSetting::Frames(i64::from(num(it.next())))),
            "--bframes" => s.bframes = Some(num(it.next())),
            "--subpel-ring" => {
                s.subpel_ring = Some(match it.next().map(String::as_str) {
                    Some("cross") => SubpelRing::Cross,
                    Some("square") => SubpelRing::Square,
                    _ => fail("--subpel-ring cross|square"),
                })
            }
            "--subpel-metric" => s.subpel_metric = Some(metric(it.next())),
            "--decision-metric" => s.decision_metric = Some(metric(it.next())),
            "--intra-nxn-inter" => {
                s.intra_nxn_inter = Some(match it.next().map(String::as_str) {
                    Some("1") => true,
                    Some("0") => false,
                    _ => fail("--intra-nxn-inter 0|1"),
                })
            }
            "--weightp" => s.weighted_pred = Some(num(it.next()) != 0),
            "--pbratio" => s.pbratio = Some(real(it.next(), "--pbratio")),
            "--aq-strength" => s.aq_strength = Some(real(it.next(), "--aq-strength")),
            "--deblock" => {
                let v = it.next().unwrap_or_else(|| fail("--deblock <alpha>:<beta>"));
                let (a, b) = v.split_once(':').unwrap_or_else(|| fail("--deblock <alpha>:<beta>"));
                s.deblock = Some(DeblockSetting::On {
                    alpha: num(Some(&a.to_string())),
                    beta: num(Some(&b.to_string())),
                });
            }
            "--cabac" => s.cabac = Some(true),
            "--no-cabac" => s.cabac = Some(false),
            "--8x8dct" => s.dct8x8 = Some(true),
            "--no-8x8dct" => s.dct8x8 = Some(false),
            "--ref" => s.refs = Some(num(it.next())),
            "--me" => {
                s.me = Some(match it.next().map(String::as_str) {
                    Some("dia") => MeMethod::Dia,
                    Some("hex") => MeMethod::Hex,
                    _ => fail("--me dia | hex"),
                })
            }
            "--scenecut" => s.scenecut = Some(num(it.next())),
            "--fast-pskip" => s.fast_pskip = Some(true),
            "--no-fast-pskip" => s.fast_pskip = Some(false),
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
    let mut frame = vec![0u8; clip.frame_size()];
    for i in 0..frames {
        clip.read_frame(i, &mut frame);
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
    out.flush().unwrap_or_else(|e| fail(&format!("{}: {e}", args[5])));
    println!(
        "{{\"frames\":{frames},\"width\":{w},\"height\":{h},\"encode_s\":{encode_s:.6},\"fps\":{:.3},\"bytes\":{},\"clip_fps\":{:.6}}}",
        frames as f64 / encode_s,
        bytes,
        f64::from(clip.fps.0) / f64::from(clip.fps.1)
    );
}
