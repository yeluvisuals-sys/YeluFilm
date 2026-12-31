//! Layer effects: strokes, shadows, glows, bevels, satin and fills worked out from the shape of a picture and laid
//! under, in and on it. Sizes are in pixels.

use super::super::math::{V3, V4, mix, sat1, v2, v3};
use super::color::{Blend, Ramp, Stops};
use super::shape::{Contour, Grid, Mask, moved, signed_distance, soft};

#[derive(Clone, Copy, Debug)]
pub(super) struct Shadow {
    pub color: V3,
    pub opacity: f32,
    pub blend: Blend,
    pub angle: f32,
    pub distance: f32,
    pub spread: f32,
    pub size: f32,
    /// Also under the shape itself, where a see-through shape shows it.
    pub under: bool,
}

pub(super) const SHADOW: Shadow =
    Shadow { color: V3::splat(0.0), opacity: 0.6, blend: Blend::Multiply, angle: 120.0, distance: 12.0, spread: 0.0, size: 16.0, under: false };
pub(super) const INNER_SHADOW: Shadow = Shadow { distance: 6.0, size: 10.0, ..SHADOW };

#[derive(Clone, Copy, Debug)]
pub(super) struct Glow {
    pub color: V3,
    pub opacity: f32,
    pub blend: Blend,
    pub spread: f32,
    pub size: f32,
    pub noise: f32,
}

pub(super) const GLOW: Glow = Glow { color: V3::splat(1.0), opacity: 0.6, blend: Blend::Screen, spread: 0.0, size: 20.0, noise: 0.0 };
/// A glow is full at this part of its fall-off already.
const GLOW_RANGE: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub(super) struct Satin {
    pub color: V3,
    pub opacity: f32,
    pub blend: Blend,
    pub angle: f32,
    pub distance: f32,
    pub size: f32,
    pub invert: bool,
    pub contour: Contour,
}

