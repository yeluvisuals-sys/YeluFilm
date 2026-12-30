//! Draws the text styles (`filmcraft_project::effect::text_styles`): chrome and other solid letters, neon, paper,
//! print, liquid, glitch, glass and lines.
//!
//! A style works on the clip's own picture, before Motion: it finds where the content is, prepares helper pictures
//! ([`prepare`]) and then works out each pixel. The formulas are YeluStudio's and run on display (sRGB) colours, as
//! they do there; [`apply`] converts from and to the renderer's linear light. A picture that didn't change, such as a
//! still title, is drawn once and kept.

mod art;
mod glitch;
mod layered;
mod liquid;
mod math;
mod neon;
mod optic;
mod paper;
mod prepare;
mod print;
mod solid;
#[cfg(test)]
mod tests;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use filmcraft_color::{linear_to_srgb, srgb_to_linear};
use filmcraft_project::EffectInstance;
use filmcraft_project::effect::text_styles::{COLOR_IDS, Family, Kind, SEED, TextStyle, rgb, text_style};
use rayon::prelude::*;

use self::art::{Art, Plane};
use self::math::{V2, V3, V4, clamp, max, min, sat1, v2, v3, v4};
use crate::effects::FxCtx;
use crate::image::Image;
use crate::vfx::{bv, cv, fv};

/// Cover from here on counts as content.
const SEEN: f32 = 0.02;
/// Rays per pixel in each direction for solid letters; a large picture has smooth edges with one.
const RAYS: f32 = 2.0;
const RAYS_ALONE_ABOVE: f32 = 3.0e6;

/// What a style is drawn with: its numbers by slot, its colours and its shape's seed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    values: [f32; 12],
    colors: [V3; 4],
    seed: f32,
}

impl Look {
    fn of(style: &TextStyle, e: &EffectInstance, cx: &FxCtx) -> Self {
        let mut values = [0.0; 12];
        for s in style.settings {
            let v = if s.kind == Kind::Switch { f32::from(u8::from(bv(e, s.id))) } else { fv(e, s.id, cx) };
            let v = if v.is_finite() { v } else { s.default as f32 };
            if let Some(slot) = values.get_mut(s.slot) {
                *slot = if s.kind == Kind::Angle { v } else { v.clamp(s.range.0 as f32, s.range.1 as f32) };
            }
        }
        // a letter turned to its side has no front left to draw
        if style.family == Family::Solid {
            values[0] = values[0].clamp(-75.0, 75.0);
            values[1] = values[1].clamp(-75.0, 75.0);
        }
        let mut colors = [V3::splat(1.0); 4];
        for ((out, id), (_, hex)) in colors.iter_mut().zip(COLOR_IDS).zip(style.colors) {
            let c = if e.param(id).is_some() { cv(e, id, cx) } else { rgb(*hex) };
            *out = clamp(v3(c[0], c[1], c[2]), V3::splat(0.0), V3::splat(1.0));
        }
        let seed = if e.param(SEED).is_some() { fv(e, SEED, cx) } else { 1.0 };
        Self { values, colors, seed: if seed.is_finite() { seed.clamp(0.0, 9999.0).floor() } else { 1.0 } }
    }
}

/// Draws the style `e` names on `img`; `false` when it names none.
pub(crate) fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) -> bool {
    let Some(style) = text_style(&e.effect) else { return false };
    let look = Look::of(style, e, cx);
    let key = fingerprint(img, style, &look);
    if let Some(kept) = kept(key) {
        img.px.copy_from_slice(&kept.px);
        return true;
    }
    if draw(img, style, &look) {
        keep(key, img);
    }
    true
}

