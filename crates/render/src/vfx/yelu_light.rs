//! YeluFilm's own light and weather: added over the picture, so it stays inside the picture's own
//! shape.

use filmcraft_project::EffectInstance;
use rayon::prelude::*;

use super::yelu_looks::{each, ink, lerp3, part, smooth, unit};
use super::yelu_motion::clock;
use super::{FxCtx, Image, chv, fbm, fv, hash01, luma, noise3, pv};
use crate::effects::gaussian;

const TAU: f32 = std::f32::consts::TAU;

pub fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    if img.w == 0 || img.h == 0 {
        return;
    }
    match e.effect.as_str() {
        "light_streaks" => light_streaks(img, e, cx),
        "club_lights" => club_lights(img, e, cx),
        "cast_shadow" => cast_shadow(img, e, cx),
        "falling_particles" => particles(img, e, cx),
        "drifting_fog" => fog(img, e, cx),
        "underwater" => underwater(img, e, cx),
        "water_ripples" => water_ripples(img, e, cx),
        _ => heat_haze(img, e, cx),
    }
}

fn light_streaks(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (from, len, k) = (part(e, "threshold", cx), part(e, "length", cx), part(e, "strength", cx));
    if k <= 0.0 {
        return;
    }
    let col = ink(e, "color", cx);
    let u = unit(img);
    let edge = super::dec([from; 3])[0];
    let mut lit = Image::new(img.w, img.h);
    lit.px.par_chunks_mut(4).zip(img.px.par_chunks(4)).for_each(|(o, p)| {
        let l = luma([p[0], p[1], p[2]]);
        let w = smooth(edge, edge + 0.35, l).min(1.0) * l.min(4.0);
        o.copy_from_slice(&[w, w, w, 0.0]);
    });
    // a long faint line and a shorter, stronger one in it
    let mut short = lit.clone();
    gaussian(&mut lit, (20.0 + 480.0 * len) * u, 1.6 * u, false);
    gaussian(&mut short, (6.0 + 110.0 * len) * u, 1.0 * u, false);
    each(img, |x, y, c| {
        let (a, b) = (lit.get_clamped(x as isize, y as isize)[0], short.get_clamped(x as isize, y as isize)[0]);
        let v = (a * 9.0 + b * 3.0) * k * c[3];
        let white = b * k * c[3] * 0.9;
        [c[0] + col[0] * v + white, c[1] + col[1] * v + white, c[2] + col[2] * v + white, c[3]]
    });
}

fn club_lights(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let k = part(e, "strength", cx);
    let t = clock(cx, e);
    let cols = [ink(e, "color1", cx), ink(e, "color2", cx), ink(e, "color3", cx)];
    let (wf, hf) = (img.w as f32, img.h as f32);
    let spots: Vec<(f32, f32, f32)> = (0..3)
        .map(|i| {
            let o = i as f32 * 2.1;
            (
                wf * (0.5 + 0.55 * (t * (0.7 + 0.13 * o) + o).sin()),
                hf * (0.45 + 0.5 * (t * (0.9 - 0.1 * o) + 1.7 * o).cos()),
                0.75 + 0.25 * (t * 2.3 + o * 1.4).sin(),
            )
        })
        .collect();
    each(img, |x, y, c| {
        let mut l = [0.0f32; 3];
        for (s, col) in spots.iter().zip(&cols) {
            let d = ((x - s.0).powi(2) + (y - s.1).powi(2)) / (hf * hf);
            let w = s.2 * (-d * 2.4).exp();
            (0..3).for_each(|i| l[i] += col[i] * w);
        }
        // coloured lamps light the scene, and a little haze in the room lights up too
        let o = [0, 1, 2].map(|i| c[i] * (1.0 - 0.85 * k) + (c[i] * l[i] * 2.6 + l[i] * 0.09 * c[3]) * k);
        [o[0], o[1], o[2], c[3]]
    });
}

