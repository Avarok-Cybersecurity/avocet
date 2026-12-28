//! 7.14 for a picture of 16x16 luma and 8x8 chroma transforms, one level, sharpness 0, 8 bit.

/// One plane as a grid.
pub struct Grid {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Grid {
    /// Vertical edges over the whole plane, then horizontal ones, every `size` samples.
    pub fn deblock(&mut self, chroma: bool, level: i32) {
        let size = if chroma { 8 } else { 16 };
        for y in 0..self.height {
            (size..self.width)
                .step_by(size)
                .for_each(|x| self.sample(x, y, (1, 0), chroma, level));
        }
        for y in (size..self.height).step_by(size) {
            (0..self.width).for_each(|x| self.sample(x, y, (0, 1), chroma, level));
        }
    }

    /// 7.14.6.1 with (dx, dy) across the edge.
    fn sample(&mut self, x: usize, y: usize, (dx, dy): (i64, i64), chroma: bool, level: i32) {
        let at = |i: i64| ((y as i64 + dy * i) * self.width as i64 + x as i64 + dx * i) as usize;
        let s = |i: i64| i32::from(self.data[at(i)]);
        let (q, p) = (|i: i64| s(i), |i: i64| s(-1 - i));
        let limit = level.max(1);
        let (blimit, thresh) = (2 * (level + 2) + limit, level >> 4);
        let far = |a: i32, b: i32| (a - b).abs();
        let hev = far(p(1), p(0)) > thresh || far(q(1), q(0)) > thresh;
        let reach = if chroma { 2 } else { 3 };
        let steps = (1..=reach).all(|i| far(p(i), p(i - 1)) <= limit && far(q(i), q(i - 1)) <= limit);
        if !steps || far(p(0), q(0)) * 2 + far(p(1), q(1)) / 2 > blimit {
            return;
        }
        let flat =
            |r: std::ops::RangeInclusive<i64>| r.into_iter().all(|i| far(p(i), p(0)) <= 1 && far(q(i), q(0)) <= 1);
        let (flat1, flat2) = (flat(1..=reach), !chroma && flat(4..=6));
        let new: Vec<(i64, i32)> = if !flat1 {
            let clamp = |v: i32| v.clamp(-128, 127);
            let [ps1, ps0, qs0, qs1] = [p(1), p(0), q(0), q(1)].map(|v| v - 128);
            let f = if hev { clamp(ps1 - qs1) } else { 0 };
            let f = clamp(f + 3 * (qs0 - ps0));
            let (f1, f2) = (clamp(f + 4) >> 3, clamp(f + 3) >> 3);
            let mut v = vec![(0, clamp(qs0 - f1) + 128), (-1, clamp(ps0 + f2) + 128)];
            if !hev {
                let f = (f1 + 1) >> 1;
                v.extend([(1, clamp(qs1 - f) + 128), (-2, clamp(ps1 + f) + 128)]);
            }
            v
        } else {
            let (log2, n) = if flat2 { (4, 6) } else { (3, reach) };
            let n2 = if log2 == 3 && !chroma { 0 } else { 1 };
            let tap = |j: i64| if j.abs() <= n2 { 2 } else { 1 };
            let sum = |i: i64| (-n..=n).map(|j| s((i + j).clamp(-(n + 1), n)) * tap(j)).sum::<i32>();
            (-n..n).map(|i| (i, (sum(i) + (1 << (log2 - 1))) >> log2)).collect()
        };
        for (i, v) in new.into_iter().map(|(i, v)| (at(i), v)).collect::<Vec<_>>() {
            self.data[i] = v as u8;
        }
    }
}
