//! Fades for the weighted-prediction tests.

/// Frame `i` of a fade: out of the picture (towards black, chroma towards grey) or, with
/// `fade_in`, into it.
pub fn fade(frames: &mut [Vec<u8>], width: usize, height: usize, fade_in: bool) {
    let n = frames.len() as i32;
    let luma = width * height;
    for (i, f) in frames.iter_mut().enumerate() {
        let k = if fade_in { i as i32 + 2 } else { n + 1 - i as i32 };
        let scale = |v: i32| (v * k + n / 2) / (n + 1);
        let (y, c) = f.split_at_mut(luma);
        y.iter_mut().for_each(|v| *v = scale(i32::from(*v)) as u8);
        c.iter_mut().for_each(|v| *v = (128 + scale(i32::from(*v) - 128)) as u8);
    }
}
