//! YeluFilm's own frames around the picture, and the miniature look.

use filmcraft_project::EffectInstance;

use super::yelu_looks::{each, ink, part, smooth, unit};
use super::{FxCtx, Image, bv, chv, dec, enc, fv, luma};
use crate::effects::gaussian;

pub fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    if img.w == 0 || img.h == 0 {
        return;
    }
    match e.effect.as_str() {
        "camera_viewfinder" => viewfinder(img, e, cx),
        "cinema_bars" => cinema_bars(img, e, cx),
        "blurred_frame" => blurred_frame(img, e, cx),
        _ => miniature(img, e, cx),
    }
}

/// How much of a pixel lies inside a shape, `d` pixels outside its edge.
fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}
/// Distance outside a box around (cx, cy) with half size (hw, hh) and rounded corners.
fn boxed(x: f32, y: f32, c: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let r = r.min(half.0).min(half.1).max(0.0);
    let (qx, qy) = ((x - c.0).abs() - half.0 + r, (y - c.1).abs() - half.1 + r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}
/// `c` with an opaque colour laid over it by `k`.
fn paint(c: [f32; 4], col: [f32; 3], k: f32) -> [f32; 4] {
    [c[0] + (col[0] - c[0]) * k, c[1] + (col[1] - c[1]) * k, c[2] + (col[2] - c[2]) * k, c[3] + (1.0 - c[3]) * k]
}

fn viewfinder(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let col = ink(e, "color", cx);
    let k = part(e, "opacity", cx);
    let (wf, hf) = (img.w as f32, img.h as f32);
    let s = wf.min(hf) / 1080.0;
    let m = part(e, "margin", cx).min(0.45) * wf.min(hf);
    let line = (4.0 * s).max(1.0) / 2.0;
    let arm = 90.0 * s;
    let (grid, rec) = (bv(e, "grid"), bv(e, "recording"));
    // the light is on for the first half of every second
    let on = rec && cx.seconds.rem_euclid(1.0) < 0.5;
    let dot = (m + 62.0 * s, m + 62.0 * s);
    let battery = (wf - m - 78.0 * s, m + 62.0 * s);
    each(img, |x, y, c| {
        let mut d = f32::MAX;
        // the four corners, folded into one
        let (qx, qy) = (x.min(wf - x) - m, y.min(hf - y) - m);
        d = d.min(boxed(qx, qy, (arm / 2.0, 0.0), (arm / 2.0 + line, line), 0.0)).min(boxed(qx, qy, (0.0, arm / 2.0), (line, arm / 2.0 + line), 0.0));
        // the cross in the middle
        let (px, py) = ((x - wf / 2.0).abs(), (y - hf / 2.0).abs());
        d = d.min(boxed(px, py, (24.0 * s, 0.0), (14.0 * s, line * 0.8), 0.0)).min(boxed(px, py, (0.0, 24.0 * s), (line * 0.8, 14.0 * s), 0.0));
        // a battery with three of its four bars left
        let shell = boxed(x, y, battery, (36.0 * s, 18.0 * s), 4.0 * s).abs() - line * 0.7;
        d = d.min(shell).min(boxed(x, y, (battery.0 + 41.0 * s, battery.1), (4.0 * s, 8.0 * s), 0.0));
        for i in 0..3 {
            d = d.min(boxed(x, y, (battery.0 - 24.0 * s + i as f32 * 16.0 * s, battery.1), (6.0 * s, 11.0 * s), 0.0));
        }
        let mut o = c;
        if grid {
            let third = |v: f32, n: f32| (v - n / 3.0).abs().min((v - 2.0 * n / 3.0).abs()) - (1.5 * s).max(0.5);
            o = paint(o, col, cover(third(x, wf).min(third(y, hf))) * k * 0.45);
        }
        o = paint(o, col, cover(d) * k);
        if on {
            let r = ((x - dot.0).powi(2) + (y - dot.1).powi(2)).sqrt();
            o = paint(o, [0.85, 0.01, 0.01], cover(r - 17.0 * s) * k);
        }
        o
    });
}

fn cinema_bars(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    const SHAPES: [f32; 7] = [2.39, 2.0, 1.85, 4.0 / 3.0, 1.0, 0.8, 9.0 / 16.0];
    let want = SHAPES[(chv(e, "ratio") as usize).min(SHAPES.len() - 1)];
    let col = ink(e, "color", cx);
    let k = part(e, "opacity", cx);
    let slide = fv(e, "slide", cx);
    let done = if slide > 0.0 { smooth(0.0, slide, cx.seconds.max(0.0) as f32) } else { 1.0 };
    let (wf, hf) = (img.w as f32, img.h as f32);
    // bars above and below, or beside the picture when the wanted shape is narrower
    let (bx, by) = if wf / hf < want { (0.0, (hf - wf / want) / 2.0) } else { ((wf - hf * want) / 2.0, 0.0) };
    let (bx, by) = (bx * done, by * done);
    each(img, |x, y, c| {
        let d = (x.min(wf - x) - bx).min(y.min(hf - y) - by);
        paint(c, col, if bx + by <= 0.0 { 0.0 } else { cover(d) } * k)
    });
}

fn blurred_frame(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let scale = (fv(e, "scale", cx) / 100.0).clamp(0.05, 1.0);
    let u = unit(img);
    let (blur, radius) = (fv(e, "blur", cx).max(0.0) * u, fv(e, "radius", cx).max(0.0) * u);
    let (dark, shadow) = (part(e, "darken", cx), part(e, "shadow", cx));
    let (wf, hf) = (img.w as f32, img.h as f32);
    let src = img.clone();
    // the background is the same picture, a little larger
    let mut back = src.clone();
    each(&mut back, |x, y, _| src.sample_bilinear_clamped(wf / 2.0 + (x - wf / 2.0) / 1.2, hf / 2.0 + (y - hf / 2.0) / 1.2));
    if blur > 0.3 {
        gaussian(&mut back, blur, blur, true);
    }
    let mid = (wf / 2.0, hf / 2.0);
    let half = (mid.0 * scale, mid.1 * scale);
    let soft = 45.0 * u;
    let r = if scale >= 1.0 { 0.0 } else { radius };
    each(img, |x, y, _| {
        let b = back.get_clamped(x as isize, y as isize);
        let below = 1.0 - smooth(-soft, soft, boxed(x, y - 14.0 * u, mid, half, r));
        let k = (1.0 - dark) * (1.0 - 0.65 * shadow * below);
        let b = [b[0] * k, b[1] * k, b[2] * k, b[3]];
        let d = boxed(x, y, mid, half, r) - if scale >= 1.0 { 1.0 } else { 0.0 };
        let a = cover(d);
        if a <= 0.0 {
            return b;
        }
        // four samples keep a smaller picture smooth
        let mut c = [0.0; 4];
        for (ox, oy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
            let o = if scale >= 1.0 { 0.0 } else { 1.0 };
            let s = src.sample_bilinear_clamped(mid.0 + (x + ox * o - mid.0) / scale, mid.1 + (y + oy * o - mid.1) / scale);
            (0..4).for_each(|i| c[i] += s[i] / 4.0);
        }
        std::array::from_fn(|i| b[i] + (c[i] - b[i]) * a)
    });
}

fn miniature(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let at = part(e, "position", cx);
    let half = part(e, "width", cx) / 2.0;
    let blur = fv(e, "blur", cx).max(0.0) * unit(img);
    let color = part(e, "color", cx);
    let hf = img.h as f32;
    // three steps of blur, mixed: cheaper than a new blur for every line
    let steps: Vec<Image> = [0.33, 0.66, 1.0]
        .iter()
        .map(|k| {
            let mut b = img.clone();
            if blur * k > 0.3 {
                gaussian(&mut b, blur * k, blur * k, true);
            }
            b
        })
        .collect();
    each(img, |x, y, c| {
        let d = smooth(0.0, 0.42, (y / hf - at).abs() - half) * 3.0;
        let i = (d.floor() as usize).min(2);
        let read = |i: usize| if i == 0 { c } else { steps[i - 1].get_clamped(x as isize, y as isize) };
        let (a, b, k) = (read(i), read(i + 1), d - i as f32);
        let m: [f32; 4] = std::array::from_fn(|j| a[j] + (b[j] - a[j]) * k);
        if color <= 0.0 {
            return m;
        }
        // toy colours: more of them, and a little more contrast
        let v = enc([m[0], m[1], m[2]]);
        let l = luma(v);
        let o = dec(v.map(|v| {
            let s = l + (v - l) * (1.0 + 0.9 * color);
            (s + (s - 0.5) * 0.18 * color).clamp(0.0, 1.0)
        }));
        [o[0], o[1], o[2], m[3]]
    });
}
