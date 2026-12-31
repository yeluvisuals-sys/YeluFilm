//! YeluFilm's own movement effects: on the beat, slow camera moves, mirrors, and pictures made of
//! several moments.

use filmcraft_project::EffectInstance;
use rayon::prelude::*;

use super::yelu_looks::{each, ink, part, smooth, unit};
use super::{FxCtx, Image, chv, fv, noise1, pv};
use crate::effects::gaussian;

const TAU: f32 = std::f32::consts::TAU;

pub fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    if img.w == 0 || img.h == 0 {
        return;
    }
    match e.effect.as_str() {
        "beat_pulse" => beat_pulse(img, e, cx),
        "beat_flash" => beat_flash(img, e, cx),
        "slow_zoom" => slow_zoom(img, e, cx),
        "dizzy" => dizzy(img, e, cx),
        "slow_prism" => prism(img, e, cx),
        "mirror_shapes" => mirror_shapes(img, e, cx),
        "endless_tunnel" => tunnel(img, e, cx),
        "time_slices" => time_slices(img, e, cx),
        _ => time_grid(img, e, cx),
    }
}

fn mirrored(v: f32, n: f32) -> f32 {
    let m = v.rem_euclid(2.0 * n);
    if m > n { 2.0 * n - m } else { m }
}
/// Outside its frame the picture goes on mirrored.
fn endless(src: &Image, x: f32, y: f32) -> [f32; 4] {
    src.sample_bilinear_clamped(mirrored(x, src.w as f32), mirrored(y, src.h as f32))
}
/// Clip seconds as an animation clock, kept small enough for exact single-precision math.
pub(super) fn clock(cx: &FxCtx, e: &EffectInstance) -> f32 {
    (cx.seconds * f64::from(fv(e, "speed", cx)) / 100.0).rem_euclid(3600.0) as f32
}

/// The number of the last beat and how much of the time to the next one has gone, or nothing
/// before the first.
fn beat(e: &EffectInstance, cx: &FxCtx) -> Option<(i64, f32)> {
    let at = (cx.seconds - f64::from(fv(e, "offset", cx))) * f64::from(fv(e, "bpm", cx)).max(1.0) / 60.0 + 1e-6;
    (at >= 0.0).then(|| (at.floor() as i64, at.fract() as f32))
}

fn beat_pulse(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let Some((n, phase)) = beat(e, cx) else { return };
    // strong on the beat, gone well before the next one
    let k = (-phase * (14.0 - 12.0 * part(e, "decay", cx))).exp() * (1.0 - smooth(0.8, 1.0, phase));
    let zoom = 1.0 + part(e, "zoom", cx) * 0.35 * k;
    let shake = part(e, "shake", cx) * 0.05 * k;
    let split = part(e, "split", cx) * 0.03 * k;
    let gain = (part(e, "flash", cx) * 1.6 * k).exp2();
    let (wf, hf) = (img.w as f32, img.h as f32);
    let (dx, dy) = (noise1(cx.seconds * 13.0, 1, n as u64) * shake * wf * 2.0, noise1(cx.seconds * 13.0, 2, n as u64) * shake * wf * 2.0);
    let src = img.clone();
    each(img, |x, y, _| {
        let at = |extra: f32| {
            let z = zoom + extra;
            endless(&src, wf / 2.0 + (x - wf / 2.0) / z + dx, hf / 2.0 + (y - hf / 2.0) / z + dy)
        };
        let g = at(split);
        if split <= 1e-5 {
            return [g[0] * gain, g[1] * gain, g[2] * gain, g[3]];
        }
        let (r, b) = (at(0.0), at(2.0 * split));
        [r[0] * gain, g[1] * gain, b[2] * gain, r[3].max(g[3]).max(b[3])]
    });
}

fn beat_flash(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let Some((_, phase)) = beat(e, cx) else { return };
    let len = part(e, "length", cx).max(0.01);
    if phase >= len {
        return;
    }
    let left = 1.0 - phase / len;
    let style = chv(e, "style");
    // white light fades from the start; black and negative first hold, or they would hardly show
    let k = part(e, "strength", cx) * if style == 0 { left } else { (left * 2.0).min(1.0) };
    let col = ink(e, "color", cx);
    each(img, |_, _, c| {
        let to = match style {
            0 => col.map(|v| v * c[3]),
            1 => [0.0; 3],
            _ => {
                let v = super::enc([c[0], c[1], c[2]]);
                let n = super::dec([1.0 - v[0], 1.0 - v[1], 1.0 - v[2]]);
                n.map(|v| v * c[3])
            }
        };
        [c[0] + (to[0] - c[0]) * k, c[1] + (to[1] - c[1]) * k, c[2] + (to[2] - c[2]) * k, c[3]]
    });
}

