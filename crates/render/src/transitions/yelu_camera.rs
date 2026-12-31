//! YeluFilm's own transitions that act like a camera: moves that hide the cut in their fastest
//! moment, a blinking eye and a closing shutter.

use super::{Tx, bell, ease_in, ease_out, fbm, hash, mix, paint, scale4, shutter, smoothstep, vnoise};
use crate::image::Image;

pub(super) fn apply(id: &str, t: &Tx) -> Option<Image> {
    let p = t.p;
    let centre = (t.wf / 2.0, t.hf / 2.0);
    // 0 at the ends and 1 at the cut, fastest at the cut
    let rush = |q: f32| if q < 0.5 { ease_in(2.0 * q) } else { 1.0 - ease_out(2.0 * q - 1.0) };
    Some(match id {
        "shake_cut" => {
            let k = t.frac("amount") * 0.16;
            let seed = t.seed();
            let n = |q: f32, c: u32| (vnoise(q * 16.0, c as f32 * 3.7, seed.wrapping_add(c)) - 0.5) * 2.0;
            camera(t, centre, 0.5, &|q| {
                let e = bell(q) * k;
                Pose { zoom: 1.0 + e, turn: n(q, 2) * e * 0.8, dx: n(q, 0) * e * t.wf, dy: n(q, 1) * e * t.hf }
            })
        }
        "zoom_through" => {
            let far = (t.frac("zoom")).max(1.0);
            let way = if t.choice("way") == 0 { 1.0 } else { -1.0 };
            camera(t, t.center(), 0.5, &|q| {
                let side = if q < 0.5 { way } else { -way };
                Pose { zoom: far.powf(side * rush(q)), ..Pose::REST }
            })
        }
        "spiral_zoom" => {
            let far = (t.frac("zoom")).max(1.0);
            let turn = t.num("rotation").to_radians() / 2.0 * if t.choice("spin") == 0 { 1.0 } else { -1.0 };
            camera(t, centre, 0.5, &|q| {
                let side = if q < 0.5 { 1.0 } else { -1.0 };
                Pose { zoom: far.powf(side * rush(q)), turn: side * turn * rush(q), ..Pose::REST }
            })
        }
        "punch_in" => {
            let steps = t.num("steps").round().max(1.0);
            let k = t.frac("amount");
            const CUT: f32 = 0.7;
            camera(t, t.center(), CUT, &|q| {
                if q < CUT {
                    // each punch moves quickly at the start of its beat and then holds
                    let at = q / CUT * steps;
                    return Pose { zoom: 1.0 + k * (at.floor() + smoothstep(0.0, 0.35, at.fract())), ..Pose::REST };
                }
                Pose { zoom: 1.0 + k * (1.0 - ease_out((q - CUT) / (1.0 - CUT))), ..Pose::REST }
            })
        }
        "fly_over" => {
            let (s, c) = t.num("angle").to_radians().sin_cos();
            let far = t.num("distance") * t.wf.min(t.hf);
            let out = t.frac("zoom").clamp(0.0, 0.8);
            camera(t, centre, 0.5, &|q| {
                let side = if q < 0.5 { -1.0 } else { 1.0 };
                Pose { zoom: 1.0 - out * bell(q), turn: 0.0, dx: side * far * c * rush(q), dy: side * far * s * rush(q) }
            })
        }
        "lens_bulge" => {
            let e = rush(p);
            let k = t.frac("amount") * 3.0 * e;
            let split = t.frac("split") * e * 0.5;
            let src = if p < 0.5 { t.a } else { t.b };
            let far = (centre.0 * centre.0 + centre.1 * centre.1).sqrt().max(1.0);
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - centre.0, y - centre.1);
                let r = ((rx * rx + ry * ry).sqrt() / far).min(1.0);
                let at = |extra: f32| {
                    // the middle grows at most 1 + k times
                    let g = 1.0 - (k + extra) / (1.0 + k + extra) * (1.0 - r);
                    src.sample_bilinear_clamped(centre.0 + rx * g, centre.1 + ry * g)
                };
                channels(at(0.0), at(split), at(2.0 * split))
            })
        }
        "color_split_zoom" => {
            let e = rush(p);
            let k = t.frac("amount") * 1.5 * e;
            let split = t.frac("split") * 0.5 * e;
            let src = if p < 0.5 { t.a } else { t.b };
            let (cx, cy) = t.center();
            paint(t.w, t.h, |x, y| {
                let at = |extra: f32| {
                    let mut acc = [0.0; 4];
                    let jitter = hash(x as i32, y as i32, 5);
                    for i in 0..6 {
                        let z = 1.0 + (k + extra) * (0.7 + 0.3 * (i as f32 + jitter) / 6.0);
                        let s = src.sample_bilinear_clamped(cx + (x - cx) / z, cy + (y - cy) / z);
                        (0..4).for_each(|c| acc[c] += s[c] / 6.0);
                    }
                    acc
                };
                channels(at(0.0), at(split), at(2.0 * split))
            })
        }
        "eye_blink" => {
            let n = t.num("blinks").round().max(1.0);
            // the shots change places behind the first closed eye
            let at = p * n;
            let open = (2.0 * at.fract() - 1.0).abs();
            let open = open * open * (3.0 - 2.0 * open);
            let src = if at < 0.5 { t.a } else { t.b };
            let blur = super::blurred(src, t.frac("blur") * 24.0 * t.unit() * (1.0 - open));
            let soft = (t.frac("softness") * 0.35 * t.hf * (1.0 - open)).max(1.0);
            paint(t.w, t.h, |x, y| {
                let u = (x - centre.0) / centre.0;
                let lid = centre.1 * (open * 1.75 * (1.0 - 0.38 * u * u) - 0.02);
                let d = (y - centre.1).abs();
                let seen = 1.0 - smoothstep(lid - soft, lid + soft * 0.2, d);
                let c = blur.get_clamped(x as isize, y as isize);
                // light through the lid: a dark, warm red rather than black
                let skin = 0.012 * (1.0 - seen);
                [c[0] * seen + skin, c[1] * seen + skin * 0.25, c[2] * seen + skin * 0.2, c[3].max(1.0 - seen)]
            })
        }
        "camera_shutter" => {
            let n = t.num("blades").round().max(3.0);
            let open = smoothstep(0.0, 1.0, (2.0 * p - 1.0).abs() * 1.12 - 0.12);
            let src = if p < 0.5 { t.a } else { t.b };
            let col = t.color("color");
            let far = (centre.0 * centre.0 + centre.1 * centre.1).sqrt();
            let sector = std::f32::consts::TAU / n;
            // the opening is a polygon; its inner radius must clear the corners when open
            let r0 = open * far * 1.03;
            let turn = (1.0 - open) * 1.1;
            let flash = t.frac("flash") * 2.0 * smoothstep(0.5, 0.56, p) * (1.0 - smoothstep(0.56, 0.85, p));
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - centre.0, y - centre.1);
                let r = (rx * rx + ry * ry).sqrt();
                let a = ry.atan2(rx) + turn;
                let i = (a / sector).round();
                let off = a - i * sector;
                let d = r * off.cos() - r0;
                // each blade is lit a little differently and shows the edge of the next one
                let blade = 0.7 + 0.6 * hash(i.rem_euclid(n) as i32, 3, 11) + 0.5 * (off / sector) + 0.35 * (1.0 - smoothstep(0.0, 7.0 * t.unit().max(0.2), d));
                let metal = [col[0] * blade, col[1] * blade, col[2] * blade, 1.0];
                let s = src.get_clamped(x as isize, y as isize);
                let lit = [s[0] * (1.0 + flash), s[1] * (1.0 + flash), s[2] * (1.0 + flash), s[3]];
                mix(lit, metal, (d + 0.5).clamp(0.0, 1.0))
            })
        }
        _ => return None,
    })
}

