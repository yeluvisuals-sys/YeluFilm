//! YeluFilm's own transitions of light, water, smoke and glass.

use super::{Tx, add_light, bell, blurred, fbm, hash, mid_mix, mix, over, paint, scale4, smoothstep, vnoise};
use crate::image::Image;

pub(super) fn apply(id: &str, t: &Tx) -> Option<Image> {
    let p = t.p;
    let seed = t.seed();
    let u = t.unit().max(1e-3);
    let env = bell(p);
    Some(match id {
        "film_burn" => {
            let col = t.color("color");
            let strength = t.frac("strength") * 3.2;
            let size = 0.6 + (1.0 - t.frac("size")) * 3.0;
            let src = if p < 0.5 { t.a } else { t.b };
            let next = smoothstep(0.44, 0.56, p);
            let other = if p < 0.5 { t.b } else { t.a };
            paint(t.w, t.h, |x, y| {
                let (nx, ny) = (x / t.hf * size, y / t.hf * size);
                // light creeps in from the sides and flares over the whole picture at the cut
                let side = ((x / t.wf - 0.5).abs() * 2.0).powi(2);
                let n = fbm(nx + p * 2.2, ny - p * 1.1, seed) * 0.75 + fbm(nx * 0.5 - p * 3.0, ny * 0.5, seed ^ 0x21) * 0.55;
                let heat = ((n - 0.75 + 0.35 * side) * 2.0 + env * env * 1.7 - 0.95).max(0.0) * smoothstep(0.0, 0.25, env);
                let k = if p < 0.5 { next } else { 1.0 - next };
                let c = mix(src.get_clamped(x as isize, y as isize), other.get_clamped(x as isize, y as isize), k);
                let lit = heat * strength;
                // the hottest parts turn yellow and then white
                let hot = [col[0] * lit, col[1] * lit + 0.35 * lit * heat, col[2] * lit + 0.25 * lit * heat * heat, 0.0];
                let keep = 1.0 - 0.5 * heat.min(1.0);
                add_light([c[0] * keep, c[1] * keep, c[2] * keep, c[3]], hot, 1.0f32.min(lit))
            })
        }
        "smoke_cover" => {
            let col = t.color("color");
            let size = 0.8 + (1.0 - t.frac("size")) * 4.0;
            let rise = t.frac("rise") * 1.6;
            // comes up fast around the cut, so that the shots stay in view for longer
            let fill = env.powi(4) * (0.55 + 0.5 * t.frac("density"));
            let k = smoothstep(0.38, 0.62, p);
            paint(t.w, t.h, |x, y| {
                let (nx, ny) = (x / t.hf * size, (y / t.hf + p * rise) * size);
                let warp = fbm(nx * 0.8, ny * 0.8 + 3.0, seed ^ 0x17);
                let n = fbm(nx + warp * 1.6, ny + warp * 0.8, seed);
                let a = smoothstep(0.75 - fill, 1.25 - fill, n + 0.25 * env).min(1.0) * smoothstep(0.0, 0.12, env);
                let light = 0.55 + 0.65 * fbm(nx * 1.3 + warp, ny * 1.3 - 0.35, seed ^ 0x3);
                let c = mix(t.pa(x, y), t.pb(x, y), k);
                over(c, [col[0] * light * a, col[1] * light * a, col[2] * light * a, a])
            })
        }
        "shatter_glass" => shatter(t),
        "water_drop" => {
            let c = t.center();
            let far = far_from(t, c);
            let n = t.num("waves").max(1.0);
            let high = t.frac("amount") * 0.09 * t.hf;
            let front = p * 1.35 - 0.1;
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - c.0, y - c.1);
                let r = (rx * rx + ry * ry).sqrt();
                let d = r / far - front;
                // rings trail behind the front and fade towards the middle and both ends
                let ring = if d > 0.1 { 0.0 } else { (d * n * 12.0).sin() * (-(d * 3.4).powi(2)).exp() * (1.0 - smoothstep(0.0, 0.1, d)) };
                let push = ring * high * smoothstep(0.0, 0.1, p) * (1.0 - smoothstep(0.75, 1.0, p));
                let (sx, sy) = if r > 1.0 { (x + rx / r * push, y + ry / r * push) } else { (x, y) };
                let glint = 1.0 + 0.5 * (push / high.max(1.0)) * (rx + ry) / (r + 1.0);
                let v = mix(t.sac(sx, sy), t.sbc(sx, sy), 1.0 - smoothstep(-0.08, 0.02, d));
                [(v[0] * glint).max(0.0), (v[1] * glint).max(0.0), (v[2] * glint).max(0.0), v[3]]
            })
        }
        "swirl_twist" => {
            let c = t.center();
            let reach = (t.frac("size") * t.wf.max(t.hf) * 0.6).max(1.0);
            let turn = t.num("rotation").to_radians() * if t.choice("spin") == 0 { -1.0 } else { 1.0 };
            let k = mid_mix(p);
            let wind = |q: f32| (q.min(0.62) / 0.62).powi(2);
            // the old shot winds up, the new one unwinds from the same side
            let (wa, wb) = (turn * wind(p), -turn * wind(1.0 - p));
            paint(t.w, t.h, |x, y| {
                let (rx, ry) = (x - c.0, y - c.1);
                let f = (1.0 - (rx * rx + ry * ry).sqrt() / reach).max(0.0).powi(2);
                let at = |img: &Image, w: f32| {
                    let (s, cs) = (w * f).sin_cos();
                    img.sample_bilinear_clamped(c.0 + rx * cs - ry * s, c.1 + rx * s + ry * cs)
                };
                if k <= 0.0 {
                    at(t.a, wa)
                } else if k >= 1.0 {
                    at(t.b, wb)
                } else {
                    mix(at(t.a, wa), at(t.b, wb), k)
                }
            })
        }
        "dream_waves" => {
            let k = smoothstep(0.2, 0.8, p);
            let base = paint(t.w, t.h, |x, y| mix(t.pa(x, y), t.pb(x, y), k));
            let high = t.frac("amount") * 0.05 * t.wf * env;
            let soft = blurred(&base, t.frac("blur") * 16.0 * u * env);
            let halo = blurred(&base, 40.0 * u);
            let glow = t.frac("glow") * env * 0.8;
            paint(t.w, t.h, |x, y| {
                let v = y / t.hf;
                let sx = x + high * ((v * 11.0 + p * 13.0).sin() + 0.4 * (v * 23.0 - p * 9.0).sin());
                let c = soft.sample_bilinear_clamped(sx, y);
                let g = halo.sample_bilinear_clamped(sx, y);
                [c[0] + g[0] * glow, c[1] + g[1] * glow, c[2] + g[2] * glow, c[3]]
            })
        }
        "dust_away" => {
            let grain = t.px("grain").max(1.0);
            let wind = t.frac("wind") * 0.45 * t.hf;
            let (dx, dy) = t.dir();
            let start = if dx + dy < 0.0 { 1.0 } else { 0.0 };
            paint(t.w, t.h, |x, y| {
                let s = (x * dx + y * dy) / t.travel() + start;
                let n = fbm(x / t.hf * 4.0, y / t.hf * 4.0, seed);
                // how far this part has blown away
                let gone = |s: f32| ((p * 1.75 - s * 0.75 - (n - 0.5) * 0.35) / 0.8 - 0.08).clamp(0.0, 1.0) * smoothstep(0.0, 0.06, p);
                let q = gone(s);
                if q <= 0.0 {
                    return t.pa(x, y);
                }
                if q >= 1.0 {
                    return t.pb(x, y);
                }
                let (cx, cy) = ((x / grain).floor() as i32, (y / grain).floor() as i32);
                let h = hash(cx, cy, seed ^ 0x4d);
                // grains fly with the wind, each its own way
                let far = q * q * wind;
                let (ox, oy) = (dx * far + (h - 0.5) * far, dy * far + (hash(cx, cy, seed ^ 0x9) - 0.6) * far);
                let keep = hash(cx, cy, seed ^ 0x88) > smoothstep(0.0, 1.0, q);
                if keep { t.sac(x - ox, y - oy) } else { t.pb(x, y) }
            })
        }
        "lightning_strike" => {
            let col = t.color("color");
            let n = t.num("bolts").round().max(1.0) as i32;
            // two flashes, the second one hides the cut
            let hit = |at: f32, fall: f32| if p < at { smoothstep(at - 0.05, at, p) } else { (-(p - at) * fall).exp() };
            let flash = (0.45 * hit(0.22, 26.0) + hit(0.5, 9.0) * (1.0 - smoothstep(0.75, 1.0, p))) * smoothstep(0.0, 0.1, p);
            let lit = t.frac("flash") * 3.0 * flash;
            let bolts: Vec<Vec<(f32, f32)>> = (0..n).map(|i| bolt(t, i, seed)).collect();
            let show = if (0.16..0.8).contains(&p) { flash.min(1.0) } else { 0.0 };
            let src = if p < 0.5 { t.a } else { t.b };
            paint(t.w, t.h, |x, y| {
                let c = src.get_clamped(x as isize, y as isize);
                let mut light = lit * 0.35;
                let mut core = 0.0f32;
                if show > 0.01 {
                    for (i, b) in bolts.iter().enumerate() {
                        let d = b.windows(2).map(|s| to_line(x, y, s[0], s[1])).fold(f32::MAX, f32::min) / u;
                        let thick = if i == 0 { 1.0 } else { 0.55 };
                        core = core.max((1.0 - smoothstep(1.5 * thick, 4.5 * thick, d)) * show);
                        light += thick * show * 14.0 / (d + 9.0);
                    }
                }
                let gain = 1.0 + lit;
                let c = [c[0] * gain, c[1] * gain, c[2] * gain, c[3]];
                add_light(c, [col[0] + core * 3.0, col[1] + core * 3.0, col[2] + core * 3.0, 0.0], light * 0.5 + core)
            })
        }
        _ => return None,
    })
}

