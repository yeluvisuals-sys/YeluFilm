//! Ribbed glass, slats, echoes and line patterns, over letters and over footage.

use std::f32::consts::TAU;

use super::art::Art;
use super::math::{
    V2, V3, V4, abs, atan2, cos, dir_of, dot, edge, float, floor, fract, ink, int, length, log, lum, max, min, mix, over, rot, sat1, sel, sin, smoothstep,
    sqrt, un4, v2, v31,
};

pub(super) struct Optic<'a>(pub &'a Art<'a>);
impl<'a> std::ops::Deref for Optic<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.0
    }
}
impl Optic<'_> {
    fn axis(&self) -> V2 {
        dir_of(self.p(5))
    }
    fn heart(&self) -> V2 {
        self.area.xy() + self.area.zw() * v2(self.p(6), self.p(7)) / 100.0
    }
    fn tone(&self, c: V4, k: f32) -> V4 {
        let d = c.xyz() * (1.0 + min(k, 0.0));
        v31(mix(d, V3::splat(c.w), max(k, 0.0)), c.w)
    }
    fn in_box(&self, q: V2) -> f32 {
        let m = self.area.xy() + self.area.zw() * 0.5;
        let g = sel(self.un(6.0), 0.0, self.full);
        let d = abs(q - m) - self.area.zw() * 0.5 - g;
        edge(max(d.x, d.y))
    }
    fn dark(&self, q: V2) -> f32 {
        if self.flat {
            return smoothstep(self.un(0.9), -self.un(0.9), self.sd(q));
        }
        let c = self.low(q, self.un(0.9));
        (1.0 - lum(un4(c))) * c.w
    }
    fn reeded(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let sh = self.p(3) / 100.0;
        let d = self.axis();
        let m = self.area.xy() + self.area.zw() * 0.5;
        let big_s = self.un(mix(1.0, 24.0, s * s));
        let big_k = k * mix(16.0, 4.0, s);
        let mut c = V4::splat(0.0);
        for j in 0..8 {
            let u = dot(q - m, d) + (float(j) + 0.5) / 8.0 - 0.5;
            let f = fract(u / big_s) - 0.5;
            let p = q + d * f * big_s * big_k;
            let t = self.src(p);
            let g = f * 2.0;
            c += self.tone(t, sh * (0.45 * smoothstep(0.1, -0.95, g) - 0.75 * smoothstep(0.05, 1.0, g)));
        }
        c / 8.0
    }
    fn fan(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let sh = self.p(3) / 100.0;
        let o = self.heart();
        let v = q - o;
        let r = length(v) + 1e-3;
        let big_n = mix(90.0, 10.0, s);
        let big_r = self.un(100.0);
        let mut c = V4::splat(0.0);
        let bend = self.p(4) / 100.0 * 2.4;
        for j in 0..8 {
            let jj = (float(j) + 0.5) / 8.0 - 0.5;
            let a = atan2(v.y, v.x) + jj / r + bend * log(r / big_r + 0.08);
            let f = fract(a / TAU * big_n) - 0.5;
            let t = f * k * 1.6;
            let g = f * 2.0;
            let rr = r * (1.0 + f * k * 0.7);
            let b = atan2(v.y, v.x) + t;
            let p = o + v2(cos(b), sin(b)) * rr;
            c += self.tone(self.src(p), sh * (0.5 * smoothstep(0.0, -0.95, g) - 0.8 * smoothstep(0.0, 1.0, g)));
        }
        c / 8.0
    }
    fn slats(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let sh = self.p(3) / 100.0;
        let d = self.axis();
        let e = v2(-d.y, d.x);
        let m = self.area.xy() + self.area.zw() * 0.5;
        let big_s = self.un(mix(1.0, 30.0, s * s));
        let u = dot(q - m, d) / big_s;
        let i = floor(u);
        let r = self.h1(v2(i, 3.0));
        let way = sel(-1.0, 1.0, fract(i * 0.5) > 0.25);
        let c = self.src(q - e * way * k * self.un(34.0) * mix(1.0, 0.35 + r, self.p(4) / 100.0));
        let f = fract(u);
        self.tone(c, -sh * 0.6 * smoothstep(0.75, 1.0, f) + sh * 0.25 * smoothstep(0.2, 0.0, f))
    }
    fn echo(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let sh = self.p(3) / 100.0;
        let d = self.axis();
        let n = int(mix(4.0, 40.0, s));
        let big_l = k * self.un(110.0) / float(n);
        let w = max(0.6, self.un(mix(0.08, 1.4, self.p(8) / 100.0)));
        let mut a = 0.0;
        for i in 0..n {
            let o = q - d * big_l * float(i);
            let x = self.sd(o);
            let ring = edge(abs(x) - w * 0.5);
            let f = 1.0 - sh * float(i) / float(n);
            a = max(a * (1.0 - edge(x) * self.p(9)), ring * f);
        }
        ink(self.c[0], a)
    }
    fn stripes(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let d = self.axis();
        let big_s = self.un(mix(0.9, 9.0, s));
        let h = self.dark(q);
        let mut u = dot(q, d) / big_s;
        let mut th = 0.5;
        if self.flat {
            u += h * k;
        } else {
            u += (h - 0.5) * k * 1.5;
            th = mix(0.12, 0.92, sat1(h * 1.15));
        }
        let t = abs(fract(u) - 0.5) * 2.0;
        let on = sat1((th - (1.0 - t)) * big_s * 0.5 + 0.5);
        let cov = self.in_box(q) * sel(1.0, self.src(q).w, !self.flat);
        over(ink(self.c[0], on * cov), ink(self.c[1], cov * self.p(9)))
    }
    fn moire(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let d = self.axis();
        let e = v2(-d.y, d.x);
        let big_s = self.un(mix(0.8, 6.0, s));
        let h = self.dark(q);
        let turn = mix(6.0, 90.0, k);
        let d2 = dir_of(self.p(5) + turn);
        let w1 = 0.5 + 0.5 * sin(q.x / big_s * 0.0 + dot(q, e) / big_s * 1.2) * 0.35;
        let w2 = 0.5 + 0.5 * sin(dot(q, v2(-d2.y, d2.x)) / big_s * 1.2) * 0.35;
        let a = sat1((w1 - abs(fract(dot(q, d) / big_s) - 0.5) * 2.0) * big_s * 0.5 + 0.5);
        let b = sat1((w2 - abs(fract(dot(q, d2) / big_s) - 0.5) * 2.0) * big_s * 0.5 + 0.5);
        let cov = self.in_box(q);
        let c = mix(ink(self.c[1], a * 0.85), ink(self.c[0], b), h);
        over(c * cov, ink(self.c[2], cov * self.p(9)))
    }
    fn scales(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let g = self.un(1.2);
        let hz = self.soft(q).z;
        let gr = v2(self.soft(q + v2(g, 0.0)).z - self.soft(q - v2(g, 0.0)).z, self.soft(q + v2(0.0, g)).z - self.soft(q - v2(0.0, g)).z) / (2.0 * g)
            * self.un(100.0);
        let big_s = self.un(mix(1.0, 9.0, s));
        let p = q + gr * k * self.un(5.0);
        let mut a = rot(p, self.p(5)) / big_s;
        let row = floor(a.y);
        a.x += fract(row * 0.5);
        let f = fract(a) - 0.5;
        let light = sat1(0.55 + dot(gr, v2(0.5, 0.75)) * 0.55);
        let r = mix(0.10, 0.56, light) * mix(1.0, 0.55 + hz * 0.7, 0.6);
        let on = sat1((r - length(f * v2(1.0, 0.92))) * big_s + 0.5);
        let mut c = mix(self.c[1], self.c[0], on);
        if !self.flat {
            let l = lum(un4(self.low(q, big_s)));
            c = mix(self.c[1], self.c[0], sat1((sqrt(l) * 0.62 - length(f)) * big_s + 0.5));
        }
        ink(c, self.src(q).w)
    }
    fn shatter(&self, q: V2) -> V4 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let sh = self.p(3) / 100.0;
        let o = self.heart();
        let n = mix(28.0, 5.0, s);
        let mut best = V4::splat(0.0);
        let v = q - o;
        let a = atan2(v.y, v.x) / TAU * n;
        for i in -1..=1 {
            let w = floor(a) + float(i);
            let id = w - n * floor(w / n);
            let r = self.h2(v2(id, 7.0));
            let mid_ = (w + 0.5) / n * TAU;
            let t = v2(cos(mid_), sin(mid_));
            let p = q - t * (0.25 + r.x) * k * self.un(26.0) - v2(-t.y, t.x) * (r.y - 0.5) * k * self.un(12.0);
            let b = p - o;
            let ang = atan2(b.y, b.x) / TAU * n;
            let x = ang - w - n * ((ang - w - 0.5) / n).round();
            let inn = min(x, 1.0 - x) / n * TAU * length(b);
            let c = self.src(p) * sat1(inn - sh * self.un(1.6) + 0.5);
            best = over(best, c);
        }
        best
    }
    pub(super) fn paint(&self, q: V2) -> V4 {
        match self.style {
            0 => self.reeded(q),
            1 => self.fan(q),
            2 => self.slats(q),
            3 => self.echo(q),
            4 => self.stripes(q),
            5 => self.moire(q),
            6 => self.scales(q),
            _ => self.shatter(q),
        }
    }
}
