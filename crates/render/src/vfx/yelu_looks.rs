//! YeluFilm's own looks: film, tape, tube television, camera colours, drawing and print.

use filmcraft_project::EffectInstance;
use rayon::prelude::*;

use super::{FxCtx, Image, chv, cv, dec, enc, fv, hash01, luma, noise1};
use crate::effects::gaussian;

type Rgba = [f32; 4];

/// Every pixel anew from its place (pixel centres) and what is there now.
pub(super) fn each(img: &mut Image, f: impl Fn(f32, f32, Rgba) -> Rgba + Sync) {
    let w = img.w;
    img.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *px = f(x as f32 + 0.5, y as f32 + 0.5, *px);
        }
    });
}
/// A percentage as 0..1.
pub(super) fn part(e: &EffectInstance, id: &str, cx: &FxCtx) -> f32 {
    (fv(e, id, cx) / 100.0).clamp(0.0, 1.0)
}
/// A colour parameter as linear light.
pub(super) fn ink(e: &EffectInstance, id: &str, cx: &FxCtx) -> [f32; 3] {
    let c = cv(e, id, cx);
    dec([c[0], c[1], c[2]])
}
pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x < a { 0.0 } else { 1.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub(super) fn lerp3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}
fn rgb(c: Rgba) -> [f32; 3] {
    [c[0], c[1], c[2]]
}
/// Straight colour of a premultiplied pixel, display-encoded.
fn shown(c: Rgba) -> [f32; 3] {
    if c[3] <= 1e-5 { [0.0; 3] } else { enc([c[0] / c[3], c[1] / c[3], c[2] / c[3]]) }
}
/// A display-encoded colour as a premultiplied pixel.
fn stored(c: [f32; 3], a: f32) -> Rgba {
    let l = dec(c);
    [l[0] * a, l[1] * a, l[2] * a, a]
}
/// Pixels of this image per pixel of a 1080-line picture.
pub(super) fn unit(img: &Image) -> f32 {
    (img.h as f32 / 1080.0).max(1e-3)
}
/// Changes `rate` times a second.
fn tick(cx: &FxCtx, rate: f64) -> i64 {
    (cx.seconds.max(0.0) * rate + 1e-6).floor() as i64
}

pub fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    if img.w == 0 || img.h == 0 {
        return;
    }
    match e.effect.as_str() {
        "tape_look" => tape_look(img, e, cx),
        "old_film" => old_film(img, e, cx),
        "film_look" => film_look(img, e, cx),
        "tube_screen" => tube_screen(img, e, cx),
        "color_map" => color_map(img, e, cx),
        "drawing_look" => drawing_look(img, e, cx),
        "print_dots" => print_dots(img, e, cx),
        "pixel_dither" => pixel_dither(img, e, cx),
        "character_art" => character_art(img, e, cx),
        "pixel_streaks" => pixel_streaks(img, e, cx),
        _ => broken_glass(img, e, cx),
    }
}

