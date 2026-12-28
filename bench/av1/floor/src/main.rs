//! Times the floor over a clip and prints one JSON line per repeat.
//!
//!   av1-floor <clip.y4m> <qindex> <deblock level> <repeats>

use av1_floor::picture::Picture;
use av1_floor::pipeline::{PARTS, Pipeline, Totals};
use av1_floor::sizes::{self, STEPS};
use avocet_core::kernels::Kernels;
use avocet_simd::Isa;
use std::error::Error;

/// Width, height, and every frame's samples.
type Clip<'a> = (usize, usize, Vec<&'a [u8]>);

/// Reads a 4:2:0 8-bit y4m file.
fn frames(data: &[u8]) -> Result<Clip<'_>, Box<dyn Error>> {
    let end = data.iter().position(|&b| b == b'\n').ok_or("no y4m header")?;
    let head = std::str::from_utf8(&data[..end])?;
    let field = |k: char| {
        head.split(' ')
            .skip(1)
            .find_map(|f| f.strip_prefix(k))
            .ok_or(format!("no {k} in the header"))
    };
    let (w, h): (usize, usize) = (field('W')?.parse()?, field('H')?.parse()?);
    if head
        .split(' ')
        .any(|f| f.starts_with('C') && (!f.starts_with("C420") || f.contains("p1")))
    {
        return Err(format!("not 4:2:0 in 8 bits: {head}").into());
    }
    let size = w * h + 2 * w.div_ceil(2) * h.div_ceil(2);
    let frame = |c: &'_ [u8]| c.starts_with(b"FRAME\n") && c.len() == size + 6;
    let chunks: Vec<&[u8]> = data[end + 1..].chunks(size + 6).collect();
    if chunks.len() < 2 || !chunks.iter().all(|c| frame(c)) {
        return Err("fewer than two whole frames".into());
    }
    Ok((w, h, chunks.into_iter().map(|c| &c[6..]).collect()))
}

fn json(names: &[&str], values: &[f64]) -> String {
    let fields: Vec<String> = names
        .iter()
        .zip(values)
        .map(|(n, v)| format!("\"{n}\":{v:.2}"))
        .collect();
    format!("{{{}}}", fields.join(","))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [clip, qindex, level, repeats] = args.as_slice() else {
        return Err("usage: av1-floor <clip.y4m> <qindex> <deblock level> <repeats>".into());
    };
    let (qindex, level, repeats): (usize, i16, usize) = (qindex.parse()?, level.parse()?, repeats.parse()?);
    if !(1..=255).contains(&qindex) || !(1..=63).contains(&level) {
        return Err("qindex is 1..=255, the deblock level 1..=63".into());
    }
    let data = std::fs::read(clip)?;
    let (w, h, frames) = frames(&data)?;
    let isa = Isa::from_env().map_err(|e| format!("{e:?}"))?;
    let mut src = Picture::new(w, h);
    for repeat in 0..repeats {
        src.load(frames[0], w, h);
        let mut p = Pipeline::new(&src, qindex, level, Kernels::new(isa));
        let mut t = Totals::default();
        let mut areas = Vec::new();
        let mut averages = 0.0;
        for (i, frame) in frames.iter().enumerate().skip(1) {
            src.load(frame, w, h);
            if i == frames.len() / 2 {
                (areas, averages) = sizes::residuals(&mut p, &src);
            }
            p.picture(&src, &mut t);
        }
        let n = t.areas as f64;
        let ns = t.ns.map(|v| v as f64 / n);
        let psnr = 10.0 * (255.0 * 255.0 * 256.0 * n / t.squared as f64).log10();
        let sizes: Vec<String> = sizes::all(&areas, qindex)
            .iter()
            .map(|(size, ns, bytes)| format!("\"{size}\":{{\"ns\":{},\"bytes\":{bytes:.2}}}", json(&STEPS, ns)))
            .collect();
        println!(
            "{{\"kind\":\"floor\",\"repeat\":{repeat},\"isa\":\"{}\",\"qindex\":{qindex},\"level\":{level},\"areas\":{},\
             \"ns\":{},\"sum\":{:.2},\"bytes_per_area\":{:.3},\"intra\":{:.4},\"empty\":{:.4},\"psnr_y\":{psnr:.2},\
             \"averages_ns\":{averages:.2},\"sizes\":{{{}}}}}",
            isa.name(),
            t.areas,
            json(&PARTS, &ns),
            ns.iter().sum::<f64>(),
            t.bytes as f64 / n,
            t.intra as f64 / n,
            t.empty as f64 / n,
            sizes.join(",")
        );
    }
    Ok(())
}
