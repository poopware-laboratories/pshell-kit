// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pixels: premultiplied ARGB, 32 bits each.
//!
//! The inner loops handle two colour channels at a time in one ordinary register. The Xoom's
//! processor has no vector unit to do better with.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x as f32
            && y >= self.y as f32
            && x < (self.x + self.w) as f32
            && y < (self.y + self.h) as f32
    }
    pub fn clip(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (
            (self.x + self.w).min(o.x + o.w),
            (self.y + self.h).min(o.y + o.h),
        );
        Rect::new(x, y, (r - x).max(0), (b - y).max(0))
    }
    pub fn empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn middle(&self) -> (f32, f32) {
        (
            self.x as f32 + self.w as f32 / 2.0,
            self.y as f32 + self.h as f32 / 2.0,
        )
    }
}

/// Multiplies all four channels by a / 256.
#[inline(always)]
pub fn scale(c: u32, a: u32) -> u32 {
    ((((c >> 8) & 0x00ff_00ff) * a) & 0xff00_ff00) | ((((c & 0x00ff_00ff) * a) >> 8) & 0x00ff_00ff)
}

/// One premultiplied colour over another.
#[inline(always)]
pub fn over(s: u32, d: u32) -> u32 {
    s + scale(d, 256 - (s >> 24))
}

/// 0..=255 coverage to 0..=256.
#[inline(always)]
fn full(a: u32) -> u32 {
    a + (a >> 7)
}

/// An opaque `0xrrggbb` with some opacity, ready to blend.
pub fn color(rgb: u32, alpha: f32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    scale(rgb & 0xff_ffff, full(a)) & 0xff_ffff | a << 24
}

#[derive(Clone, Default)]
pub struct Surface {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Surface {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        Self {
            w,
            h,
            px: vec![0; (w * h) as usize],
        }
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }
    #[inline]
    fn row(&mut self, y: i32, x: i32, w: i32) -> &mut [u32] {
        let i = (y * self.w + x) as usize;
        &mut self.px[i..i + w as usize]
    }
    pub fn at(&self, x: i32, y: i32) -> u32 {
        self.px[(y * self.w + x) as usize]
    }

    /// Replaces what was there, opacity included.
    pub fn clear(&mut self, r: Rect, c: u32) {
        let r = r.clip(&self.bounds());
        for y in r.y..r.y + r.h {
            self.row(y, r.x, r.w).fill(c);
        }
    }

    pub fn fill(&mut self, r: Rect, c: u32) {
        let r = r.clip(&self.bounds());
        if r.empty() || c == 0 {
            return;
        }
        if c >> 24 == 255 {
            return self.clear(r, c);
        }
        for y in r.y..r.y + r.h {
            self.row(y, r.x, r.w)
                .iter_mut()
                .for_each(|d| *d = over(c, *d));
        }
    }

    /// A shape given by how much it covers each pixel, in one colour.
    pub fn mask(&mut self, x: i32, y: i32, w: i32, cover: &[u8], c: u32) {
        if w <= 0 {
            return;
        }
        let r = Rect::new(x, y, w, cover.len() as i32 / w).clip(&self.bounds());
        for yy in r.y..r.y + r.h {
            let from = ((yy - y) * w + r.x - x) as usize;
            for (d, &a) in self.row(yy, r.x, r.w).iter_mut().zip(&cover[from..]) {
                match a {
                    0 => {}
                    255 => *d = over(c, *d),
                    a => *d = over(scale(c, full(a as u32)), *d),
                }
            }
        }
    }

    /// Draws part of another surface.
    pub fn draw(&mut self, s: &Surface, from: Rect, x: i32, y: i32, alpha: f32) {
        let from = from.clip(&s.bounds());
        let r = Rect::new(x, y, from.w, from.h).clip(&self.bounds());
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 {
            return;
        }
        for yy in r.y..r.y + r.h {
            let i = ((from.y + yy - y) * s.w + from.x + r.x - x) as usize;
            let src = &s.px[i..i + r.w as usize];
            for (d, &p) in self.row(yy, r.x, r.w).iter_mut().zip(src) {
                let p = if a == 256 { p } else { scale(p, a) };
                match p >> 24 {
                    0 => {}
                    255 => *d = p,
                    _ => *d = over(p, *d),
                }
            }
        }
    }

