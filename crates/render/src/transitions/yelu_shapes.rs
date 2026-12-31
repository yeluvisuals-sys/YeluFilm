//! YeluFilm's own paper, paint and shape transitions.

use super::yelu_camera::ragged;
use super::{Tx, bell, ease_in_out, ease_out, fbm, hash, mix, over, paint, scale4, smoothstep, vnoise};
use crate::image::Image;

/// Position along the direction of travel (0..1, 0 where the next shot appears first) and across
/// it (in frame heights).
fn along(t: &Tx, x: f32, y: f32) -> (f32, f32) {
    let (dx, dy) = t.dir();
    let s = (x * dx + y * dy) / t.travel() + if dx + dy < 0.0 { 1.0 } else { 0.0 };
    (s, (x * dy.abs() + y * dx.abs()) / t.hf)
}

/// Progress of one piece among many: piece at `place` (0..1) starts later the larger `stagger`.
fn turn_of(p: f32, place: f32, stagger: f32) -> f32 {
    let s = stagger.clamp(0.0, 0.9);
    ((p - place * s) / (1.0 - s)).clamp(0.0, 1.0)
}

/// Distance outside a rounded box of half size (hw, hh), below 0 inside.
fn rounded(x: f32, y: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.min(hw).min(hh).max(0.0);
    let (qx, qy) = (x.abs() - hw + r, y.abs() - hh + r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn far_from(t: &Tx, c: (f32, f32)) -> f32 {
    let (x, y) = (c.0.max(t.wf - c.0), c.1.max(t.hf - c.1));
    (x * x + y * y).sqrt().max(1.0)
}

pub(super) fn apply(id: &str, t: &Tx) -> Option<Image> {
    paper(id, t).or_else(|| shapes(id, t))
}

fn paper(id: &str, t: &Tx) -> Option<Image> {
    let p = t.p;
    let seed = t.seed();
    let u = t.unit().max(1e-3);
    Some(match id {
        "torn_paper" => {
            let rough = t.frac("roughness") * 0.16;
            let edge = t.px("edge") / t.travel();
            let shade = t.frac("shadow");
            let margin = rough * 1.6 + edge * 1.5 + 0.03;
            let front = -margin + p * (1.0 + 2.0 * margin);
            paint(t.w, t.h, |x, y| {
                let (s, across) = along(t, x, y);
                let tear = front + ragged(across, seed) * rough;
                // the white core of the paper shows in a band of uneven width
                let core = tear + edge * (0.35 + 1.1 * vnoise(across * 9.0, 0.5, seed ^ 0x31));
                let px = t.travel();
                let paper = 0.82 + 0.16 * fbm(x / u / 14.0, y / u / 14.0, seed ^ 9);
                let mut c = t.pa(x, y);
                c = mix(c, [paper, paper, paper * 0.97, 1.0], cover((s - core) * px));
                // the next shot lies underneath, in the shadow of the sheet
                let under = 1.0 - 0.75 * shade * (1.0 - smoothstep(0.0, 0.05, tear - s));
                let b = t.pb(x, y);
                mix(c, [b[0] * under, b[1] * under, b[2] * under, b[3]], cover((s - tear) * px))
            })
        }
        "ink_spread" => {
            let n = t.num("drops").round().max(1.0) as i32;
            let rough = 0.15 + t.frac("roughness") * 0.6;
            let ink = t.color("color");
            let edge = t.frac("edge") * 0.25 + 1e-3;
            let drops: Vec<(f32, f32, f32)> =
                (0..n).map(|i| (hash(i, 0, seed) * t.wf, hash(i, 1, seed) * t.hf, if i == 0 { 0.0 } else { hash(i, 2, seed) * 0.45 })).collect();
            let reach = t.wf.max(t.hf);
            let top = 0.72 + rough * 0.8 + edge;
            // every drop starts as a point, so the first frame has no ink yet
            let grown = ease_in_out(p) * 0.35 + p * 0.65;
            paint(t.w, t.h, |x, y| {
                let near = drops.iter().map(|(cx, cy, late)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / reach + late).fold(f32::MAX, f32::min);
                let d = near + fbm(x / t.hf * 5.0, y / t.hf * 5.0, seed ^ 0x55) * rough + 0.04 * vnoise(x / u / 5.0, y / u / 5.0, seed ^ 3);
                let line = grown * top;
                let wet = smoothstep(d - 0.012, d + 0.012, line);
                let dry = smoothstep(d + edge * 0.35, d + edge, line);
                let c = mix(t.pa(x, y), ink, wet);
                mix(c, t.pb(x, y), dry)
            })
        }
        "brush_paint" => {
            let n = t.num("strokes").round().max(1.0);
            let rough = t.frac("roughness");
            let (sn, cs) = t.num("angle").to_radians().sin_cos();
            // the turned grid of strokes covers the whole frame
            let (wide, high) = (t.wf * cs.abs() + t.hf * sn.abs(), t.hf * cs.abs() + t.wf * sn.abs());
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - t.wf / 2.0, y - t.hf / 2.0);
                let (gx, gy) = ((rx * cs + ry * sn) / wide + 0.5, (ry * cs - rx * sn) / high + 0.5);
                let row = gy * n + (vnoise(gx * 5.0, 0.5, seed) - 0.5) * 0.5 * rough;
                // a stroke also covers a part of the one above it
                let stroke = |i: f32| {
                    if i < 0.0 || i >= n {
                        return 0.0;
                    }
                    let q = (p * (n + 1.4) - i) / 2.4;
                    let g = if i as i32 % 2 == 0 { gx } else { 1.0 - gx };
                    let hair = vnoise(gy * high / u / 5.0, i, seed ^ 0x1234);
                    let tip = q * (1.25 + 0.45 * rough) - 0.02 - hair * 0.4 * rough;
                    let dry = fbm(gx * 30.0, gy * high / u / 6.0, seed ^ 0x99) * rough * smoothstep(tip - 0.35, tip, g);
                    smoothstep(g, g + 0.012, tip) * (1.0 - smoothstep(0.45, 0.6, dry))
                };
                let i = row.floor().clamp(0.0, n - 1.0);
                let k = stroke(i).max(if row - i < 0.12 { stroke(i - 1.0) } else { 0.0 });
                mix(t.pa(x, y), t.pb(x, y), k)
            })
        }
        "paint_wave" => {
            let k = t.frac("waves") * 0.16;
            let cols = [t.color("color1"), t.color("color2"), t.color("color3")];
            let margin = k * 1.3 + 0.01;
            let front = |late: f32| {
                let q = ease_in_out(((p - late) / 0.64).clamp(0.0, 1.0));
                -margin + q * (1.0 + 2.0 * margin)
            };
            let fronts = [front(0.0), front(0.12), front(0.24), front(0.36)];
            paint(t.w, t.h, |x, y| {
                let (s, across) = along(t, x, y);
                let mut c = t.pa(x, y);
                for (i, f) in fronts.iter().enumerate() {
                    let w = i as f32;
                    let line = f + k * ((across * (4.2 + w * 0.7) + p * 5.0 + w * 1.9).sin() + 0.3 * (across * 9.0 - p * 7.0 + w).sin());
                    let layer = if i < 3 { cols[i] } else { t.pb(x, y) };
                    c = mix(c, layer, cover((s - line) * t.travel()));
                }
                c
            })
        }
        "picture_melt" => {
            let n = t.num("columns").round().max(1.0);
            let vary = t.frac("variation");
            paint(t.w, t.h, |x, y| {
                let col = (x / t.wf * n).floor();
                // neighbours melt at nearly the same time, a few run ahead
                let late = (vnoise(col * 0.35, 0.5, seed) * 0.7 + hash(col as i32, 1, seed) * 0.3) * vary * 0.6;
                let q = turn_of(p, 1.0, late);
                let drop = q * q * 1.15 * t.hf;
                if y < drop {
                    return t.pb(x, y);
                }
                // stretched as it runs down
                let sy = (y - drop) / (1.0 + 0.5 * q * (1.0 - y / t.hf));
                t.a.sample_bilinear_clamped(x, sy)
            })
        }
        _ => return None,
    })
}