/// The style on two letters over its own background, for the Effects panel. Its colours are linear Rec. 709.
pub fn thumbnail(style: &TextStyle, w: usize, h: usize) -> Image {
    // drawn larger first, for smooth edges and details that would be lost in a tiny picture
    const FINER: usize = 3;
    let mut big = Image::new(w * FINER, h * FINER);
    let size = (h * FINER) as f32 * 0.72;
    let font = filmcraft_text::TextStyle { family: "Anton".into(), style: "Regular".into(), size, ..Default::default() };
    let layout = filmcraft_text::layout("Yf", &font, &filmcraft_text::ParagraphStyle::default());
    let width = layout.lines.first().map_or(0.0, |l| l.width);
    let at = filmcraft_text::render::at((big.w as f32 - width) / 2.0, big.h as f32 * 0.81);
    let (mask, x, y) = filmcraft_text::render::rasterize(&layout, &at);
    crate::graphics::paint_mask(&mut big, &mask, x, y, [0.93, 0.42, 0.18, 1.0], 1.0);
    if let Some(e) = filmcraft_project::find_effect(style.id).map(filmcraft_project::EffectDef::instance) {
        let cx = FxCtx {
            t: filmcraft_time::Tick::ZERO,
            px_scale: 1.0,
            mask_scale: 1.0,
            seconds: 0.0,
            timecode: "",
            clip_name: "",
            project: None,
            env: None,
            frame_rate: 25.0,
            working: filmcraft_color::WorkingSpace::Rec709,
        };
        let look = Look::of(style, &e, &cx);
        draw(&mut big, style, &look);
    }
    let ground = rgb(style.background).map(srgb_to_linear);
    let mut out = Image::new(w, h);
    for (i, p) in out.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w * FINER, i / w * FINER);
        let rows = (y..y + FINER).flat_map(|y| big.px.as_chunks::<4>().0.iter().skip(y * big.w + x).take(FINER));
        for q in rows {
            for ((o, v), b) in p.iter_mut().zip(q).zip(ground) {
                *o += (v + b * (1.0 - q[3])) / (FINER * FINER) as f32;
            }
        }
        p[3] = 1.0;
    }
    out
}

/// How many pixel numbers the finished pictures may hold together (about 260 MB).
const KEPT_NUMBERS: usize = 64 << 20;
static KEPT: Mutex<Vec<(u64, Arc<Image>)>> = Mutex::new(Vec::new());

fn kept(key: u64) -> Option<Arc<Image>> {
    let mut all = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let at = all.iter().position(|(k, _)| *k == key)?;
    let entry = all.remove(at);
    let img = Arc::clone(&entry.1);
    all.push(entry);
    Some(img)
}

fn keep(key: u64, img: &Image) {
    if img.px.len() > KEPT_NUMBERS {
        return;
    }
    let mut all = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    all.push((key, Arc::new(img.clone())));
    while all.iter().map(|(_, i)| i.px.len()).sum::<usize>() > KEPT_NUMBERS {
        all.remove(0);
    }
}

/// A number that stands for the picture and everything the style is drawn with.
fn fingerprint(img: &Image, style: &TextStyle, look: &Look) -> u64 {
    let rows: Vec<u64> = img
        .px
        .par_chunks((img.w * 4).max(1))
        .map(|row| row.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, v| (h.rotate_left(5) ^ u64::from(v.to_bits())).wrapping_mul(0x517c_c1b7_2722_0a95)))
        .collect();
    let mut h = DefaultHasher::new();
    (style.id, img.w, img.h, rows).hash(&mut h);
    for v in look.values.iter().copied().chain(look.colors.iter().flat_map(|c| [c.x, c.y, c.z])).chain([look.seed]) {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Where the content is in a picture (left, top, right and bottom, the last two not included) and its highest point.
struct Content {
    min: (usize, usize),
    max: (usize, usize),
    top: V2,
}

fn content(img: &Image) -> Option<Content> {
    let seen = |p: &[f32; 4]| p[3] > SEEN;
    let rows: Vec<Option<(usize, usize)>> = img
        .px
        .par_chunks(img.w * 4)
        .map(|row| {
            let a = row.as_chunks::<4>().0.iter().position(seen)?;
            let b = row.as_chunks::<4>().0.iter().rposition(seen)?;
            Some((a, b + 1))
        })
        .collect();
    let y0 = rows.iter().position(Option::is_some)?;
    let y1 = rows.iter().rposition(Option::is_some)? + 1;
    let x0 = rows.iter().flatten().map(|r| r.0).min()?;
    let x1 = rows.iter().flatten().map(|r| r.1).max()?;
    let line = (y0 + (y1 - y0) * 3 / 100).min(y1 - 1);
    let on: Vec<usize> = img.px.chunks_exact(img.w * 4).nth(line)?.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| seen(p)).map(|(x, _)| x).collect();
    let mid = if on.is_empty() { (x0 + x1) as f32 / 2.0 } else { on.iter().sum::<usize>() as f32 / on.len() as f32 };
    Some(Content { min: (x0, y0), max: (x1, y1), top: v2(mid, y0 as f32) })
}