fn tape_look(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (wear, bleed, noise) = (part(e, "wear", cx), part(e, "bleed", cx), part(e, "noise", cx));
    let (track, fade) = (part(e, "tracking", cx), part(e, "fade", cx));
    let u = unit(img);
    let t = tick(cx, 25.0);
    let (hf, wf) = (img.h as f32, img.w as f32);
    // the stripe wanders down and comes back at the top
    let stripe = ((cx.seconds * 0.17).rem_euclid(1.25) as f32 - 0.12) * hf;
    let mut src = img.clone();
    // the tones once per pixel, as each one is read eight times
    src.px.par_chunks_mut(4).for_each(|p| {
        let v = shown([p[0], p[1], p[2], p[3]]);
        p[..3].copy_from_slice(&v);
    });
    let at = |x: f32, y: f32| {
        let c = src.sample_bilinear_clamped(x, y);
        [c[0], c[1], c[2]]
    };
    let line = 2.25 * u;
    each(img, |x, y, _| {
        let row = (y / line).floor() as i64;
        let sway = noise1(cx.seconds * 1.7 + f64::from(y / hf) * 3.0, 1, 7) * 5.0 + (hash01(row, t, 1, 3) - 0.5) * 3.0;
        let near = (1.0 - (y - stripe).abs() / (0.045 * hf)).max(0.0) * track;
        // the bottom lines of a tape picture never sit straight
        let foot = smooth(0.965, 1.0, y / hf) * 60.0;
        let sx = x + (sway * wear + near * (hash01(row, t, 2, 5) - 0.3) * 90.0 + foot * wear) * u;
        let c = at(sx, y);
        // brightness is sharp-ish, colour lags behind and is much softer
        let soft = at(sx - 2.0 * u, y);
        let l = luma(c) * 0.65 + luma(soft) * 0.35;
        let mut tint = [0.0f32; 3];
        for k in 0..6 {
            let s = at(sx - (k as f32 * 7.0 - 6.0) * bleed * u, y - 2.0 * bleed * u);
            let sl = luma(s);
            (0..3).for_each(|i| tint[i] += (s[i] - sl) / 6.0);
        }
        let grain = hash01((x / (2.0 * u)) as i64, row, t, 11) - 0.5;
        let snow = if hash01((x / (9.0 * u)) as i64, row, t, 13) < near * 0.55 { 0.7 } else { 0.0 };
        let sat = 1.15 - 0.6 * fade;
        let v = [0, 1, 2].map(|i| {
            let tone = l * (1.0 - 0.16 * fade) + 0.07 * fade + [0.02, 0.0, 0.035][i] * fade;
            tone + tint[i] * sat + grain * noise * 0.22 * (1.2 - l) + snow
        });
        let a = src.get_clamped((sx.clamp(0.0, wf - 1.0)) as isize, y as isize)[3];
        stored(v, a)
    });
}

fn old_film(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (tone, flicker, dust, scratch) = (part(e, "tone", cx), part(e, "flicker", cx), part(e, "dust", cx), part(e, "scratches", cx));
    let (shake, grain) = (part(e, "shake", cx), part(e, "grain", cx));
    let u = unit(img);
    let t = tick(cx, 16.0);
    let (wf, hf) = (img.w as f32, img.h as f32);
    let r = |k: i64| hash01(t, k, 0, 21);
    let light = 1.0 - flicker * (0.35 * r(0) + 0.12 * (r(1) * 2.0 - 1.0));
    // the picture weaves, and jumps now and then
    let jump = if r(2) < 0.06 { 26.0 } else { 0.0 };
    let (dx, dy) = ((r(3) - 0.5) * 7.0 * shake * u, ((r(4) - 0.5) * 9.0 + jump) * shake * u);
    // scratches stay in place for a while
    let lines: Vec<(f32, f32, f32)> = (0..5)
        .filter(|k| hash01(t / 9, *k, 1, 22) < scratch * 0.75)
        .map(|k| {
            (
                (hash01(t / 9, k, 2, 22) + (hash01(t, k, 3, 22) - 0.5) * 0.004) * wf,
                (0.6 + hash01(t / 9, k, 4, 22)) * u,
                if hash01(t / 9, k, 5, 22) < 0.7 { 0.45 } else { -0.5 },
            )
        })
        .collect();
    let specks: Vec<(f32, f32, f32, f32)> = (0..14)
        .filter(|k| hash01(t, *k, 1, 23) < dust * 0.7)
        .map(|k| {
            (
                hash01(t, k, 2, 23) * wf,
                hash01(t, k, 3, 23) * hf,
                (1.5 + 9.0 * hash01(t, k, 4, 23).powi(3)) * u,
                if hash01(t, k, 5, 23) < 0.6 { -0.8 } else { 0.6 },
            )
        })
        .collect();
    let src = img.clone();
    each(img, |x, y, _| {
        let s = src.sample_bilinear_clamped(x + dx, y + dy);
        let c = shown(s);
        let l = luma(c);
        let old = [l * 1.05 + 0.05, l * 0.9 + 0.025, l * 0.7];
        let (nx, ny) = (x / wf - 0.5, y / hf - 0.5);
        let edge = 1.0 - (0.35 + 0.35 * tone) * smooth(0.25, 0.75, (nx * nx + ny * ny).sqrt());
        let mut mark = 0.0f32;
        for (lx, lw, k) in &lines {
            mark += k * (1.0 - (x - lx).abs() / lw).max(0.0) * (0.4 + 0.6 * hash01((y / (40.0 * u)) as i64, t, 3, 24));
        }
        for (sx, sy, sr, k) in &specks {
            let d = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() + (hash01((x / sr) as i64, (y / sr) as i64, 7, 25) - 0.5) * sr;
            mark += k * (1.0 - smooth(sr * 0.6, *sr, d));
        }
        let g = (hash01((x / (1.6 * u)) as i64, (y / (1.6 * u)) as i64, t, 26) - 0.5) * grain * 0.25;
        let v = lerp3(c, old, tone).map(|v| v * light * edge + g + mark);
        stored(v, s[3])
    });
}

