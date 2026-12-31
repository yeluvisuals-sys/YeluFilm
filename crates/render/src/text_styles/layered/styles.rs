//! The layered styles themselves: YeluStudio's layer styles and layered chrome looks.

use super::super::math::V3;
use super::color::{Blend, Stops, hex};
use super::effects::{BEVEL, Bevel, Effects, Fill, GLOW, Glow, Gradient, INNER_SHADOW, Position, SATIN, SHADOW, Satin, Shadow, Slope, Stroke};
use super::shape::Contour;

const WHITE: V3 = V3::splat(1.0);
const BLACK: V3 = V3::splat(0.0);

/// Several layers around one shape, made for strokes of 100 pixels wide.
#[derive(Default)]
pub(super) struct Look {
    pub shape: Effects,
    /// Extra edges around it, from the inside out.
    pub rims: Vec<Effects>,
    /// Tone curves for red, green and blue.
    pub curves: Option<[&'static [(f32, f32)]; 3]>,
    /// The colours dark to light turn into.
    pub map: Option<Stops>,
    /// How far the colours are taken back to grey.
    pub grey: f32,
    pub grain: f32,
    pub letters: Effects,
    pub sparkles: Option<Sparkles>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Sparkles {
    pub count: usize,
    /// The length of a ray, in widths of the letters' strokes.
    pub size: f32,
    pub angle: f32,
    /// Coloured light around the first one: colour, size and opacity.
    pub light: Option<(V3, f32, f32)>,
}

pub(super) enum Made {
    /// Made for a shape of 400 pixels high.
    Layer(Box<Effects>),
    Look(Box<Look>),
}

fn metal(stops: Stops, light: u32, dark: u32, edge: u32) -> Effects {
    Effects {
        gradient: Some(Gradient { stops, angle: 90.0, scale: 1.0 }),
        bevel: Some(Bevel {
            size: 26.0,
            depth: 400.0,
            soften: 2.0,
            angle: 90.0,
            altitude: 32.0,
            gloss: Contour::RingDouble,
            light: (hex(light), Blend::Screen, 0.7),
            dark: (hex(dark), Blend::Multiply, 0.5),
            ..BEVEL
        }),
        strokes: vec![Stroke::outside(hex(edge), 3.0)],
        drop_shadows: vec![Shadow { angle: 90.0, distance: 8.0, size: 18.0, opacity: 0.45, ..SHADOW }],
        ..Effects::default()
    }
}

fn neon(c: V3, soft: V3) -> Effects {
    Effects {
        color: Some(WHITE),
        inner_glow: Some(Glow { color: soft, opacity: 0.95, size: 12.0, blend: Blend::Normal, ..GLOW }),
        strokes: vec![Stroke::outside(c, 2.0)],
        outer_glow: Some(Glow { color: c, opacity: 1.0, size: 46.0, spread: 0.08, ..GLOW }),
        drop_shadows: vec![Shadow { color: c, blend: Blend::Screen, opacity: 0.55, distance: 0.0, size: 110.0, under: true, ..SHADOW }],
        ..Effects::default()
    }
}

const fn lit(k: f32) -> (V3, Blend, f32) {
    (WHITE, Blend::Screen, k)
}
const fn dim(k: f32) -> (V3, Blend, f32) {
    (BLACK, Blend::Multiply, k)
}

/// The layered style with this number, in the colours `c`.
pub(super) fn made(number: i32, c: &[V3; 4]) -> Made {
    match number {
        0..=7 => Made::Layer(Box::new(metals(number))),
        8..=13 => Made::Layer(Box::new(lights(number, c))),
        14..=20 => Made::Layer(Box::new(materials(number, c))),
        21..=27 => Made::Layer(Box::new(outlines(number, c))),
        _ => Made::Look(Box::new(look(number))),
    }
}

fn metals(number: i32) -> Effects {
    match number {
        0 => metal(&[(0.0, 0x2b3038), (0.3, 0x8d98a6), (0.47, 0xf4f7fa), (0.5, 0x39414c), (0.72, 0xa9b6c4), (1.0, 0xffffff)], 0xffffff, 0x0b1018, 0x5c6570),
        1 => metal(&[(0.0, 0x050608), (0.35, 0x3a4048), (0.49, 0xb9c2cc), (0.5, 0x0b0d10), (0.8, 0x4d5661), (1.0, 0xc9d1da)], 0xffffff, 0x000000, 0x1c2026),
        2 => Effects {
            color: Some(hex(0x8c96a2)),
            bevel: Some(Bevel {
                size: 60.0,
                depth: 1000.0,
                soften: 5.0,
                angle: 90.0,
                altitude: 32.0,
                gloss: Contour::RingDouble,
                light: lit(0.9),
                dark: dim(0.85),
                ..BEVEL
            }),
            satin: Some(Satin {
                color: WHITE,
                blend: Blend::SoftLight,
                opacity: 0.6,
                angle: 90.0,
                distance: 24.0,
                size: 30.0,
                contour: Contour::Ring,
                ..SATIN
            }),
            drop_shadows: vec![Shadow { angle: 90.0, distance: 10.0, size: 24.0, opacity: 0.4, ..SHADOW }],
            ..Effects::default()
        },
        3 => Effects {
            gradient: Some(Gradient {
                stops: &[(0.0, 0x8f949a), (0.25, 0xe9ecef), (0.5, 0xb4b9bf), (0.75, 0xf5f6f8), (1.0, 0x9ba0a6)],
                angle: 25.0,
                scale: 1.0,
            }),
            bevel: Some(Bevel { size: 8.0, depth: 160.0, chisel: true, angle: 110.0, altitude: 40.0, light: lit(0.8), dark: dim(0.4), ..BEVEL }),
            drop_shadows: vec![Shadow { angle: 100.0, distance: 5.0, size: 12.0, opacity: 0.45, ..SHADOW }],
            ..Effects::default()
        },
        4 => metal(&[(0.0, 0x5d3606), (0.3, 0xc98b1f), (0.47, 0xfff0b8), (0.5, 0x8a5710), (0.75, 0xe9b84a), (1.0, 0xfff6d6)], 0xfff7da, 0x3b1f00, 0x8b5a12),
        5 => Effects {
            gradient: Some(Gradient {
                stops: &[(0.0, 0x8a5a12), (0.35, 0xe8b84a), (0.55, 0xfff3c4), (0.75, 0xd29a2e), (1.0, 0x8a5a12)],
                angle: 90.0,
                scale: 1.0,
            }),
            bevel: Some(Bevel { size: 8.0, chisel: true, light: lit(0.6), dark: (hex(0x3b1f00), Blend::Multiply, 0.45), ..BEVEL }),
            satin: Some(Satin { color: hex(0x5a3500), opacity: 0.25, ..SATIN }),
            drop_shadows: vec![Shadow { distance: 5.0, size: 10.0, ..SHADOW }],
            ..Effects::default()
        },
        6 => metal(&[(0.0, 0x5b2a26), (0.3, 0xc47d70), (0.47, 0xffe9e2), (0.5, 0x8d4a42), (0.75, 0xe3a596), (1.0, 0xfff3ee)], 0xfff4ef, 0x38110d, 0x96574d),
        _ => metal(&[(0.0, 0x3e1806), (0.3, 0xa9532a), (0.47, 0xffd9bd), (0.5, 0x6d2f12), (0.75, 0xd2794a), (1.0, 0xffe6d3)], 0xffeadb, 0x2a0d00, 0x7a3a1b),
    }
}

fn lights(number: i32, c: &[V3; 4]) -> Effects {
    match number {
        8..=10 => neon(c[0], c[1]),
        11 => Effects {
            strokes: vec![Stroke { position: Position::Center, ..Stroke::outside(c[0], 5.0) }],
            outer_glow: Some(Glow { color: c[1], opacity: 1.0, size: 36.0, spread: 0.1, ..GLOW }),
            inner_glow: Some(Glow { color: c[1], opacity: 0.9, size: 30.0, ..GLOW }),
            hollow: 1.0,
            ..Effects::default()
        },
        12 => Effects { outer_glow: Some(Glow { color: c[0], opacity: 0.75, size: 60.0, ..GLOW }), ..Effects::default() },
        _ => Effects {
            gradient: Some(Gradient { stops: &[(0.0, 0xff5a00), (0.5, 0xffc400), (1.0, 0xfffbe0)], angle: 90.0, scale: 1.0 }),
            outer_glow: Some(Glow { color: hex(0xff7a00), opacity: 1.0, size: 34.0, ..GLOW }),
            drop_shadows: vec![Shadow { color: hex(0xd01800), blend: Blend::Screen, opacity: 0.8, distance: 0.0, size: 90.0, under: true, ..SHADOW }],
            ..Effects::default()
        },
    }
}

fn materials(number: i32, c: &[V3; 4]) -> Effects {
    match number {
        // glass
        14 => Effects {
            inner_shadow: Some(Shadow { color: WHITE, blend: Blend::Screen, opacity: 0.6, distance: 3.0, size: 8.0, ..INNER_SHADOW }),
            bevel: Some(Bevel { size: 18.0, soften: 5.0, depth: 120.0, gloss: Contour::Ring, light: lit(0.75), dark: dim(0.2), ..BEVEL }),
            strokes: vec![Stroke { opacity: 0.4, position: Position::Inside, ..Stroke::outside(WHITE, 1.0) }],
            drop_shadows: vec![Shadow { opacity: 0.35, distance: 8.0, size: 24.0, ..SHADOW }],
            hollow: 0.88,
            ..Effects::default()
        },
        // a drop of water
        15 => Effects {
            inner_shadow: Some(Shadow { opacity: 0.4, distance: 10.0, size: 22.0, blend: Blend::Overlay, ..INNER_SHADOW }),
            inner_glow: Some(Glow { color: BLACK, blend: Blend::Overlay, opacity: 0.35, size: 14.0, ..GLOW }),
            bevel: Some(Bevel { size: 30.0, soften: 10.0, depth: 260.0, altitude: 65.0, light: lit(1.0), dark: (WHITE, Blend::ColorDodge, 0.35), ..BEVEL }),
            drop_shadows: vec![Shadow { opacity: 0.5, distance: 6.0, size: 12.0, ..SHADOW }],
            hollow: 0.96,
            ..Effects::default()
        },
        // shiny plastic
        16 => Effects {
            bevel: Some(Bevel { size: 24.0, soften: 6.0, depth: 200.0, altitude: 60.0, gloss: Contour::CoveDeep, light: lit(0.85), dark: dim(0.3), ..BEVEL }),
            inner_glow: Some(Glow { color: BLACK, blend: Blend::Multiply, opacity: 0.3, size: 20.0, ..GLOW }),
            drop_shadows: vec![Shadow { opacity: 0.4, distance: 7.0, size: 14.0, ..SHADOW }],
            ..Effects::default()
        },
        // pressed in
        17 => Effects {
            inner_shadow: Some(Shadow { opacity: 0.7, distance: 4.0, size: 8.0, ..INNER_SHADOW }),
            bevel: Some(Bevel { slope: Slope::Outer, size: 3.0, down: true, light: lit(0.45), dark: dim(0.3), ..BEVEL }),
            hollow: 0.65,
            ..Effects::default()
        },
        // embossed without ink
        18 => Effects {
            bevel: Some(Bevel { slope: Slope::Emboss, size: 8.0, soften: 3.0, light: lit(0.6), dark: dim(0.45), ..BEVEL }),
            hollow: 1.0,
            ..Effects::default()
        },
        // chiselled
        19 => Effects {
            bevel: Some(Bevel { size: 60.0, depth: 140.0, chisel: true, light: lit(0.75), dark: dim(0.6), ..BEVEL }),
            drop_shadows: vec![Shadow { distance: 5.0, size: 8.0, opacity: 0.5, ..SHADOW }],
            ..Effects::default()
        },
        // paper
        _ => Effects {
            color: Some(c[0]),
            bevel: Some(Bevel { size: 1.0, light: lit(0.4), dark: dim(0.15), paper: Some((1.0, 60.0)), ..BEVEL }),
            drop_shadows: vec![Shadow { opacity: 0.35, distance: 6.0, size: 16.0, ..SHADOW }],
            ..Effects::default()
        },
    }
}

fn outlines(number: i32, c: &[V3; 4]) -> Effects {
    let hard = |color: V3, angle: f32, distance: f32| Shadow { color, opacity: 1.0, blend: Blend::Normal, angle, distance, size: 0.0, ..SHADOW };
    match number {
        21 => Effects { drop_shadows: vec![Shadow { opacity: 0.35, distance: 14.0, size: 40.0, ..SHADOW }], ..Effects::default() },
        22 => Effects {
            drop_shadows: vec![Shadow { opacity: 0.35, distance: 4.0, size: 8.0, ..SHADOW }, Shadow { opacity: 0.3, distance: 26.0, size: 60.0, ..SHADOW }],
            ..Effects::default()
        },
        23 => Effects { drop_shadows: vec![hard(c[0], 135.0, 14.0)], ..Effects::default() },
        24 => Effects { strokes: vec![Stroke::outside(c[0], 4.0)], hollow: 1.0, ..Effects::default() },
        25 => Effects { strokes: vec![Stroke::outside(c[0], 6.0), Stroke::outside(c[1], 12.0)], ..Effects::default() },
        26 => Effects {
            strokes: vec![Stroke::outside(c[0], 14.0)],
            drop_shadows: vec![Shadow { opacity: 0.4, distance: 6.0, size: 12.0, angle: 100.0, ..SHADOW }],
            ..Effects::default()
        },
        _ => Effects {
            strokes: vec![Stroke::outside(c[0], 5.0), Stroke::outside(c[1], 12.0), Stroke::outside(c[2], 20.0)],
            drop_shadows: vec![hard(c[2], 125.0, 18.0)],
            ..Effects::default()
        },
    }
}

const STEEL: Stops = &[(0.0, 0x707070), (1.0, 0xffffff)];

fn look(number: i32) -> Look {
    match number {
        28 => blue(),
        29 => purple(),
        30 => rainbow(),
        31 => pink(),
        _ => midnight(),
    }
}

const BLUE_CURVE: &[(f32, f32)] = &[(0.0, 0.15), (0.35, 0.2), (0.5, 0.6), (0.65, 1.0), (0.8, 0.35), (0.92, 0.6), (1.0, 0.95)];
fn blue() -> Look {
    Look {
        shape: Effects {
            color: Some(WHITE),
            bevel: Some(Bevel {
                size: 60.0,
                depth: 130.0,
                soften: 12.0,
                angle: 175.0,
                altitude: 45.0,
                gloss: Contour::Ring,
                light: lit(0.3),
                dark: dim(0.6),
                ..BEVEL
            }),
            inner_shadow: Some(Shadow { opacity: 0.16, distance: 0.0, size: 43.0, ..INNER_SHADOW }),
            ..Effects::default()
        },
        curves: Some([BLUE_CURVE; 3]),
        map: Some(&[(0.0, 0x16246f), (0.25, 0x3f5cd8), (0.5, 0x8f9ff2), (0.75, 0xd3dbff), (1.0, 0xffffff)]),
        letters: Effects {
            outer_glow: Some(Glow { color: hex(0x8fa0ff), opacity: 0.5, size: 130.0, ..GLOW }),
            inner_glow: Some(Glow { color: hex(0xdfe6ff), opacity: 0.8, size: 14.0, ..GLOW }),
            ..Effects::default()
        },
        sparkles: Some(Sparkles { count: 14, size: 2.6, angle: 45.0, light: None }),
        ..Look::default()
    }
}

fn purple() -> Look {
    Look {
        shape: Effects {
            bevel: Some(Bevel { size: 25.0, depth: 1000.0, soften: 5.0, gloss: Contour::RingDouble, light: lit(0.9), dark: dim(0.25), ..BEVEL }),
            inner_shadow: Some(Shadow { blend: Blend::Overlay, opacity: 0.6, angle: 90.0, distance: 20.0, spread: 0.07, size: 170.0, ..INNER_SHADOW }),
            satin: Some(Satin {
                color: WHITE,
                blend: Blend::VividLight,
                opacity: 0.52,
                angle: -135.0,
                distance: 70.0,
                size: 110.0,
                contour: Contour::RingDouble,
                ..SATIN
            }),
            gradient: Some(Gradient {
                stops: &[(0.0, 0x101010), (0.14, 0xe8e8e8), (0.3, 0x202020), (0.42, 0xe8e8e8), (0.6, 0x181818), (0.78, 0xf0f0f0), (1.0, 0x303030)],
                angle: -45.0,
                scale: 0.87,
            }),
            ..Effects::default()
        },
        map: Some(&[(0.0, 0x000000), (0.22, 0x08000c), (0.45, 0xc223d8), (0.6, 0xf03ad0), (0.7, 0xff8a1c), (0.9, 0xff981c), (1.0, 0xfff3cf)]),
        letters: Effects { outer_glow: Some(Glow { color: hex(0xd420ff), opacity: 0.8, size: 38.0, noise: 0.35, ..GLOW }), ..Effects::default() },
        sparkles: Some(Sparkles { count: 1, size: 1.1, angle: 20.0, light: None }),
        ..Look::default()
    }
}

// red, green and blue that run apart, like oil on water
#[rustfmt::skip]
const RAINBOW_RED: &[(f32, f32)] = &[(0.0, 0.92), (0.05, 0.2), (0.1, 0.95), (0.16, 0.95), (0.22, 0.2), (0.3, 0.72), (0.4, 0.5), (0.5, 0.08), (0.6, 0.1), (0.68, 0.5), (0.76, 0.98), (0.84, 0.3), (0.92, 0.95), (1.0, 0.3)];
#[rustfmt::skip]
const RAINBOW_GREEN: &[(f32, f32)] = &[(0.0, 0.93), (0.05, 0.2), (0.1, 0.95), (0.16, 0.45), (0.22, 0.6), (0.3, 0.3), (0.4, 0.33), (0.5, 0.1), (0.6, 0.45), (0.68, 0.85), (0.76, 0.9), (0.84, 0.35), (0.92, 0.95), (1.0, 0.32)];
#[rustfmt::skip]
const RAINBOW_BLUE: &[(f32, f32)] = &[(0.0, 0.95), (0.05, 0.25), (0.1, 0.9), (0.16, 0.15), (0.22, 0.85), (0.3, 0.15), (0.4, 0.22), (0.5, 0.3), (0.6, 0.82), (0.68, 0.95), (0.76, 0.6), (0.84, 0.9), (0.92, 0.9), (1.0, 0.4)];

fn rainbow() -> Look {
    Look {
        shape: Effects {
            gradient: Some(Gradient {
                stops: &[(0.0, 0x565656), (0.2, 0xa8a8a8), (0.42, 0x626262), (0.62, 0xb8b8b8), (0.8, 0x5a5a5a), (1.0, 0xa4a4a4)],
                angle: 78.0,
                scale: 1.0,
            }),
            satin: Some(Satin { color: WHITE, blend: Blend::Overlay, opacity: 0.3, angle: 17.0, distance: 60.0, size: 90.0, invert: false, ..SATIN }),
            bevel: Some(Bevel { size: 30.0, depth: 140.0, soften: 10.0, angle: 110.0, altitude: 50.0, light: lit(1.0), dark: dim(0.95), ..BEVEL }),
            ..Effects::default()
        },
        curves: Some([RAINBOW_RED, RAINBOW_GREEN, RAINBOW_BLUE]),
        grey: 0.12,
        letters: Effects {
            bevel: Some(Bevel { depth: 272.0, angle: 90.0, light: (BLACK, Blend::Multiply, 0.25), dark: dim(0.45), ..BEVEL }),
            strokes: vec![Stroke::outside(hex(0x5d626c), 2.0)],
            ..Effects::default()
        },
        ..Look::default()
    }
}

const PINK_CURVE: &[(f32, f32)] = &[(0.0, 0.75), (0.12, 0.15), (0.25, 0.9), (0.4, 0.55), (0.5, 0.08), (0.62, 0.95), (0.75, 0.6), (0.86, 0.15), (1.0, 0.9)];
fn pink() -> Look {
    Look {
        shape: Effects {
            gradient: Some(Gradient { stops: &[(0.0, 0x0c0c0c), (1.0, 0xf4f4f4)], angle: -100.0, scale: 1.0 }),
            bevel: Some(Bevel { size: 30.0, depth: 200.0, soften: 3.0, gloss: Contour::Ring, light: lit(0.45), dark: dim(0.35), ..BEVEL }),
            ..Effects::default()
        },
        curves: Some([PINK_CURVE; 3]),
        map: Some(&[(0.0, 0x0d0838), (0.2, 0x2a1a94), (0.38, 0x6a3fd0), (0.55, 0xc566dc), (0.72, 0xf0a4e6), (0.88, 0xfbdcf4), (1.0, 0xffffff)]),
        sparkles: Some(Sparkles { count: 1, size: 3.2, angle: 20.0, light: Some((hex(0x3a1fd0), 12.0, 0.6)) }),
        grain: 0.16,
        ..Look::default()
    }
}

fn midnight() -> Look {
    let rim = |size: f32, position: Position, bevel: Bevel| Effects {
        strokes: vec![Stroke { fill: Fill::Gradient(STEEL), opacity: 1.0, size, position }],
        bevel: Some(Bevel { slope: Slope::Stroke, angle: 90.0, ..bevel }),
        ..Effects::default()
    };
    Look {
        shape: Effects {
            color: Some(hex(0x808080)),
            bevel: Some(Bevel { size: 100.0, depth: 300.0, soften: 14.0, angle: 148.0, gloss: Contour::RingDouble, light: lit(0.9), dark: dim(0.9), ..BEVEL }),
            ..Effects::default()
        },
        rims: vec![
            rim(6.0, Position::Inside, Bevel { size: 7.0, gloss: Contour::Ring, dark: dim(0.9), ..BEVEL }),
            rim(4.0, Position::Outside, Bevel { size: 4.0, depth: 95.0, gloss: Contour::RingDouble, dark: dim(0.0), ..BEVEL }),
        ],
        map: Some(&[(0.0, 0x000000), (0.2, 0x05030f), (0.34, 0x30245f), (0.5, 0x4a78cc), (0.66, 0x8fc0ee), (0.82, 0xdff0f8), (1.0, 0xf2fafc)]),
        grain: 0.12,
        ..Look::default()
    }
}