/// Whether what is fully covered has one colour, as text and shapes do (`img` holds display colours).
fn is_flat(img: &Image) -> bool {
    let step = (img.px.len() / 4 / 60_000).max(1);
    let (mut n, mut sum, mut squares) = (0.0f64, [0.0f64; 3], [0.0f64; 3]);
    for p in img.px.as_chunks::<4>().0.iter().step_by(step).filter(|p| p[3] >= 0.875) {
        n += 1.0;
        for k in 0..3 {
            let v = f64::from(p[k] / p[3]);
            sum[k] += v;
            squares[k] += v * v;
        }
    }
    n > 0.0 && (0..3).all(|k| squares[k] / n - (sum[k] / n).powi(2) < 0.0009)
}

/// How far a style reaches outside the content, in parts of its short side and of its long side.
fn margin(style: &TextStyle, v: &[f32; 12]) -> (f32, f32) {
    let k = v[0] / 100.0;
    match style.family {
        Family::Paper => {
            let border = v[0] * if style.number == 5 { 4.2 } else { 1.8 };
            ((border + v[5] * 0.14 + if matches!(style.number, 1 | 4) { 22.0 } else { 7.0 }) / 100.0, 0.0)
        }
        Family::Solid => ((v[2] * 1.1 + v[4] * 0.35 + 12.0) / 100.0, 0.1 + v[5] / 400.0),
        Family::Neon => match style.number {
            6 => ((v[0] * 0.55 + 4.0) / 100.0, 0.0),
            7 => ((v[6] * 1.2 + 4.0) / 100.0, 0.0),
            _ => ((v[2] * 0.9 + v[3] * 0.15 + v[0] * 0.1 + 10.0) / 100.0, 0.0),
        },
        Family::Liquid => ((v[0] * 0.8 + 8.0) / 100.0, if style.number == 2 { k } else { 0.05 }),
        Family::Glitch => ((v[2] * 0.15 + 4.0) / 100.0, v[0] * 0.0032),
        Family::Print => ((v[6] * 0.06 + 3.0) / 100.0, 0.0),
        Family::Optic => {
            let s = v[1] / 100.0;
            match style.number {
                0 => (0.02 + ((0.01 + 0.23 * s * s) * k * (16.0 - 12.0 * s)) / 2.0, 0.0),
                1 => (0.05, k * 0.3),
                2 => (0.02 + k * 0.46, 0.0),
                3 => (0.04 + k * 1.1, 0.0),
                7 => (0.02 + k * 0.4, 0.0),
                _ => (0.08, 0.0),
            }
        }
        // these find their own reach
        _ => (0.0, 0.0),
    }
}

