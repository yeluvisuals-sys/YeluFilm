//! Printed looks: inks, dots, stamps, engraved lines and a worn poster.

use super::art::Art;
use super::math::{
    V2, V3, V4, abs, distance, edge, exp, float, floor, fract, ink, length, lum, max, min, mix, pow, rot, sat1, sel, sin, smoothstep, sqrt, step, un4, v2, v3,
    v31,
};

pub(super) struct Print<'a>(pub &'a Art<'a>);
impl<'a> std::ops::Deref for Print<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.0
    }
}
impl Print<'_> {
    fn art(&self, q: V2, r: f32) -> V4 {
        let c = self.low(q, r);
        if self.flat {
            let t = (q.y - self.area.y) / self.area.w;
            let s = (q.x - self.area.x) / self.area.z;
            return v31(V3::splat(sat1(0.12 + 0.62 * t + 0.10 * sin(s * 5.0 + t * 2.0))), c.w);
        }
        v31(un4(c), c.w)
    }
    fn dens(&self, c: V3) -> f32 {
        sat1(pow(1.0 - lum(c), mix(2.2, 0.55, self.p(2) / 100.0)))
    }

    fn dots(&self, q: V2, deg: f32, cell: f32, k: i32) -> f32 {
        let g = rot(q, deg) / cell;
        let id = floor(g) + 0.5;
        let mut m = 0.0;
        for j in -1..=1 {
            for i in -1..=1 {
                let c = id + v2(float(i), float(j));
                let a = self.art(rot(c * cell, -deg), cell);
                let mut v = self.dens(a.xyz());
                if k == 1 {
                    v = sat1(0.95 * sat1(1.25 - abs(lum(a.xyz()) - 0.48) * 2.3));
                }
                let r = sqrt(v) * 0.76;
                m = max(m, sat1((r - distance(g, c)) * cell / 1.3 + 0.5) * step(0.02, v));
            }
        }
        m
    }

    fn worn(&self, q: V2, s: f32) -> f32 {
        let g = self.p(3) / 100.0;
        let w = self.p(4) / 100.0;
        let fine = self.fbm(q / self.un(0.55) + s * 13.0, 3);
        let blot = self.fbm(q / self.un(9.0) + s * 29.0, 4);
        let mut k = 1.0 - g * 0.85 * smoothstep(0.52, 0.74, fine);
        let lim = mix(0.95, 0.44, w);
        k *= 1.0 - smoothstep(lim, lim + 0.09, blot * 0.62 + fine * 0.38) * min(1.0, w * 4.0);
        k
    }
    fn scratches(&self, q: V2) -> f32 {
        let w = self.p(4) / 100.0;
        let mut s = 0.0;
        for i in 0..3 {
            let r = rot(q, 20.0 + float(i) * 57.0) / self.un(1.0);
            let lane = floor(r.x / 9.0);
            let x = fract(r.x / 9.0) - self.h1(v2(lane, 5.0 + float(i)));
            let on = step(1.0 - w * 0.55, self.h1(v2(lane, floor(r.y / 70.0) + 40.0 * float(i))));
            s = max(
                s,
                on * smoothstep(0.028, 0.010, abs(x + (self.noise(v2(r.y / 9.0, lane)) - 0.5) * 0.18))
                    * smoothstep(0.35, 0.6, self.noise(v2(r.y / 5.0, lane + 9.0))),
            );
        }
        s
    }
    fn creases(&self, q: V2) -> f32 {
        let u = (q - self.area.xy()) / self.area.zw();
        let j = (self.fbm(q / self.un(4.0), 3) - 0.5) * self.un(1.6);
        let d = min(min(abs(u.x - 0.5) * self.area.z, abs(u.y - 0.34) * self.area.w), abs(u.y - 0.67) * self.area.w) + j;
        exp(-abs(d) / self.un(0.55)) * smoothstep(0.3, 0.62, self.noise(q / self.un(2.2) + 3.0))
    }
    fn mul(&self, base: V3, inkc: V3, a: f32) -> V3 {
        base * mix(V3::splat(1.0), inkc, a)
    }

    pub(super) fn paint(&self, q0: V2) -> V4 {
        let q = q0 + (v2(self.fbm(q0 / self.un(1.1), 3), self.fbm(q0 / self.un(1.1) + 50.0, 3)) - 0.5) * self.un(2.6) * self.p(5) / 100.0;
        let sh = self.un(self.p(6) * 0.045) * v2(0.9, -0.55);
        let cell = self.un(0.7 + self.p(0) * 0.055) * sel(1.0, 0.6, self.full);
        match self.style {
            0 => self.riso(q0, q, sh, cell),
            1 => self.comic(q, sh, cell),
            2 => self.halftone(q0, q, cell),
            3 => self.stamp(q0, q),
            4 => self.screen(q0, q, sh),
            5 => self.engraving(q0, q, cell),
            _ => self.worn_poster(q0, q, sh),
        }
    }
    fn fibres(&self, q: V2) -> f32 {
        1.0 + (self.fbm(q / self.un(0.5), 3) - 0.5) * 0.10 + (self.fbm(q / self.un(7.0), 2) - 0.5) * 0.05
    }
    fn on_paper(&self, q0: V2, paper: V3, c: V3, cov: f32, a: f32) -> V4 {
        if self.p(7) < 0.5 {
            return ink(c, sat1(cov));
        }
        ink(mix(paper * self.fibres(q0), c, sat1(cov)), a)
    }
    fn riso(&self, q0: V2, q: V2, sh: V2, cell: f32) -> V4 {
        let a = self.src(q).w;
        let q2 = q + sh;
        let a2 = self.src(q2).w;
        let deg = self.p(1);
        let d1 = self.dots(q, deg, cell, 0) * a * self.worn(q, 1.0);
        let ar = self.art(q2, self.un(0.4));
        let g2 = sat1(self.dots(q2, deg + 45.0, cell, 1) * 0.75 + 0.25 * step(self.grain(q0 + 400.0), self.dens(ar.xyz()))) * a2 * self.worn(q2, 2.0);
        let c = self.mul(self.mul(V3::splat(1.0), self.c[1], g2), self.c[0], d1);
        if self.p(7) < 0.5 {
            return ink(c, sat1(1.0 - (1.0 - d1) * (1.0 - g2)));
        }
        ink(self.c[2] * self.fibres(q0) * c, max(a, a2))
    }
    fn outlines(&self, q: V2) -> f32 {
        if self.flat {
            return 0.0;
        }
        let o = self.un(0.7);
        let gx = lum(self.art(q + v2(o, 0.0), o).xyz()) - lum(self.art(q - v2(o, 0.0), o).xyz());
        let gy = lum(self.art(q + v2(0.0, o), o).xyz()) - lum(self.art(q - v2(0.0, o), o).xyz());
        smoothstep(0.16, 0.26, length(v2(gx, gy)))
    }
    fn comic(&self, q: V2, sh: V2, cell: f32) -> V4 {
        let a = self.src(q).w;
        let q2 = q + sh;
        let a2 = self.src(q2).w;
        let t = self.p(2) / 100.0;
        let deg = self.p(1);
        let l = lum(self.art(q, self.un(0.5)).xyz());
        let g = rot(q2, deg) / cell;
        let id = floor(g) + 0.5;
        let v = sat1((mix(1.05, 0.72, 1.0 - t) - lum(self.art(rot(id * cell, -deg), cell).xyz())) * 1.5);
        let dt = sat1((sqrt(v) * 0.62 - distance(g, id)) * cell / 1.3 + 0.5) * a2;
        let shade = smoothstep(0.02, -0.02, l - 0.38 * (0.5 + t)) * a;
        let rim = edge(abs(self.sd(q)) - self.un(1.5)) * sel(1.0, 0.0, self.full);
        let bl = max(sat1(smoothstep(0.02, -0.02, l - 0.16 * (0.5 + t))) * sel(1.0, 0.0, self.flat), self.outlines(q)) * a;
        let kk = max(bl, rim) * self.worn(q, 1.0);
        let r2 = max(dt, shade * 0.92) * self.worn(q2, 2.0);
        let c = mix(self.mul(V3::splat(1.0), self.c[1], r2), self.c[0], kk);
        if self.p(7) < 0.5 {
            return ink(c, sat1(max(r2, kk)));
        }
        ink(mix(self.c[2] * c, self.c[0], kk), max(a, rim))
    }
    fn halftone(&self, q0: V2, q: V2, cell: f32) -> V4 {
        let a = self.src(q).w;
        self.on_paper(q0, self.c[1], self.c[0], self.dots(q, self.p(1), cell, 0) * a * self.worn(q, 1.0), a)
    }
    fn stamp(&self, q0: V2, q: V2) -> V4 {
        let a = self.src(q).w;
        let mut on = 1.0;
        if !self.flat {
            let th = mix(0.25, 0.85, self.p(2) / 100.0);
            on = smoothstep(0.05, -0.05, lum(self.art(q, self.un(0.3)).xyz()) - th - (self.fbm(q / self.un(1.5), 2) - 0.5) * 0.2);
        }
        let rim = exp(-abs(self.sd(q) + self.un(0.8)) / self.un(0.7));
        let press = 0.70 + 0.5 * self.fbm(q / self.un(22.0) + 3.0, 2);
        self.on_paper(q0, self.c[1], self.c[0] * (1.0 - rim * 0.12), a * on * self.worn(q, 1.0) * sat1(press + rim * 0.35), a)
    }
    fn screen(&self, q0: V2, q: V2, sh: V2) -> V4 {
        let a = self.src(q).w;
        let k = mix(-0.16, 0.16, self.p(2) / 100.0);
        let n = (self.fbm(q / self.un(1.2), 3) - 0.5) * 0.07;
        let l3 = lum(self.art(q + sh, self.un(0.5)).xyz()) + n;
        let l2 = lum(self.art(q, self.un(0.5)).xyz()) + n;
        let l1 = lum(self.art(q - sh * 0.6, self.un(0.4)).xyz()) + n;
        let w = 0.012;
        let i3 = smoothstep(w, -w, l3 - 0.78 - k) * self.src(q + sh).w * self.worn(q, 1.0);
        let i2 = smoothstep(w, -w, l2 - 0.55 - k) * a * self.worn(q, 2.0);
        let i1 = smoothstep(w, -w, l1 - 0.30 - k) * self.src(q - sh * 0.6).w * self.worn(q, 3.0);
        let c = mix(mix(self.c[2], self.c[1], i2), self.c[0], i1);
        self.on_paper(q0, self.c[3], c, 1.0 - (1.0 - i3) * (1.0 - i2) * (1.0 - i1), a)
    }
    fn engraving(&self, q0: V2, q: V2, cell: f32) -> V4 {
        let a = self.src(q).w;
        let deg = self.p(1);
        let g0 = rot(q, deg);
        let bend = (lum(self.art(q, self.un(5.0)).xyz()) - 0.5) * cell * 2.2;
        let y = (g0.y + bend) / cell;
        let v = self.dens(self.art(q, cell * 0.7).xyz());
        let line = sat1((v * 0.52 - abs(fract(y) - 0.5)) * cell / 1.2 + 0.5) * step(0.03, v);
        let g1 = rot(q, deg + 60.0);
        let v2 = sat1((v - 0.62) * 2.4);
        let cross = sat1((v2 * 0.45 - abs(fract(g1.y / cell) - 0.5)) * cell / 1.2 + 0.5) * step(0.03, v2);
        self.on_paper(q0, self.c[1], self.c[0], max(line, cross) * a * self.worn(q, 1.0), a)
    }
    fn worn_poster(&self, q0: V2, q: V2, sh: V2) -> V4 {
        let base = self.src(q);
        let a = base.w;
        let t = self.p(2) / 100.0;
        let r = self.src(q + sh * 0.7);
        let b = self.src(q - sh * 0.7);
        let k = v3(r.x / max(r.w, 1e-3), un4(base).y, b.z / max(b.w, 1e-3));
        let mut c = mix(k, V3::splat(lum(k)), 0.18) * 0.90 + 0.07;
        c *= 1.0 - (0.5 - t) * -0.35 - max(t - 0.5, 0.0) * 0.5;
        let folded = self.creases(q0);
        let sc = max(self.scratches(q0), folded * min(1.0, self.p(4) / 45.0));
        let cov = a * self.worn(q, 1.0) * (1.0 - sc * 0.9);
        if self.p(7) < 0.5 {
            return ink(c, sat1(cov));
        }
        ink(mix(self.c[0] * self.fibres(q0) * (1.0 - 0.10 * folded), c, sat1(cov)), a)
    }
}
