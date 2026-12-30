//! Small vectors and the shader-style functions the text styles are written with. The styles come from YeluStudio,
//! where they are GPU shaders; these names and meanings match, so a formula reads the same in both programs.

use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

macro_rules! vector {
    ($name:ident, $($field:ident),+) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub(super) struct $name { $(pub $field: f32),+ }
        impl $name {
            pub(super) const fn splat(v: f32) -> Self { Self { $($field: v),+ } }
        }
        impl Vector for $name {
            fn map(self, f: impl Fn(f32) -> f32) -> Self { Self { $($field: f(self.$field)),+ } }
            fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self { Self { $($field: f(self.$field, o.$field)),+ } }
            fn sum(self) -> f32 { 0.0 $(+ self.$field)+ }
        }
        vector!(@op $name, Add, add, AddAssign, add_assign, +, $($field),+);
        vector!(@op $name, Sub, sub, SubAssign, sub_assign, -, $($field),+);
        vector!(@op $name, Mul, mul, MulAssign, mul_assign, *, $($field),+);
        vector!(@op $name, Div, div, DivAssign, div_assign, /, $($field),+);
        impl Neg for $name {
            type Output = Self;
            fn neg(self) -> Self { Self { $($field: -self.$field),+ } }
        }
        impl Mix<f32> for $name {
            fn mix(self, b: Self, k: f32) -> Self { self + (b - self) * k }
        }
        impl Mix<Self> for $name {
            fn mix(self, b: Self, k: Self) -> Self { self + (b - self) * k }
        }
    };
    (@op $name:ident, $op:ident, $f:ident, $assign:ident, $g:ident, $sign:tt, $($field:ident),+) => {
        impl $op for $name {
            type Output = Self;
            #[inline]
            fn $f(self, o: Self) -> Self { Self { $($field: self.$field $sign o.$field),+ } }
        }
        impl $op<f32> for $name {
            type Output = Self;
            #[inline]
            fn $f(self, o: f32) -> Self { Self { $($field: self.$field $sign o),+ } }
        }
        impl $op<$name> for f32 {
            type Output = $name;
            #[inline]
            fn $f(self, o: $name) -> $name { $name { $($field: self $sign o.$field),+ } }
        }
        impl $assign for $name {
            #[inline]
            fn $g(&mut self, o: Self) { *self = *self $sign o; }
        }
        impl $assign<f32> for $name {
            #[inline]
            fn $g(&mut self, o: f32) { *self = *self $sign o; }
        }
    };
}

/// Works on each component.
pub(super) trait Vector: Copy {
    fn map(self, f: impl Fn(f32) -> f32) -> Self;
    fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self;
    fn sum(self) -> f32;
}

impl Vector for f32 {
    #[inline]
    fn map(self, f: impl Fn(f32) -> f32) -> Self {
        f(self)
    }
    #[inline]
    fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        f(self, o)
    }
    fn sum(self) -> f32 {
        self
    }
}

pub(super) trait Mix<K> {
    fn mix(self, b: Self, k: K) -> Self;
}

impl Mix<f32> for f32 {
    #[inline]
    fn mix(self, b: Self, k: f32) -> Self {
        self + (b - self) * k
    }
}

vector!(V2, x, y);
vector!(V3, x, y, z);
vector!(V4, x, y, z, w);

pub(super) const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}
pub(super) const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}
pub(super) const fn v4(x: f32, y: f32, z: f32, w: f32) -> V4 {
    V4 { x, y, z, w }
}
pub(super) const fn v21(a: V2, z: f32) -> V3 {
    V3 { x: a.x, y: a.y, z }
}
pub(super) const fn v31(a: V3, w: f32) -> V4 {
    V4 { x: a.x, y: a.y, z: a.z, w }
}

impl V3 {
    pub(super) const fn xy(self) -> V2 {
        v2(self.x, self.y)
    }
}
impl V4 {
    pub(super) const fn xy(self) -> V2 {
        v2(self.x, self.y)
    }
    pub(super) const fn zw(self) -> V2 {
        v2(self.z, self.w)
    }
    pub(super) const fn xyz(self) -> V3 {
        v3(self.x, self.y, self.z)
    }
}

/// Three columns.
#[derive(Clone, Copy, Debug)]
pub(super) struct M3(pub V3, pub V3, pub V3);

impl M3 {
    pub(super) fn transpose(self) -> Self {
        let (a, b, c) = (self.0, self.1, self.2);
        Self(v3(a.x, b.x, c.x), v3(a.y, b.y, c.y), v3(a.z, b.z, c.z))
    }
}
impl Mul<V3> for M3 {
    type Output = V3;
    #[inline]
    fn mul(self, v: V3) -> V3 {
        self.0 * v.x + self.1 * v.y + self.2 * v.z
    }
}
impl Mul for M3 {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self(self * o.0, self * o.1, self * o.2)
    }
}

