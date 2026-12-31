//! YeluFilm's own effects: Slow Shutter (a long exposure made of earlier frames) and Digital
//! Glitch (bursts of torn, colour-split picture).

use filmcraft_project::EffectInstance;
use rayon::prelude::*;

use super::{FxCtx, Image, bv, chv, fv};

/// Most earlier frames one picture is built from.
const MAX_FRAMES: usize = 24;

/// Slow Shutter: the last Trail Length seconds of the clip in one picture, renewed Frame Rate times
/// a second (0 = every frame). The frames are mixed as light, as a camera's open shutter does.
pub fn slow_shutter(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let Some(env) = cx.env else { return };
    let strength = (fv(e, "strength", cx) / 100.0).clamp(0.0, 1.0);
    if strength <= 0.0 {
        return;
    }
    // what is behind us in the clip: before its first frame there is nothing to smear
    let now = env.clip_offset().max(0.0);
    let rate = fv(e, "rate", cx) as f64;
    // the moment held on screen
    let held = if rate > 0.01 { ((now * rate + 1e-6).floor() / rate).min(now) } else { now };
    if now - held > 1e-6
        && let Some(f) = env.frame(held - now, e).filter(|f| (f.w, f.h) == (img.w, img.h))
    {
        *img = f;
    }
    let trail = (fv(e, "trail", cx).max(0.0) as f64).min(held);
    let fps = env.frame_rate().max(1.0);
    let n = ((trail * fps).round() as usize).min(MAX_FRAMES);
    if n == 0 {
        return;
    }
    let style = chv(e, "style");
    let mut acc = img.clone();
    let mut total = 1.0f32;
    for k in 1..=n {
        if filmcraft_media::cancel::cancelled() {
            return;
        }
        let age = k as f32 / (n + 1) as f32;
        let Some(f) = env.frame(held - now - trail * k as f64 / n as f64, e).filter(|f| (f.w, f.h) == (img.w, img.h)) else { continue };
        // Smear keeps the newest frame a little stronger, so the subject stays readable
        let w = match style {
            0 => 1.0 - 0.6 * age,
            1 => 1.0 - age * age,
            _ => 0.6 * (1.0 - age),
        };
        total += w;
        acc.px.par_chunks_mut(4).zip(f.px.par_chunks(4)).for_each(|(a, p)| match style {
            0 => (0..4).for_each(|c| a[c] += p[c] * w),
            1 => (0..4).for_each(|c| a[c] = a[c].max(p[c] * w)),
            _ => {
                // each older frame shows through what is there, fainter the older it is
                let keep = 1.0 - w / (1.0 + w);
                (0..4).for_each(|c| a[c] = a[c] * keep + p[c] * (1.0 - keep));
            }
        });
    }
    let gain = if style == 0 { 1.0 / total } else { 1.0 };
    img.px.par_chunks_mut(4).zip(acc.px.par_chunks(4)).for_each(|(o, a)| {
        for c in 0..4 {
            o[c] += (a[c] * gain - o[c]) * strength;
        }
    });
}

/// 0..1 from three integers and the seed.
fn rnd(a: i64, b: i64, c: i64, seed: u64) -> f32 {
    (super::hash_u(a, b, c, seed) >> 8 & 0xff_ffff) as f32 / 16_777_216.0
}

/// Digital Glitch: in bursts, strips and blocks of the picture jump sideways, the colours come
/// apart and scan lines show. The same moment always looks the same.
pub fn digital_glitch(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let amount = (fv(e, "amount", cx) / 100.0).clamp(0.0, 1.0);
    let seed = fv(e, "seed", cx).max(0.0) as u64;
    let rate = fv(e, "bursts", cx).max(0.1) as f64;
    let length = (fv(e, "burst_length", cx) / 100.0).clamp(0.0, 1.0) as f64;
    let t = cx.seconds.max(0.0) * rate;
    let (burst, phase) = (t.floor(), t.fract());
    // a burst starts anywhere in its beat that leaves room for it
    let start = f64::from(rnd(burst as i64, 1, 0, seed)) * (1.0 - length);
    if amount <= 0.0 || length <= 0.0 || (length < 1.0 && !(start..start + length).contains(&phase)) {
        return;
    }
    let mut k = amount;
    if bv(e, "smooth_start") && length < 1.0 {
        k *= ((phase - start) / length * std::f64::consts::PI).sin().max(0.0) as f32;
    }
    // the pattern jumps about 15 times a second, whatever the frame rate
    let tick = (cx.seconds.max(0.0) * 15.0 + 1e-6).floor() as i64;
    let block = (fv(e, "block_size", cx) * cx.px_scale).max(1.0);
    let unit = img.w as f32;
    let split = fv(e, "split", cx) / 100.0 * k * unit * 0.025 * (0.4 + 1.2 * rnd(tick, 2, 0, seed));
    let lines = fv(e, "lines", cx) / 100.0 * k;
    let line = (3.0 * cx.px_scale).max(1.0);
    let src = img.clone();
    let w = img.w;
    // strips of uneven height: a few rows of blocks share one jump
    img.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let fy = y as f32 + 0.5;
        let by = (fy / block).floor() as i64;
        let strip = by / (1 + (rnd(by / 4, tick, 3, seed) * 3.0) as i64);
        let shift = if rnd(strip, tick, 4, seed) < 0.15 + 0.45 * k { (rnd(strip, tick, 5, seed) - 0.5) * unit * 0.22 * k } else { 0.0 };
        let dark = if (fy / line) as i64 % 2 == 0 { 1.0 - 0.6 * lines } else { 1.0 };
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let bx = (fx / (block * 2.5)).floor() as i64;
            let torn = rnd(bx, by, tick.wrapping_add(7919), seed) < 0.10 * k;
            let (ox, oy) =
                if torn { ((rnd(bx, by, tick + 1, seed) - 0.5) * unit * 0.3, (rnd(bx, by, tick + 2, seed) - 0.5) * block * 4.0) } else { (0.0, 0.0) };
            let (sx, sy) = (fx - shift - ox, fy - oy);
            let s = split * if torn { 2.0 } else { 1.0 };
            let r = src.sample_bilinear_clamped(sx - s, sy);
            let g = src.sample_bilinear_clamped(sx, sy);
            let b = src.sample_bilinear_clamped(sx + s, sy);
            let a = r[3].max(g[3]).max(b[3]);
            row[x * 4..x * 4 + 4].copy_from_slice(&[r[0] * dark, g[1] * dark, b[2] * dark, a]);
        }
    });
}
