//! Sparkles: little stars of light on the points and corners of letters or a logo.

use super::super::math::{V2, V3, V4, dir_of, distance, dot, exp, length, sat1, v2, v31};
use super::color::Blend;
use super::effects::Picture;
use super::shape::{Grid, nearest, soft};
use super::styles::Sparkles;

struct Star {
    at: V2,
    /// The length of the longest ray.
    r: f32,
    /// The direction of that ray.
    dir: V2,
}

/// How wide the strokes of the letters are on average: for a straight bar that is four times the mean distance to its
/// edge.
pub(super) fn stroke_width(p: &Picture) -> f32 {
    let g = p.grid;
    let rim = |i: usize| i.is_multiple_of(g.w) || i % g.w == g.w - 1 || i < g.w || i >= g.w * (g.h - 1);
    let near = nearest(g, |i| p.cover[i] < 0.5 || rim(i));
    let (mut sum, mut n) = (0.0f64, 0.0f64);
    for (i, j) in near.iter().map(|j| *j as usize).enumerate().filter(|(i, j)| i != j && *j < p.cover.len()) {
        let (dx, dy) = ((i % g.w) as f64 - (j % g.w) as f64, (i / g.w) as f64 - (j / g.w) as f64);
        sum += dx.hypot(dy) - 0.5;
        n += 1.0;
    }
    if n > 0.0 { ((4.0 * sum / n) as f32).max(1.0) } else { 1.0 }
}

/// Fixed random numbers: the same letters always get the same stars.
struct Random(u32);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f32 / 4_294_967_296.0
    }
}

/// The sharpest corners that stick out, rather high than low and never close together.
fn place(cover: &[f32], g: Grid, stem: f32, o: &Sparkles) -> Vec<Star> {
    let smooth = soft(cover.to_vec(), g, (stem * 0.9).max(3.0));
    let covered = |i: usize| cover[i] >= 0.5;
    let rows: Vec<usize> = (0..cover.len()).filter(|i| covered(*i)).map(|i| i / g.w).collect();
    let (Some(top), Some(bottom)) = (rows.first(), rows.last()) else { return Vec::new() };
    let high = (bottom - top).max(1) as f32;
    let mut random = Random(1);
    let mut corners: Vec<(V2, f32)> = Vec::new();
    for y in 1..g.h.saturating_sub(1) {
        for x in 1..g.w.saturating_sub(1) {
            let i = y * g.w + x;
            // along a straight edge half of the surroundings is covered; the less, the sharper the point
            if !covered(i) || smooth[i] >= 0.46 || [i - 1, i + 1, i - g.w, i + g.w].into_iter().all(covered) {
                continue;
            }
            let score = 0.5 - smooth[i] + 0.12 * (1.0 - (y - top) as f32 / high) + 0.05 * random.next();
            corners.push((v2(x as f32 + 0.5, y as f32 + 0.5), score));
        }
    }
    corners.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<Star> = Vec::new();
    for (at, _) in corners {
        if out.len() >= o.count {
            break;
        }
        if out.iter().all(|s| distance(s.at, at) >= stem * 1.7) {
            let k = if out.is_empty() { 1.0 } else { 0.55 + 0.45 * random.next() };
            out.push(Star { at, r: (stem * o.size * k).max(3.0), dir: dir_of(o.angle) });
        }
    }
    out
}

impl Star {
    /// How bright it is at a point: a clear middle, two long and two shorter rays, and a soft glow.
    fn at(&self, p: V2) -> f32 {
        let d = (p - self.at) / self.r;
        let far = length(d);
        if far >= 1.0 {
            return 0.0;
        }
        let (u, v) = (dot(d, self.dir).abs(), (d.x * self.dir.y - d.y * self.dir.x).abs());
        let ray = |along: f32, across: f32, long: f32| {
            let t = along / long;
            // a ray is at least a pixel wide, or it would vanish in a small picture
            let wide = (0.6 / self.r).max(0.017 * (1.0 - t));
            if t >= 1.0 { 0.0 } else { (1.0 - t).powf(1.6) * exp(-(across / wide).powi(2)) }
        };
        sat1(ray(u, v, 1.0) + ray(v, u, 0.72) + 1.1 * exp(-(far / 0.045).powi(2)) + 0.3 * exp(-(far / 0.15).powi(2)))
    }
}

/// Puts stars, and the light around the first one, on `p`. `shape` tells where the corners are.
pub(super) fn lay(p: &mut Picture, shape: &Picture, o: &Sparkles, stem: f32) {
    let g = p.grid;
    let stars = place(&shape.cover, g, stem, o);
    let Some(first) = stars.first() else { return };
    let out: Vec<V4> = g.map(|x, y, i| {
        let at = v2(x as f32 + 0.5, y as f32 + 0.5);
        let mut c = v31(p.color[i], p.cover[i]);
        if let Some((color, size, opacity)) = o.light {
            let a = sat1(1.0 - distance(at, first.at) / (size * stem)).powi(2);
            c = Blend::LinearDodge.over(c, color, a * opacity);
        }
        let star = stars.iter().fold(0.0, |v, s| v + (1.0 - v) * s.at(at));
        Blend::Normal.over(c, V3::splat(1.0), star)
    });
    p.color = g.map(|_, _, i| out[i].xyz());
    p.cover = g.map(|_, _, i| out[i].w);
}
