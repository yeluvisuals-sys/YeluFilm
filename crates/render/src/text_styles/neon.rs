//! Neon and retro: glowing tubes, lit letters, outlines and stripes.

use super::art::Art;
use super::math::{
    V2, V3, V4, abs, dir_of, dot, edge, exp, float, fract, ink, length, max, min, mix, normalize, over, sat1, sel, sin, smoothstep, step, v2, v3, v31,
};

pub(super) struct Neon<'a>(pub &'a Art<'a>);
impl<'a> std::ops::Deref for Neon<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.0
    }
}
impl Neon<'_> {
    fn hot(&self, c: V3) -> V3 {
        mix(c, V3::splat(1.0), 0.88)
    }

    fn tube(&self, d0: f32, r: f32, c: V3) -> V4 {
        let d = abs(d0);
        let core = smoothstep(r * 0.62, r * 0.18, d);
        let body = edge(d - r);
        let g = self.p(1) / 100.0;
        let far = self.un(1.0 + self.p(2) * 0.16);
        let halo = (0.62 * exp(-max(d - r, 0.0) / (far * 0.35)) + 0.38 * exp(-max(d - r, 0.0) / far)) * g * sel(1.0, 0.55, d0 < 0.0);
        let col = mix(c * (0.86 + 0.14 * smoothstep(r, 0.0, d)), self.hot(c), core);
        over(ink(col, body), ink(mix(c, V3::splat(1.0), 0.12 * halo), sat1(halo)))
    }
    fn haze(&self, q: V2, c: V3, k: f32) -> V4 {
        let s = self.soft(q);
        let g = self.p(1) / 100.0;
        ink(c, sat1((s.y * 0.75 + s.z * 0.85) * g * k) * mix(0.35, 1.0, smoothstep(-self.un(6.0), self.un(2.0), self.sd(q))))
    }

    fn add(&self, a: V4, b: V4) -> V4 {
        let al = 1.0 - (1.0 - a.w) * (1.0 - b.w);
        let c = a.xyz() + b.xyz() - a.xyz() * b.xyz();
        v31(min(c, V3::splat(al)), al)
    }
    fn ramp3(&self, t: f32, a: V3, b: V3, c: V3) -> V3 {
        if t < 0.5 {
            return mix(a, b, smoothstep(0.0, 1.0, t * 2.0));
        }
        mix(b, c, smoothstep(0.0, 1.0, t * 2.0 - 1.0))
    }

    fn tube_letters(&self, q: V2) -> V4 {
        let d = self.sd(q);
        let r = self.un(0.5 + self.p(0) * 0.045);
        let c0 = self.c[0];
        let t = self.tube(d + r * 0.2, r, c0);
        self.add(t, self.haze(q, c0, 0.55))
    }
    fn double_tube(&self, q: V2) -> V4 {
        let d = self.sd(q);
        let r = self.un(0.5 + self.p(0) * 0.045);
        let c0 = self.c[0];
        let c1 = self.c[1];
        let g = self.un(self.p(3) * 0.13) + r * 2.0;
        let a = self.tube(d + r * 0.6, r, c0);
        let b = self.tube(d - g, r, c1);
        self.add(self.add(a, b), self.add(self.haze(q, c1, 0.4), self.haze(q, c0, 0.15)))
    }
    fn filled(&self, q: V2) -> V4 {
        let d = self.sd(q);
        let c0 = self.c[0];
        let s = self.soft(q);
        let a = self.src(q).w;
        let inner = smoothstep(0.0, -self.un(5.0), d);
        let face = mix(mix(c0, V3::splat(1.0), 0.55), V3::splat(1.0), 0.35 + 0.65 * inner);
        let g = self.p(1) / 100.0;
        let far = self.un(1.0 + self.p(2) * 0.16);
        let hal = sat1((0.75 * exp(-max(d, 0.0) / (far * 0.35)) + 0.35 * s.y + 0.8 * s.z) * g * 1.15);
        over(ink(face, a), ink(mix(c0, V3::splat(1.0), 0.25 * exp(-max(d, 0.0) / self.un(1.5))), hal))
    }
    fn outline(&self, q: V2) -> V4 {
        let d = self.sd(q);
        let r = self.un(0.5 + self.p(0) * 0.045);
        let c0 = self.c[0];
        let g = self.un(self.p(3) * 0.16) + r;
        let t = self.tube(d - g, r, c0);
        let own = self.src(q);
        let lit = own.xyz() + c0 * own.w * 0.35 * exp(-max(-d, 0.0) / self.un(5.0)) * self.p(1) / 100.0;
        let glow = self.add(t, self.haze(q, c0, 0.7));
        let o = over(v31(min(lit, V3::splat(own.w)), own.w), glow);
        over(ink(t.xyz() / max(t.w, 1e-3), t.w * edge(abs(d - g) - r)), o)
    }
    fn eighties(&self, q: V2) -> V4 {
        let d = self.sd(q);
        let c1 = self.c[1];
        let u = (q - self.area.xy()) / self.area.zw();
        let a = self.src(q).w;
        let h = 0.52 + 0.035 * sin(u.x * 9.0) + 0.02 * sin(u.x * 23.0 + 1.0);
        let mut f = if u.y < h {
            let t = u.y / h;
            mix(self.c[0] * mix(0.35, 1.0, smoothstep(0.0, 0.55, t)), c1, smoothstep(0.35, 1.0, t))
        } else {
            let t = (u.y - h) / (1.0 - h);
            self.ramp3(t, self.c[2] * v3(0.18, 0.08, 0.22), self.c[2], mix(self.c[2], v3(1.0, 0.85, 0.6), 0.75))
        };
        f = mix(f, self.c[0] * 0.25, 0.7 * exp(-abs(u.y - h) * self.area.w / self.un(0.8)) * step(h, u.y));
        let w = self.un(0.4 + self.p(0) * 0.05);
        let e = self.un(0.4);
        let n = v2(self.sd(q + v2(e, 0.0)) - self.sd(q - v2(e, 0.0)), self.sd(q + v2(0.0, e)) - self.sd(q - v2(0.0, e))) / (2.0 * e);
        let shine = sat1(dot(n, normalize(v2(-0.6, -1.0))) * 0.5 + 0.5);
        let rim = mix(self.c[2] * 0.45, self.c[3], shine);
        let ln = self.p(4) / 100.0;
        if ln > 0.0 {
            f *= 1.0 - ln * 0.55 * smoothstep(0.35, 0.65, abs(fract(q.y / self.un(2.4)) * 2.0 - 1.0));
        }
        let mut o = over(ink(rim, edge(abs(d - w * 0.5) - w * 0.5)), ink(f, max(a, edge(d))));
        let sp = q - (self.top + v2(0.0, self.un(3.0)));
        let l = self.un(17.0);
        let star = max(exp(-abs(sp.y) / self.un(0.35)) * exp(-abs(sp.x) / (l * 0.32)), exp(-abs(sp.x) / self.un(0.35)) * exp(-abs(sp.y) / (l * 0.32)))
            + exp(-length(sp) / self.un(1.6));
        let g = self.p(1) / 100.0;
        let far = self.un(1.0 + self.p(2) * 0.16);
        let hal = sat1((0.8 * exp(-max(d - w, 0.0) / (far * 0.5)) + 0.6 * self.soft(q).z) * g);
        o = over(o, ink(self.c[2], hal));
        over(ink(V3::splat(1.0), sat1(star) * min(1.0, g * 2.0)), o)
    }
    fn sunset(&self, q: V2) -> V4 {
        let c0 = self.c[0];
        let c1 = self.c[1];
        let u = (q - self.area.xy()) / self.area.zw();
        let mut a = self.src(q).w;
        let k = self.p(4) / 100.0;
        let y = (u.y - 0.38) / 0.62;
        if y > 0.0 && k > 0.0 {
            let n = 7.0;
            let s = fract(y * n);
            let w = k * mix(0.12, 0.78, y);
            a *= 1.0 - sat1((w * 0.5 - abs(s - 0.5)) * self.area.w * 0.62 / n + 0.5);
        }
        let g = self.p(1) / 100.0;
        let s = self.soft(q);
        let col = self.ramp3(sat1(u.y), c0, c1, self.c[2]);
        over(ink(col, a), ink(mix(c1, self.c[2], 0.35), sat1((0.55 * s.y + 0.8 * s.z) * g)))
    }
    fn seventies(&self, q: V2) -> V4 {
        let d = self.sd(q);
        let c0 = self.c[0];
        let c1 = self.c[1];
        let own = self.src(q);
        let w = self.un(1.0 + self.p(0) * 0.13);
        let mut o = ink(self.c[3], edge(d - w * 3.0));
        o = over(ink(self.c[2], edge(d - w * 2.0)), o);
        o = over(ink(c1, edge(d - w)), o);
        over(ink(c0, own.w), o)
    }
    fn trail(&self, q: V2) -> V4 {
        let c0 = self.c[0];
        let c1 = self.c[1];
        let own = self.src(q);
        let v = dir_of(self.p(5));
        let len = self.un(self.p(6));
        let n = 72;
        let mut o = V4::splat(0.0);
        for i in 1..=n {
            let t = float(i) / float(n);
            let dd = self.sd(q - v * t * len);
            if dd < 0.5 {
                let c = sel(sel(self.c[3], self.c[2], t < 0.667), c1, t < 0.334);
                let al = edge(dd);
                o = over(o, ink(c, al));
                if o.w > 0.995 {
                    break;
                }
            }
        }
        over(ink(c0, own.w), o)
    }
    pub(super) fn paint(&self, q: V2) -> V4 {
        match self.style {
            0 => self.tube_letters(q),
            1 => self.double_tube(q),
            2 => self.filled(q),
            3 => self.outline(q),
            4 => self.eighties(q),
            5 => self.sunset(q),
            6 => self.seventies(q),
            _ => self.trail(q),
        }
    }
}