fn film_look(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (hal, grain, fade, soft) = (part(e, "halation", cx), part(e, "grain", cx), part(e, "fade", cx), part(e, "contrast", cx));
    let warm = (fv(e, "warmth", cx) / 100.0).clamp(-1.0, 1.0);
    let u = unit(img);
    let t = tick(cx, 24.0);
    let mut glow = Image::new(img.w, img.h);
    if hal > 0.0 {
        glow.px.par_chunks_mut(4).zip(img.px.par_chunks(4)).for_each(|(g, p)| {
            let k = smooth(0.35, 1.1, luma([p[0], p[1], p[2]]));
            (0..3).for_each(|i| g[i] = p[i].min(4.0) * k);
        });
        gaussian(&mut glow, 20.0 * u, 20.0 * u, true);
    }
    let bloom = glow;
    each(img, |x, y, c| {
        let g = bloom.get_clamped(x as isize, y as isize);
        let l = luma([g[0], g[1], g[2]]) * hal * 1.4 * c[3];
        let v = shown([c[0] + l * 1.1, c[1] + l * 0.28, c[2] + l * 0.08, c[3]]);
        // one S-curve per channel, with the blacks lifted to a cool grey
        let curve = |v: f32| v + (smooth(0.0, 1.0, v) - v) * soft * 0.8;
        // grain of two sizes, strongest in the middle tones
        let n = |s: f32, k: i64| hash01((x / (s * u).max(1.0)) as i64, (y / (s * u).max(1.0)) as i64, t, 30 + k as u64) - 0.5;
        let mid = 1.0 - (luma(v) - 0.45).abs();
        let g = (n(1.2, 0) * 0.6 + n(2.8, 1) * 0.4) * grain * 0.28 * mid;
        let tint = [1.0 + 0.1 * warm, 1.0 + 0.01 * warm, 1.0 - 0.12 * warm];
        let base = [0.055, 0.06, 0.075];
        stored([0, 1, 2].map(|i| (curve(v[i]) * (1.0 - 0.13 * fade) + base[i] * fade * 1.4) * tint[i] + g), c[3])
    });
}

