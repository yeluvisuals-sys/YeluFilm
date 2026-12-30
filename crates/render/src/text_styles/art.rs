//! What a text style draws from: the clip's picture with its edge distances, blurs and smaller copies, and the style's
//! settings. All of it counts in pixels from the top left of the content, and [`Art::un`] is a percentage of the
//! content's short side, so a style looks the same at every size and preview resolution.

use rayon::prelude::*;

use super::math::{V2, V3, V4, abs, clamp, distance, floor, mix, v2, v4};
use crate::image::Image;

/// A picture of `N` numbers per pixel, read with linear interpolation.
#[derive(Clone, Default)]
pub(super) struct Plane<const N: usize> {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; N]>,
}

impl<const N: usize> Plane<N> {
    /// `f` of every pixel's column and row.
    pub(super) fn from_fn(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; N] + Sync) -> Self {
        let mut px = vec![[0.0; N]; w * h];
        px.par_chunks_mut(w.max(1)).enumerate().for_each(|(y, row)| {
            for (x, p) in row.iter_mut().enumerate() {
                *p = f(x, y);
            }
        });
        Self { w, h, px }
    }

    /// The pixel at a column and row, the nearest one outside the picture.
    #[inline]
    pub(super) fn at(&self, x: i32, y: i32) -> [f32; N] {
        let x = x.clamp(0, self.w as i32 - 1) as usize;
        let y = y.clamp(0, self.h as i32 - 1) as usize;
        self.px.get(y * self.w + x).copied().unwrap_or([0.0; N])
    }

    /// The value at `u` × `v`, both 0 to 1 over the picture.
    #[inline]
    pub(super) fn sample(&self, uv: V2) -> [f32; N] {
        let (gx, gy) = (uv.x * self.w as f32 - 0.5, uv.y * self.h as f32 - 0.5);
        let (ix, iy) = (gx.floor(), gy.floor());
        let (fx, fy) = (gx - ix, gy - iy);
        let (x, y) = (ix as i32, iy as i32);
        let (a, b, c, d) = (self.at(x, y), self.at(x + 1, y), self.at(x, y + 1), self.at(x + 1, y + 1));
        std::array::from_fn(|i| (a[i] + (b[i] - a[i]) * fx) * (1.0 - fy) + (c[i] + (d[i] - c[i]) * fx) * fy)
    }
}

/// See the module's description.
pub(super) struct Art<'a> {
    pub img: &'a Image,
    /// The picture's size, and where the content starts in it.
    pub origin: V2,
    /// The content: left, top (both zero), width and height.
    pub area: V4,
    /// Which sides of the content lie on the picture's edge (left, top, right, bottom): there it runs on outside.
    pub hit: [bool; 4],
    /// The start and size of the part being worked on, which has room around the content.
    pub off: V2,
    pub size: V2,
    /// One percent of the content's short side, in pixels.
    pub unit: f32,
    /// The style's number in its family.
    pub style: i32,
    pub seed: f32,
    /// The content has one colour, like plain text, so it holds no light and dark of its own.
    pub flat: bool,
    /// The content fills the whole picture, like footage.
    pub full: bool,
    /// Rays per pixel in each direction, for the solid styles.
    pub samples: f32,
    /// The content's highest point.
    pub top: V2,
    pub values: [f32; 12],
    pub c: [V3; 4],
    /// Distance to the content's edge, below zero inside.
    pub sdf: Plane<1>,
    /// The content's cover blurred by a little, more and most, and how far a balloon of its shape bulges.
    pub blurred: Plane<4>,
    /// For paper: the distance with small holes and notches closed.
    pub hull: Plane<1>,
    /// Smaller and smaller copies of the picture.
    pub small: Vec<Plane<4>>,
}

fn scramble(mut x: u32, mut y: u32) -> (u32, u32) {
    let k = 1_664_525u32;
    x = x.wrapping_mul(k).wrapping_add(1_013_904_223);
    y = y.wrapping_mul(k).wrapping_add(1_013_904_223);
    x = x.wrapping_add(y.wrapping_mul(k));
    y = y.wrapping_add(x.wrapping_mul(k));
    x ^= x >> 16;
    y ^= y >> 16;
    x = x.wrapping_add(y.wrapping_mul(k));
    y = y.wrapping_add(x.wrapping_mul(k));
    (x ^ (x >> 16), y ^ (y >> 16))
}

