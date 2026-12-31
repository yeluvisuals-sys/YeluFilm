//! Content that waves, melts, stretches and flows together.

use std::f32::consts::TAU;

use super::art::Art;
use super::math::{V2, V3, V4, abs, dir_of, dot, float, floor, ink, length, lum, max, mix, normalize, pow, rot, sat1, sin, smoothstep, sqrt, un4, v2, v3};

pub(super) struct Liquid<'a>(pub &'a Art<'a>);
impl<'a> std::ops::Deref for Liquid<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.0
    }
}
impl Liquid<'_> {
    fn wave1(&self, x: f32, k: f32) -> f32 {
        sin(x + self.h1(v2(k, 3.0)) * TAU) * 0.6 + sin(x * 1.73 + self.h1(v2(k, 4.0)) * TAU) * 0.28 + sin(x * 0.61 + self.h1(v2(k, 5.0)) * TAU) * 0.35
    }
    fn flow(&self, q: V2, s: f32) -> V2 {
        let e = 0.05;
        let o = self.seed * 3.7;
        let a = self.noise(q / s + o);
        v2(self.noise(q / s + o + v2(0.0, e)) - a, -(self.noise(q / s + o + v2(e, 0.0)) - a)) / e
    }

    fn drip(&self, x: f32, k: f32) -> f32 {
        let i = floor(x);
        let r = self.h2(v2(i, k));
        let c = 0.5 + (r.x - 0.5) * 0.3;
        let u = (x - i - c) / mix(0.26, 0.35, r.y);
        let len = self.h2(v2(i, k + 21.0)).x;
        sqrt(sat1(1.0 - u * u)) * len * (0.35 + 0.65 * len)
    }

    fn waves(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let c = self.area.xy() + self.area.zw() * 0.5;
        let ref_ = self.unit * 100.0;
        let v = dir_of(self.p(4));
        let n = v2(-v.y, v.x);
        let big_l = ref_ * mix(0.2, 1.8, s) / TAU;
        q - n * self.wave1(dot(q - c, v) / big_l, 1.0) * k * ref_ * 0.32 - v * self.wave1(dot(q - c, n) / (big_l * 0.8), 2.0) * k * ref_ * 0.09
    }
    fn melt(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let ref_ = self.unit * 100.0;
        let y0 = self.area.y + self.area.w * self.p(3) / 100.0;
        let w = ref_ * mix(0.05, 0.3, s);
        if q.y <= y0 {
            return q;
        }
        let n = self.noise(v2(q.x / w, 1.0));
        let g = (0.10 * n + max(self.drip(q.x / w, 1.0), 0.6 * self.drip(q.x / (w * 0.55) + 0.5, 8.0))) * k * 1.9;
        let t = q.y - y0;
        let sway = sin(t / (w * 3.0) + n * 9.0) * w * 0.10 * sat1(t / ref_);
        v2(q.x + sway, y0 + t / (1.0 + g * smoothstep(0.0, ref_ * 0.35, t)))
    }
    fn stretch(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let c = self.area.xy() + self.area.zw() * 0.5;
        let ref_ = self.unit * 100.0;
        let v = dir_of(self.p(4) - 90.0);
        let n = v2(-v.y, v.x);
        let half_ = 0.5 * (abs(v.x) * self.area.z + abs(v.y) * self.area.w);
        let t = dot(q - c, v);
        let o = dot(q - c, n);
        let at = (self.p(3) / 100.0 * 2.0 - 1.0) * half_;
        let len = k * 2.0 * half_;
        let big_l0 = at - len * 0.5;
        let (s0, f) = if t < big_l0 {
            (t + len * 0.5, 0.0)
        } else if t > at + len * 0.5 {
            (t - len * 0.5, 1.0)
        } else {
            (at, (t - big_l0) / max(len, 1e-3))
        };
        let side = (smoothstep(0.0, 1.0, f) - 0.5) * s * ref_ * 0.9;
        c + v * s0 + n * (o - side)
    }
    fn liquify(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let ref_ = self.unit * 100.0;
        let mut w = q;
        let big_l = ref_ * mix(0.15, 1.2, s);
        for i in 0..4 {
            w -= self.flow(w, big_l / (1.0 + float(i) * 0.7)) * k * ref_ * 0.055 / (1.0 + float(i) * 0.5);
        }
        w
    }
    fn goo(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let ref_ = self.unit * 100.0;
        let big_l = ref_ * mix(0.08, 0.7, s);
        q - (v2(self.noise(q / big_l), self.noise(q / big_l + 60.0)) - 0.5) * k * ref_ * 0.5
    }
    fn twist(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let c = self.area.xy() + self.area.zw() * 0.5;
        let big_r = 0.5 * length(self.area.zw()) * mix(0.35, 1.15, s);
        let r = q - c;
        let l = length(r) / big_r;
        let f = 1.0 - smoothstep(0.0, 1.0, l);
        c + rot(r, f * f * k * 420.0)
    }
    fn bulge(&self, q: V2) -> V2 {
        let k = self.p(0) / 100.0;
        let s = self.p(1) / 100.0;
        let c = self.area.xy() + self.area.zw() * 0.5;
        let big_r = 0.5 * length(self.area.zw()) * mix(0.35, 1.15, s);
        let r = q - c;
        let l = length(r) / big_r;
        if l >= 1.0 {
            return q;
        }
        let z = mix(1.0, pow(max(l, 1e-4), k * 1.3), 1.0 - smoothstep(0.75, 1.0, l));
        c + r * z
    }
    fn back(&self, q: V2) -> V2 {
        match self.style {
            0 => self.waves(q),
            1 => self.melt(q),
            2 => self.stretch(q),
            3 => self.liquify(q),
            4 => self.goo(q),
            5 => self.twist(q),
            _ => self.bulge(q),
        }
    }

    fn field(&self, q: V2) -> f32 {
        let w = self.back(q);
        let g = self.p(2) / 100.0;
        let s = self.soft(w).x;
        let c = 0.5 - self.sd(w) / self.un(8.0);
        mix(c, s, smoothstep(0.0, 0.25, g))
    }
    pub(super) fn paint(&self, q: V2) -> V4 {
        let w = self.back(q);
        let mut o = V4::splat(0.0);
        if self.full {
            o = self.src(w);
        } else {
            let f = self.field(q);
            let fx = self.field(q + v2(1.0, 0.0)) - f;
            let fy = self.field(q + v2(0.0, 1.0)) - f;
            let a = sat1((f - 0.5) / max(length(v2(fx, fy)), 1e-4) + 0.5);
            if a <= 0.0 {
                return o;
            }
            let mut p = w;
            let e = self.un(0.5);
            for _ in 0..2 {
                let d = self.sd(p) + self.un(0.35);
                if d <= 0.0 {
                    break;
                }
                p -= normalize(v2(self.sd(p + v2(e, 0.0)) - self.sd(p - v2(e, 0.0)), self.sd(p + v2(0.0, e)) - self.sd(p - v2(0.0, e))) + 1e-6) * d;
            }
            let mut c = self.src(p);
            if c.w < 0.05 {
                c = self.low(p, self.un(3.0));
            }

            o = ink(un4(c), a);
        }
        let g = self.p(5) / 100.0;
        if g > 0.0 {
            let e = self.un(1.4);
            let hx = self.lift(q + v2(e, 0.0)) - self.lift(q - v2(e, 0.0));
            let hy = self.lift(q + v2(0.0, e)) - self.lift(q - v2(0.0, e));
            let n = normalize(v3(-hx / (2.0 * e), -hy / (2.0 * e), 0.8));
            let big_h = normalize(v3(-0.45, -0.75, 0.75));
            let sp = pow(sat1(dot(n, big_h)), 46.0) + 0.35 * pow(sat1(dot(n, normalize(v3(0.5, 0.7, 0.45)))), 14.0);
            let sh = sat1(dot(n, normalize(v3(-0.3, -0.6, 0.9))));
            let mut c = un4(o);
            c = mix(c, c * c * 0.6, g * 0.75 * (1.0 - smoothstep(0.35, 0.95, sh)));
            c = mix(c, V3::splat(1.0), sat1(sp * g));
            o = ink(c, o.w);
        }
        o
    }
    fn lift(&self, q: V2) -> f32 {
        let w = self.back(q);
        if self.full {
            return lum(self.low(w, self.un(3.0)).xyz()) * self.un(16.0);
        }
        let s = self.soft(w);
        self.un(16.0) * sqrt(sat1((s.x - 0.42) * 1.72))
    }
}