fn tube_screen(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (curve, lines, dots) = (part(e, "curve", cx), part(e, "lines", cx), part(e, "dots", cx));
    let (roll, edges) = (part(e, "roll", cx), part(e, "edges", cx));
    let u = unit(img);
    let (wf, hf) = (img.w as f32, img.h as f32);
    let src = img.clone();
    // a line and a colour dot can't be finer than the picture has pixels for
    let (pitch, dot) = ((4.5 * u).max(2.0), (2.0 * u).max(1.0));
    each(img, |x, y, _| {
        let (nx, ny) = (x / wf * 2.0 - 1.0, y / hf * 2.0 - 1.0);
        let k = curve * 0.22;
        let (sx, sy) = (nx * (1.0 + k * ny * ny) * (1.0 + 0.02 * curve), ny * (1.0 + k * 1.3 * nx * nx) * (1.0 + 0.02 * curve));
        let glass = ((1.0 - sx.abs()) * wf / 2.0).min((1.0 - sy.abs()) * hf / 2.0);
        let inside = if curve > 0.0 { smooth(-1.0, 6.0 * u + 1.0, glass) } else { 1.0 };
        let c = src.sample_bilinear_clamped((sx + 1.0) / 2.0 * wf, (sy + 1.0) / 2.0 * hf);
        // bright parts of a tube fill the gaps between its lines
        let l = luma(rgb(c)).min(1.0);
        let wave = 0.5 - 0.5 * ((sy + 1.0) / 2.0 * hf / pitch * std::f32::consts::TAU).cos();
        let scan = 1.0 - lines * 0.75 * wave * (1.0 - 0.5 * l) + lines * 0.3;
        let which = (x / dot) as usize % 3;
        let band = 1.0
            + roll * 0.35 * smooth(0.75, 1.0, (0.5 + 0.5 * ((sy * 0.5 - cx.seconds.rem_euclid(1000.0) as f32 * 0.35) * std::f32::consts::TAU).cos()).max(0.0));
        let corner = 1.0 - edges * 0.8 * smooth(0.5, 1.45, (sx * sx + sy * sy).sqrt());
        let v = [0, 1, 2].map(|i| c[i] * scan * band * corner * inside * if i == which { 1.0 + dots * 0.9 } else { 1.0 - dots * 0.45 });
        [v[0], v[1], v[2], c[3].max(if curve > 0.0 { 1.0 - inside } else { 0.0 })]
    });
}

fn ramp(stops: &[(f32, [f32; 3])], v: f32) -> [f32; 3] {
    let mut last = stops[0];
    for s in stops {
        if v <= s.0 {
            return lerp3(last.1, s.1, if s.0 > last.0 { (v - last.0) / (s.0 - last.0) } else { 1.0 });
        }
        last = *s;
    }
    last.1
}

fn color_map(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let (grain, amount) = (part(e, "grain", cx), part(e, "amount", cx));
    let own = |id: &str| {
        let c = cv(e, id, cx);
        [c[0], c[1], c[2]]
    };
    let map = chv(e, "map");
    let stops: Vec<(f32, [f32; 3])> = match map {
        0 => vec![
            (0.0, [0.02, 0.0, 0.15]),
            (0.2, [0.25, 0.0, 0.55]),
            (0.45, [0.85, 0.1, 0.4]),
            (0.65, [1.0, 0.45, 0.05]),
            (0.85, [1.0, 0.9, 0.2]),
            (1.0, [1.0, 1.0, 0.95]),
        ],
        1 => vec![(0.0, [0.0, 0.05, 0.01]), (0.5, [0.1, 0.65, 0.2]), (1.0, [0.8, 1.0, 0.75])],
        2 => vec![(0.0, [0.9, 0.98, 1.0]), (0.45, [0.3, 0.55, 0.75]), (1.0, [0.01, 0.03, 0.1])],
        3 => vec![(0.0, [0.02, 0.08, 0.2]), (0.5, [0.45, 0.4, 0.4]), (1.0, [1.0, 0.72, 0.4])],
        4 => vec![(0.0, [0.12, 0.02, 0.3]), (0.55, [0.75, 0.2, 0.65]), (1.0, [1.0, 0.8, 0.85])],
        _ => vec![(0.0, own("dark")), (1.0, own("light"))],
    };
    let u = unit(img);
    let t = tick(cx, 24.0);
    let (wf, hf) = (img.w as f32, img.h as f32);
    each(img, |x, y, c| {
        let v = shown(c);
        let mut l = luma(v);
        if map == 1 {
            // an image intensifier: dark scenes come up, the edges fall away
            l = l.max(0.0).powf(0.6);
        }
        l += (hash01((x / (2.0 * u).max(1.0)) as i64, (y / (2.0 * u).max(1.0)) as i64, t, 41) - 0.5) * grain * 0.6;
        let mut o = ramp(&stops, l.clamp(0.0, 1.0));
        if map == 1 {
            let d = ((x / wf - 0.5).powi(2) + ((y / hf - 0.5) * hf / wf).powi(2)).sqrt();
            o = o.map(|v| v * (1.0 - 0.75 * smooth(0.28, 0.55, d)));
        }
        stored(lerp3(v, o, amount), c[3])
    });
}