fn slow_zoom(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let t = cx.seconds.max(0.0) as f32;
    let turn = (fv(e, "turn", cx) * t).to_radians();
    let zoom = ((fv(e, "start", cx) + fv(e, "rate", cx) * t) / 100.0).clamp(1.0, 20.0);
    if (zoom - 1.0).abs() < 1e-5 && turn.abs() < 1e-6 {
        return;
    }
    let (wf, hf) = (img.w as f32, img.h as f32);
    // a turned picture must still reach the corners
    let (s, c) = turn.sin_cos();
    let fit = (c.abs() + s.abs() * hf / wf).max(c.abs() + s.abs() * wf / hf);
    let z = zoom * fit;
    let at = pv(e, "center", cx, img);
    let (ax, ay) = if turn.abs() < 1e-6 { (at.x as f32, at.y as f32) } else { (wf / 2.0, hf / 2.0) };
    let src = img.clone();
    each(img, |x, y, _| {
        let (rx, ry) = ((x - ax) / z, (y - ay) / z);
        src.sample_bilinear_clamped(ax + rx * c + ry * s, ay + ry * c - rx * s)
    });
}

fn dizzy(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let t = clock(cx, e);
    let (sway, ghosts, blur) = (part(e, "amount", cx), part(e, "ghosts", cx), part(e, "blur", cx));
    let (wf, hf) = (img.w as f32, img.h as f32);
    let mut src = img.clone();
    let s = blur * (0.6 + 0.4 * (t * 1.3).sin()) * 18.0 * unit(img);
    if s > 0.3 {
        gaussian(&mut src, s, s, true);
    }
    let turn = (t * 0.9).sin() * 0.12 * sway;
    let zoom = 1.0 + sway * (0.12 + 0.05 * (t * 1.1).sin());
    let (dx, dy) = ((t * 0.7).sin() * 0.05 * sway * wf, (t * 1.1 + 1.0).sin() * 0.04 * sway * hf);
    let (sn, cs) = turn.sin_cos();
    // the second image drifts away and comes back
    let (gx, gy) = ((t * 0.8).sin() * 0.06 * ghosts * wf, (t * 1.3).cos() * 0.03 * ghosts * hf);
    let k = 0.5 * ghosts;
    each(img, |x, y, _| {
        let bend = sway * 0.012 * wf * (y / hf * 7.0 + t * 2.0).sin();
        let (rx, ry) = ((x - wf / 2.0) / zoom, (y - hf / 2.0) / zoom);
        let (sx, sy) = (wf / 2.0 + rx * cs - ry * sn + dx + bend, hf / 2.0 + rx * sn + ry * cs + dy);
        let a = endless(&src, sx, sy);
        if k <= 0.0 {
            return a;
        }
        let b = endless(&src, sx + gx, sy + gy);
        std::array::from_fn(|i| a[i] * (1.0 - k) + b[i] * k)
    });
}

fn prism(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let t = clock(cx, e);
    let n = fv(e, "copies", cx).round().clamp(1.0, 12.0) as usize;
    let far = part(e, "distance", cx) * 0.6 * img.h as f32;
    let (k, split) = (part(e, "strength", cx), part(e, "split", cx) * 0.12);
    let spots: Vec<(f32, f32)> = (0..n).map(|i| (i as f32 / n as f32 * TAU + t).sin_cos()).map(|(s, c)| (c * far, s * far)).collect();
    let (wf, hf) = (img.w as f32, img.h as f32);
    let reach = (wf * wf + hf * hf).sqrt() / 2.0;
    let src = img.clone();
    each(img, |x, y, c| {
        // the middle of the glass is clear, the facets lie around it
        let r = ((x - wf / 2.0).powi(2) + (y - hf / 2.0).powi(2)).sqrt() / reach;
        let m = k * smooth(0.12, 0.6, r);
        if m <= 0.0 {
            return c;
        }
        let mut acc = [0.0f32; 4];
        for (dx, dy) in &spots {
            let s = |o: f32| endless(&src, x + dx * o, y + dy * o);
            let (r, g, b) = (s(1.0 - split), s(1.0), s(1.0 + split));
            acc = [acc[0] + r[0], acc[1] + g[1], acc[2] + b[2], acc[3] + g[3]];
        }
        std::array::from_fn(|i| c[i] + (acc[i] / n as f32 - c[i]) * m)
    });
}

fn mirror_shapes(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let n = fv(e, "segments", cx).round().max(1.0);
    let spin = fv(e, "angle", cx).to_radians();
    let t = clock(cx, e);
    let zoom = (fv(e, "zoom", cx) / 100.0).max(0.05);
    let (cx0, cy0) = (img.w as f32 / 2.0, img.h as f32 / 2.0);
    let wedge = TAU / n;
    let src = img.clone();
    each(img, |x, y, _| {
        let (rx, ry) = (x - cx0, y - cy0);
        let r = (rx * rx + ry * ry).sqrt() / zoom;
        let a = (ry.atan2(rx) + spin).rem_euclid(wedge);
        let a = a.min(wedge - a) + t * 0.6;
        let (s, c) = a.sin_cos();
        endless(&src, cx0 + c * r, cy0 + s * r)
    });
}

