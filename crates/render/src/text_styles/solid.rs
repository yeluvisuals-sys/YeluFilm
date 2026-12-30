//! Solid letters: each pixel sends a ray to the shape, which has depth, round edges and a bulge.

use std::f32::consts::PI;

use super::art::Art;
use super::math::{
    M3, V2, V3, V4, abs, away_from_zero, clamp, dir_of, dot, exp, float, fract, ink, int, length, max, min, mix, normalize, over, pow, reflect, refract, sat1,
    sel, sin, smoothstep, sqrt, step, un4, v2, v3, v21, v31,
};

pub(super) struct Solid<'a> {
    art: &'a Art<'a>,
    /// Turns the letters towards the viewer.
    r0: M3,
}
impl<'a> std::ops::Deref for Solid<'a> {
    type Target = Art<'a>;
    fn deref(&self) -> &Art<'a> {
        self.art
    }
}
impl<'a> Solid<'a> {
    pub(super) fn new(art: &'a Art<'a>) -> Self {
        let (sa, ca) = art.p(0).to_radians().sin_cos();
        let (sb, cb) = art.p(1).to_radians().sin_cos();
        let y = M3(v3(ca, 0.0, -sa), v3(0.0, 1.0, 0.0), v3(sa, 0.0, ca));
        let x = M3(v3(1.0, 0.0, 0.0), v3(0.0, cb, sb), v3(0.0, -sb, cb));
        Self { art, r0: x * y }
    }

    fn mid(&self) -> V2 {
        self.area.xy() + self.area.zw() * 0.5
    }
    fn half_depth(&self) -> f32 {
        self.un(self.p(2)) * 0.5
    }
    fn solid(&self, p: V3) -> f32 {
        let q = self.mid() + p.xy();
        let d = self.sd(q);
        let puff = self.p(4) / 100.0;
        let r = min(self.un(self.p(3)), self.half_depth());
        let mut hz = self.half_depth();
        if puff > 0.0 {
            hz += puff * 0.85 * self.unit * 100.0 * sqrt(max(self.soft(q).w, 0.0)) * smoothstep(0.0, -self.un(0.6), d);
        }
        let w = v2(d + r, abs(p.z) - hz + r);
        min(max(w.x, w.y), 0.0) + length(max(w, V2::splat(0.0))) - r
    }
    fn normal_at(&self, p: V3) -> V3 {
        let e = max(self.un(sel(0.35, 1.4, self.style == 5)), 1.6 * self.size.x / self.sdf.w as f32);
        // four points around it, the corners of a tetrahedron
        let mut n = V3::default();
        for k in [v3(1.0, -1.0, -1.0), v3(-1.0, -1.0, 1.0), v3(-1.0, 1.0, -1.0), v3(1.0, 1.0, 1.0)] {
            n += k * self.solid(p + k * e);
        }
        normalize(n)
    }