/// `img` in display colours, still premultiplied.
fn display(img: &Image) -> Image {
    let mut out = img.clone();
    out.px.par_chunks_mut(4).for_each(|p| {
        let a = p[3].clamp(0.0, 1.0);
        for v in &mut p[..3] {
            *v = if a > 0.0 { linear_to_srgb((*v / a).clamp(0.0, 1.0)) * a } else { 0.0 };
        }
        p[3] = a;
    });
    out
}

/// Replaces `img` by the style of it. `false`, with `img` as it was, when there is nothing to see in it.
fn draw(img: &mut Image, style: &TextStyle, look: &Look) -> bool {
    if img.px.iter().any(|v| !v.is_finite()) {
        return false;
    }
    let Some(found) = content(img) else { return false };
    let from = display(img);
    let (w, h) = (img.w, img.h);
    let hit = [found.min.0 == 0, found.min.1 == 0, found.max.0 == w, found.max.1 == h];
    if style.family.is_layered() {
        let v = &look.values;
        let settings = layered::Settings { number: style.number, colors: &look.colors, size: v[0], strength: v[1], turn: v[5], sparkles: v[9] > 0.5 };
        layered::draw(img, &from, &layered::Place { min: found.min, max: found.max, hit }, &settings);
        return true;
    }
    let origin = v2(found.min.0 as f32, found.min.1 as f32);
    let size = v2((found.max.0 - found.min.0) as f32, (found.max.1 - found.min.1) as f32);
    let long = size.x.max(size.y);
    let short = size.x.min(size.y).max(long * 0.08).max(8.0);
    let (m_short, m_long) = margin(style, &look.values);
    let room = (short * m_short + long * m_long).ceil();
    // a little outside the picture too, so that a shape cut off by its edge has no border there
    let pad = room.min(short * 0.3).ceil();
    let start = max(origin - room, V2::splat(-pad));
    let end = min(origin + size + room, v2(w as f32, h as f32) + pad);
    let area = end - start;
    let mut art = Art {
        img: &from,
        origin,
        area: v4(0.0, 0.0, size.x, size.y),
        hit,
        off: start - origin,
        size: area,
        unit: short / 100.0,
        style: style.number,
        seed: look.seed,
        flat: is_flat(&from),
        full: hit == [true; 4],
        samples: if area.x * area.y > RAYS_ALONE_ABOVE { 1.0 } else { RAYS },
        top: found.top - origin,
        values: look.values,
        c: look.colors,
        sdf: Plane::default(),
        blurred: Plane::default(),
        hull: Plane::default(),
        small: Vec::new(),
    };
    prepare::prepare(&mut art, style.family);
    let paint: Box<dyn Fn(V2) -> V4 + Sync> = match style.family {
        Family::Paper => Box::new(|q| paper::Paper(&art).paint(q)),
        Family::Solid => {
            let solid = solid::Solid::new(&art);
            Box::new(move |q| solid.paint(q))
        }
        Family::Print => Box::new(|q| print::Print(&art).paint(q)),
        Family::Neon => Box::new(|q| neon::Neon(&art).paint(q)),
        Family::Liquid => Box::new(|q| liquid::Liquid(&art).paint(q)),
        Family::Glitch => Box::new(|q| glitch::Glitch(&art).paint(q)),
        Family::Optic => Box::new(|q| optic::Optic(&art).paint(q)),
        // drawn above
        _ => return false,
    };
    let (x0, y0, x1, y1) = (start.x.max(0.0), start.y.max(0.0), end.x.min(w as f32), end.y.min(h as f32));
    img.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        row.fill(0.0);
        let y = y as f32;
        if y < y0 || y >= y1 {
            return;
        }
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate().take(x1 as usize).skip(x0 as usize) {
            let c = paint(v2(x as f32, y) + 0.5 - origin);
            let a = sat1(c.w);
            if a > 0.0 {
                for (out, v) in p.iter_mut().zip([c.x, c.y, c.z]) {
                    *out = srgb_to_linear(sat1(v / a)) * a;
                }
                p[3] = a;
            }
        }
    });
    true
}