/// Red, green and blue of three samples in one pixel.
fn channels(r: [f32; 4], g: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [r[0], g[1], b[2], r[3].max(g[3]).max(b[3])]
}

#[derive(Clone, Copy)]
struct Pose {
    zoom: f32,
    turn: f32,
    dx: f32,
    dy: f32,
}
impl Pose {
    const REST: Pose = Pose { zoom: 1.0, turn: 0.0, dx: 0.0, dy: 0.0 };
}

fn mirrored(v: f32, n: f32) -> f32 {
    let m = v.rem_euclid(2.0 * n);
    if m > n { 2.0 * n - m } else { m }
}

/// The shot at `t.p` seen by a moving camera, with motion blur. Outside its frame the picture goes
/// on mirrored, so no move shows an empty edge. A becomes B at `cut`.
fn camera(t: &Tx, about: (f32, f32), cut: f32, pose: &dyn Fn(f32) -> Pose) -> Image {
    let first = t.p < cut;
    let src = if first { t.a } else { t.b };
    let (open, _) = shutter(t, 0.1);
    let side = |q: f32| if first { q.clamp(0.0, cut - 1e-4) } else { q.clamp(cut, 1.0) };
    // sharp again at both ends, where the shutter would reach outside the transition
    let open = open.min(t.p).min(1.0 - t.p);
    let now = pose(side(t.p));
    let far = pose(side(t.p + open / 2.0));
    let near = pose(side(t.p - open / 2.0));
    let reach = t.wf.max(t.hf);
    let moved = ((far.zoom / near.zoom).ln().abs() * 0.5 + (far.turn - near.turn).abs() * 0.5) * reach + (far.dx - near.dx).abs() + (far.dy - near.dy).abs();
    let n = if open <= 0.0 { 1 } else { ((moved / 6.0).ceil() as usize).clamp(1, 28) };
    let poses: Vec<Pose> = if n == 1 {
        vec![now]
    } else {
        // twice as many as are used per pixel: neighbours take turns, which hides the steps
        {
            let (from, to) = (side(t.p - open / 2.0), side(t.p + open / 2.0));
            (0..2 * n).map(|i| pose(from + (to - from) * (i as f32 + 0.5) / (2 * n) as f32)).collect()
        }
    };
    let turns: Vec<(f32, f32)> = poses.iter().map(|q| (-q.turn).sin_cos()).collect();
    paint(t.w, t.h, |x, y| {
        let odd = if poses.len() > 1 { (x as usize + y as usize) % 2 } else { 0 };
        let mut acc = [0.0; 4];
        for (q, (s, c)) in poses.iter().zip(&turns).skip(odd).step_by(2) {
            let (rx, ry) = ((x - about.0 - q.dx) / q.zoom, (y - about.1 - q.dy) / q.zoom);
            let (sx, sy) = (about.0 + rx * c - ry * s, about.1 + rx * s + ry * c);
            let v = src.sample_bilinear_clamped(mirrored(sx, t.wf), mirrored(sy, t.hf));
            (0..4).for_each(|k| acc[k] += v[k]);
        }
        scale4(acc, 1.0 / n as f32)
    })
}

/// How rough an edge is at `at` along it: large, soft shapes with fine ones on top (−1..1).
pub(super) fn ragged(at: f32, seed: u32) -> f32 {
    (fbm(at * 3.0, 0.5, seed) - 0.5) * 1.4 + (vnoise(at * 60.0, 1.5, seed ^ 0x77) - 0.5) * 0.25
}