pub(super) const SATIN: Satin =
    Satin { color: V3::splat(0.0), opacity: 0.5, blend: Blend::Multiply, angle: 20.0, distance: 11.0, size: 14.0, invert: true, contour: Contour::Gaussian };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Position {
    Outside,
    Center,
    Inside,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Fill {
    Color(V3),
    Gradient(Stops),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Stroke {
    pub fill: Fill,
    pub opacity: f32,
    pub size: f32,
    pub position: Position,
}

impl Stroke {
    pub(super) const fn outside(color: V3, size: f32) -> Self {
        Self { fill: Fill::Color(color), opacity: 1.0, size, position: Position::Outside }
    }

    /// How wide it is outside and inside the edge.
    fn widths(&self) -> (f32, f32) {
        match self.position {
            Position::Outside => (self.size, 0.0),
            Position::Center => (self.size / 2.0, self.size / 2.0),
            Position::Inside => (0.0, self.size),
        }
    }
}

/// What a bevel's slope runs along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slope {
    Inner,
    Outer,
    /// Half inside and half outside.
    Emboss,
    /// Along the first stroke instead of the shape.
    Stroke,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bevel {
    pub slope: Slope,
    pub chisel: bool,
    pub down: bool,
    pub size: f32,
    pub depth: f32,
    pub soften: f32,
    pub angle: f32,
    pub altitude: f32,
    pub gloss: Contour,
    pub light: (V3, Blend, f32),
    pub dark: (V3, Blend, f32),
    /// Size and depth of paper grain on the surface.
    pub paper: Option<(f32, f32)>,
}

pub(super) const BEVEL: Bevel = Bevel {
    slope: Slope::Inner,
    chisel: false,
    down: false,
    size: 10.0,
    depth: 100.0,
    soften: 0.0,
    angle: 120.0,
    altitude: 30.0,
    gloss: Contour::Linear,
    light: (V3::splat(1.0), Blend::Screen, 0.75),
    dark: (V3::splat(0.0), Blend::Multiply, 0.75),
    paper: None,
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Gradient {
    pub stops: Stops,
    pub angle: f32,
    pub scale: f32,
}

/// The effects on one picture. Of several shadows or strokes the first lies on top.
#[derive(Clone, Debug, Default)]
pub(super) struct Effects {
    pub drop_shadows: Vec<Shadow>,
    pub outer_glow: Option<Glow>,
    pub gradient: Option<Gradient>,
    pub color: Option<V3>,
    pub satin: Option<Satin>,
    pub inner_glow: Option<Glow>,
    pub inner_shadow: Option<Shadow>,
    pub strokes: Vec<Stroke>,
    pub bevel: Option<Bevel>,
    /// How see-through the picture itself becomes under its effects; 0 leaves it as it is.
    pub hollow: f32,
}

impl Effects {
    /// The same look on a shape `k` times as large, with its light turned by `turn` degrees.
    pub(super) fn fitted(mut self, k: f32, turn: f32) -> Self {
        for s in self.drop_shadows.iter_mut().chain(&mut self.inner_shadow) {
            s.size *= k;
            s.distance *= k;
            s.angle += turn;
        }
        for g in self.outer_glow.iter_mut().chain(&mut self.inner_glow) {
            g.size *= k;
        }
        if let Some(s) = &mut self.satin {
            s.size *= k;
            s.distance *= k;
            s.angle += turn;
        }
        for s in &mut self.strokes {
            s.size *= k;
        }
        if let Some(b) = &mut self.bevel {
            b.size *= k;
            b.soften *= k;
            b.angle += turn;
            if let Some(p) = &mut b.paper {
                p.0 *= k;
            }
        }
        self
    }

    /// How far the effects reach outside the shape.
    pub(super) fn reach(&self) -> f32 {
        let shadows = self.drop_shadows.iter().map(|s| s.distance + s.size);
        let glow = self.outer_glow.iter().map(|g| g.size + 1.0);
        let bevel = self.bevel.iter().filter(|b| b.slope != Slope::Inner).map(|b| b.size + b.soften + 2.0);
        let strokes = self.strokes.iter().map(|s| s.widths().0);
        shadows.chain(glow).chain(bevel).chain(strokes).fold(0.0, f32::max).ceil() + 2.0
    }
}

/// A picture with straight (not premultiplied) display colours.
pub(super) struct Picture {
    pub grid: Grid,
    pub color: Vec<V3>,
    pub cover: Mask,
}

enum Paint {
    Flat(V3),
    Each(Vec<V3>),
}

/// One effect, ready to lay down.
struct Part {
    cover: Mask,
    paint: Paint,
    blend: Blend,
    opacity: f32,
}

impl Part {
    fn color(&self, i: usize) -> V3 {
        match &self.paint {
            Paint::Flat(c) => *c,
            Paint::Each(all) => all[i],
        }
    }
}

/// The way a shadow falls when its light comes from `angle`.
fn away(angle: f32, distance: f32) -> (f32, f32) {
    let (s, c) = angle.to_radians().sin_cos();
    (-c * distance, s * distance)
}

/// A random number from 0 to 1 that belongs to a pixel.
pub(super) fn grain(x: usize, y: usize) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ 0x9e37_79b9;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65536.0
}

/// Left, top, right and bottom of what is covered, the last two not included.
fn bounds(cover: &[f32], g: Grid) -> [f32; 4] {
    let mut b = [g.w, g.h, 0, 0];
    for (i, _) in cover.iter().enumerate().filter(|(_, a)| **a > 0.01) {
        let (x, y) = (i % g.w, i / g.w);
        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
    }
    b.map(|v| v as f32)
}

/// The shape with everything its effects are worked out from.
struct Shape<'a> {
    grid: Grid,
    cover: &'a [f32],
    distance: Mask,
    bounds: [f32; 4],
    /// The picture is see-through, so an effect must cut itself off at the edge.
    cut: bool,
}

impl Shape<'_> {
    fn map(&self, f: impl Fn(usize) -> f32 + Sync) -> Mask {
        self.grid.map(|_, _, i| f(i))
    }
    fn inside(&self, a: Mask) -> Mask {
        if self.cut { self.map(|i| a[i] * self.cover[i]) } else { a }
    }
    fn outside(&self, a: Mask) -> Mask {
        if self.cut { self.map(|i| a[i] * (1.0 - self.cover[i])) } else { a }
    }

    /// The shape `r` pixels larger, or smaller when `r` is below zero.
    fn grown(&self, r: f32) -> Mask {
        if r.abs() < 0.05 {
            return self.cover.to_vec();
        }
        self.map(|i| {
            let edge = sat1(self.distance[i] + r + 0.5);
            if r > 0.0 { self.cover[i].max(edge) } else { self.cover[i].min(edge) }
        })
    }

    /// A soft copy: a part of the size widens the shape, the rest softens it. The inner one runs in from the edge.
    fn fall_off(&self, size: f32, spread: f32, inner: bool, by: (f32, f32)) -> Mask {
        let grow = size * sat1(spread);
        let a = soft(moved(&self.grown(if inner { -grow } else { grow }), self.grid, by), self.grid, size - grow);
        if inner { self.map(|i| 1.0 - a[i]) } else { a }
    }

    fn shadow(&self, s: &Shadow, inner: bool) -> Part {
        let a = self.fall_off(s.size, s.spread, inner, away(s.angle, s.distance));
        let cover = match (inner, s.under) {
            (true, _) => self.inside(a),
            (false, true) => a,
            (false, false) => self.outside(a),
        };
        Part { cover, paint: Paint::Flat(s.color), blend: s.blend, opacity: s.opacity }
    }

    fn glow(&self, g: &Glow, inner: bool) -> Part {
        let a = self.fall_off(g.size, g.spread, inner, (0.0, 0.0));
        let a = self.grid.map(|x, y, i| {
            let v = (a[i] / GLOW_RANGE).min(1.0);
            if g.noise <= 0.0 || v <= 0.0 {
                return v;
            }
            // pixels drop out where the glow is thin and flicker where it is full
            let n = grain(x, y);
            if v >= 0.95 {
                sat1(v * (1.0 + (n - 0.5) * 2.0 * g.noise))
            } else if n < g.noise * (1.0 - v) * (0.22 + 0.024 / v) {
                0.0
            } else {
                sat1(v * (1.0 + 2.0 * g.noise * n))
            }
        });
        let cover = if inner { self.inside(a) } else { self.outside(a) };
        Part { cover, paint: Paint::Flat(g.color), blend: g.blend, opacity: g.opacity }
    }

    /// A straight gradient from edge to edge of `b`, through its middle.
    fn gradient(&self, g: &Gradient, b: [f32; 4]) -> Paint {
        let ramp = Ramp::new(g.stops, true);
        let (w, h) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
        let (s, c) = g.angle.to_radians().sin_cos();
        let long = (w / c.abs().max(1e-6)).min(h / s.abs().max(1e-6)).max(1.0) * g.scale;
        let mid = v2(f32::midpoint(b[0], b[2]), f32::midpoint(b[1], b[3]));
        Paint::Each(self.grid.map(|x, y, _| {
            let d = v2(x as f32 + 0.5, y as f32 + 0.5) - mid;
            ramp.at((d.x * c - d.y * s) / long + 0.5)
        }))
    }

    fn satin(&self, s: &Satin) -> Part {
        let g = self.grid;
        let a = soft(self.cover.to_vec(), g, s.size);
        let by = away(s.angle, s.distance.max(1.0));
        let (p, q) = (moved(&a, g, by), moved(&a, g, (-by.0, -by.1)));
        let mut a = self.map(|i| (p[i] - q[i]).abs());
        if let Some(t) = s.contour.table() {
            a = t.reversed().apply(&a, g, true);
        }
        if s.invert {
            a = self.map(|i| 1.0 - a[i]);
        }
        Part { cover: self.inside(a), paint: Paint::Flat(s.color), blend: s.blend, opacity: s.opacity }
    }

    /// The part of a stroke under the shape and the part on it.
    fn stroke(&self, s: &Stroke) -> (Option<Part>, Option<Part>) {
        let (out, within) = s.widths();
        let part = |cover: Mask| {
            let b = self.bounds;
            let paint = match s.fill {
                Fill::Color(c) => Paint::Flat(c),
                Fill::Gradient(stops) => self.gradient(&Gradient { stops, angle: 90.0, scale: 1.0 }, [b[0] - out, b[1] - out, b[2] + out, b[3] + out]),
            };
            Part { cover, paint, blend: Blend::Normal, opacity: s.opacity }
        };
        let d = &self.distance;
        let under = (out > 0.0).then(|| part(self.outside(self.map(|i| if d[i] < 0.0 { sat1(out + d[i] + 0.5) } else { sat1(1.5 - d[i]) }))));
        let on = (within > 0.0).then(|| part(self.inside(self.map(|i| if self.cover[i] > 0.0 { sat1(within - d[i] + 0.5) } else { 0.0 }))));
        (under, on)
    }

    /// The height of a bevel: rounded from a soft copy of the shape, or chiselled from the distance to its edge.
    fn height(&self, b: &Bevel, cover: &[f32], distance: &[f32], scale: f32) -> Mask {
        let size = b.size.max(1.0);
        let g = self.grid;
        let half = b.slope == Slope::Emboss;
        let mut a = if b.chisel {
            self.map(|i| if half { sat1(0.5 + 0.5 * distance[i] / (size / 2.0 + 0.5)) } else { sat1((distance[i] + 0.5) / (size + 1.0)) })
        } else {
            soft(cover.to_vec(), g, if half { size / 2.0 } else { size })
        };
        if let Some((width, depth)) = b.paper {
            let paper = Paper::new(width);
            let k = depth / 100.0 / scale;
            a = g.map(|x, y, i| a[i] + k * paper.at(x as f32 + 0.5 - self.bounds[0], y as f32 + 0.5 - self.bounds[1]));
        }
        if b.soften >= 1.0 {
            // grain goes above one, and softening works from 0 to 1
            let top = a.iter().copied().fold(1.0, f32::max);
            a = soft(self.map(|i| a[i] / top), g, b.soften);
            a = self.map(|i| a[i] * top);
        }
        a
    }

    /// How light and how dark each pixel of a height becomes.
    fn lit(&self, b: &Bevel, height: &[f32], scale: f32) -> (Mask, Mask) {
        let g = self.grid;
        let (s, c) = b.angle.to_radians().sin_cos();
        let (up, flat) = b.altitude.clamp(0.0, 90.0).to_radians().sin_cos();
        let to = v3(flat * c, -flat * s, up);
        let mut a = g.map(|x, y, i| {
            let left = if x > 0 { height[i - 1] } else { height[i] };
            let right = if x + 1 < g.w { height[i + 1] } else { height[i] };
            let above = if y > 0 { height[i - g.w] } else { height[i] };
            let below = if y + 1 < g.h { height[i + g.w] } else { height[i] };
            let (gx, gy) = ((right - left) * 0.5 * scale, (below - above) * 0.5 * scale);
            (to.z - gx * to.x - gy * to.y) / (gx * gx + gy * gy + 1.0).sqrt()
        });
        if let Some(t) = b.gloss.table() {
            a = t.apply(&a, g, true);
        }
        let light = self.map(|i| sat1((a[i] - up) / (1.0 - up).max(1e-3)));
        let dark = self.map(|i| sat1((up - a[i]) / up.max(1e-3)));
        (light, dark)
    }

    /// The light and dark of a bevel, under, in and on the shape.
    fn bevel(&self, b: &Bevel, strokes: &[Stroke], parts: &mut Parts) {
        let size = b.size.max(1.0);
        let wide = !b.chisel && b.slope != Slope::Emboss;
        let scale = b.depth / 100.0 * if wide { size } else { size / 2.0 } * if b.down { -1.0 } else { 1.0 };
        let put = |to: &mut Vec<Part>, light: Mask, dark: Mask| {
            for (cover, (color, blend, opacity)) in [(dark, b.dark), (light, b.light)] {
                to.push(Part { cover, paint: Paint::Flat(color), blend, opacity });
            }
        };
        if b.slope == Slope::Stroke {
            let Some((out, within)) = strokes.first().map(Stroke::widths) else { return };
            let d = &self.distance;
            let ring = self.map(|i| sat1(out + d[i] + 0.5).min(sat1(within - d[i] + 0.5)));
            let height = self.height(b, &ring, &[], scale);
            let (light, dark) = self.lit(b, &height, scale);
            put(&mut parts.on, self.map(|i| light[i] * ring[i]), self.map(|i| dark[i] * ring[i]));
            return;
        }
        let height = self.height(b, self.cover, &self.distance, scale);
        let (light, dark) = self.lit(b, &height, scale);
        if b.slope != Slope::Inner {
            // outside the shape only where the slope still runs
            let g = self.grid;
            let runs = g.map(|x, y, i| {
                let up = |on: bool, j: usize| on && height[j] > 1e-5;
                let any = up(true, i) || up(x > 0, i.wrapping_sub(1)) || up(x + 1 < g.w, i + 1) || up(y > 0, i.wrapping_sub(g.w)) || up(y + 1 < g.h, i + g.w);
                self.cover[i] < 0.999 && any
            });
            let only = |a: &Mask| self.outside(self.map(|i| if runs[i] { a[i] } else { 0.0 }));
            put(&mut parts.under, only(&light), only(&dark));
        }
        if b.slope != Slope::Outer {
            put(&mut parts.within, self.inside(light), self.inside(dark));
        }
    }
}

