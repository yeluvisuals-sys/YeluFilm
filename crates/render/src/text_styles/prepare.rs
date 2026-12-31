//! The helper pictures of a text style: the distance to the content's edge, blurs, the bulge of a balloon and smaller
//! copies.

use filmcraft_project::effect::text_styles::Family;

use super::art::{Art, Plane};
use super::math::{V2, V4, exp, float, length, sat1, v2};

/// The longest side of each helper picture.
const DISTANCE_MAX: f32 = 2048.0;
const SOFT_MAX: f32 = 640.0;
const SMALL_MAX: f32 = 1536.0;
const BULGE_MAX: f32 = 512.0;
/// No edge anywhere near.
const FAR: f32 = 30_000.0;

/// How many pixels one pixel of a helper picture of at most `max` covers, and its size.
fn fit(size: V2, max: f32) -> (f32, usize, usize) {
    let k = (size.x.max(size.y) / max).max(1.0);
    (k, (size.x / k).ceil().max(1.0) as usize, (size.y / k).ceil().max(1.0) as usize)
}

/// The content made smaller, `k` pixels into one.
fn shrunk(art: &Art, max: f32) -> (f32, Plane<4>) {
    let (k, w, h) = fit(art.size, max);
    let n = k.ceil().clamp(1.0, 8.0) as i32;
    let plane = Plane::from_fn(w, h, |x, y| {
        let mut s = V4::default();
        for j in 0..n {
            for i in 0..n {
                let sub = (v2(float(i), float(j)) + 0.5) / float(n);
                s += art.src((v2(x as f32, y as f32) + sub) * k + art.off);
            }
        }
        let s = s / float(n * n);
        [s.x, s.y, s.z, s.w]
    });
    (k, plane)
}

/// Where the edge runs through a pixel next to it, from the slope of the cover; `None` away from the edge.
fn edge_point(cover: &impl Fn(i32, i32) -> f32, x: i32, y: i32) -> Option<V2> {
    let c = cover(x, y);
    let inside = c >= 0.5;
    let (right, left, below, above) = (cover(x + 1, y), cover(x - 1, y), cover(x, y + 1), cover(x, y - 1));
    if [right, left, below, above].iter().all(|v| (*v >= 0.5) == inside) {
        return None;
    }
    let (a, b, d, e) = (cover(x + 1, y + 1), cover(x - 1, y + 1), cover(x + 1, y - 1), cover(x - 1, y - 1));
    let g = v2(right - left, below - above) + 0.25 * v2(a - b + d - e, a - d + b - e);
    let l = length(g).max(1e-4);
    let o = ((0.5 - c) / (l * 0.33).max(0.25)).clamp(-0.7, 0.7);
    Some(v2(x as f32 + 0.5, y as f32 + 0.5) + g / l * o)
}

/// The distance to the edge of a cover, times `k`, plus `add`: below zero inside. Two sweeps over the picture hand
/// each pixel the nearest edge point its neighbours know.
fn distances(w: usize, h: usize, cover: impl Fn(i32, i32) -> f32 + Sync, k: f32, add: f32) -> Plane<1> {
    let start = Plane::<2>::from_fn(w, h, |x, y| edge_point(&cover, x as i32, y as i32).map_or([f32::INFINITY; 2], |p| [p.x, p.y]));
    let mut near = start.px;
    let (wi, hi) = (w as isize, h as isize);
    let gap = |p: [f32; 2], x: isize, y: isize| {
        let (dx, dy) = (p[0] - x as f32 - 0.5, p[1] - y as f32 - 0.5);
        dx * dx + dy * dy
    };
    let take = |near: &mut Vec<[f32; 2]>, x: isize, y: isize, from: &[(isize, isize)]| {
        let i = (y * wi + x) as usize;
        let mut best = near[i];
        let mut d = gap(best, x, y);
        for (ox, oy) in from {
            let (nx, ny) = (x + ox, y + oy);
            if nx < 0 || ny < 0 || nx >= wi || ny >= hi {
                continue;
            }
            let p = near[(ny * wi + nx) as usize];
            let e = gap(p, x, y);
            if e < d || d.is_nan() {
                (best, d) = (p, e);
            }
        }
        near[i] = best;
    };
    for y in 0..hi {
        for x in 0..wi {
            take(&mut near, x, y, &[(-1, 0), (0, -1), (-1, -1), (1, -1)]);
        }
        for x in (0..wi).rev() {
            take(&mut near, x, y, &[(1, 0)]);
        }
    }
    for y in (0..hi).rev() {
        for x in (0..wi).rev() {
            take(&mut near, x, y, &[(1, 0), (0, 1), (1, 1), (-1, 1)]);
        }
        for x in 0..wi {
            take(&mut near, x, y, &[(-1, 0)]);
        }
    }
    Plane::from_fn(w, h, |x, y| {
        let d = (gap(near[y * w + x], x as isize, y as isize).sqrt() * k).min(FAR);
        let d = if d.is_nan() { FAR } else { d };
        [if cover(x as i32, y as i32) >= 0.5 { -d } else { d } + add]
    })
}

/// Irons out the small steps that would show in reflections.
fn ironed(p: &Plane<1>) -> Plane<1> {
    let mut weights = Vec::with_capacity(25);
    for j in -2..=2 {
        for i in -2..=2 {
            weights.push((i, j, exp(-float(i * i + j * j) * 0.45)));
        }
    }
    let total: f32 = weights.iter().map(|w| w.2).sum();
    Plane::from_fn(p.w, p.h, |x, y| [weights.iter().map(|(i, j, k)| k * p.at(x as i32 + i, y as i32 + j)[0]).sum::<f32>() / total])
}