fn drawing_look(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let style = chv(e, "style");
    let (lines, amount) = (part(e, "lines", cx), part(e, "amount", cx));
    let u = unit(img);
    let wide = (fv(e, "detail", cx) * u).max(0.5);
    let (w, h) = (img.w, img.h);
    let mut soft = img.clone();
    gaussian(&mut soft, wide * 0.8, wide * 0.8, true);
    let tones: Vec<f32> = soft.px.par_chunks(4).map(|p| luma(shown([p[0], p[1], p[2], p[3]]))).collect();
    let at = |x: f32, y: f32| tones[(y.clamp(0.0, h as f32 - 1.0) as usize) * w + x.clamp(0.0, w as f32 - 1.0) as usize];
    let d = wide.max(1.0);
    let t = tick(cx, 8.0);
    each(img, |x, y, c| {
        let (gx, gy) = (
            at(x + d, y - d) + 2.0 * at(x + d, y) + at(x + d, y + d) - at(x - d, y - d) - 2.0 * at(x - d, y) - at(x - d, y + d),
            at(x - d, y + d) + 2.0 * at(x, y + d) + at(x + d, y + d) - at(x - d, y - d) - 2.0 * at(x, y - d) - at(x + d, y - d),
        );
        let edge = (gx * gx + gy * gy).sqrt();
        let l = at(x, y);
        let v = shown(c);
        let gain = 0.4 + lines * 2.6;
        let o = match style {
            0 => {
                // graphite: lines, and hatching that gets denser in the dark
                let paper = 0.95 + 0.05 * (hash01((x / (1.5 * u).max(1.0)) as i64, (y / (1.5 * u).max(1.0)) as i64, 0, 51) - 0.5);
                let hatch = |a: f32, b: f32, from: f32| {
                    let s =
                        ((x * a + y * b) / (1.7 * u).max(0.9) + noise1(f64::from(x * b - y * a) / f64::from(70.0 * u), 2, t as u64) * 0.6).sin() * 0.5 + 0.5;
                    s * (1.0 - smooth(from - 0.3, from, l))
                };
                let dark = hatch(0.7, 0.7, 0.6) * 0.32 + hatch(0.7, -0.7, 0.38) * 0.32 + (0.3 - l).max(0.0) * 0.7;
                let v = paper * (1.0 - (edge * gain).min(1.0) * 0.85) * (1.0 - dark);
                [v, v, v * 0.985]
            }
            1 => {
                // flat colours in four steps and black outlines
                let step = |v: f32| {
                    let s = v * 4.0;
                    (s.floor() + smooth(0.4, 0.6, s.fract())) / 4.0
                };
                let sl = step(l).max(0.04);
                let k = sl / l.max(0.03);
                let line = 1.0 - smooth(0.35, 0.6, edge * gain);
                [0, 1, 2].map(|i| ((sl + (v[i] * k - sl) * 1.45) * line).clamp(0.0, 1.0))
            }
            2 => {
                // the direction of a line gives its colour
                let hue = gy.atan2(gx) / std::f32::consts::TAU + 0.5 + cx.seconds.rem_euclid(1000.0) as f32 * 0.06 + y / h as f32 * 0.4;
                let c = [0.0, 0.33, 0.67].map(|o: f32| 0.5 + 0.5 * ((hue + o) * std::f32::consts::TAU).cos());
                let k = (edge * gain).powf(1.3).min(1.6);
                [0, 1, 2].map(|i| v[i] * 0.08 + c[i] * k + (k - 0.9).max(0.0))
            }
            _ => {
                let grid = |v: f32, s: f32| 1.0 - smooth(0.0, 1.4, ((v / s).fract() - 0.5).abs().mul_add(-2.0, 1.0) * s / 2.0);
                let cell = (60.0 * u).max(8.0);
                let g = grid(x, cell).max(grid(y, cell)) * 0.13;
                let k = (edge * gain).min(1.0);
                lerp3([0.05 + g, 0.22 + g, 0.5 + g], [0.9, 0.96, 1.0], (k + (l - 0.75).max(0.0) * 0.3).min(1.0))
            }
        };
        stored(lerp3(v, o, amount), c[3])
    });
}