/// Paper grain: three sizes of soft noise that repeat every 256 steps.
struct Paper {
    /// Pixels per step.
    k: f32,
    side: usize,
    px: Vec<f32>,
}

/// Random numbers on a grid of `n` × `n`, flowing over in between; it repeats after 256.
fn noise(n: usize, seed: u32) -> impl Fn(f32, f32) -> f32 {
    let mut s = seed;
    let all: Vec<f32> = (0..n * n)
        .map(|_| {
            s = (s ^ (s >> 15)).wrapping_mul(0x2c1b_3c6d).wrapping_add(0x9e37_79b9);
            (s ^ (s >> 13)) as f32 / 4_294_967_296.0
        })
        .collect();
    move |x, y| {
        let (fx, fy) = (x / 256.0 * n as f32, y / 256.0 * n as f32);
        let (ix, iy) = (fx as usize, fy as usize);
        let at = |i: usize, j: usize| all[j % n * n + i % n];
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (u, v) = (ease(fx - ix as f32), ease(fy - iy as f32));
        mix(mix(at(ix, iy), at(ix + 1, iy), u), mix(at(ix, iy + 1), at(ix + 1, iy + 1), u), v)
    }
}

impl Paper {
    fn new(k: f32) -> Self {
        let k = k.clamp(0.02, 50.0);
        let (fine, finer, coarse) = (noise(64, 7), noise(128, 21), noise(16, 3));
        let at = |x: usize, y: usize| {
            let (x, y) = (x as f32, y as f32);
            0.5 + (fine(x, y) - 0.5) * 0.22 + (finer(x, y) - 0.5) * 0.24 + (coarse(x, y) - 0.5) * 0.08
        };
        // smaller than its own size it takes means first, or it would flicker
        let side = if k < 1.0 { ((256.0 * k).round() as usize).max(1) } else { 256 };
        let px = Grid { w: side, h: side }.map(|x, y, _| {
            let span = |v: usize| v * 256 / side..((v + 1) * 256 / side).max(v * 256 / side + 1);
            let n = span(x).len() * span(y).len();
            span(y).flat_map(|y| span(x).map(move |x| (x, y))).map(|(x, y)| at(x, y)).sum::<f32>() / n as f32
        });
        Self { k, side, px }
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        let f = self.side as f32 / (256.0 * self.k);
        let (u, v) = (x * f - 0.5, y * f - 0.5);
        let n = self.side as i32;
        let at = |x: i32, y: i32| self.px[y.rem_euclid(n) as usize * self.side + x.rem_euclid(n) as usize];
        let (ix, iy) = (u.floor(), v.floor());
        let (x, y) = (ix as i32, iy as i32);
        mix(mix(at(x, y), at(x + 1, y), u - ix), mix(at(x, y + 1), at(x + 1, y + 1), u - ix), v - iy)
    }
}