/// The cover blurred by each of three radii.
fn blurred(cover: &Plane<4>, radii: [f32; 3]) -> Plane<4> {
    let first = Plane::from_fn(cover.w, cover.h, |x, y| [cover.at(x as i32, y as i32)[3]; 4]);
    [(1.0, 0.0), (0.0, 1.0)].iter().fold(first, |from, (dx, dy)| {
        let size = v2(from.w as f32, from.h as f32);
        let taps: Vec<Vec<(f32, f32)>> = radii
            .iter()
            .map(|r| {
                let s = r.max(0.3);
                let gap = (s / 6.0).max(1.0);
                let n = (3.0 * s / gap).ceil() as i32;
                let raw: Vec<(f32, f32)> = (-n..=n).map(|i| float(i) * gap).map(|x| (x, exp(-x * x / (2.0 * s * s)))).collect();
                let sum: f32 = raw.iter().map(|t| t.1).sum();
                raw.into_iter().map(|(x, k)| (x, k / sum)).collect()
            })
            .collect();
        Plane::from_fn(from.w, from.h, |x, y| {
            let p = v2(x as f32 + 0.5, y as f32 + 0.5);
            let mut o = [0.0; 4];
            for (c, taps) in taps.iter().enumerate() {
                o[c] = taps.iter().map(|(at, k)| k * from.sample((p + v2(*dx, *dy) * *at) / size)[c]).sum();
            }
            o
        })
    })
}

/// How far a film over the shape bulges when it is blown up, solved from a coarse grid to a fine one.
fn bulge(art: &Art) -> Plane<1> {
    let (k0, ..) = fit(art.size, BULGE_MAX);
    let long = art.size.x.max(art.size.y);
    let mut steps = Vec::new();
    let mut k = k0;
    while long / k >= 12.0 {
        steps.push(k);
        k *= 2.0;
    }
    let mut film = Plane { w: 1, h: 1, px: vec![[0.0]] };
    for k in steps.into_iter().rev() {
        let (w, h) = ((art.size.x / k).round().max(1.0) as usize, (art.size.y / k).round().max(1.0) as usize);
        let size = v2(w as f32, h as f32);
        let uv = |x: usize, y: usize| v2(x as f32 + 0.5, y as f32 + 0.5) / size;
        let inside: Vec<bool> = Plane::<1>::from_fn(w, h, |x, y| art.sdf.sample(uv(x, y))).px.iter().map(|d| d[0] < 0.0).collect();
        film = Plane::from_fn(w, h, |x, y| if inside[y * w + x] { film.sample(uv(x, y)) } else { [0.0] });
        for _ in 0..48 {
            film = Plane::from_fn(w, h, |x, y| {
                if !inside[y * w + x] {
                    return [0.0];
                }
                let (x, y) = (x as i32, y as i32);
                [(film.at(x + 1, y)[0] + film.at(x - 1, y)[0] + film.at(x, y + 1)[0] + film.at(x, y - 1)[0]) * 0.25 + k * k]
            });
        }
    }
    film
}

/// Fills in the helper pictures of `art` that `family` draws with.
pub(super) fn prepare(art: &mut Art, family: Family) {
    let short = art.unit * 100.0;
    let needs_edge = !matches!(family, Family::Glitch);
    if needs_edge {
        let (k, cover) = shrunk(art, DISTANCE_MAX);
        let sdf = distances(cover.w, cover.h, |x, y| cover.at(x, y)[3], k, 0.0);
        if family == Family::Paper {
            // thicker first, then as much thinner again, which closes what is small
            let grow = art.unit
                * match art.style {
                    0 => 5.0,
                    1 | 4 => 20.0,
                    _ => 11.0,
                };
            art.hull = distances(sdf.w, sdf.h, |x, y| sat1(0.5 - (sdf.at(x, y)[0] - grow) / k), k, grow);
        }
        art.sdf = if family == Family::Solid { ironed(&sdf) } else { sdf };
    }
    if matches!(family, Family::Print | Family::Glitch | Family::Optic | Family::Paper | Family::Liquid) {
        let (_, mut level) = shrunk(art, SMALL_MAX);
        while level.w.max(level.h) > 2 {
            let next = Plane::from_fn((level.w / 2).max(1), (level.h / 2).max(1), |x, y| {
                let (x, y) = (x as i32 * 2, y as i32 * 2);
                let (a, b, c, d) = (level.at(x, y), level.at(x + 1, y), level.at(x, y + 1), level.at(x + 1, y + 1));
                std::array::from_fn(|i| (a[i] + b[i] + c[i] + d[i]) * 0.25)
            });
            art.small.push(std::mem::replace(&mut level, next));
        }
        art.small.push(level);
    }
    let puffed = family == Family::Solid && art.p(4) > 0.0;
    if matches!(family, Family::Neon | Family::Liquid | Family::Optic) || puffed {
        let (k, cover) = shrunk(art, SOFT_MAX);
        let u = art.unit / k;
        let near = if family == Family::Liquid { 0.6 + art.p(2) * 0.055 } else { 2.0 };
        let reach = 1.0 + art.p(2) * 0.16;
        art.blurred = blurred(&cover, [near * u, reach * u * 0.6, reach * u * 1.7]);
        if puffed {
            let film = bulge(art);
            let (w, h) = (art.blurred.w, art.blurred.h);
            let scale = 1.0 / (short * short);
            let film = Plane::<1>::from_fn(w, h, |x, y| film.sample(v2((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)));
            for (p, f) in art.blurred.px.iter_mut().zip(&film.px) {
                p[3] = f[0] * scale;
            }
        }
    }
}
