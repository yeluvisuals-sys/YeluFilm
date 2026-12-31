//! What layer effects need to know about a shape: how far each pixel is from its edge, soft copies, and the curves
//! that shape a slope or a glow.

use rayon::prelude::*;

/// One number per pixel of the area worked on, row by row.
pub(super) type Mask = Vec<f32>;

/// The size of the area worked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Grid {
    pub w: usize,
    pub h: usize,
}

impl Grid {
    /// `f` of every pixel's column, row and place in the list.
    pub(super) fn map<T: Send + Clone + Default>(self, f: impl Fn(usize, usize, usize) -> T + Sync) -> Vec<T> {
        let mut out = vec![T::default(); self.w * self.h];
        out.par_chunks_mut(self.w.max(1)).enumerate().for_each(|(y, row)| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = f(x, y, y * self.w + x);
            }
        });
        out
    }

    const fn turned(self) -> Self {
        Self { w: self.h, h: self.w }
    }
}

/// Rows become columns.
fn turned(a: &[f32], g: Grid) -> Mask {
    g.turned().map(|x, y, _| a[x * g.w + y])
}

/// The mean over `size` pixels along each row, nothing outside. A width with a fraction counts the outer pixels partly.
fn box_rows(a: &[f32], g: Grid, size: f32) -> Mask {
    let r = (size - 1.0) / 2.0;
    let whole = (r + 1e-6).floor();
    let part = (r - whole).max(0.0);
    let n = whole as usize;
    let mut out = vec![0.0; a.len()];
    out.par_chunks_mut(g.w).zip(a.par_chunks(g.w)).for_each(|(out, row)| {
        let at = |x: usize| row.get(x).copied().unwrap_or(0.0);
        let mut sum: f64 = row.iter().take(n + 1).map(|v| f64::from(*v)).sum();
        for (x, o) in out.iter_mut().enumerate() {
            let next = at(x + n + 1);
            let last = if x > n { at(x - n - 1) } else { 0.0 };
            *o = (((sum as f32) + part * (next + last)) / size).clamp(0.0, 1.0);
            sum += f64::from(next) - if x >= n { f64::from(at(x - n)) } else { 0.0 };
        }
    });
    out
}

/// A soft copy whose softness reaches exactly `size` pixels: two box blurs of that width.
pub(super) fn soft(a: Mask, g: Grid, size: f32) -> Mask {
    if size <= 1.001 {
        return a;
    }
    let twice = |a: &[f32], g: Grid| turned(&box_rows(&box_rows(a, g, size), g, size), g);
    twice(&twice(&a, g), g.turned())
}

/// The place in the list of the nearest pixel `seed` holds for; `u32::MAX` when there is none.
pub(super) fn nearest(g: Grid, seed: impl Fn(usize) -> bool) -> Vec<u32> {
    // along the columns: the nearest row with a seed
    let mut rows = vec![u32::MAX; g.w * g.h];
    for i in 0..rows.len() {
        rows[i] = if seed(i) {
            (i / g.w) as u32
        } else if i >= g.w {
            rows[i - g.w]
        } else {
            u32::MAX
        };
    }
    for i in (0..rows.len().saturating_sub(g.w)).rev() {
        let (y, below) = ((i / g.w) as u32, rows[i + g.w]);
        if below != u32::MAX && (rows[i] == u32::MAX || below.abs_diff(y) < rows[i].abs_diff(y)) {
            rows[i] = below;
        }
    }
    // along the rows: which column's distance wins where, as the lowest of parabolas
    let mut out = vec![u32::MAX; g.w * g.h];
    out.par_chunks_mut(g.w).zip(rows.par_chunks(g.w)).enumerate().for_each(|(y, (out, rows))| {
        let mut low: Vec<(usize, f64, f64)> = Vec::new();
        for (x, row) in rows.iter().enumerate().filter(|(_, r)| **r != u32::MAX) {
            let up = f64::from(row.abs_diff(y as u32));
            let height = up * up + (x * x) as f64;
            let mut from = f64::NEG_INFINITY;
            while let Some((x0, h0, from0)) = low.last() {
                from = (height - h0) / (2.0 * (x as f64 - *x0 as f64));
                if from > *from0 {
                    break;
                }
                low.pop();
                from = f64::NEG_INFINITY;
            }
            low.push((x, height, from));
        }
        let mut k = 0;
        for (x, o) in out.iter_mut().enumerate() {
            while low.get(k + 1).is_some_and(|n| n.2 < x as f64) {
                k += 1;
            }
            if let Some((from, ..)) = low.get(k) {
                *o = rows[*from] * g.w as u32 + *from as u32;
            }
        }
    });
    out
}

/// How far a straight edge with this direction is from a pixel's middle when it fills `a` of the pixel.
fn edge_at(nx: f32, ny: f32, a: f32) -> f32 {
    let (nx, ny) = (nx.abs(), ny.abs());
    let p = if nx.max(ny) > 0.0 { nx.max(ny) } else { 1.0 };
    let q = nx.min(ny);
    let corner = q / p / 2.0;
    if a < corner {
        0.5 * (p + q) - (2.0 * p * q * a).sqrt()
    } else if a < 1.0 - corner {
        (0.5 - a) * p
    } else {
        -0.5 * (p + q) + (2.0 * p * q * (1.0 - a)).sqrt()
    }
}