    fn studio(&self, d: V3, sharp: f32) -> f32 {
        let up = -d.y;
        let w = mix(0.5, 0.05, sharp);
        let sky = mix(1.05, 0.26, smoothstep(0.0, 0.75, up));
        let ground = mix(0.06, 0.55, smoothstep(0.0, 0.95, -up));
        let mut v = mix(ground, sky, smoothstep(-w, w, up - 0.10 + 0.16 * d.x + 0.07 * sin(d.x * 7.0)));
        let l = dir_of(self.p(6));
        let az = d.x * l.y - d.y * l.x;
        let al = dot(d.xy(), l);
        v += 0.75 * smoothstep(0.26 + w, 0.26 - w, abs(az + 0.1)) * smoothstep(0.25, 0.25 + w * 2.0, al) * smoothstep(1.02, 0.7, al);
        v += 0.35 * smoothstep(0.10 + w, 0.10 - w, abs(d.x + 0.55)) * smoothstep(0.7, 0.2, abs(d.y));
        v -= 0.35 * smoothstep(0.08 + w, 0.08 - w, abs(d.x - 0.35)) * smoothstep(0.75, 0.3, abs(d.y));
        max(v, 0.0)
    }
    fn metal(&self, t: V3, v: f32) -> V3 {
        let dark = t * t * 0.10;
        let body = t * 0.88;
        let c = mix(dark, body, smoothstep(0.0, 0.62, v));
        mix(c, mix(t, V3::splat(1.0), 0.86), smoothstep(0.62, 1.15, v))
    }
    fn shade(&self, p: V3, n0: V3, rd: V3) -> V4 {
        let st = self.style;
        let n = normalize(self.r0 * n0);
        let q = self.mid() + p.xy();
        let mut tint = self.c[0];
        if self.p(9) > 0.5 {
            tint = self.own_tint(q);
        }
        if st == 5 {
            return v31(self.block_face(n0, tint), 1.0);
        }
        if st == 0 || st == 1 {
            let v = self.studio(reflect(rd, n), self.p(7) / 100.0) + pow(1.0 - sat1(dot(n, -rd)), 4.0) * 0.4;
            let occl = 0.72 + 0.28 * sat1(dot(n, self.light()) * 0.5 + 0.6);
            return v31(self.metal(tint, v * occl), 1.0);
        }
        if st == 2 {
            return self.glass(p, n, rd, tint);
        }
        v31(clamp(self.coat(self.base_colour(q, n0, tint), n, rd), V3::splat(0.0), V3::splat(1.0)), 1.0)
    }
    fn light(&self) -> V3 {
        normalize(v21(dir_of(self.p(6)) * 0.75, 0.75))
    }
    fn own_tint(&self, q: V2) -> V3 {
        let d = self.sd(q);
        let e = self.un(0.6);
        let g = v2(self.sd(q + v2(e, 0.0)) - self.sd(q - v2(e, 0.0)), self.sd(q + v2(0.0, e)) - self.sd(q - v2(0.0, e)));
        un4(self.src(q - normalize(g + 1e-5) * max(d + self.un(1.2), 0.0)))
    }
    fn block_face(&self, n0: V3, tint: V3) -> V3 {
        let under = smoothstep(0.45, 0.65, abs(n0.y));
        if self.p(9) > 0.5 && n0.z < 0.7 {
            return tint * mix(0.62, 0.38, under);
        }
        mix(mix(self.c[1], self.c[2], under), tint, smoothstep(0.6, 0.75, n0.z))
    }
    fn glass(&self, p: V3, n: V3, rd: V3, tint: V3) -> V4 {
        let shine = self.p(7) / 100.0;
        let rf = refract(rd, n, 1.0 / 1.33);
        let dir = self.r0.transpose() * rf;
        let mut t = self.un(0.8);
        for _ in 0..40 {
            let d = -self.solid(p + dir * t);
            if d < 0.4 {
                break;
            }
            t += max(d * 0.9, 0.4);
        }
        let nb = normalize(self.r0 * self.normal_at(p + dir * t));
        let v2 = self.studio(normalize(rf - nb * 0.55), 0.55);
        let thick = 1.0 - exp(-t / self.un(45.0));
        let spec = self.studio(reflect(rd, n), max(shine, 0.4));
        let body = mix(V3::splat(1.0), tint, 0.35 + 0.6 * thick) * (0.35 + 0.75 * v2);
        let hi = smoothstep(0.85, 1.35, spec) * (0.35 + 0.65 * shine);
        let rim = pow(1.0 - sat1(dot(n, -rd)), 2.2);
        let back = pow(1.0 - abs(dot(nb, -rd)), 3.0);
        let a = sat1(0.20 + 0.34 * thick + 0.6 * rim + 0.30 * back + hi);
        v31(clamp(body + hi + rim * 0.35, V3::splat(0.0), V3::splat(1.0)), a)
    }
    fn base_colour(&self, q: V2, n0: V3, tint: V3) -> V3 {
        let st = self.style;
        if st == 3 {
            let mut side = self.c[1];
            if self.p(9) > 0.5 {
                side = tint * 0.72;
            }
            return mix(side, tint, smoothstep(0.55, 0.85, n0.z));
        }
        if st == 6 {
            let g = q / self.un(5.2);
            let w = v2(step(0.5, fract(g.x)), step(0.5, fract(g.y)));
            let t = q / max(1.4, self.un(0.42));
            return mix(self.c[1], tint, (w.x + w.y) * 0.5) * (0.90 + 0.13 * sin(t.x * PI) * sin(t.y * PI) + 0.10 * (self.fbm(q / self.un(9.0), 3) - 0.5));
        }
        if st == 7 {
            return mix(tint, self.c[1], sat1((q.y - self.area.y) / self.area.w));
        }
        tint
    }
    fn coat(&self, base: V3, n: V3, rd: V3) -> V3 {
        let st = self.style;
        let shine = self.p(7) / 100.0;
        let big_l = self.light();
        let big_v = -rd;
        let fr = pow(1.0 - sat1(dot(n, big_v)), 4.0);
        let dif = sat1(dot(n, big_l) * 0.5 + 0.5);
        let deep = base * base;
        let mut c = mix(deep * 0.45, base, smoothstep(0.1, 0.85, dif));
        c = mix(c, V3::splat(1.0), 0.10 * smoothstep(0.75, 1.0, dif));
        let sp = pow(sat1(dot(n, normalize(big_l + big_v))), mix(8.0, 160.0, shine)) * shine;
        if st == 7 {
            c = mix(base * mix(0.62, 1.0, sat1(n.z * 1.3 - 0.2)), self.c[1], 0.65 * smoothstep(0.05, 0.75, n.y));
            let top = smoothstep(0.10, 0.22, -n.y) * smoothstep(0.98, 0.80, -n.y) * smoothstep(0.25, 0.5, n.z);
            return mix(c, V3::splat(1.0), sat1(top * mix(0.35, 0.85, sat1(-n.y * 1.3)) * (0.3 + 0.7 * shine) + sp * 0.8 + fr * 0.25));
        }
        if st == 4 {
            let v = self.studio(reflect(rd, n), shine);
            c = mix(c, V3::splat(1.0), sat1(smoothstep(0.95, 1.5, v) * 0.75 * shine + fr * 0.35 + sp));
            return c + base * 0.22 * pow(1.0 - sat1(dot(n, big_v)), 2.0);
        }
        mix(c, V3::splat(1.0), sat1(sp * 0.8 + fr * 0.10 * shine))
    }
    fn march(&self, ro: V3, rd: V3, rd0: V3) -> V4 {
        let hz = self.half_depth() + self.p(4) / 100.0 * self.un(60.0) + 1.0;
        let ext = v21(self.area.zw() * 0.5 + 2.0, hz);
        let safe = away_from_zero(rd);
        let t0 = (-ext - ro) / safe;
        let t1 = (ext - ro) / safe;
        let a = max(max(min(t0.x, t1.x), min(t0.y, t1.y)), min(t0.z, t1.z));
        let b = min(min(max(t0.x, t1.x), max(t0.y, t1.y)), max(t0.z, t1.z));
        if b <= max(a, 0.0) {
            return V4::splat(0.0);
        }
        let mut t = max(a, 0.0);
        let mut best = 1e9;
        let mut tb = t;
        let k = mix(0.98, 0.5, sat1(self.p(4) / 40.0));
        for _ in 0..160 {
            let d = self.solid(ro + rd * t);
            if d < best {
                best = d;
                tb = t;
            }
            if d < 0.25 || t > b {
                break;
            }
            t += max(d * k, 0.35);
        }
        let cov = sat1(1.25 - best);
        if cov <= 0.0 {
            return V4::splat(0.0);
        }
        let p = ro + rd * tb;
        let c = self.shade(p, self.normal_at(p), rd0);
        ink(c.xyz(), c.w * cov)
    }
    fn ray(&self, q: V2) -> V4 {
        let big = max(self.area.z, self.area.w);
        let big_f = big * mix(40.0, 1.35, sqrt(self.p(5) / 100.0));
        let rd0 = normalize(v21(q - self.mid(), -big_f));
        let inv = self.r0.transpose();
        let ro = inv * v3(0.0, 0.0, big_f);
        let out = self.march(ro, inv * rd0, rd0);
        if out.w >= 0.999 || self.p(8) <= 0.0 {
            return out;
        }
        let qs = q + dir_of(self.p(6)) * self.un(9.0);
        let rs = inv * normalize(v21(qs - self.mid(), -big_f));
        let tz = (-self.half_depth() - ro.z) / rs.z;
        let h = ro + rs * tz;
        let s = self.un(11.0);
        over(out, ink(v3(0.02, 0.02, 0.05), smoothstep(s, -s, self.sd(self.mid() + h.xy())) * self.p(8) / 100.0 * 0.8))
    }
    pub(super) fn paint(&self, q: V2) -> V4 {
        let n = int(self.samples);
        let mut s = V4::splat(0.0);
        for j in 0..n {
            for i in 0..n {
                s += self.ray(q + (v2(float(i), float(j)) + 0.5) / float(n) - 0.5);
            }
        }
        s / float(n * n)
    }
}
