//! Pictures in memory, and scaling them.

/// Red, green, blue, alpha for each pixel, row by row; the color is not multiplied by alpha.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// A side longer than this, or more pixels than `MAX_PIXELS`, is not a picture to look at.
const MAX_SIDE: u32 = 16384;
const MAX_PIXELS: u64 = 1 << 27;

/// Refuses sizes that would take too much memory.
pub fn check_size(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS {
        return Err(format!("The picture's size, {w} x {h}, is not supported."));
    }
    Ok(())
}

/// From pixels whose color is multiplied by alpha; `bgra`: blue comes first.
#[cfg(any(windows, target_os = "macos"))]
pub fn from_premultiplied(w: u32, h: u32, mut px: Vec<u8>, bgra: bool) -> Bitmap {
    for p in px.as_chunks_mut::<4>().0 {
        if bgra {
            p.swap(0, 2);
        }
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Bitmap { w, h, rgba: px }
}

impl Bitmap {
    pub fn opaque(&self) -> bool {
        self.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
    }

    /// A quarter turn clockwise.
    pub fn turned(&self) -> Bitmap {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut rgba = Vec::with_capacity(self.rgba.len());
        for x in 0..w {
            for y in (0..h).rev() {
                let i = (y * w + x) * 4;
                rgba.extend_from_slice(&self.rgba[i..i + 4]);
            }
        }
        Bitmap { w: self.h, h: self.w, rgba }
    }

    /// Half the size, each pixel the average of four.
    fn half(&self) -> Bitmap {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        let at = |x: u32, y: u32| {
            let i = (y.min(self.h - 1) * self.w + x.min(self.w - 1)) as usize * 4;
            &self.rgba[i..i + 4]
        };
        for y in 0..h {
            for x in 0..w {
                let p = [at(x * 2, y * 2), at(x * 2 + 1, y * 2), at(x * 2, y * 2 + 1), at(x * 2 + 1, y * 2 + 1)];
                rgba.extend_from_slice(&blend(p, [1, 1, 1, 1]));
            }
        }
        Bitmap { w, h, rgba }
    }

    /// The part `x, y, w, h` of this picture drawn `full` wide and high. Good down to half the size.
    fn sample(&self, full: (u32, u32), part: (u32, u32, u32, u32), smooth: bool) -> Vec<u8> {
        // The two pixels beside a place, and how much of the second, 0 to 256.
        let line = |from: u32, n: u32, full: u32, size: u32| -> Vec<(u32, u32, u32)> {
            (from..from + n)
                .map(|i| {
                    let p = (i as f32 + 0.5) * size as f32 / full as f32;
                    if !smooth {
                        let a = (p as u32).min(size - 1);
                        return (a, a, 0);
                    }
                    let p = (p - 0.5).clamp(0.0, (size - 1) as f32);
                    (p as u32, (p as u32 + 1).min(size - 1), (p.fract() * 256.0) as u32)
                })
                .collect()
        };
        let xs = line(part.0, part.2, full.0, self.w);
        let mut out = Vec::with_capacity((part.2 * part.3 * 4) as usize);
        for (y0, y1, fy) in line(part.1, part.3, full.1, self.h) {
            let row = |y: u32| &self.rgba[(y * self.w) as usize * 4..][..self.w as usize * 4];
            let (a, b) = (row(y0), row(y1));
            for &(x0, x1, fx) in &xs {
                let at = |r: &'_ [u8], x: u32| -> [u8; 4] { r[x as usize * 4..][..4].try_into().expect("four bytes") };
                if fx == 0 && fy == 0 {
                    out.extend_from_slice(&at(a, x0));
                    continue;
                }
                let p = [&at(a, x0)[..], &at(a, x1)[..], &at(b, x0)[..], &at(b, x1)[..]];
                out.extend_from_slice(&blend(p, [(256 - fx) * (256 - fy), fx * (256 - fy), (256 - fx) * fy, fx * fy]));
            }
        }
        out
    }
}

/// An average by weight and alpha: a transparent pixel has no color to give.
#[inline(always)]
fn blend(p: [&[u8]; 4], w: [u32; 4]) -> [u8; 4] {
    let total: u32 = w.iter().sum();
    if p.iter().all(|p| p[3] == 255) {
        let ch = |k: usize| ((0..4).map(|i| p[i][k] as u32 * w[i]).sum::<u32>() / total) as u8;
        return [ch(0), ch(1), ch(2), 255];
    }
    let a: u64 = (0..4).map(|i| p[i][3] as u64 * w[i] as u64).sum();
    if a == 0 {
        return [0; 4];
    }
    let ch = |k: usize| ((0..4).map(|i| p[i][k] as u64 * p[i][3] as u64 * w[i] as u64).sum::<u64>() / a) as u8;
    [ch(0), ch(1), ch(2), (a / total as u64) as u8]
}

/// A picture and its halves, so that a small copy costs little and has no jagged lines.
pub struct Levels(Vec<Bitmap>);

impl Levels {
    pub fn new(b: Bitmap) -> Levels {
        Levels(vec![b])
    }

    pub fn full(&self) -> &Bitmap {
        &self.0[0]
    }

    /// The part `x, y, w, h` of the picture drawn `full` pixels wide and high.
    pub fn scaled(&mut self, full: (u32, u32), part: (u32, u32, u32, u32), smooth: bool) -> Vec<u8> {
        let mut i = 0;
        while self.0[i].w / 2 >= full.0.max(1) && self.0[i].h / 2 >= full.1.max(1) {
            if i + 1 == self.0.len() {
                self.0.push(self.0[i].half());
            }
            i += 1;
        }
        self.0[i].sample(full, part, smooth)
    }
}