fn shapes(id: &str, t: &Tx) -> Option<Image> {
    let p = t.p;
    let seed = t.seed();
    Some(match id {
        "color_bars" => {
            let n = t.num("bars").round().max(1.0);
            let stagger = t.frac("stagger") * 0.7;
            let (c1, c2) = (t.color("color1"), t.color("color2"));
            let across_len = t.wf * t.hf / t.travel() / t.hf;
            paint(t.w, t.h, |x, y| {
                let (s, across) = along(t, x, y);
                let i = (across / across_len * n).floor().clamp(0.0, n - 1.0);
                let q = turn_of(p, if n > 1.0 { i / (n - 1.0) } else { 0.0 }, stagger);
                // a bar runs in over the old shot and out again off the new one
                let head = ease_in_out((q * 1.7).min(1.0)) * 1.002 - 0.001;
                let tail = ease_in_out(((q - 0.41) * 1.7).clamp(0.0, 1.0)) * 1.002 - 0.001;
                let bar = if i as i32 % 2 == 0 { c1 } else { c2 };
                let c = mix(t.pa(x, y), bar, cover((s - head) * t.travel()));
                mix(c, t.pb(x, y), cover((s - tail) * t.travel()))
            })
        }
        "color_rings" => {
            let c = t.center();
            let gap = 0.05 + t.frac("spacing") * 0.3;
            let r = |late: f32| ease_in_out(((p - late) / (1.0 - 2.0 * gap)).clamp(0.0, 1.0)) * (far_from(t, c) + 1.0);
            let layers = [(r(0.0), Some(t.color("color1"))), (r(gap), Some(t.color("color2"))), (r(2.0 * gap), None)];
            paint(t.w, t.h, |x, y| {
                let d = ((x - c.0).powi(2) + (y - c.1).powi(2)).sqrt();
                layers.iter().fold(t.pa(x, y), |acc, (r, col)| if *r <= 0.0 { acc } else { mix(acc, col.unwrap_or_else(|| t.pb(x, y)), cover(d - r)) })
            })
        }
        "honeycomb" => {
            let size = t.px("size").max(4.0) / 2.0;
            let c = t.center();
            let far = far_from(t, c) + size;
            let stagger = t.frac("stagger") * 0.85;
            let step = (size * 3f32.sqrt(), size * 1.5);
            paint(t.w, t.h, |x, y| {
                // the nearest of the hexagon centres around this point
                let row = ((y - c.1) / step.1).round();
                let mut best = (f32::MAX, 0.0, 0.0);
                for r in [row - 1.0, row, row + 1.0] {
                    let odd = if r.rem_euclid(2.0) == 1.0 { 0.5 } else { 0.0 };
                    let col = ((x - c.0) / step.0 - odd).round() + odd;
                    let (hx, hy) = (col * step.0, r * step.1);
                    let d = (x - c.0 - hx).powi(2) + (y - c.1 - hy).powi(2);
                    if d < best.0 {
                        best = (d, hx, hy);
                    }
                }
                let (hx, hy) = (best.1, best.2);
                let q = ease_out(turn_of(p, (hx * hx + hy * hy).sqrt() / far, stagger));
                let (qx, qy) = ((x - c.0 - hx).abs(), (y - c.1 - hy).abs());
                let inner = size * 3f32.sqrt() / 2.0;
                let d = qx.max(qx * 0.5 + qy * 0.866_025_4) - (inner + 1.0) * q;
                mix(t.pa(x, y), t.pb(x, y), if q <= 0.0 { 0.0 } else { cover(d) })
            })
        }
        "tile_grow" => {
            let n = t.num("columns").round().max(1.0);
            let cell = t.wf / n;
            let rows = (t.hf / cell).ceil().max(1.0);
            let round = t.frac("round");
            let (dx, dy) = t.dir();
            let stagger = t.frac("stagger") * 0.85;
            paint(t.w, t.h, |x, y| {
                let (i, j) = ((x / cell).floor().min(n - 1.0), (y / cell).floor());
                let (u, v) = (i / (n - 1.0).max(1.0), j / (rows - 1.0).max(1.0));
                // diagonal: mostly along the direction, a little across it
                let main = u * dx.abs() + v * dy.abs();
                let main = if dx + dy < 0.0 { 1.0 - main } else { main };
                let place = main * 0.7 + (u * dy.abs() + v * dx.abs()) * 0.3;
                let q = ease_out(turn_of(p, place, stagger));
                let half = (cell / 2.0 + 0.5) * q;
                // corners turn square as the tiles meet
                let d = rounded(x - (i + 0.5) * cell, y - (j + 0.5) * cell, half, half, half * round * (1.0 - q));
                mix(t.pa(x, y), t.pb(x, y), if q <= 0.0 { 0.0 } else { cover(d) })
            })
        }
        "spiral_wipe" => {
            let c = t.center();
            let turns = t.num("turns").round().max(1.0);
            let spin = if t.choice("spin") == 0 { 1.0 } else { -1.0 };
            let far = far_from(t, c);
            let soft = 0.004 + t.frac("softness") * 0.3;
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - c.0, y - c.1);
                let a = (spin * ry.atan2(rx) / std::f32::consts::TAU + 0.25).rem_euclid(1.0);
                let ring = (rx * rx + ry * ry).sqrt() / far * turns;
                // the arm winds outwards: one turn further is one ring further
                let at = ((ring - a).ceil().max(0.0) + a) / (turns + 1.0);
                mix(t.pa(x, y), t.pb(x, y), 1.0 - smoothstep(p * (1.0 + soft) - soft, p * (1.0 + soft), at))
            })
        }
        "zigzag_wipe" => {
            let n = t.num("teeth").round().max(1.0);
            let depth = t.frac("depth") * 0.6;
            let band = t.px("band") / t.travel();
            let col = t.color("color");
            let across_len = t.wf / t.travel();
            let front = -depth + p * (1.0 + band + depth);
            paint(t.w, t.h, |x, y| {
                let (s, across) = along(t, x, y);
                let tooth = 1.0 - (2.0 * (across / across_len.max(1e-3) * n).fract() - 1.0).abs();
                let line = front + tooth * depth;
                let c = mix(t.pa(x, y), col, cover((s - line) * t.travel()));
                mix(c, t.pb(x, y), cover((s - line + band) * t.travel()))
            })
        }
        "falling_tiles" => {
            let n = t.num("columns").round().max(1.0);
            let cell = t.wf / n;
            let rows = (t.hf / cell).ceil().max(1.0) as i32;
            let vary = t.frac("variation");
            paint(t.w, t.h, |x, y| {
                let i = (x / cell).floor().min(n - 1.0);
                // the lowest tiles go first; the one in front is the one that fell furthest
                for j in 0..rows {
                    let place = 1.0 - (j as f32 + 0.5) / rows as f32;
                    let late = (place * (1.0 - vary) + hash(i as i32, j, seed) * vary) * 0.55;
                    let q = ((p - late) / 0.45).clamp(0.0, 1.0);
                    let sy = y - q * q * (t.hf + cell) * 1.02;
                    if sy >= 0.0 && (sy / cell).floor() as i32 == j {
                        return scale_rgb(t.pa(x, sy), 1.0 - 0.45 * smoothstep(0.0, 0.25, q));
                    }
                }
                t.pb(x, y)
            })
        }
        "card_swipe" => {
            let (dx, dy) = t.dir();
            let small = t.frac("size").clamp(0.1, 1.0);
            let r = t.px("radius");
            let back = t.color("color");
            let lift = smoothstep(0.0, 0.3, p) * (1.0 - smoothstep(0.7, 1.0, p));
            let size = 1.0 - (1.0 - small) * lift;
            let slide = ease_in_out(((p - 0.12) / 0.76).clamp(0.0, 1.0)) * 1.06;
            let card = |img: &Image, off: f32, x: f32, y: f32| {
                let (rx, ry) = (x - t.wf / 2.0 - dx * off * t.wf, y - t.hf / 2.0 - dy * off * t.hf);
                let k = cover(rounded(rx, ry, t.wf / 2.0 * size + 1.0, t.hf / 2.0 * size + 1.0, r * lift));
                if k <= 0.0 { [0.0; 4] } else { scale4(img.sample_bilinear_clamped(rx / size + t.wf / 2.0, ry / size + t.hf / 2.0), k) }
            };
            paint(t.w, t.h, |x, y| {
                let mut c = scale4(back, smoothstep(0.0, 0.1, p) * (1.0 - smoothstep(0.9, 1.0, p)));
                if slide < 1.06 {
                    c = over(c, card(t.a, slide, x, y));
                }
                over(c, card(t.b, slide - 1.06, x, y))
            })
        }
        "stage_curtain" => {
            let col = t.color("color");
            let folds = t.num("folds").round().max(1.0);
            let shade = t.frac("shade");
            // closes quickly, hangs still for a moment and opens on the next shot
            let shut = (1.0 - ease_in_out((((p - 0.5).abs() - 0.06) / 0.44).clamp(0.0, 1.0))) * 1.005;
            let src = if p < 0.5 { t.a } else { t.b };
            paint(t.w, t.h, |x, y| {
                let half = t.wf / 2.0;
                let from = if x < half { x } else { t.wf - x };
                // the hem swings behind
                let edge = half * shut + (half * 0.05 * (y / t.hf).powi(2) * bell(shut.min(1.0)));
                let k = if shut <= 0.0 { 0.0 } else { cover(from - edge) };
                let c = src.get_clamped(x as isize, y as isize);
                if k <= 0.0 {
                    return c;
                }
                let at = from / edge.max(1.0);
                let wave = (at * folds * std::f32::consts::TAU + (y / t.hf) * 0.9 * (at * 7.0).sin()).cos() * 0.5 + 0.5;
                let cloth = (1.0 - shade * 0.9 * wave) * (0.92 + 0.16 * vnoise(x / 3.0, y / 9.0, 4)) * (1.0 - 0.35 * shade * (y / t.hf));
                mix(c, [col[0] * cloth, col[1] * cloth, col[2] * cloth, 1.0], k)
            })
        }
        "speed_lines" => {
            let (c1, c2) = (t.color("color1"), t.color("color2"));
            let n = t.num("lines").round().max(1.0);
            let c = t.center();
            let far = far_from(t, c);
            let src = if p < 0.5 { t.a } else { t.b };
            let env = bell(p).powi(2);
            // new lines about every twelfth of the way
            let beat = seed.wrapping_add((p * 12.0) as u32 * 131);
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - c.0, y - c.1);
                let r = (rx * rx + ry * ry).sqrt() / far;
                let a = (ry.atan2(rx) / std::f32::consts::TAU + 0.5) * n;
                let i = a.floor();
                let (h, dark) = (hash(i as i32, 0, beat), hash(i as i32, 1, beat) < 0.45);
                // wedges point at the centre and close over it at the cut
                let open = (1.0 - env) * (0.55 + 0.75 * h) + 0.02 * (1.0 - env);
                let slim = ((a - i - 0.5).abs() * 2.0) * (1.0 - env);
                let k = if env <= 0.0 { 0.0 } else { smoothstep(open + slim * 0.6, open + slim * 0.6 + 0.02, r + env * 0.05) };
                mix(src.get_clamped(x as isize, y as isize), if dark { c2 } else { c1 }, k)
            })
        }
        _ => return None,
    })
}

fn scale_rgb(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}