    /// A rounded rectangle with smooth edges. The radius may be half the height: a pill or a circle.
    pub fn round(&mut self, r: Rect, radius: f32, c: u32) {
        self.round_corners(r, [radius; 4], c)
    }

    /// Radii: top left, top right, bottom right, bottom left.
    pub fn round_corners(&mut self, r: Rect, radii: [f32; 4], c: u32) {
        let most = r.w.min(r.h) as f32 / 2.0;
        let radii = radii.map(|v| v.clamp(0.0, most));
        let clip = r.clip(&self.bounds());
        for y in clip.y..clip.y + clip.h {
            let (top, bottom) = (y - r.y, r.y + r.h - 1 - y);
            let edge = |left: bool| {
                let (rad, d) = if (top as f32) < radii[if left { 0 } else { 1 }] {
                    (radii[if left { 0 } else { 1 }], top)
                } else if (bottom as f32) < radii[if left { 3 } else { 2 }] {
                    (radii[if left { 3 } else { 2 }], bottom)
                } else {
                    (0.0, 0)
                };
                (rad, rad - d as f32 - 0.5)
            };
            let (lr, ldy) = edge(true);
            let (rr, rdy) = edge(false);
            // Pixels of a corner next to the straight part of the row.
            let (nl, nr) = (lr.ceil() as i32, rr.ceil() as i32);
            let cover = |rad: f32, dy: f32, i: i32| {
                (rad - ((rad - i as f32 - 0.5).powi(2) + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
            };
            for i in 0..nl {
                self.dot(r.x + i, y, c, cover(lr, ldy, i));
            }
            for i in 0..nr {
                self.dot(r.x + r.w - 1 - i, y, c, cover(rr, rdy, i));
            }
            self.fill(Rect::new(r.x + nl, y, r.w - nl - nr, 1), c);
        }
    }

    #[inline]
    fn dot(&mut self, x: i32, y: i32, c: u32, cover: f32) {
        if x >= 0 && x < self.w && y >= 0 && y < self.h && cover > 0.0 {
            let d = &mut self.px[(y * self.w + x) as usize];
            *d = over(scale(c, (cover * 256.0) as u32), *d);
        }
    }

    /// A soft shadow around a rounded rectangle.
    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, dy: i32, alpha: f32) {
        let b = blur.ceil() as i32;
        let area = Rect::new(r.x - b, r.y - b + dy, r.w + 2 * b, r.h + 2 * b).clip(&self.bounds());
        let (cx, cy) = (
            r.x as f32 + r.w as f32 / 2.0,
            (r.y + dy) as f32 + r.h as f32 / 2.0,
        );
        let (hw, hh) = (r.w as f32 / 2.0 - radius, r.h as f32 / 2.0 - radius);
        for y in area.y..area.y + area.h {
            let qy = ((y as f32 + 0.5 - cy).abs() - hh).max(0.0);
            for x in area.x..area.x + area.w {
                let qx = ((x as f32 + 0.5 - cx).abs() - hw).max(0.0);
                let far = (qx * qx + qy * qy).sqrt() - radius;
                let t = (0.5 - far / (2.0 * blur)).clamp(0.0, 1.0);
                if t > 0.0 {
                    self.dot(x, y, 0xff00_0000, t * t * (3.0 - 2.0 * t) * alpha);
                }
            }
        }
    }

    /// Darkens or lightens from one opacity at the top to another at the bottom.
    pub fn veil(&mut self, r: Rect, rgb: u32, top: f32, bottom: f32) {
        for i in 0..r.h {
            let t = i as f32 / r.h.max(1) as f32;
            self.fill(
                Rect::new(r.x, r.y + i, r.w, 1),
                color(rgb, top + (bottom - top) * t),
            );
        }
    }

    /// A copy in another size. Averages when it gets smaller, so that pictures stay smooth.
    pub fn resized(&self, w: i32, h: i32) -> Surface {
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let mut out = Surface::new(w, h);
        let (sx, sy) = (self.w as f32 / out.w as f32, self.h as f32 / out.h as f32);
        let spans = |n: i32, s: f32, max: i32| -> Vec<Vec<(i32, f32)>> {
            (0..n)
                .map(|i| {
                    if s <= 1.0 {
                        let p = (i as f32 + 0.5) * s - 0.5;
                        let a = p.floor();
                        let f = p - a;
                        return vec![
                            ((a as i32).clamp(0, max - 1), 1.0 - f),
                            ((a as i32 + 1).clamp(0, max - 1), f),
                        ];
                    }
                    let (a, b) = (i as f32 * s, ((i + 1) as f32 * s).min(max as f32));
                    (a as i32..(b.ceil() as i32).min(max))
                        .map(|j| (j, ((j + 1) as f32).min(b) - (j as f32).max(a)))
                        .filter(|v| v.1 > 0.0)
                        .collect()
                })
                .collect()
        };
        let (xs, ys) = (spans(out.w, sx, self.w), spans(out.h, sy, self.h));
        for (y, rows) in ys.iter().enumerate() {
            for (x, cols) in xs.iter().enumerate() {
                let (mut c, mut t) = ([0f32; 4], 0f32);
                for &(j, wy) in rows {
                    for &(i, wx) in cols {
                        let (p, k) = (self.at(i, j), wx * wy);
                        for (n, v) in c.iter_mut().enumerate() {
                            *v += ((p >> (n * 8)) & 255) as f32 * k;
                        }
                        t += k;
                    }
                }
                let px = c.iter().enumerate().fold(0u32, |o, (n, v)| {
                    o | (((v / t) + 0.5) as u32).min(255) << (n * 8)
                });
                out.px[y * w as usize + x] = px;
            }
        }
        out
    }

    /// The same for pictures that move or that must be ready at once: four samples for each pixel.
    pub fn shrunk(&self, w: i32, h: i32) -> Surface {
        let mut out = Surface::new(w, h);
        let (sx, sy) = (
            ((self.w as i64) << 16) / out.w as i64,
            ((self.h as i64) << 16) / out.h as i64,
        );
        let (hx, hy) = ((sx / 2) >> 16, (sy / 2) >> 16);
        let (max_x, max_y) = (self.w as i64 - 1, self.h as i64 - 1);
        for (y, line) in out.px.chunks_exact_mut(w.max(1) as usize).enumerate() {
            let a = (y as i64 * sy + sy / 4) >> 16;
            let (a, b) = (
                a.min(max_y) as usize * self.w as usize,
                (a + hy).min(max_y) as usize * self.w as usize,
            );
            let (a, b) = (
                &self.px[a..a + self.w as usize],
                &self.px[b..b + self.w as usize],
            );
            let mut at = sx / 4;
            for o in line {
                let i = (at >> 16).min(max_x) as usize;
                let j = ((at >> 16) + hx).min(max_x) as usize;
                let q = |c: u32| (c >> 2) & 0x3f3f_3f3f;
                let left = |c: u32| c & 0x0303_0303;
                let (p, q2, r, s) = (a[i], a[j], b[i], b[j]);
                *o = q(p)
                    + q(q2)
                    + q(r)
                    + q(s)
                    + (((left(p) + left(q2) + left(r) + left(s) + 0x0202_0202) >> 2) & 0x0303_0303);
                at += sx;
            }
        }
        out
    }

    /// Draws part of another picture at another size.
    pub fn stretch(&mut self, s: &Surface, from: Rect, to: Rect) {
        let c = to.clip(&self.bounds());
        if c.empty() || from.empty() || from.clip(&s.bounds()) != from {
            return;
        }
        let (sx, sy) = (
            ((from.w as i64) << 16) / to.w as i64,
            ((from.h as i64) << 16) / to.h as i64,
        );
        for y in c.y..c.y + c.h {
            let j = from.y as i64 + (((y - to.y) as i64 * sy + sy / 2) >> 16);
            let line = &s.px[(j * s.w as i64) as usize..][..s.w as usize];
            let mut at = ((from.x as i64) << 16) + (c.x - to.x) as i64 * sx + sx / 2;
            for o in self.row(y, c.x, c.w) {
                let p = line[(at >> 16) as usize];
                *o = if p >> 24 == 255 { p } else { over(p, *o) };
                at += sx;
            }
        }
    }

    /// Makes round corners that are see-through outside.
    /// A strongly blurred copy: made small, where averaging does the blurring, and smoothly large again.
    pub fn blurred(&self) -> Surface {
        let mut s = self.shrunk((self.w / 2).max(1), (self.h / 2).max(1));
        for _ in 0..4 {
            s = s.shrunk((s.w / 2).max(1), (s.h / 2).max(1));
        }
        // Up in two steps, so that no squares show.
        s.grown(self.w / 8, self.h / 8).grown(self.w, self.h)
    }

    /// Larger, mixing the four nearest pixels, in whole numbers so that it is quick.
    pub fn grown(&self, w: i32, h: i32) -> Surface {
        let mut out = Surface::new(w, h);
        // Where each pixel falls in the small picture, in 256ths.
        let at = |i: i32, n: i32, of: i32| -> (usize, usize, u32) {
            let p = (((2 * i + 1) * of * 256) / (2 * n) - 128).max(0);
            let a = (p >> 8).min(of - 1);
            (a as usize, (a + 1).min(of - 1) as usize, (p & 255) as u32)
        };
        let xs: Vec<_> = (0..w).map(|x| at(x, w, self.w)).collect();
        let mix = |a: u32, b: u32, t: u32| {
            let lo = ((a & 0x00ff_00ff) * (256 - t) + (b & 0x00ff_00ff) * t) >> 8 & 0x00ff_00ff;
            let hi =
                ((a >> 8 & 0x00ff_00ff) * (256 - t) + (b >> 8 & 0x00ff_00ff) * t) & 0xff00_ff00;
            lo | hi
        };
        let sw = self.w as usize;
        for (y, line) in out.px.chunks_exact_mut(w.max(1) as usize).enumerate() {
            let (a, b, t) = at(y as i32, h, self.h);
            let (ra, rb) = (&self.px[a * sw..][..sw], &self.px[b * sw..][..sw]);
            for (o, &(i, j, u)) in line.iter_mut().zip(&xs) {
                *o = mix(mix(ra[i], ra[j], u), mix(rb[i], rb[j], u), t);
            }
        }
        out
    }

    /// Clears outside the two upper corners only.
    pub fn cut_top_corners(&mut self, r: Rect, radius: f32) {
        let mut top = Surface::new(r.w, r.h.min(radius.ceil() as i32 * 2));
        let band = Rect::new(r.x, r.y, top.w, top.h);
        top.draw(self, band, 0, 0, 1.0);
        top.cut_corners(top.bounds(), radius);
        let n = (radius.ceil() as i32).min(top.h);
        for y in 0..n {
            for x in (0..n).chain(top.w - n..top.w) {
                self.px[((r.y + y) * self.w + r.x + x) as usize] = top.px[(y * top.w + x) as usize];
            }
        }
    }

    pub fn cut_corners(&mut self, r: Rect, radius: f32) {
        let n = (radius.ceil() as i32).min(r.w / 2).min(r.h / 2);
        for y in 0..n {
            for x in 0..n {
                let d = (radius - x as f32 - 0.5).hypot(radius - y as f32 - 0.5) - radius + 0.5;
                if d <= 0.0 {
                    continue;
                }
                let keep = ((1.0 - d.min(1.0)) * 256.0) as u32;
                for (px, py) in [
                    (r.x + x, r.y + y),
                    (r.x + r.w - 1 - x, r.y + y),
                    (r.x + x, r.y + r.h - 1 - y),
                    (r.x + r.w - 1 - x, r.y + r.h - 1 - y),
                ] {
                    let p = &mut self.px[(py * self.w + px) as usize];
                    *p = scale(*p, keep);
                }
            }
        }
    }

    /// Fills a whole surface of this size, cutting off what sticks out.
    pub fn covering(&self, w: i32, h: i32) -> Surface {
        let k = (w as f32 / self.w as f32).max(h as f32 / self.h as f32);
        let big = self.resized(
            (self.w as f32 * k).round().max(w as f32) as i32,
            (self.h as f32 * k).round().max(h as f32) as i32,
        );
        let mut out = Surface::new(w, h);
        out.draw(
            &big,
            Rect::new((big.w - w) / 2, (big.h - h) / 2, w, h),
            0,
            0,
            1.0,
        );
        out
    }

    /// 16 bits a pixel, half the memory to move, with a fine pattern instead of visible bands.
    pub fn to_565(&self, out: &mut [u16], stride: usize) {
        const D: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        for (y, (src, dst)) in self
            .px
            .chunks_exact(self.w as usize)
            .zip(out.chunks_mut(stride))
            .enumerate()
        {
            let d = &D[y & 3];
            for (x, (&p, o)) in src.iter().zip(dst).enumerate() {
                let t = d[x & 3];
                let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
                let (r, g, b) = (
                    (r + t / 2).min(255) >> 3,
                    (g + t / 4).min(255) >> 2,
                    (b + t / 2).min(255) >> 3,
                );
                *o = (r << 11 | g << 5 | b) as u16;
            }
        }
    }

    pub fn from_rgba(w: i32, h: i32, data: &[u8], premultiplied: bool) -> Surface {
        let px = data
            .chunks_exact(4)
            .map(|p| {
                let a = p[3] as u32;
                let c = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
                (if premultiplied {
                    c
                } else {
                    scale(c, full(a)) & 0xff_ffff
                }) | a << 24
            })
            .collect();
        Surface { w, h, px }
    }

    pub fn open(path: &std::path::Path) -> Option<Surface> {
        let i = image::open(path).ok()?.into_rgba8();
        Some(Surface::from_rgba(
            i.width() as i32,
            i.height() as i32,
            &i,
            false,
        ))
    }

    pub fn save(&self, path: &str) -> Result<(), image::ImageError> {
        let data: Vec<u8> = self
            .px
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
            .collect();
        image::save_buffer(
            path,
            &data,
            self.w as u32,
            self.h as u32,
            image::ColorType::Rgba8,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending() {
        assert_eq!(over(0xff12_3456, 0xffff_ffff), 0xff12_3456);
        assert_eq!(over(0, 0xff12_3456), 0xff12_3456);
        let half = over(color(0, 0.5), 0xffff_ffff);
        assert!(
            half >> 24 >= 254 && ((half & 255) as i32 - 127).abs() <= 2,
            "{half:x}"
        );
        assert_eq!(color(0xffffff, 1.0), 0xffff_ffff);
    }

    #[test]
    fn nothing_outside() {
        let mut s = Surface::new(10, 10);
        s.round(Rect::new(-5, -5, 30, 30), 8.0, 0xffff_ffff);
        s.fill(Rect::new(8, 8, 50, 50), 0x8000_0000);
        s.mask(-2, -2, 4, &[255; 16], 0xffff_0000);
        s.shadow(Rect::new(5, 5, 20, 20), 4.0, 6.0, 2, 0.5);
        let t = s.clone();
        s.draw(&t, Rect::new(-3, -3, 99, 99), -4, 7, 0.5);
        s.clear(Rect::new(20, 20, 5, 5), 1);
        assert_eq!(s.px.len(), 100);
    }

    #[test]
    fn circles_are_round() {
        let mut s = Surface::new(40, 40);
        s.round(Rect::new(0, 0, 40, 40), 20.0, 0xffff_ffff);
        let area: f32 = s.px.iter().map(|p| (p >> 24) as f32 / 255.0).sum();
        assert!((area - std::f32::consts::PI * 400.0).abs() < 8.0, "{area}");
        assert_eq!(s.at(0, 0), 0);
        assert_eq!(s.at(3, 20), s.at(36, 20));
        assert_eq!(s.at(20, 2), s.at(20, 37));
    }

    #[test]
    fn resizing_keeps_colours() {
        let mut s = Surface::new(64, 64);
        s.clear(s.bounds(), 0xff40_8020);
        for (w, h) in [(16, 16), (100, 30), (64, 64), (7, 200)] {
            assert!(s.resized(w, h).px.iter().all(|&p| p == 0xff40_8020));
        }
        assert_eq!(s.covering(33, 90).px.len(), 33 * 90);
    }

    #[test]
    fn sixteen_bits() {
        let mut s = Surface::new(4, 4);
        s.clear(s.bounds(), 0xffff_ffff);
        let mut out = [0u16; 20];
        s.to_565(&mut out, 5);
        assert_eq!(out[0], 0xffff);
        assert_eq!(out[4], 0);
    }
}
