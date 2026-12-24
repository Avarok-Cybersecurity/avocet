//! PSNR and SSIM of one frame's reconstruction against its source (visible picture only).

use crate::ext::{FrameStats, psnr};
use avocet_core::encoder::stats::{plane_sse, ssim_sum};
use avocet_core::frame::Picture as CorePicture;
use avocet_core::params::Geometry;

pub(crate) fn frame(
    geo: &Geometry,
    src: &CorePicture,
    rec: &CorePicture,
    want_psnr: bool,
    want_ssim: bool,
) -> FrameStats {
    let (w, h) = (geo.width(), geo.height());
    let dims = [(w, h), (w / 2, h / 2), (w / 2, h / 2)];
    let planes = [(&src.y, &rec.y), (&src.cb, &rec.cb), (&src.cr, &rec.cr)];
    let sse: [u64; 3] = std::array::from_fn(|i| plane_sse(planes[i].0, planes[i].1, dims[i].0, dims[i].1));
    let samples: [u64; 3] = dims.map(|(pw, ph)| (pw * ph) as u64);
    let psnr = want_psnr.then(|| {
        let all = psnr(sse.iter().sum(), samples.iter().sum());
        [
            psnr(sse[0], samples[0]),
            psnr(sse[1], samples[1]),
            psnr(sse[2], samples[2]),
            all,
        ]
    });
    let ssim = want_ssim.then(|| {
        let (sum, n) = ssim_sum(&src.y, &rec.y, w, h);
        if n == 0 { 1.0 } else { sum / n as f64 }
    });
    FrameStats {
        sse,
        samples,
        psnr,
        ssim,
    }
}