fn tunnel(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let step = (fv(e, "step", cx) / 100.0).clamp(0.05, 0.98);
    let turn = fv(e, "turn", cx).to_radians();
    let shade = part(e, "shade", cx);
    // we fly forward: every picture grows into the place of the one before it
    let go = clock(cx, e).rem_euclid(1.0);
    let levels = ((0.004f32.ln() / step.ln()).ceil() as usize).clamp(1, 60);
    let frames: Vec<(f32, f32, f32, f32)> = (0..levels)
        .map(|i| {
            let at = i as f32 - go;
            let (s, c) = (turn * at).sin_cos();
            (step.powf(at), s, c, 1.0 - shade * 0.9 * (1.0 - step.powf(at.max(0.0))))
        })
        .collect();
    let (wf, hf) = (img.w as f32, img.h as f32);
    let src = img.clone();
    each(img, |x, y, _| {
        let (rx, ry) = (x - wf / 2.0, y - hf / 2.0);
        // the smallest picture that covers this point lies on top
        for (z, s, c, light) in frames.iter().rev() {
            let (px, py) = ((rx * c + ry * s) / z, (ry * c - rx * s) / z);
            if px.abs() <= wf / 2.0 && py.abs() <= hf / 2.0 {
                let v = src.sample_bilinear_clamped(px + wf / 2.0, py + hf / 2.0);
                return [v[0] * light, v[1] * light, v[2] * light, v[3]];
            }
        }
        endless(&src, x, y)
    });
}

/// The clip as it was `back` seconds ago (never before its start); now where nothing else is known.
fn earlier(img: &Image, e: &EffectInstance, cx: &FxCtx, back: f64) -> Option<Image> {
    let env = cx.env?;
    let back = back.min(env.clip_offset().max(0.0));
    if back < 1e-4 {
        return None;
    }
    env.frame(-back, e).filter(|f| (f.w, f.h) == (img.w, img.h))
}

fn time_slices(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let n = fv(e, "slices", cx).round().clamp(2.0, 24.0) as usize;
    let delay = f64::from(fv(e, "delay", cx).max(0.0));
    let down = chv(e, "axis") == 0;
    let (w, h) = (img.w, img.h);
    let now = img.clone();
    // the first slice is now, the last one is the furthest back
    for i in 1..n {
        if filmcraft_media::cancel::cancelled() {
            return;
        }
        let Some(f) = earlier(&now, e, cx, delay * i as f64 / (n - 1) as f64) else { continue };
        let len = if down { h } else { w };
        let (from, to) = (i * len / n, (i + 1) * len / n);
        img.px.par_chunks_mut(w * 4).zip(f.px.par_chunks(w * 4)).enumerate().for_each(|(y, (o, s))| {
            if !down {
                o[from * 4..to * 4].copy_from_slice(&s[from * 4..to * 4]);
            } else if (from..to).contains(&y) {
                o.copy_from_slice(s);
            }
        });
    }
}

fn time_grid(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let cols = fv(e, "columns", cx).round().clamp(1.0, 5.0) as usize;
    let rows = fv(e, "rows", cx).round().clamp(1.0, 5.0) as usize;
    let delay = f64::from(fv(e, "delay", cx).max(0.0));
    let gap = fv(e, "gap", cx).max(0.0) * unit(img) / 2.0;
    let n = cols * rows;
    if n == 1 {
        return;
    }
    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        if filmcraft_media::cancel::cancelled() {
            return;
        }
        frames.push(earlier(img, e, cx, delay * i as f64 / (n - 1) as f64).unwrap_or_else(|| img.clone()));
    }
    let (tw, th) = (img.w as f32 / cols as f32, img.h as f32 / rows as f32);
    // the whole height or width of the picture shows, cut to the shape of the tile
    let k = (img.w as f32 / tw).min(img.h as f32 / th);
    let taps = (k.ceil() as usize).clamp(1, 4);
    each(img, |x, y, _| {
        let (i, j) = (((x / tw) as usize).min(cols - 1), ((y / th) as usize).min(rows - 1));
        let (rx, ry) = (x - i as f32 * tw, y - j as f32 * th);
        if rx < gap || ry < gap || rx > tw - gap || ry > th - gap {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let f = &frames[j * cols + i];
        let mut acc = [0.0; 4];
        for s in 0..taps * taps {
            let (ox, oy) = (((s % taps) as f32 + 0.5) / taps as f32 - 0.5, ((s / taps) as f32 + 0.5) / taps as f32 - 0.5);
            let v = f.sample_bilinear_clamped(f.w as f32 / 2.0 + (rx - tw / 2.0 + ox) * k, f.h as f32 / 2.0 + (ry - th / 2.0 + oy) * k);
            (0..4).for_each(|c| acc[c] += v[c] / (taps * taps) as f32);
        }
        acc
    });
}