/// The effects from the lowest to the topmost, by where they lie.
#[derive(Default)]
struct Parts {
    under: Vec<Part>,
    within: Vec<Part>,
    on: Vec<Part>,
}

fn parts(shape: &Shape, fx: &Effects) -> Parts {
    let mut p = Parts::default();
    p.under.extend(fx.drop_shadows.iter().rev().map(|s| shape.shadow(s, false)));
    p.under.extend(fx.outer_glow.iter().map(|g| shape.glow(g, false)));
    let full = || if shape.cut { shape.cover.to_vec() } else { vec![1.0; shape.cover.len()] };
    if let Some(g) = &fx.gradient {
        p.within.push(Part { cover: full(), paint: shape.gradient(g, shape.bounds), blend: Blend::Normal, opacity: 1.0 });
    }
    if let Some(c) = fx.color {
        p.within.push(Part { cover: full(), paint: Paint::Flat(c), blend: Blend::Normal, opacity: 1.0 });
    }
    p.within.extend(fx.satin.iter().map(|s| shape.satin(s)));
    p.within.extend(fx.inner_glow.iter().map(|g| shape.glow(g, true)));
    p.within.extend(fx.inner_shadow.iter().map(|s| shape.shadow(s, true)));
    for s in fx.strokes.iter().rev().filter(|s| s.size > 0.0) {
        let (under, on) = shape.stroke(s);
        p.under.extend(under);
        p.within.extend(on);
    }
    if let Some(b) = &fx.bevel {
        shape.bevel(b, &fx.strokes, &mut p);
    }
    p
}

/// `from` with its effects.
pub(super) fn styled(from: &Picture, fx: &Effects) -> Picture {
    let grid = from.grid;
    let cut = fx.hollow > 0.0;
    let shape = Shape { grid, cover: &from.cover, distance: signed_distance(&from.cover, grid), bounds: bounds(&from.cover, grid), cut };
    let parts = parts(&shape, fx);
    let out: Vec<V4> = grid.map(|_, _, i| {
        let lay = |c: V4, p: &Part| p.blend.over(c, p.color(i), p.cover[i] * p.opacity);
        let c = parts.under.iter().fold(V4::default(), lay);
        let own = from.color[i];
        let c = if cut {
            let c = Blend::Normal.over(c, own, from.cover[i] * (1.0 - fx.hollow));
            parts.within.iter().fold(c, lay)
        } else {
            let own = parts.within.iter().fold(own, |c, p| {
                let s = p.color(i);
                mix(c, p.blend.on(c, s), p.cover[i] * p.opacity)
            });
            Blend::Normal.over(c, own, from.cover[i])
        };
        parts.on.iter().fold(c, lay)
    });
    Picture { grid, color: grid.map(|_, _, i| out[i].xyz()), cover: grid.map(|_, _, i| out[i].w) }
}