/// A point on the edge and the direction outward there.
#[derive(Clone, Copy, Default)]
struct EdgePoint {
    x: f32,
    y: f32,
    nx: f32,
    ny: f32,
}

/// The edge next to a covered pixel, `None` for a pixel that isn't at the edge. The soft pixels say where it runs.
fn edge_point(a: &[f32], g: Grid, x: usize, y: usize) -> Option<EdgePoint> {
    let at = |dx: isize, dy: isize| {
        let (x, y) = (x as isize + dx, y as isize + dy);
        if x < 0 || y < 0 || x >= g.w as isize || y >= g.h as isize { 0.0 } else { a[y as usize * g.w + x as usize] }
    };
    let here = at(0, 0);
    let (l, r, u, d) = (at(-1, 0), at(1, 0), at(0, -1), at(0, 1));
    if here < 0.5 || [l, r, u, d].iter().all(|v| *v >= 0.5) {
        return None;
    }
    let (lu, ru, ld, rd) = (at(-1, -1), at(1, -1), at(-1, 1), at(1, 1));
    let (nx, ny) = (lu + 2.0 * l + ld - ru - 2.0 * r - rd, lu + 2.0 * u + ru - ld - 2.0 * d - rd);
    let m = nx.hypot(ny);
    let (nx, ny) = if m < 1e-3 { (0.0, 0.0) } else { (nx / m, ny / m) };
    // when this pixel is nearly full, its soft neighbour knows better where the edge is
    let big = if m < 1e-3 { 1.0 } else { nx.abs().max(ny.abs()) };
    let low = match (nx.abs() > ny.abs(), nx > 0.0, ny > 0.0) {
        (true, true, _) => r,
        (true, false, _) => l,
        (false, _, true) => d,
        (false, _, false) => u,
    };
    let o = if here > 0.9 && low < 0.5 { big - edge_at(nx, ny, low) } else { -edge_at(nx, ny, here) };
    Some(EdgePoint { x: x as f32 + nx * o, y: y as f32 + ny * o, nx, ny })
}

/// The distance of every pixel to the shape's edge: above zero inside, below zero outside.
pub(super) fn signed_distance(a: &[f32], g: Grid) -> Mask {
    let points = g.map(|x, y, _| edge_point(a, g, x, y));
    let near = nearest(g, |i| points[i].is_some());
    g.map(|x, y, i| {
        let inside = a[i] >= 0.5;
        let mut sign = if inside { 1.0 } else { -1.0 };
        let mut best = 1e9f32;
        let around = [
            Some(i),
            (x > 0).then(|| i.wrapping_sub(1)),
            (x + 1 < g.w).then_some(i + 1),
            (y > 0).then(|| i.wrapping_sub(g.w)),
            (y + 1 < g.h).then_some(i + g.w),
        ];
        for p in around.into_iter().flatten().filter_map(|j| points.get(near[j] as usize).copied().flatten()) {
            let (dx, dy) = (x as f32 - p.x, y as f32 - p.y);
            let mut e = dx.hypot(dy);
            // close by, measure square to the edge as long as the point is straight across
            if e < 3.0 && (dx * p.ny - dy * p.nx).abs() < 0.8 {
                let out = dx * p.nx + dy * p.ny;
                e = out.abs();
                if e < best && e < 0.75 {
                    sign = if out > 0.0 { -1.0 } else { 1.0 };
                }
            }
            best = best.min(e);
        }
        sign * best
    })
}

/// A copy moved by whole pixels, empty where nothing came from.
pub(super) fn moved(a: &[f32], g: Grid, by: (f32, f32)) -> Mask {
    let (dx, dy) = (by.0.round() as isize, by.1.round() as isize);
    g.map(|x, y, _| {
        let (x, y) = (x as isize - dx, y as isize - dy);
        if x < 0 || y < 0 || x >= g.w as isize || y >= g.h as isize { 0.0 } else { a[y as usize * g.w + x as usize] }
    })
}

/// How a slope, glow or gloss runs from its start to its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Contour {
    #[default]
    Linear,
    CoveDeep,
    Gaussian,
    Ring,
    RingDouble,
}

