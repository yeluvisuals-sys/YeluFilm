//! Styles built from layer effects (strokes, shadows, glows, bevels) and the chrome looks made of several such layers
//! with tone curves and sparkles.

mod color;
mod effects;
mod shape;
mod sparkles;
mod styles;

use filmcraft_color::srgb_to_linear;
use rayon::prelude::*;

use self::color::{Blend, Curve, Ramp, film_grey};
use self::effects::{Effects, Picture, grain, styled};
use self::shape::Grid;
use self::styles::{Look, Made, made};
use super::math::{V3, V4, clamp, dot, mix, sat1, v3, v4};
use crate::image::Image;

/// The height of the shape layer styles are made for, and the stroke width of the looks.
const MADE_FOR: f32 = 400.0;
const LOOK_MADE_FOR: f32 = 100.0;
/// Where a shape runs into the edge of the picture it goes on this far outside, in parts of its short side.
const BEYOND: f32 = 0.5;

/// What the styles in this file are drawn with.
pub(super) struct Settings<'a> {
    pub number: i32,
    pub colors: &'a [V3; 4],
    /// Percent.
    pub size: f32,
    pub strength: f32,
    /// Degrees the light turns.
    pub turn: f32,
    pub sparkles: bool,
}

/// The content of a picture: its left, top, right and bottom, and whether it touches the picture's edge there.
pub(super) struct Place {
    pub min: (usize, usize),
    pub max: (usize, usize),
    pub hit: [bool; 4],
}

/// Draws the style on `img`; `from` is the same picture in display colours, premultiplied.
pub(super) fn draw(img: &mut Image, from: &Image, place: &Place, s: &Settings) {
    let (w, h) = ((place.max.0 - place.min.0) as f32, (place.max.1 - place.min.1) as f32);
    let short = w.min(h).max(1.0);
    let size = s.size / 100.0;
    let made = made(s.number, s.colors);
    let k = match &made {
        Made::Layer(_) => (short / MADE_FOR).clamp(0.02, 12.0),
        Made::Look(_) => (sparkles::stroke_width(&cut(from, place, 1.0)) / LOOK_MADE_FOR).clamp(0.02, 12.0),
    } * size;
    let reach = match &made {
        Made::Layer(fx) => fx.clone().fitted(k, s.turn).reach(),
        Made::Look(l) => l.reach(k, s.turn, s.sparkles),
    };
    let pad = reach.min(w.max(h) + short).ceil();
    let area = Area::around(from, place, pad, (short * BEYOND).ceil());
    let picture = area.picture(from);
    let done = match made {
        Made::Layer(fx) => styled(&picture, &fx.fitted(k, s.turn)),
        Made::Look(l) => (*l).draw(&picture, k, s),
    };
    area.write(img, &done, sat1(s.strength / 100.0));
}

/// The content with `pad` empty pixels around it.
fn cut(from: &Image, place: &Place, pad: f32) -> Picture {
    Area::around(from, place, pad, 1.0).picture(from)
}

/// The part of the picture worked on; it can stick out where the shape runs into the picture's edge.
struct Area {
    x: isize,
    y: isize,
    grid: Grid,
}

impl Area {
    fn around(img: &Image, place: &Place, pad: f32, beyond: f32) -> Self {
        let (pad, beyond) = (pad as isize, pad.min(beyond) as isize);
        let low = |at: usize, hit: bool| if hit { -beyond } else { (at as isize - pad).max(0) };
        let high = |at: usize, hit: bool, end: usize| if hit { end as isize + beyond } else { (at as isize + pad).min(end as isize) };
        let (x, y) = (low(place.min.0, place.hit[0]), low(place.min.1, place.hit[1]));
        let (x1, y1) = (high(place.max.0, place.hit[2], img.w), high(place.max.1, place.hit[3], img.h));
        Self { x, y, grid: Grid { w: (x1 - x).max(1) as usize, h: (y1 - y).max(1) as usize } }
    }

    fn picture(&self, img: &Image) -> Picture {
        let all: Vec<V4> = self.grid.map(|x, y, _| {
            let x = (self.x + x as isize).clamp(0, img.w as isize - 1) as usize;
            let y = (self.y + y as isize).clamp(0, img.h as isize - 1) as usize;
            let p = &img.px[(y * img.w + x) * 4..][..4];
            v4(p[0], p[1], p[2], p[3])
        });
        let color = self.grid.map(|_, _, i| if all[i].w > 0.0 { all[i].xyz() / all[i].w } else { V3::default() });
        Picture { grid: self.grid, color, cover: self.grid.map(|_, _, i| all[i].w) }
    }

    /// Puts `done` over the picture, or partly so.
    fn write(&self, img: &mut Image, done: &Picture, strength: f32) {
        let g = self.grid;
        img.px.par_chunks_mut(img.w * 4).enumerate().for_each(|(y, row)| {
            let Some(from) = y.checked_add_signed(-self.y).filter(|y| *y < g.h) else { return };
            for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let Some(x) = x.checked_add_signed(-self.x).filter(|x| *x < g.w) else { continue };
                let i = from * g.w + x;
                let (c, a) = (done.color[i], sat1(done.cover[i]));
                let new = [c.x, c.y, c.z, 1.0];
                for (k, (out, v)) in p.iter_mut().zip(new).enumerate() {
                    let v = if k < 3 { srgb_to_linear(sat1(v)) } else { v };
                    *out = mix(*out, v * a, strength);
                }
            }
        });
    }
}

impl Look {
    fn reach(&self, k: f32, turn: f32, sparkles: bool) -> f32 {
        let one = |fx: &Effects| fx.clone().fitted(k, turn).reach();
        let edges: f32 = self.rims.iter().map(one).sum();
        let stars = self.sparkles.filter(|_| sparkles).map_or(0.0, |s| s.size.max(s.light.map_or(0.0, |l| l.1)) * LOOK_MADE_FOR * k);
        (one(&self.shape) + edges + one(&self.letters)).max(stars)
    }

    fn draw(self, from: &Picture, k: f32, s: &Settings) -> Picture {
        let fit = |fx: Effects| fx.fitted(k, s.turn);
        let mut p = styled(from, &fit(self.shape));
        for rim in self.rims {
            p = styled(&p, &fit(rim));
        }
        let curves = self.curves.map(|c| c.map(Curve::new));
        let map = self.map.map(|stops| Ramp::new(stops, false));
        let color = p.grid.map(|x, y, i| {
            let mut c = clamp(p.color[i], V3::splat(0.0), V3::splat(1.0));
            if let Some([r, g, b]) = &curves {
                c = v3(r.at(c.x), g.at(c.y), b.at(c.z));
            }
            if let Some(map) = &map {
                c = map.at(dot(c, v3(0.2126, 0.7152, 0.0722)));
            }
            if self.grey > 0.0 {
                c = mix(c, V3::splat(film_grey(c)), self.grey);
            }
            if self.grain > 0.0 {
                let n = (grain(x, y) + grain(x + 5077, y) + grain(x, y + 9341)) / 3.0;
                c = mix(c, Blend::Overlay.on(c, V3::splat(n)), self.grain);
            }
            c
        });
        let mut p = styled(&Picture { color, ..p }, &fit(self.letters));
        if let Some(stars) = self.sparkles.filter(|_| s.sparkles) {
            sparkles::lay(&mut p, from, &stars, LOOK_MADE_FOR * k);
        }
        p
    }
}