fn print_dots(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let size = (fv(e, "size", cx) * unit(img)).max(2.0);
    let base = fv(e, "angle", cx).to_radians();
    let own = |id: &str| {
        let c = cv(e, id, cx);
        [c[0], c[1], c[2]]
    };
    let (one, paper) = (own("ink"), own("paper"));
    let color = chv(e, "style") == 0;
    let src = {
        let mut s = img.clone();
        gaussian(&mut s, size * 0.3, size * 0.3, true);
        // the tones once per pixel, not once per dot; a little lighter, since ink darkens a print
        s.px.par_chunks_mut(4).for_each(|p| {
            let v = shown([p[0], p[1], p[2], p[3]]).map(|v| v.clamp(0.0, 1.0).powf(0.8));
            p[..3].copy_from_slice(&v);
        });
        s
    };
    // how much of this pixel the dot of one ink covers
    let dot = |x: f32, y: f32, angle: f32, tone: &dyn Fn([f32; 3]) -> f32| {
        let (s, c) = angle.sin_cos();
        let (gx, gy) = ((x * c + y * s) / size, (y * c - x * s) / size);
        let mut most = 0.0f32;
        // a dark dot reaches into the cells around it
        for (ox, oy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (cx, cy) = ((gx - 0.5).floor() + ox + 0.5, (gy - 0.5).floor() + oy + 0.5);
            let (px, py) = ((cx * c - cy * s) * size, (cy * c + cx * s) * size);
            let v = src.get_clamped(px as isize, py as isize);
            let t = tone([v[0], v[1], v[2]]).clamp(0.0, 1.0);
            let r = t.sqrt() * 0.74 * size;
            let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
            most = most.max((r - d + 0.5).clamp(0.0, 1.0) * (r * 2.0).min(1.0));
        }
        most
    };
    let deg = std::f32::consts::PI / 180.0;
    each(img, |x, y, c| {
        let o = if color {
            let black = |v: [f32; 3]| (1.0 - v[0].max(v[1]).max(v[2])).powf(1.4);
            let k = dot(x, y, base, &black);
            let part = |i: usize, a: f32| dot(x, y, base + a * deg, &|v: [f32; 3]| 1.0 - v[i] - black(v) * 0.7);
            let (cy, mg, ye) = (part(0, -30.0), part(1, 30.0), part(2, -45.0));
            [
                paper[0] * (1.0 - 0.93 * cy) * (1.0 - 0.08 * mg) * (1.0 - 0.9 * k),
                paper[1] * (1.0 - 0.32 * cy) * (1.0 - 0.9 * mg) * (1.0 - 0.06 * ye) * (1.0 - 0.9 * k),
                paper[2] * (1.0 - 0.1 * cy) * (1.0 - 0.45 * mg) * (1.0 - 0.95 * ye) * (1.0 - 0.9 * k),
            ]
        } else {
            lerp3(paper, one, dot(x, y, base, &|v| 1.0 - luma(v)))
        };
        stored(o, c[3])
    });
}

/// Average of the picture in the cell of `size` pixels at (i, j).
fn cell_mean(src: &Image, i: i64, j: i64, w: f32, h: f32) -> Rgba {
    let mut acc = [0.0; 4];
    for k in 0..16 {
        let (ox, oy) = (((k % 4) as f32 + 0.5) / 4.0, ((k / 4) as f32 + 0.5) / 4.0);
        let s = src.sample_bilinear_clamped((i as f32 + ox) * w, (j as f32 + oy) * h);
        (0..4).for_each(|c| acc[c] += s[c] / 16.0);
    }
    acc
}