type Corner = (f32, f32, bool);
const fn p(x: f32, y: f32) -> Corner {
    (x, y, false)
}
const COVE_DEEP: &[Corner] = &[p(0.0, 0.258), p(0.25, 0.281), p(0.41, 0.312), p(0.565, 0.426), p(0.69, 0.665), p(0.77, 0.987), (0.8, 1.0, true), p(1.0, 1.0)];
const GAUSSIAN: &[Corner] = &[p(0.0, 0.0), p(0.314, 0.254), p(0.361, 0.363), p(0.706, 0.893), p(1.0, 1.0)];
const RING: &[Corner] = &[
    p(0.0, 0.0),
    p(0.141, 0.482),
    p(0.22, 0.81),
    p(0.314, 0.998),
    p(0.361, 0.962),
    p(0.518, 0.484),
    p(0.565, 0.302),
    p(0.659, 0.065),
    p(0.72, 0.02),
    p(0.784, 0.093),
    p(0.878, 0.405),
    p(1.0, 1.0),
];
const RING_DOUBLE: &[Corner] =
    &[p(0.0, 0.0), p(0.128, 0.29), p(0.25, 0.861), p(0.375, 0.733), p(0.5, 0.0), p(0.628, 0.685), p(0.75, 0.792), p(0.875, 0.005), p(1.0, 1.0)];

/// Steps in a contour's table.
const STEPS: usize = 1024;

/// A contour worked out in steps.
pub(super) struct Table(Vec<f32>);

/// The second derivative of a natural spline at each point.
fn bends(p: &[Corner]) -> Vec<f32> {
    let n = p.len();
    let mut m = vec![0.0; n];
    let (mut c, mut d) = (vec![0.0; n], vec![0.0; n]);
    for i in 1..n.saturating_sub(1) {
        let (h0, h1) = (p[i].0 - p[i - 1].0, p[i + 1].0 - p[i].0);
        let r = 6.0 * ((p[i + 1].1 - p[i].1) / h1 - (p[i].1 - p[i - 1].1) / h0);
        let w = 2.0 * (h0 + h1) - h0 * c[i - 1];
        c[i] = h1 / w;
        d[i] = (r - h0 * d[i - 1]) / w;
    }
    for i in (1..n.saturating_sub(1)).rev() {
        m[i] = d[i] - c[i] * m[i + 1];
    }
    m
}

impl Contour {
    /// `None` for the straight one, which changes nothing.
    pub(super) fn table(self) -> Option<Table> {
        let points = match self {
            Self::Linear => return None,
            Self::CoveDeep => COVE_DEEP,
            Self::Gaussian => GAUSSIAN,
            Self::Ring => RING,
            Self::RingDouble => RING_DOUBLE,
        };
        // each part between two corners is a curve of its own
        let mut parts: Vec<(&[Corner], Vec<f32>)> = Vec::new();
        let mut from = 0;
        for i in 1..points.len() {
            if i + 1 == points.len() || points[i].2 {
                let part = &points[from..=i];
                parts.push((part, bends(part)));
                from = i;
            }
        }
        let at = |x: f32| {
            let (part, m) = parts.iter().find(|(p, _)| p.last().is_some_and(|l| x <= l.0)).or(parts.last())?;
            let k = part.windows(2).position(|w| x <= w[1].0)?;
            let h = part[k + 1].0 - part[k].0;
            let b = (x - part[k].0) / h;
            let a = 1.0 - b;
            Some(a * part[k].1 + b * part[k + 1].1 + ((a * a * a - a) * m[k] + (b * b * b - b) * m[k + 1]) * h * h / 6.0)
        };
        Some(Table((0..=STEPS).map(|i| at(i as f32 / STEPS as f32).unwrap_or(1.0).clamp(0.0, 1.0)).collect()))
    }
}

impl Table {
    /// Read from its end, as the difference from its last value: how satin uses a contour.
    pub(super) fn reversed(&self) -> Self {
        let last = self.0.last().copied().unwrap_or(1.0);
        Self(self.0.iter().rev().map(|v| (v - last).abs()).collect())
    }

    fn at(&self, v: f32) -> f32 {
        let x = v.clamp(0.0, 1.0) * STEPS as f32;
        let i = (x as usize).min(STEPS - 1);
        self.0[i] + (self.0[i + 1] - self.0[i]) * (x - i as f32)
    }

    /// Puts every value through the curve. With `smooth` a pixel takes the mean of the piece of curve that falls within
    /// it, so steep curves get no jagged lines.
    pub(super) fn apply(&self, a: &[f32], g: Grid, smooth: bool) -> Mask {
        let mut sums = vec![0.0f64];
        for v in &self.0 {
            sums.push(sums.last().copied().unwrap_or(0.0) + f64::from(*v));
        }
        g.map(|x, y, i| {
            let v = a[i].clamp(0.0, 1.0);
            if !smooth {
                return self.at(v);
            }
            let near = |on: bool, j: usize| if on { a[j].clamp(0.0, 1.0) } else { v };
            let across = near(x + 1 < g.w, i + 1) - near(x > 0, i.wrapping_sub(1));
            let down = near(y + 1 < g.h, i + g.w) - near(y > 0, i.wrapping_sub(g.w));
            let half = (across.abs().max(down.abs()) / 4.0).min(0.5);
            let n = STEPS as f32;
            if half * n < 1.0 {
                return self.at(v);
            }
            let (lo, hi) = (((v - half) * n).round().max(0.0) as usize, ((v + half) * n).round().min(n) as usize);
            ((sums[hi + 1] - sums[lo]) / (hi + 1 - lo) as f64) as f32
        })
    }
}