pub(super) fn floor<T: Vector>(v: T) -> T {
    v.map(f32::floor)
}
/// The part after the whole number below, also under zero.
pub(super) fn fract<T: Vector>(v: T) -> T {
    v.map(|x| x - x.floor())
}
pub(super) fn abs<T: Vector>(v: T) -> T {
    v.map(f32::abs)
}
pub(super) fn min<T: Vector>(a: T, b: T) -> T {
    a.zip(b, f32::min)
}
pub(super) fn max<T: Vector>(a: T, b: T) -> T {
    a.zip(b, f32::max)
}
pub(super) fn clamp<T: Vector>(v: T, lo: T, hi: T) -> T {
    min(max(v, lo), hi)
}
pub(super) fn dot<T: Vector>(a: T, b: T) -> f32 {
    a.zip(b, |x, y| x * y).sum()
}
pub(super) fn length<T: Vector>(v: T) -> f32 {
    dot(v, v).sqrt()
}
pub(super) fn distance<T: Vector>(a: T, b: T) -> f32 {
    length(a.zip(b, |x, y| x - y))
}
/// Length one; a zero vector stays zero.
pub(super) fn normalize<T: Vector>(v: T) -> T {
    let l = length(v).max(1e-20);
    v.map(|x| x / l)
}
pub(super) fn mix<K, T: Mix<K>>(a: T, b: T, k: K) -> T {
    a.mix(b, k)
}
pub(super) fn step(limit: f32, x: f32) -> f32 {
    if x >= limit { 1.0 } else { 0.0 }
}
/// From 0 at `a` to 1 at `b`, also with `a` above `b`.
pub(super) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let d = b - a;
    let t = if d == 0.0 { step(a, x) } else { sat1((x - a) / d) };
    t * t * (3.0 - 2.0 * t)
}
pub(super) fn sat1(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
pub(super) fn exp(x: f32) -> f32 {
    x.exp()
}
pub(super) fn log(x: f32) -> f32 {
    x.ln()
}
pub(super) fn pow(x: f32, y: f32) -> f32 {
    x.powf(y)
}
pub(super) fn sqrt(x: f32) -> f32 {
    x.sqrt()
}
pub(super) fn sin(x: f32) -> f32 {
    x.sin()
}
pub(super) fn cos(x: f32) -> f32 {
    x.cos()
}
pub(super) fn atan2(y: f32, x: f32) -> f32 {
    y.atan2(x)
}
pub(super) fn float(i: i32) -> f32 {
    i as f32
}
pub(super) fn int(x: f32) -> i32 {
    x as i32
}
/// `b` when `on`, else `a`.
pub(super) fn sel<T>(a: T, b: T, on: bool) -> T {
    if on { b } else { a }
}
pub(super) fn reflect(i: V3, n: V3) -> V3 {
    i - n * (2.0 * dot(n, i))
}
/// The direction of a ray `i` that enters a material with ratio `eta` at a surface with normal `n`.
pub(super) fn refract(i: V3, n: V3, eta: f32) -> V3 {
    let d = dot(n, i);
    let k = 1.0 - eta * eta * (1.0 - d * d);
    if k < 0.0 { V3::default() } else { i * eta - n * (eta * d + k.sqrt()) }
}
/// Keeps a direction's parts far enough from zero to divide by.
pub(super) fn away_from_zero(v: V3) -> V3 {
    v.map(|x| {
        if x.abs() > 1e-6 {
            x
        } else if x < 0.0 {
            -1e-6
        } else {
            1e-6
        }
    })
}

pub(super) fn lum(c: V3) -> f32 {
    dot(c, v3(0.3, 0.59, 0.11))
}
/// The plain colour of a premultiplied one.
pub(super) fn un4(c: V4) -> V3 {
    c.xyz() / c.w.max(1e-4)
}
/// `a` on top of `b`, both premultiplied.
pub(super) fn over(a: V4, b: V4) -> V4 {
    a + b * (1.0 - a.w)
}
pub(super) fn ink(c: V3, a: f32) -> V4 {
    v31(c * a, a)
}
/// The cover of a shape whose edge is `d` pixels away (below zero inside).
pub(super) fn edge(d: f32) -> f32 {
    sat1(0.5 - d)
}
/// The direction of an angle in degrees, counted against the clock from the right.
pub(super) fn dir_of(deg: f32) -> V2 {
    let (s, c) = deg.to_radians().sin_cos();
    v2(c, -s)
}
pub(super) fn rot(p: V2, deg: f32) -> V2 {
    let (s, c) = deg.to_radians().sin_cos();
    v2(p.x * c - p.y * s, p.x * s + p.y * c)
}