fn far_from(t: &Tx, c: (f32, f32)) -> f32 {
    let (x, y) = (c.0.max(t.wf - c.0), c.1.max(t.hf - c.1));
    (x * x + y * y).sqrt().max(1.0)
}

/// A jagged line from the top of the picture to (nearly) the bottom.
fn bolt(t: &Tx, i: i32, seed: u32) -> Vec<(f32, f32)> {
    let r = |k: i32| hash(i, k, seed);
    let (x0, x1) = ((0.2 + 0.6 * r(0)) * t.wf, (0.15 + 0.7 * r(1)) * t.wf);
    let down = if i == 0 { 1.05 } else { 0.4 + 0.5 * r(2) };
    (0..=22)
        .map(|k| {
            let v = k as f32 / 22.0;
            let wide = (vnoise(v * 5.0, i as f32 + 0.5, seed ^ 0x61) - 0.5) * 0.35 + (hash(k, i, seed ^ 0x5) - 0.5) * 0.07;
            (x0 + (x1 - x0) * v + wide * t.hf * (0.3 + v), v * down * t.hf)
        })
        .collect()
}

fn to_line(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let k = (((x - a.0) * vx + (y - a.1) * vy) / (vx * vx + vy * vy).max(1e-6)).clamp(0.0, 1.0);
    ((x - a.0 - vx * k).powi(2) + (y - a.1 - vy * k).powi(2)).sqrt()
}