fn cast_shadow(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let k = part(e, "strength", cx);
    let kind = chv(e, "pattern");
    let u = unit(img);
    let size = (fv(e, "size", cx) * u).max(2.0);
    let soft = 0.02 + part(e, "softness", cx) * 0.45;
    let t = clock(cx, e);
    let (sn, cs) = fv(e, "angle", cx).to_radians().sin_cos();
    let (wf, hf) = (img.w as f32, img.h as f32);
    each(img, |x, y, c| {
        let (rx, ry) = (x - wf / 2.0, y - hf / 2.0);
        let (gx, gy) = ((rx * cs + ry * sn) / size, (ry * cs - rx * sn) / size);
        // light: 1 in the sun, 0 in the shadow
        let bars = |v: f32, open: f32| {
            let d = ((v.rem_euclid(1.0)) - 0.5).abs() * 2.0;
            1.0 - smooth(open - soft, open + soft, d)
        };
        let light = match kind {
            0 => bars(gy + 0.06 * (t * 0.8).sin(), 0.62) * (1.0 - smooth(0.0, 0.3, (gx.abs() * size / hf - 0.75).max(0.0))),
            1 => {
                // two by three panes of one window
                let (px, py) = (gx / 3.2 + 0.02 * (t * 0.6).sin(), gy / 3.2);
                let frame = |v: f32, n: f32| 1.0 - smooth(n / 2.0 - 0.05, n / 2.0 + soft * 0.5, v.abs());
                bars(px, 0.86) * bars(py + 0.5, 0.86) * frame(px - 0.5, 2.0) * frame(py, 3.0)
            }
            _ => {
                // leaves: patches of light that sway in the wind
                let (wx, wy) = (gx + 0.35 * (t * 1.1 + gy * 0.6).sin(), gy + 0.2 * (t * 0.8 + gx * 0.5).cos());
                let n = fbm(wx * 0.9, wy * 1.3, t * 0.12, 3.0, 71) + 0.35 * noise3(wx * 2.6, wy * 3.1, t * 0.2, 72);
                smooth(-soft * 0.8, soft * 0.8, n + 0.03)
            }
        };
        let warm = [1.12, 1.03, 0.9];
        let o = [0, 1, 2].map(|i| c[i] * ((1.0 - k * 0.88) + (k * 0.88 + 0.25 * k) * light) * (1.0 + (warm[i] - 1.0) * k * light));
        [o[0], o[1], o[2], c[3]]
    });
}

/// One particle in this frame.
struct Bit {
    x: f32,
    y: f32,
    /// Half length and half width.
    a: f32,
    b: f32,
    turn: (f32, f32),
    col: [f32; 3],
    alpha: f32,
    /// How soft its edge is (0..1), and whether only the edge shows (bubbles).
    soft: f32,
    ring: bool,
    light: bool,
}

