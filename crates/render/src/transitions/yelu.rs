//! YeluFilm's own transitions: Flash Wipe (a streaked, flashing cut for fast montages), Passing
//! Object (something out of focus passes the lens and hides the cut) and Cutout Stack (pieces cut
//! from the next shot land on the last one, one after another).

use super::{Tx, bell, hash, line_frame, luma, mix, over, paint, scale4, smoothstep, taps, vnoise};
use crate::image::Image;

pub(super) fn apply(id: &str, t: &Tx) -> Option<Image> {
    let p = t.p;
    Some(match id {
        "flash_wipe" => {
            let env = bell(p);
            let vertical = t.choice("axis") == 1;
            // half the streak: at 100 % the picture is smeared over its whole width or height
            let len = t.frac("blur").clamp(0.0, 1.0) * env * 0.5 * if vertical { t.hf } else { t.wf };
            let (dx, dy) = if vertical { (0.0, len) } else { (len, 0.0) };
            let src = if p < 0.5 { t.a } else { t.b };
            let mut out = line_frame(src, dx, dy, taps(len * 2.0), |x, y| (x, y));
            // the flash is exposure, not white paint: up to two and a half stops at the cut
            let gain = (2.5 * t.frac("flash").clamp(0.0, 1.0) * env).exp2();
            for px in out.px.as_chunks_mut::<4>().0 {
                px[..3].iter_mut().for_each(|c| *c *= gain);
            }
            out
        }
        "object_wipe" => {
            let (dx, dy) = t.dir();
            let travel = t.travel();
            let width = t.frac("width").max(0.05);
            let soft = t.frac("softness").clamp(0.01, 1.0) * 0.5;
            let color = t.color("color");
            let seed = t.seed();
            // everything along the way in frame lengths; the edge is a little uneven, like a shoulder
            let uneven = 0.12;
            let clear = soft + uneven;
            let lead = -clear + p * (1.0 + width + 2.0 * clear);
            paint(t.w, t.h, |x, y| {
                let s = (x * dx + y * dy) / travel + if dx + dy < 0.0 { 1.0 } else { 0.0 };
                let across = (x * dy.abs() + y * dx.abs()) / t.hf;
                let bump = |n: u32| (vnoise(across * 1.7, 0.5, seed.wrapping_add(n)) - 0.5) * 2.0 * uneven;
                let front = lead + bump(0);
                let back = lead - width + bump(17);
                // 1 where the object's front has passed, 1 where its back has passed too
                let passed = 1.0 - smoothstep(front - soft, front + soft, s);
                let gone = 1.0 - smoothstep(back - soft, back + soft, s);
                // the shots change places behind the middle of the object
                let mid = (front + back) / 2.0;
                let under = mix(t.pa(x, y), t.pb(x, y), 1.0 - smoothstep(mid - soft / 2.0, mid + soft / 2.0, s));
                let grain = 0.75 + 0.5 * vnoise(x / t.hf * 2.5 - lead * 2.0, y / t.hf * 2.5, seed ^ 0x5bd1);
                let shade = [color[0] * grain, color[1] * grain, color[2] * grain, 1.0];
                over(under, scale4(shade, passed * (1.0 - gone)))
            })
        }
        "cutout_stack" => {
            let n = t.num("pieces").round().clamp(2.0, 40.0) as usize;
            let seed = t.seed();
            // pieces land at an even beat; the next shot itself is the last to land
            let landed = (p * (n + 1) as f32) as usize;
            let last = landed >= n;
            let shown: Vec<Cutout> = if last { Vec::new() } else { (0..landed).map(|i| Cutout::new(t, i, n, seed)).collect() };
            // black and white and grain come and go at the ends, so neither cut shows them
            let look = smoothstep(0.0, 0.12, p) * (1.0 - smoothstep(0.88, 1.0, p));
            let (mono, grain) = (t.frac("mono").min(1.0) * look, t.frac("grain") * look * 0.5);
            let edge = t.px("edge");
            // new grain with every piece
            let beat = seed.wrapping_add(landed as u32 * 7919);
            paint(t.w, t.h, |x, y| {
                let mut c = if last { t.pb(x, y) } else { t.pa(x, y) };
                for piece in &shown {
                    c = piece.over(t, x, y, edge, c);
                }
                let l = luma(c);
                let g = 1.0 + (hash(x as i32, y as i32, beat) - 0.5) * 2.0 * grain;
                [0, 1, 2, 3].map(|k| if k == 3 { c[3] } else { (c[k] + (l - c[k]) * mono) * g })
            })
        }
        _ => return None,
    })
}

/// A piece of the incoming shot, cut out by hand: a turned four-cornered shape with uneven sides,
/// a white paper edge and a shadow. The picture in it turns along and is a little enlarged.
struct Cutout {
    c: (f32, f32),
    sin_cos: (f32, f32),
    /// Outward normal and distance from the centre of each side.
    sides: [(f32, f32, f32); 4],
    zoom: f32,
}

impl Cutout {
    fn new(t: &Tx, i: usize, n: usize, seed: u32) -> Self {
        let r = |k: i32| hash(i as i32, k, seed);
        // spread over the picture: steps of the golden ratio across, thirds down
        let u = (i as f32 * 0.618_034 + r(0) * 0.15 + 0.2).fract();
        let v = ((i % 3) as f32 + 0.5 + (r(1) - 0.5) * 0.6) / 3.0;
        // later pieces are larger, so the stack closes over the old shot
        let size = 0.17 + 0.16 * (i as f32 / n as f32) + 0.08 * r(2);
        let (hw, hh) = (size * t.wf, size * t.hf * (1.0 + 0.5 * r(3)));
        let lean = |k: i32| (r(k) - 0.5) * 0.3;
        let side = |angle: f32, d: f32| (angle.cos(), angle.sin(), d);
        let q = std::f32::consts::FRAC_PI_2;
        Self {
            c: (u * t.wf, v * t.hf),
            sin_cos: ((r(4) - 0.5) * 0.35).sin_cos(),
            sides: [side(lean(5), hw), side(q + lean(6), hh), side(2.0 * q + lean(7), hw), side(3.0 * q + lean(8), hh)],
            zoom: 1.0 + 0.25 * r(9),
        }
    }
    /// Distance to the cut line, below 0 inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let (px, py) = self.local(x, y);
        self.sides.iter().map(|(nx, ny, d)| px * nx + py * ny - d).fold(f32::MIN, f32::max)
    }
    fn local(&self, x: f32, y: f32) -> (f32, f32) {
        let (dx, dy) = (x - self.c.0, y - self.c.1);
        let (s, c) = self.sin_cos;
        (dx * c + dy * s, dy * c - dx * s)
    }
    fn over(&self, t: &Tx, x: f32, y: f32, edge: f32, under: [f32; 4]) -> [f32; 4] {
        let drop = 10.0 * t.unit();
        let soft = 14.0 * t.unit().max(0.05);
        let shadow = 0.5 * (1.0 - smoothstep(-soft, soft, self.distance(x - drop, y - drop) - edge));
        let mut c = over(under, [0.0, 0.0, 0.0, shadow]);
        let d = self.distance(x, y);
        let paper = (0.5 - (d - edge)).clamp(0.0, 1.0);
        if paper > 0.0 {
            c = mix(c, [0.9, 0.9, 0.88, 1.0], paper);
        }
        let inside = (0.5 - d).clamp(0.0, 1.0);
        if inside > 0.0 {
            let (px, py) = self.local(x, y);
            c = mix(c, t.sbc(self.c.0 + px / self.zoom, self.c.1 + py / self.zoom), inside);
        }
        c
    }
}
