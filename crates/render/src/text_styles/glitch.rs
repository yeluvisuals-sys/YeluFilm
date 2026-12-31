//! Broken signals: split colours, jumping rows, tape, blocks, haze, a stuck scanner and one-bit pixels.

use super::art::Art;
use super::math::{V2, V3, V4, abs, clamp, dir_of, exp, float, floor, fract, ink, lum, max, min, mix, over, sat1, sel, sin, smoothstep, step, un4, v2, v31};

pub(super) struct Glitch<'a>(pub &'a Art<'a>);
impl<'a> std::ops::Deref for Glitch<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.0
    }
}
impl Glitch<'_> {
    fn premul_shift(&self, q: V2, o: V2) -> V4 {
        let k = self.p(2) / 100.0;
        let m = self.src(q);
        if k <= 0.0 {
            return m;
        }
        let a = self.src(q - o);
        let b = self.src(q + o);
        if self.flat {
            let s = 1.0 - (1.0 - a.w) * (1.0 - b.w);
            let c = min(self.c[0] * a.w + self.c[1] * b.w, V3::splat(1.0));
            return over(m, v31(min(c, V3::splat(s)), s));
        }
        let al = max(m.w, max(a.w, b.w));
        let big_a = self.c[0];
        let big_b = self.c[1];
        let sum = max(big_a + big_b, V3::splat(0.35));
        let wa = big_a / sum;
        let wb = big_b / sum;
        let c = a.xyz() * wa + b.xyz() * wb;
        v31(mix(c, m.xyz(), V3::splat(0.12)), al)
    }
    fn row_split(&self) -> V2 {
        dir_of(self.p(5)) * self.un(self.p(2) * sel(0.10, 0.032, self.full))
    }
    fn finish(&self, q: V2, c0: V4) -> V4 {
        let mut c = c0;
        let sc = self.p(3) / 100.0;
        let n = self.p(4) / 100.0;
        if sc > 0.0 {
            let big_l = max(3.0, self.un(1.5));
            c = v31(c.xyz() * (1.0 - sc * 0.6 * smoothstep(0.25, 0.6, abs(fract(q.y / big_l) * 2.0 - 1.0))), c.w);
        }
        if n > 0.0 {
            let g = (self.grain(q) - 0.5) * n * 0.55;
            c = v31(clamp(c.xyz() + g * c.w, V3::splat(0.0), V3::splat(c.w)), c.w);
        }
        c
    }
    fn split(&self, q: V2) -> V4 {
        let sp = self.row_split();
        self.finish(q, self.premul_shift(q, sp))
    }
    fn slices(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let wide = max(self.area.z, self.unit * 100.0);
        let sp = self.row_split();
        let big_l = self.un(mix(1.5, 16.0, s));
        let y = q.y / big_l;
        let row = floor(y + self.noise(v2(floor(y), 2.0)) * 0.9);
        let r = self.h2(v2(row, 11.0));
        let on = step(1.0 - 0.25 - k * 0.45, r.y);
        let j = (r.x - 0.5) * 2.0;
        let x = j * abs(j) * on * k * wide * 0.28;
        self.finish(q, self.premul_shift(q - v2(x, 0.0), sp * (1.0 + on * 1.6)))
    }
    fn vhs(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let sp = self.row_split();
        let big_l = self.un(1.0);
        let y = q.y / big_l;
        let mut x = (self.noise(v2(y * 0.35, 1.0)) - 0.5) * k * self.un(5.0) + (self.noise(v2(y * 2.2, 5.0)) - 0.5) * k * self.un(1.8);
        let band = smoothstep(0.80, 0.95, self.noise(v2(y * 0.045 * mix(3.0, 0.6, s), 19.0)));
        x += band * (self.noise(v2(y * 1.1, 7.0)) - 0.3) * k * self.un(38.0);
        let p = q - v2(x, 0.0);
        let mut c = self.premul_shift(p, sp * (1.0 + band));
        let ch = self.low(p - v2(self.un(3.0), 0.0), self.un(3.5));
        let l = lum(c.xyz());
        let soft_ = v31(clamp(V3::splat(l) + (ch.xyz() - lum(ch.xyz())) * 1.35, V3::splat(0.0), V3::splat(max(c.w, 1e-4))), c.w);
        c = mix(c, soft_, 0.55 * (sel(1.0, 0.0, self.flat)));
        let snow = step(0.985 - 0.05 * band, self.noise(v2(q.x / self.un(5.0), floor(q.y / max(1.0, self.un(0.45))) * 3.7))) * self.p(4) / 100.0;
        c = v31(mix(c.xyz(), V3::splat(c.w), snow * c.w), c.w);
        self.finish(q, c)
    }
    fn blocks(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let wide = max(self.area.z, self.unit * 100.0);
        let sp = self.row_split();
        let big_b = self.un(mix(4.0, 34.0, s));
        let mut o = V2::splat(0.0);
        let mut f = 0.0;
        let mut tint = 0.0;
        for i in 0..3 {
            let g = q / v2(big_b * (1.6 - float(i) * 0.45), big_b * (0.55 - float(i) * 0.14));
            let r = self.h2(floor(g) + float(i) * 57.0);
            let r2 = self.h2(floor(g) + 200.0 + float(i) * 31.0);
            if r.x < k * 0.42 {
                o += (r2 - 0.5) * v2(wide * 0.22, self.un(16.0)) * k;
                f = 1.0;
                if r.y < 0.16 {
                    tint = 1.0 + step(0.08, r.y);
                }
            }
        }
        let mut c = self.premul_shift(q - o, sp * (1.0 + f * 1.5));
        if tint > 0.5 {
            let t = sel(self.c[1], self.c[0], tint < 1.5);
            c = v31(mix(c.xyz(), t * c.w, 0.8), c.w);
        }
        self.finish(q, c)
    }
    fn haze(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let wide = max(self.area.z, self.unit * 100.0);
        let sp = self.row_split();
        let v = dir_of(self.p(5));
        let big_l = k * wide * 0.30;
        let mut c = V4::splat(0.0);
        let mut w = 0.0;
        let j = self.grain(q) - 0.5;
        for i in 0..48 {
            let t = (float(i) + 0.5 + j) / 48.0;
            let g = exp(-t * 2.2);
            let p = q - v * big_l * t;
            let b = self.low(p, big_l / 48.0 + 1.0);
            let hue = mix(V3::splat(1.0), mix(self.c[0], self.c[1], t) * 1.5, self.p(2) / 100.0 * t);
            c += v31(min(b.xyz() * hue, V3::splat(b.w)), b.w) * g;
            w += g;
        }
        c /= w;
        let m = self.premul_shift(q, sp * 0.4);
        self.finish(q, over(m * 0.42, c * 0.95))
    }
    fn smear(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let wide = max(self.area.z, self.unit * 100.0);
        let sp = self.row_split();
        let v = q.y / self.un(100.0);
        let zone = smoothstep(0.42, 0.60, self.noise(v2(v * mix(9.0, 1.6, s), 3.0)));
        let big_h = self.un(mix(6.0, 45.0, s)) * k * 2.0;
        let row = floor(q.y / max(big_h, 1.0));
        let y0 = (row + 0.35) * max(big_h, 1.0);
        let mut p = q;
        p.y = mix(q.y, y0, zone * sat1(k * 1.6));
        p.x += (self.noise(v2(q.y / self.un(6.0), 9.0)) - 0.5) * zone * k * wide * 0.32 + zone * sin(q.y / self.un(9.0)) * k * self.un(9.0);
        self.finish(q, self.premul_shift(p, sp * (1.0 + zone * 2.0)))
    }
    fn dither(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let px = max(1.0, floor(self.un(0.45 + self.p(1) * 0.035) * sel(1.0, 0.42, self.full) + 0.5));
        let i = floor(q / px);
        let c = self.low((i + 0.5) * px, px);
        let mut l = lum(un4(c));
        if self.flat {
            l = sat1(0.95 * (i.y * px - self.area.y) / self.area.w + 0.03);
        }
        // how early each pixel of an 8 x 8 block turns light, by mixing the bits of its column and row
        let (x, y) = (i.x as i32, i.y as i32);
        let mut b = 0.0;
        for j in 0..3 {
            let (bx, by) = (x >> (2 - j) & 1, y >> (2 - j) & 1);
            b += float((bx ^ by) * 2 + by) * 4.0_f32.powi(j);
        }
        let on = step((b + 0.5) / 64.0, sat1((l - 0.5) * 1.15 + 0.5 + (0.5 - k) * -0.8));
        ink(mix(self.c[0], self.c[1], on), step(0.5, c.w))
    }
    pub(super) fn paint(&self, q: V2) -> V4 {
        match self.style {
            0 => self.split(q),
            1 => self.slices(q),
            2 => self.vhs(q),
            3 => self.blocks(q),
            4 => self.haze(q),
            5 => self.smear(q),
            _ => self.dither(q),
        }
    }
}
