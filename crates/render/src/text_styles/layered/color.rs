//! Colours of the layered styles: blend modes, gradients and tone curves, on display (sRGB) colours.

use super::super::math::{V3, V4, Vector, mix, sat1, v3, v31};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Blend {
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    ColorDodge,
    VividLight,
    LinearDodge,
}

impl Blend {
    /// The light `s` gives on top of `b`.
    fn part(self, b: f32, s: f32) -> f32 {
        match self {
            Self::Normal => s,
            Self::Multiply => b * s,
            Self::Screen => b + s - b * s,
            Self::Overlay if b <= 0.5 => 2.0 * b * s,
            Self::Overlay => Self::Screen.part(2.0 * b - 1.0, s),
            Self::SoftLight if s <= 0.5 => b - (1.0 - 2.0 * s) * b * (1.0 - b),
            Self::SoftLight => {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
            Self::ColorDodge if b <= 0.0 => 0.0,
            Self::ColorDodge if s >= 1.0 => 1.0,
            Self::ColorDodge => (b / (1.0 - s)).min(1.0),
            // the dark half burns, the light half dodges
            Self::VividLight if s > 0.5 => Self::ColorDodge.part(b, 2.0 * s - 1.0),
            Self::VividLight if b >= 1.0 => 1.0,
            Self::VividLight if s <= 0.0 => 0.0,
            Self::VividLight => 1.0 - ((1.0 - b) / (2.0 * s)).min(1.0),
            Self::LinearDodge => (b + s).min(1.0),
        }
    }

    /// The colour `s` gives on an opaque `b`.
    pub(super) fn on(self, b: V3, s: V3) -> V3 {
        b.zip(s, |b, s| self.part(sat1(b), sat1(s)))
    }

    /// `s` with cover `a` on top of `b`; neither is premultiplied.
    pub(super) fn over(self, b: V4, s: V3, a: f32) -> V4 {
        let out = a + b.w * (1.0 - a);
        if out <= 0.0 {
            return V4::default();
        }
        let mixed = mix(s, self.on(b.xyz(), s), b.w);
        v31((mixed * a + b.xyz() * (b.w * (1.0 - a))) / out, out)
    }
}

pub(super) fn hex(c: u32) -> V3 {
    let part = |shift: u32| (c >> shift & 0xFF) as f32 / 255.0;
    v3(part(16), part(8), part(0))
}

/// Places from 0 to 1 and their colours, in order.
pub(super) type Stops = &'static [(f32, u32)];

/// A gradient worked out in steps.
pub(super) struct Ramp(Vec<V3>);

impl Ramp {
    const STEPS: usize = 1024;

    /// `smooth` lets the colours flow through the stops, without going past them.
    pub(super) fn new(stops: Stops, smooth: bool) -> Self {
        let n = stops.len();
        let slope = |i: usize| {
            let between = |a: usize, b: usize| (hex(stops[b].1) - hex(stops[a].1)) / (stops[b].0 - stops[a].0).max(1e-6);
            match (i > 0, i + 1 < n) {
                (true, true) => between(i - 1, i).zip(between(i, i + 1), |a, b| if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }),
                (true, false) => between(i - 1, i),
                (false, true) => between(i, i + 1),
                (false, false) => V3::default(),
            }
        };
        let at = |t: f32| {
            let k = stops.windows(2).position(|w| t <= w[1].0).unwrap_or(n.saturating_sub(2));
            let ((p0, a), (p1, b)) = (stops[k], stops[(k + 1).min(n - 1)]);
            let (a, b, h) = (hex(a), hex(b), (p1 - p0).max(1e-6));
            let f = sat1((t - p0) / h);
            if !smooth || n < 3 {
                return mix(a, b, f);
            }
            let (f2, f3) = (f * f, f * f * f);
            a * (2.0 * f3 - 3.0 * f2 + 1.0) + slope(k) * ((f3 - 2.0 * f2 + f) * h) + b * (3.0 * f2 - 2.0 * f3) + slope(k + 1) * ((f3 - f2) * h)
        };
        Self((0..Self::STEPS).map(|i| at(i as f32 / (Self::STEPS - 1) as f32)).collect())
    }

    pub(super) fn at(&self, t: f32) -> V3 {
        let x = sat1(t) * (Self::STEPS - 1) as f32;
        let i = (x as usize).min(Self::STEPS - 2);
        mix(self.0[i], self.0[i + 1], x - i as f32)
    }
}

/// A tone curve through points, that never overshoots them.
pub(super) struct Curve {
    points: &'static [(f32, f32)],
    slopes: Vec<f32>,
}

impl Curve {
    pub(super) fn new(points: &'static [(f32, f32)]) -> Self {
        let d: Vec<f32> = points.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
        let mut m: Vec<f32> = Vec::with_capacity(points.len());
        m.extend(d.first());
        m.extend(d.windows(2).map(|w| if w[0] * w[1] <= 0.0 { 0.0 } else { f32::midpoint(w[0], w[1]) }));
        m.extend(d.last());
        for (i, d) in d.iter().enumerate() {
            if *d == 0.0 {
                m[i] = 0.0;
                m[i + 1] = 0.0;
                continue;
            }
            let (a, b) = (m[i] / d, m[i + 1] / d);
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                m[i] = t * a * d;
                m[i + 1] = t * b * d;
            }
        }
        Self { points, slopes: m }
    }

    pub(super) fn at(&self, x: f32) -> f32 {
        let Some(k) = self.points.windows(2).position(|w| x <= w[1].0) else { return self.points.last().map_or(x, |p| p.1) };
        let ((x0, a), (x1, b)) = (self.points[k], self.points[k + 1]);
        let h = x1 - x0;
        let t = sat1((x - x0) / h);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * a + (t3 - 2.0 * t2 + t) * h * self.slopes[k] + (3.0 * t2 - 2.0 * t3) * b + (t3 - t2) * h * self.slopes[k + 1]
    }
}

/// Grey as a black-and-white film sees it: yellow and magenta light, blue dark.
pub(super) fn film_grey(c: V3) -> f32 {
    const WEIGHTS: [f32; 7] = [0.4, 0.6, 0.4, 0.6, 0.2, 0.8, 0.4];
    let (lo, hi) = (c.x.min(c.y).min(c.z), c.x.max(c.y).max(c.z));
    let chroma = hi - lo;
    if chroma <= 1e-6 {
        return lo;
    }
    let turn = if hi == c.x {
        ((c.y - c.z) / chroma).rem_euclid(6.0)
    } else if hi == c.y {
        (c.z - c.x) / chroma + 2.0
    } else {
        (c.x - c.y) / chroma + 4.0
    };
    let i = (turn as usize).min(5);
    sat1(lo + chroma * mix(WEIGHTS[i], WEIGHTS[i + 1], turn - i as f32))
}