fn pixel_dither(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
    let size = (fv(e, "size", cx) * unit(img)).max(1.0);
    let mix = part(e, "dither", cx);
    let colors = chv(e, "colors");
    let palette: &[[f32; 3]] = match colors {
        0 => &[[0.04, 0.04, 0.05], [0.94, 0.94, 0.92]],
        1 => &[[0.06, 0.16, 0.1], [0.19, 0.38, 0.2], [0.52, 0.65, 0.2], [0.76, 0.84, 0.38]],
        _ => &[[0.09, 0.05, 0.25], [0.35, 0.2, 0.75], [0.95, 0.35, 0.65], [0.6, 0.95, 1.0]],
    };
    let src = img.clone();
    let (cols, rows) = ((img.w as f32 / size).ceil() as usize, (img.h as f32 / size).ceil() as usize);
    let cells: Vec<Rgba> = (0..cols * rows)
        .into_par_iter()
        .map(|k| {
            let (i, j) = (k % cols, k / cols);
            let c = cell_mean(&src, i as i64, j as i64, size, size);
            let v = shown(c);
            let d = (BAYER[(j % 4) * 4 + i % 4] + 0.5) / 16.0 - 0.5;
            let o = if colors == 3 {
                // six steps per colour
                v.map(|v| ((v * 5.0 + 0.5 + d * mix).floor() / 5.0).clamp(0.0, 1.0))
            } else {
                let n = palette.len() as f32;
                palette[((luma(v) * (n - 1.0) + 0.5 + d * mix).floor().clamp(0.0, n - 1.0)) as usize]
            };
            stored(o, c[3])
        })
        .collect();
    each(img, |x, y, _| cells[((y / size) as usize).min(rows - 1) * cols + ((x / size) as usize).min(cols - 1)]);
}