impl Art<'_> {
    /// The setting in `slot`.
    #[inline]
    pub(super) fn p(&self, slot: usize) -> f32 {
        self.values.get(slot).copied().unwrap_or(0.0)
    }
    /// `x` percent of the content's short side, in pixels.
    #[inline]
    pub(super) fn un(&self, x: f32) -> f32 {
        x * self.unit
    }
    /// Two random numbers that belong to the whole-number cell `p` is in.
    pub(super) fn h2(&self, p: V2) -> V2 {
        let x = (p.x.floor() as i32).wrapping_add(32768 + self.seed as i32 * 131);
        let y = (p.y.floor() as i32).wrapping_add(32768);
        let (a, b) = scramble(x as u32, y as u32);
        v2(a as f32, b as f32) / 4_294_967_295.0
    }
    pub(super) fn h1(&self, p: V2) -> f32 {
        self.h2(p).x
    }
    /// Smooth random hills, one per whole number.
    pub(super) fn noise(&self, p: V2) -> f32 {
        let i = floor(p);
        let f = p - i;
        let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
        let row = |y: f32| mix(self.h1(i + v2(0.0, y)), self.h1(i + v2(1.0, y)), s.x);
        mix(row(0.0), row(1.0), s.y)
    }
    /// `n` layers of [`Self::noise`], each finer and weaker.
    pub(super) fn fbm(&self, p: V2, n: i32) -> f32 {
        let (mut p, mut a, mut s, mut t) = (p, 0.5, 0.0, 0.0);
        for _ in 0..n {
            s += a * self.noise(p);
            t += a;
            a *= 0.5;
            p = v2(1.6 * p.x - 1.2 * p.y, 1.2 * p.x + 1.6 * p.y) + 17.3;
        }
        s / t
    }
    /// Grain of single pixels, finer the larger the picture.
    pub(super) fn grain(&self, q: V2) -> f32 {
        let s = self.un(0.22).max(1.0);
        (self.h1(q / s) + self.h1(q / s + 91.0)) * 0.5
    }

    fn load(&self, x: i32, y: i32) -> V4 {
        let (w, h) = (self.img.w as i32, self.img.h as i32);
        let (x, y) = (x + self.origin.x as i32, y + self.origin.y as i32);
        let outside = (x < 0 && !self.hit[0]) || (y < 0 && !self.hit[1]) || (x >= w && !self.hit[2]) || (y >= h && !self.hit[3]);
        if outside {
            return V4::default();
        }
        let i = (y.clamp(0, h - 1) as usize * self.img.w + x.clamp(0, w - 1) as usize) * 4;
        self.img.px.get(i..i + 4).map_or(V4::default(), |p| v4(p[0], p[1], p[2], p[3]))
    }
    /// Footage goes on mirrored outside its frame.
    fn mirrored(&self, q: V2) -> V2 {
        if !self.full {
            return q;
        }
        let s = self.area.zw();
        let m = abs(q);
        s - abs(s - (m - 2.0 * s * floor(m / (2.0 * s))))
    }
    /// The content at a point, premultiplied.
    pub(super) fn src(&self, q: V2) -> V4 {
        let g = self.mirrored(q) - 0.5;
        let i = floor(g);
        let f = g - i;
        let (x, y) = (i.x as i32, i.y as i32);
        mix(mix(self.load(x, y), self.load(x + 1, y), f.x), mix(self.load(x, y + 1), self.load(x + 1, y + 1), f.x), f.y)
    }
    fn distance_in(&self, plane: &Plane<1>, q: V2) -> f32 {
        let p = q - self.off;
        let c = clamp(p, V2::default(), self.size);
        plane.sample(c / self.size)[0] + distance(p, c)
    }
    /// The distance to the content's edge, below zero inside.
    pub(super) fn sd(&self, q: V2) -> f32 {
        self.distance_in(&self.sdf, q)
    }
    /// [`Self::sd`] with small holes and notches closed, the way someone would really cut it out.
    pub(super) fn hull(&self, q: V2) -> f32 {
        self.distance_in(&self.hull, q)
    }
    /// The cover blurred a little (x), more (y) and most (z), and the bulge (w).
    pub(super) fn soft(&self, q: V2) -> V4 {
        let [x, y, z, w] = self.blurred.sample((q - self.off) / self.size);
        v4(x, y, z, w)
    }
    /// The content's colour averaged over about `r` pixels.
    pub(super) fn low(&self, q: V2, r: f32) -> V4 {
        let uv = (self.mirrored(q) - self.off) / self.size;
        let Some(first) = self.small.first() else { return V4::default() };
        let level = (r * first.w as f32 / self.size.x).max(1.0).log2().min(self.small.len() as f32 - 1.0);
        let k = level.floor();
        let at = |i: usize| {
            self.small.get(i).map_or(V4::default(), |p| {
                let [x, y, z, w] = p.sample(uv);
                v4(x, y, z, w)
            })
        };
        let a = at(k as usize);
        if level - k < 1e-3 { a } else { mix(a, at(k as usize + 1), level - k) }
    }
}