fn particles(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let kind = chv(e, "kind");
    let n = fv(e, "count", cx).round().clamp(0.0, 1000.0) as i64;
    let size = fv(e, "size", cx).max(1.0) / 100.0 * unit(img);
    let wind = (fv(e, "wind", cx) / 100.0).clamp(-1.0, 1.0);
    let strength = part(e, "strength", cx);
    let seed = fv(e, "seed", cx).max(0.0) as u64;
    let t = (cx.seconds * f64::from(fv(e, "speed", cx)) / 100.0).max(0.0);
    let (wf, hf) = (img.w as f32, img.h as f32);
    let bits: Vec<Bit> = (0..n)
        .map(|i| {
            let r = |k: i64| hash01(i, k, 0, seed);
            // near particles are larger and faster
            let near = r(0).powi(2);
            let f = t as f32;
            // frame heights per second, downwards
            let (fall, drift) = match kind {
                0 => (0.09 + 0.16 * near, 0.25),
                1 => (1.7 + 1.1 * near, 0.6),
                2 => (0.22 + 0.2 * near, 0.3),
                3 => (-(0.12 + 0.2 * near), 0.4),
                4 => (0.012 * (r(8) - 0.3), 0.06),
                _ => (-(0.08 + 0.12 * near), 0.15),
            };
            let sway = match kind {
                1 => 0.0,
                4 => 0.05 * (f * (0.2 + 0.3 * r(9)) + r(5) * TAU).sin(),
                _ => 0.025 * (f * (0.8 + 1.6 * r(9)) + r(5) * TAU).sin(),
            };
            // every particle comes back on the other side, at a new place across
            let trip = f64::from(r(1)) * 1.2 + t * f64::from(fall);
            let round = trip.div_euclid(1.2) as i64;
            let y = (trip.rem_euclid(1.2) as f32 - 0.1) * hf;
            let x = (hash01(i, round, 2, seed) * 1.3 + (t * f64::from(wind * drift)) as f32 + sway).rem_euclid(1.3) - 0.15;
            let base = |a: f32, b: f32, col: [f32; 3], alpha: f32, soft: f32| Bit {
                x: x * wf,
                y,
                a: a * size,
                b: b * size,
                turn: (0.0, 1.0),
                col,
                alpha,
                soft,
                ring: false,
                light: false,
            };
            match kind {
                0 => {
                    let s = 3.0 + 13.0 * near;
                    base(s, s, [0.95, 0.97, 1.0], 0.55 + 0.4 * r(3), 0.8)
                }
                1 => {
                    let lean = (wind * drift).atan2(fall);
                    Bit { turn: lean.sin_cos(), ..base(26.0 + 44.0 * near, 1.1 + 1.3 * near, [0.78, 0.85, 0.95], 0.3 + 0.4 * near, 0.9) }
                }
                2 => {
                    const COLORS: [[f32; 3]; 6] =
                        [[0.9, 0.08, 0.15], [1.0, 0.65, 0.05], [0.1, 0.55, 0.95], [0.15, 0.75, 0.25], [0.85, 0.15, 0.7], [1.0, 0.9, 0.2]];
                    // paper tumbles: its width goes to nothing and back
                    let flip = (f * (3.0 + 5.0 * r(4)) + r(6) * TAU).cos();
                    let shade = 0.65 + 0.35 * flip.abs();
                    let col = COLORS[(r(7) * 6.0) as usize % 6].map(|v| v * shade);
                    Bit {
                        turn: (f * (r(8) - 0.5) * 4.0 + r(5) * TAU).sin_cos(),
                        ..base(7.0 + 7.0 * near, (4.0 + 4.0 * near) * flip.abs().max(0.12), col, 1.0, 0.1)
                    }
                }
                3 => {
                    let glow = 0.5 + 0.5 * (f * (4.0 + 7.0 * r(4)) + r(6) * TAU).sin();
                    let s = 3.5 + 8.0 * near;
                    Bit { light: true, ..base(s, s, [3.2, 0.9 + 0.5 * r(7), 0.15], (0.35 + 0.65 * glow) * smooth(-0.1, 0.35, y / hf), 1.0) }
                }
                4 => {
                    let s = 2.5 + 16.0 * near;
                    Bit { light: true, ..base(s, s, [1.0, 0.92, 0.75], (0.2 + 0.45 * r(3)) * (0.6 + 0.4 * (f * 0.7 + r(6) * TAU).sin()), 1.0) }
                }
                _ => {
                    let s = 8.0 + 26.0 * near;
                    Bit { ring: true, light: true, ..base(s, s, [0.6, 0.8, 0.95], 0.35 + 0.35 * r(3), 0.3) }
                }
            }
        })
        .collect();
    let w = img.w;
    // rows are drawn side by side, each with only the particles that touch it
    img.px.par_chunks_mut(w * 4).enumerate().for_each(|(row, out)| {
        let y = row as f32 + 0.5;
        for p in &bits {
            let (a, b) = (p.a.max(0.6), p.b.max(0.6));
            let reach = a.max(b) + 1.5;
            if (y - p.y).abs() > reach {
                continue;
            }
            // smaller than a pixel: fainter instead of thinner
            let thin = (p.a / a).min(1.0) * (p.b / b).min(1.0);
            let (from, to) = ((p.x - reach).floor().max(0.0) as usize, ((p.x + reach).ceil().max(0.0) as usize).min(w));
            for (x, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate().take(to).skip(from) {
                let (rx, ry) = (x as f32 + 0.5 - p.x, y - p.y);
                let (s, c) = p.turn;
                let (along, across) = (rx * s + ry * c, rx * c - ry * s);
                let square = kind == 2;
                let d = if square { (along.abs() / a).max(across.abs() / b) } else { ((along / a).powi(2) + (across / b).powi(2)).sqrt() };
                let edge = 1.5 / b.min(a);
                let mut k = 1.0 - smooth(1.0 - p.soft.max(edge.min(1.0)), 1.0 + edge * 0.3, d);
                if p.ring {
                    let spot = (1.0 - smooth(0.0, 0.25, ((rx / a + 0.4).powi(2) + (ry / a + 0.4).powi(2)).sqrt())) * 0.9;
                    k = k * smooth(0.55, 0.95, d) + k * 0.08 + spot * k;
                }
                let k = k * p.alpha * strength * thin;
                if k > 0.0 {
                    let cover = if p.light { 0.0 } else { k };
                    (0..3).for_each(|i| px[i] = px[i] * (1.0 - cover) + p.col[i] * k * px[3]);
                }
            }
        }
    });
}

fn fog(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (dense, high) = (part(e, "density", cx), part(e, "height", cx));
    let size = (fv(e, "size", cx) * unit(img)).max(4.0);
    let col = ink(e, "color", cx);
    let seed = fv(e, "seed", cx).max(0.0) as u64;
    let t = clock(cx, e);
    let hf = img.h as f32;
    if dense <= 0.0 {
        return;
    }
    each(img, |x, y, c| {
        // two layers pass each other
        let a = fbm(x / size + t * 0.09, y / size * 1.6, t * 0.05, 4.0, seed);
        let b = fbm(x / size * 1.9 - t * 0.05 + 7.0, y / size * 2.6, t * 0.07, 3.0, seed ^ 0x51);
        let up = 1.0 - y / hf;
        let ground = 1.0 - smooth(high - 0.25, high + 0.45, up);
        let k = ((0.55 + 0.75 * a + 0.35 * b).clamp(0.0, 1.0) * (0.35 + 0.85 * ground) * dense * 1.25).min(0.96) * ground.max(0.12);
        let shade = 0.88 + 0.3 * b;
        let o = lerp3([c[0], c[1], c[2]], col.map(|v| v * shade * c[3]), k);
        [o[0], o[1], o[2], c[3]]
    });
}

/// The bright net of light on the bottom of a pool, 0..1.
fn caustic(x: f32, y: f32, t: f32) -> f32 {
    let line = |s: u64, dx: f32| 1.0 - noise3(x + dx, y - dx * 0.6, t, s).abs() * 3.2;
    (line(81, t * 0.3).max(0.0) * line(82, -t * 0.25).max(0.0)).powf(1.6)
}

fn underwater(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (waves, light, tint) = (part(e, "waves", cx), part(e, "light", cx), part(e, "tint", cx));
    let t = clock(cx, e);
    let hf = img.h as f32;
    let high = waves * 0.022 * hf;
    let src = img.clone();
    each(img, |x, y, _| {
        let (u, v) = (x / hf, y / hf);
        let dx = (v * 9.0 + t * 1.6).sin() + 0.6 * (u * 7.0 - v * 5.0 + t * 1.1).sin();
        let dy = (u * 8.0 + t * 1.3).sin() * 0.7;
        let c = src.sample_bilinear_clamped(x + dx * high, y + dy * high);
        let net = caustic(u * 3.2 + dx * 0.05, v * 4.2, t * 0.35) * light * (1.25 - v * 0.8).max(0.0);
        // red goes first, the deeper the darker
        let deep = 1.0 - 0.45 * tint * v;
        let keep = [1.0 - 0.82 * tint, 1.0 - 0.22 * tint, 1.0 - 0.02 * tint];
        let haze = [0.0, 0.045, 0.085];
        let o = [0, 1, 2].map(|i| (c[i] * keep[i] * (1.0 + net * 2.2) + (haze[i] + 0.10 * net * keep[i]) * tint.max(light * 0.4) * c[3]) * deep);
        [o[0], o[1], o[2], c[3]]
    });
}

fn water_ripples(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let high = part(e, "height", cx) * 0.05 * img.h as f32;
    let size = (fv(e, "size", cx) * unit(img)).max(2.0);
    let t = clock(cx, e);
    let at = pv(e, "center", cx, img);
    let (ax, ay) = (at.x as f32, at.y as f32);
    let far = img.w.max(img.h) as f32;
    let src = img.clone();
    each(img, |x, y, _| {
        let (rx, ry) = (x - ax, y - ay);
        let r = (rx * rx + ry * ry).sqrt();
        let w = (r / size * TAU - t * 5.0).sin() / (1.0 + 2.5 * r / far) * smooth(0.0, size * 0.5, r);
        let k = if r > 1e-3 { w * high / r } else { 0.0 };
        let c = src.sample_bilinear_clamped(x + rx * k, y + ry * k);
        // the slope that faces the light is brighter
        let shine = (1.0 + 0.22 * w * (high / size * 12.0).min(1.0) * (-(rx + ry) / (r + 1.0))).max(0.0);
        [c[0] * shine, c[1] * shine, c[2] * shine, c[3]]
    });
}

fn heat_haze(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let k = part(e, "amount", cx) * 0.03 * img.h as f32;
    let size = (fv(e, "size", cx) * unit(img)).max(2.0);
    let high = part(e, "height", cx);
    let t = clock(cx, e);
    let hf = img.h as f32;
    if k <= 0.0 {
        return;
    }
    let src = img.clone();
    each(img, |x, y, _| {
        let up = 1.0 - y / hf;
        let m = if high >= 1.0 { 1.0 } else { 1.0 - smooth(high * 0.5, high.max(0.01), up) };
        // hot air rises: the pattern moves up, taller than it is wide
        let (gx, gy) = (x / size, y / size * 0.45 + t * 1.6);
        let (dx, dy) = (noise3(gx, gy, t * 0.7, 91), noise3(gx + 9.0, gy * 1.3, t * 0.7, 92));
        src.sample_bilinear_clamped(x + dx * k * m, y + dy * k * 0.7 * m)
    });
}
