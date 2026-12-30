//! Paper collage: stickers, cut-outs, torn paper, newspaper, cardboard and instant photos.

use super::art::Art;
use super::math::{
    V2, V3, V4, abs, clamp, dir_of, distance, dot, edge, exp, floor, fract, ink, length, lum, max, min, mix, over, pow, rot, sat1, sel, smoothstep, sqrt, step,
    un4, v2, v3,
};

pub(super) struct Paper<'a>(pub &'a Art<'a>);
impl<'a> std::ops::Deref for Paper<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.0
    }
}
impl Paper<'_> {
    fn facet(&self, p0: V2) -> f32 {
        let p = v2(p0.x - p0.y * 0.57735, p0.y * 1.1547);
        let i = floor(p);
        let f = p - i;
        let a = self.h1(i);
        let c = self.h1(i + 1.0);
        if f.x > f.y {
            let b = self.h1(i + v2(1.0, 0.0));
            return a + (b - a) * f.x + (c - b) * f.y;
        }
        let b = self.h1(i + v2(0.0, 1.0));
        a + (b - a) * f.y + (c - b) * f.x
    }
    fn folds(&self, q: V2) -> f32 {
        let w = v2(self.noise(q / self.un(17.0)), self.noise(q / self.un(17.0) + 40.0)) * 0.8;
        self.facet(q / self.un(26.0) + w) + 0.45 * self.facet(rot(q, 40.0) / self.un(11.0) + w) + 0.2 * self.facet(rot(q, 75.0) / self.un(4.5))
    }

    fn cut(&self, q: V2, big_l: f32) -> f32 {
        let g = rot(q, 17.0) / big_l;
        let p = v2(g.x - g.y * 0.57735, g.y * 1.1547);
        let i = floor(p);
        let f = p - i;
        let a = self.cut_at(i, big_l);
        let c = self.cut_at(i + 1.0, big_l);
        if f.x > f.y {
            let b = self.cut_at(i + v2(1.0, 0.0), big_l);
            return a + (b - a) * f.x + (c - b) * f.y;
        }
        let b = self.cut_at(i + v2(0.0, 1.0), big_l);
        a + (b - a) * f.y + (c - b) * f.x
    }
    fn cut_at(&self, i: V2, big_l: f32) -> f32 {
        let y = i.y / 1.1547;
        let q = rot(v2(i.x + y * 0.57735, y) * big_l, -17.0);
        self.hull(q) + (self.h1(i + 7.0) - 0.5) * big_l * 0.25
    }
    fn rbox(&self, p: V2, h: V2, r: f32) -> f32 {
        let d = abs(p) - h + r;
        length(max(d, V2::splat(0.0))) + min(max(d.x, d.y), 0.0) - r
    }

    fn sheet(&self, q: V2) -> V2 {
        let st = self.style;
        let b = self.un(self.p(0));
        let r = self.p(1) / 100.0;
        if st == 0 {
            let d = self.hull(q) - b;
            return v2(d, d);
        }
        if st == 5 {
            let c = self.area.xy() + self.area.zw() * 0.5;
            let h = self.area.zw() * 0.5 + b;
            let foot = b * 2.4;
            let d = self.rbox(q - c - v2(0.0, foot * 0.5), h + v2(0.0, foot * 0.5), self.un(0.8));
            return v2(d, d);
        }
        if st == 1 || st == 4 {
            let big_l = self.un(mix(5.0, 24.0, r));
            let d = min(self.cut(q, big_l) - b, self.hull(q) - b * 0.4);
            return v2(d, d);
        }
        self.ripped(q, b, r)
    }
    fn ripped(&self, q: V2, b: f32, r: f32) -> V2 {
        let big = (self.fbm(q / self.un(16.0), 3) - 0.5) * self.un(16.0) * r;
        let mid = (self.fbm(q / self.un(3.5) + 9.0, 4) - 0.5) * self.un(4.2) * r;
        let hair = (self.fbm(q / self.un(0.55) + 31.0, 3) - 0.5) * self.un(1.3) * (0.3 + r);
        let d = self.hull(q) - b + big + mid;
        let rim = self.un(1.1 + 3.6 * smoothstep(0.35, 0.75, self.noise(q / self.un(13.0) + 77.0)) * (0.35 + r));
        v2(min(d + hair, self.hull(q) - b * 0.12), d + rim + hair * 0.5 + (self.noise(q / self.un(1.4)) - 0.5) * self.un(0.8))
    }

    fn shadow(&self, q: V2, big_l: V2) -> V4 {
        let lift = self.un(1.0 + self.p(5) * 0.09);
        let wide = self.sheet_soft(q + big_l * lift, lift * 1.5);
        let near = self.sheet_soft(q + big_l * lift * 0.25, self.un(0.9));
        ink(v3(0.05, 0.04, 0.06), (1.0 - (1.0 - 0.55 * wide) * (1.0 - 0.4 * near)) * self.p(4) / 100.0)
    }
    fn stock(&self, q: V2, fib: f32) -> V3 {
        let t = self.p(2) / 100.0;
        let paper = self.c[0];
        let mott = self.fbm(q / self.un(6.0) + 5.0, 3) - 0.5;
        if self.style == 4 {
            let g = self.fbm(v2(q.x / self.un(3.5), q.y / self.un(0.35)), 3) - 0.5;
            let sp = smoothstep(0.80, 0.86, self.noise(v2(q.x / self.un(0.9), q.y / self.un(0.45))));
            return paper * (1.0 + t * (g * 0.35 + mott * 0.2 - sp * 0.2));
        }
        paper * (1.0 + t * (fib * 0.16 + mott * 0.10))
    }
    fn news(&self, q: V2, paper: V3) -> V4 {
        let c = self.src(q);
        let cell = self.un(0.8 + self.p(7) * 0.035);
        let g = rot(q, 45.0) / cell;
        let id = floor(g) + 0.5;
        let lc = self.low(rot(id * cell, -45.0), cell);
        let tone = pow(sat1((lum(un4(lc)) - 0.04) * 1.12), 0.8);
        let rad = sqrt(1.0 - tone) * 0.78;
        let dt = sat1((rad - distance(g, id)) * cell / 1.2 + 0.5);
        let m = mix(dt, sat1((0.55 - lum(un4(c))) * 4.0 + 0.5), 0.25) * 0.93;
        let line = self.un(3.2);
        let row = floor(q.y / line);
        let ly = fract(q.y / line);
        let word = q.x / self.un(1.0) + self.h1(v2(row, 3.0)) * 50.0;
        let gap = step(0.18, fract(word / 5.0 + self.noise(v2(word * 0.35, row * 7.0)) * 0.9));
        let glyph = step(0.42, self.noise(v2(word * 2.6, row * 13.0 + floor(ly * 5.0) * 3.1)));
        let txt = step(0.3, ly) * step(ly, 0.72) * gap * glyph * 0.5;
        over(ink(mix(paper, self.c[1], m), sat1(c.w)), ink(mix(paper, self.c[1], txt), 1.0))
    }
    fn card(&self, q: V2, paper0: V3) -> V4 {
        let d = max(max(self.area.x - q.x, q.x - self.area.x - self.area.z), max(self.area.y - q.y, q.y - self.area.y - self.area.w));
        let mut paper = mix(paper0, self.c[1] * (1.0 + 0.10 * (q.y - self.area.y) / self.area.w), edge(d));
        paper *= 1.0 - 0.16 * exp(-abs(min(d, 0.0)) / self.un(0.9)) * step(d, 0.0);
        over(self.src(q), ink(paper, 1.0))
    }
    fn printed(&self, q: V2, s: V2, fib: f32) -> V4 {
        let st = self.style;
        let paper = self.stock(q, fib);
        if st == 5 {
            return self.card(q, paper);
        }
        let c = self.src(q);
        if st == 4 {
            let k = un4(c);
            return over(ink(mix(k, k * paper * 1.5, 0.22), c.w), ink(paper, 1.0));
        }
        let mut face = over(c, ink(paper, 1.0));
        if st == 3 {
            face = self.news(q, paper);
        }
        if st == 2 || st == 3 {
            let core = v3(0.97, 0.96, 0.93) * (1.0 + fib * 0.22);
            face = mix(ink(core * (0.93 + 0.09 * self.noise(q / self.un(0.8))), 1.0), face, edge(s.y / self.un(0.25)));
        }
        face
    }
    fn relief(&self, q: V2, col0: V3, big_l: V2, s: V2) -> V3 {
        let mut col = col0;
        let st = self.style;
        let e = self.un(0.35);
        let k = self.p(3) / 100.0;
        let t = self.p(2) / 100.0;
        if k > 0.0 {
            let h0 = self.folds(q);
            let g = v2(self.folds(q + v2(e, 0.0)) - h0, self.folds(q + v2(0.0, e)) - h0) / e * self.unit * 10.0;
            let sh = clamp(dot(g, -big_l), -1.6, 1.6);
            col *= 1.0 + sh * k * 0.32;
            col += max(sh - 0.35, 0.0) * k * 0.16;
        }
        if st != 4 && t > 0.0 {
            let g = self.fbm((q + big_l * self.un(0.25)) / self.un(0.45), 2) - self.fbm(q / self.un(0.45), 2);
            col *= 1.0 - g * t * 0.16;
        }
        let n = v2(self.sheet(q + v2(e, 0.0)).x - s.x, self.sheet(q + v2(0.0, e)).x - s.x) / e;
        let rim = exp(-max(-s.x, 0.0) / self.un(sel(0.45, 0.8, st == 0)));
        col *= 1.0 + dot(n, big_l) * rim * sel(0.16, 0.12, st == 0);
        if st == 0 {
            let w = dot(q - self.area.xy(), v2(0.8, 0.6)) / (self.area.z + self.area.w);
            col += 0.07 * smoothstep(0.16, 0.0, abs(w - 0.30)) + 0.04 * smoothstep(0.05, 0.0, abs(w - 0.52));
        }
        col
    }
    fn tape(&self, q: V2, below: V4) -> V4 {
        let mut at = self.top - v2(0.0, self.un(self.p(0) * 0.8));
        if self.style == 5 {
            at = v2(self.area.x + self.area.z * 0.5, self.area.y - self.un(self.p(0)));
        }
        let w = clamp(self.un(30.0), self.un(12.0), max(self.un(12.0), self.area.z * 0.42));
        let hgt = w * 0.27;
        let t = rot(q - at, 5.0);
        let tooth = abs(fract(t.y / (hgt * 0.22)) - 0.5) * hgt * 0.16;
        let d = max(abs(t.x) - w * 0.5 + tooth, abs(t.y) - hgt * 0.5);
        let ts = smoothstep(self.un(1.2), -self.un(1.2), max(abs(t.x + self.un(0.5)) - w * 0.5, abs(t.y - self.un(0.6)) - hgt * 0.5)) * 0.16;
        let out = over(ink(V3::splat(0.0), ts * (1.0 - edge(d))), below);
        let wr = self.noise(v2(t.x / self.un(1.2), t.y / self.un(9.0))) - 0.5;
        let col = v3(0.96, 0.91, 0.74) * (1.0 + wr * 0.13) + 0.10 * smoothstep(hgt * 0.08, 0.0, abs(t.y + hgt * 0.32));
        over(ink(clamp(col, V3::splat(0.0), V3::splat(1.0)), edge(d) * 0.74), out)
    }
    pub(super) fn paint(&self, q: V2) -> V4 {
        let big_l = dir_of(self.p(6));
        let s = self.sheet(q);
        let a = edge(s.x);
        let mut out = self.shadow(q, big_l);
        if a > 0.0 {
            let fib = self.fbm(q / self.un(0.5), 3) - 0.5;
            let col = self.relief(q, self.printed(q, s, fib).xyz(), big_l, s);
            out = over(ink(clamp(col, V3::splat(0.0), V3::splat(1.0)), a), out);
        }
        if self.p(8) > 0.5 {
            return self.tape(q, out);
        }
        out
    }
    fn sheet_soft(&self, q: V2, r: f32) -> f32 {
        smoothstep(r, -r, self.sheet(q).x)
    }
}