/// Ten characters from empty to full, five dots wide and seven high (one byte per row).
const GLYPHS: [[u8; 7]; 10] = [
    [0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0b01100, 0b01100],
    [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
    [0, 0, 0, 0b11111, 0, 0, 0],
    [0, 0, 0b11111, 0, 0b11111, 0, 0],
    [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
    [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
    [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
    [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
    [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01111],
];

fn character_art(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let high = (fv(e, "size", cx) * unit(img)).max(4.0);
    let wide = high * 0.62;
    let colors = chv(e, "colors");
    let invert = super::bv(e, "invert");
    let src = img.clone();
    let (cols, rows) = ((img.w as f32 / wide).ceil() as usize, (img.h as f32 / high).ceil() as usize);
    let cells: Vec<Rgba> = (0..cols * rows).into_par_iter().map(|k| cell_mean(&src, (k % cols) as i64, (k / cols) as i64, wide, high)).collect();
    each(img, |x, y, _| {
        let (i, j) = (((x / wide) as usize).min(cols - 1), ((y / high) as usize).min(rows - 1));
        let c = cells[j * cols + i];
        let v = shown(c);
        let l = luma(v);
        let tone = if invert { 1.0 - l } else { l };
        let g = &GLYPHS[((tone.powf(0.7) * 10.0) as usize).min(9)];
        // a column and a row of space between the characters; edges smoothed over a pixel
        let (gx, gy) = ((x / wide - i as f32) * 6.0, (y / high - j as f32) * 8.0);
        let on = |gx: f32, gy: f32| {
            let (px, py) = (gx.floor(), gy.floor());
            if !(0.0..5.0).contains(&px) || !(0.0..7.0).contains(&py) { 0.0 } else { f32::from(g[py as usize] >> (4 - px as u8) & 1) }
        };
        let (sx, sy) = (1.5 / wide, 2.0 / high);
        let k = (on(gx - sx, gy - sy) + on(gx + sx, gy - sy) + on(gx - sx, gy + sy) + on(gx + sx, gy + sy)) / 4.0;
        let lit = match colors {
            0 => [0.2 * tone, 0.35 + 0.65 * tone, 0.25 * tone],
            1 => [0.35 + 0.65 * tone; 3],
            _ => {
                let top = v[0].max(v[1]).max(v[2]).max(0.05);
                v.map(|v| v / top * (0.35 + 0.65 * top))
            }
        };
        stored(lerp3([0.01, 0.015, 0.012], lit, k), c[3])
    });
}

fn pixel_streaks(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let vertical = chv(e, "axis") == 1;
    let (from, amount) = (part(e, "threshold", cx), part(e, "amount", cx));
    let seed = fv(e, "seed", cx).max(0.0) as u64;
    let (w, h) = (img.w, img.h);
    let (n, len) = if vertical { (w, h) } else { (h, w) };
    let longest = part(e, "length", cx) * len as f32;
    if longest < 1.0 || amount <= 0.0 {
        return;
    }
    let place = |line: usize, i: usize| if vertical { (i * w + line) * 4 } else { (line * w + i) * 4 };
    let thick = (2.0 * unit(img)).max(1.0);
    let sorted: Vec<Vec<Rgba>> = (0..n)
        .into_par_iter()
        .map(|line| {
            let mut row: Vec<Rgba> = (0..len).map(|i| std::array::from_fn(|c| img.px[place(line, i) + c])).collect();
            let keys: Vec<f32> = row.iter().map(|p| luma(shown(*p))).collect();
            // lines next to each other break at about the same place
            let group = (line as f32 / thick) as i64;
            let mut i = 0;
            while i < len {
                if keys[i] < from {
                    i += 1;
                    continue;
                }
                let most = ((0.25 + 0.75 * hash01(group, i as i64 / 64, 0, seed)) * longest).max(1.0) as usize;
                let end = (i..len.min(i + most)).find(|k| keys[*k] < from).unwrap_or(len.min(i + most));
                row[i..end].sort_by(|a, b| luma(rgb(*b)).total_cmp(&luma(rgb(*a))));
                i = end.max(i + 1);
            }
            row
        })
        .collect();
    each(img, |x, y, c| {
        let (x, y) = (x as usize, y as usize);
        let s = if vertical { sorted[x][y] } else { sorted[y][x] };
        std::array::from_fn(|i| c[i] + (s[i] - c[i]) * amount)
    });
}

fn broken_glass(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let n = fv(e, "pieces", cx).max(1.0);
    let cell = (img.w as f32 / n).max(2.0);
    let shift = fv(e, "shift", cx) * unit(img);
    let (edge, turn) = (part(e, "edge", cx), part(e, "turn", cx) * 0.35);
    let seed = fv(e, "seed", cx).max(0.0) as u64;
    let src = img.clone();
    let line = (2.0 * unit(img)).max(0.75);
    each(img, |x, y, _| {
        let (i, j) = ((x / cell).floor() as i64, (y / cell).floor() as i64);
        let site = |i: i64, j: i64| ((i as f32 + hash01(i, j, 1, seed)) * cell, (j as f32 + hash01(i, j, 2, seed)) * cell);
        let (mut best, mut second, mut who) = (f32::MAX, f32::MAX, (0, 0));
        for (a, b) in (-2..=2).flat_map(|a| (-2..=2).map(move |b| (i + a, j + b))) {
            let s = site(a, b);
            let d = (x - s.0).powi(2) + (y - s.1).powi(2);
            if d < best {
                (second, best, who) = (best, d, (a, b));
            } else if d < second {
                second = d;
            }
        }
        let s = site(who.0, who.1);
        let r = |k: i64| hash01(who.0, who.1, k, seed) - 0.5;
        // the line between two pieces is where both middles are equally far
        let gap = second.sqrt() - best.sqrt();
        let (sn, cs) = (r(3) * turn).sin_cos();
        let (rx, ry) = (x - s.0, y - s.1);
        let c = src.sample_bilinear_clamped(s.0 + rx * cs - ry * sn + r(4) * 2.0 * shift, s.1 + rx * sn + ry * cs + r(5) * 2.0 * shift);
        let shine = 1.0 + r(6) * 0.35 * edge;
        let lit = (1.0 - smooth(0.0, line * 1.6, gap)) * edge * 0.8 * c[3];
        let dark = 1.0 - 0.35 * edge * (1.0 - smooth(line, line * 9.0, gap));
        [c[0] * shine * dark + lit, c[1] * shine * dark + lit, c[2] * shine * dark + lit, c[3]]
    });
}