/// One piece of glass on its way out.
struct Shard {
    site: (f32, f32),
    /// Where its middle is now, how it is turned and how large it still is.
    now: (f32, f32),
    turn: (f32, f32),
    zoom: f32,
    reach: f32,
    alpha: f32,
    shine: f32,
}

/// The old shot cracks from the centre out, and the pieces fly off to show the next one.
fn shatter(t: &Tx) -> Image {
    let p = t.p;
    let seed = t.seed();
    let n = t.num("pieces").round().clamp(2.0, 60.0) as i32;
    let c = t.center();
    let size = t.wf.max(t.hf);
    let (fall, spin) = (t.frac("gravity"), t.frac("turn"));
    // smaller pieces near the impact, as real glass breaks
    let sites: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let a = (i as f32 * 2.399_963) + hash(i, 0, seed) * 0.9;
            let r = ((i as f32 + 0.5) / n as f32).powf(0.75) * size * 0.75;
            (c.0 + a.cos() * r, c.1 + a.sin() * r)
        })
        .collect();
    let nearest = |x: f32, y: f32| {
        let (mut best, mut second, mut who) = (f32::MAX, f32::MAX, 0usize);
        for (i, s) in sites.iter().enumerate() {
            let d = (x - s.0).powi(2) + (y - s.1).powi(2);
            if d < best {
                (second, best, who) = (best, d, i);
            } else if d < second {
                second = d;
            }
        }
        (who, second.sqrt() - best.sqrt())
    };
    // how far each piece reaches from its middle, measured on a coarse grid
    let mut reach = vec![0.0f32; sites.len()];
    let step = (size / 96.0).max(1.0);
    let (gw, gh) = ((t.wf / step).ceil() as usize, (t.hf / step).ceil() as usize);
    for gy in 0..=gh {
        for gx in 0..=gw {
            let (x, y) = ((gx as f32 * step).min(t.wf), (gy as f32 * step).min(t.hf));
            let (who, _) = nearest(x, y);
            let s = sites[who];
            reach[who] = reach[who].max(((x - s.0).powi(2) + (y - s.1).powi(2)).sqrt() + 2.0 * step);
        }
    }
    let crack = smoothstep(0.02, 0.16, p);
    let shards: Vec<Shard> = sites
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let r = |k: i32| hash(i as i32, k, seed ^ 0xabc);
            let away = ((s.0 - c.0) / size, (s.1 - c.1) / size);
            let late = (away.0 * away.0 + away.1 * away.1).sqrt() * 0.18;
            let q = ((p - 0.14 - late) / (0.86 - late)).clamp(0.0, 1.0);
            let e = q * q * 0.6 + q * 0.4;
            Shard {
                site: *s,
                now: (s.0 + (away.0 * 1.5 + (r(0) - 0.5) * 0.4) * size * e, s.1 + ((away.1 * 1.2 + (r(1) - 0.5) * 0.3) * e + fall * 1.6 * q * q) * size),
                turn: (-(r(2) - 0.5) * 5.0 * spin * e).sin_cos(),
                zoom: 1.0 + (r(3) - 0.35) * 0.8 * e,
                reach: reach[i],
                alpha: 1.0 - smoothstep(0.72, 1.0, q),
                shine: 1.0 + (r(4) - 0.4) * 0.9 * smoothstep(0.0, 0.25, q),
            }
        })
        .collect();
    let line = 2.2 * t.unit().max(0.3);
    paint(t.w, t.h, |x, y| {
        let mut c = t.pb(x, y);
        for (i, s) in shards.iter().enumerate() {
            let (rx, ry) = ((x - s.now.0) / s.zoom, (y - s.now.1) / s.zoom);
            if s.alpha <= 0.0 || rx * rx + ry * ry > s.reach * s.reach {
                continue;
            }
            let (sn, cs) = s.turn;
            let (sx, sy) = (s.site.0 + rx * cs - ry * sn, s.site.1 + rx * sn + ry * cs);
            if sx < 0.0 || sy < 0.0 || sx >= t.wf || sy >= t.hf {
                continue;
            }
            let (who, gap) = nearest(sx, sy);
            if who != i {
                continue;
            }
            let v = t.sac(sx, sy);
            let edge = (1.0 - smoothstep(0.0, line, gap)) * crack * 0.7;
            let lit = [v[0] * s.shine + edge, v[1] * s.shine + edge, v[2] * s.shine + edge, v[3].max(edge)];
            c = over(c, scale4(lit, s.alpha));
        }
        c
    })
}
