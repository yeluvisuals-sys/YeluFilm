//! YeluFilm's own transitions (Effects panel ▸ YeluFilm). Their pixels live in
//! `filmcraft_render::transitions` (`yelu`, `yelu_camera`, `yelu_shapes`, `yelu_nature`).

use super::{AXIS_OPTS, Badges, SPIN_OPTS, angle, centre, colour, direction, motion_blur, num, range, seed, tr};
use crate::effect::{EffectDef, ch};

const CAMERA: &[&str] = &["YeluFilm", "Camera Transitions"];
const PAPER: &[&str] = &["YeluFilm", "Paper & Paint Transitions"];
const SHAPES: &[&str] = &["YeluFilm", "Shape Transitions"];
const NATURE: &[&str] = &["YeluFilm", "Light & Nature Transitions"];

const ZOOM_WAYS: &[&str] = &["In", "Out"];

pub(super) fn defs() -> Vec<EffectDef> {
    let m = Badges::A32;
    vec![
        tr(
            "flash_wipe",
            "Flash Wipe",
            CAMERA,
            m,
            vec![ch("axis", "Direction", AXIS_OPTS, 0), num("blur", "Blur", 60.0, 100.0, "%"), num("flash", "Flash", 50.0, 100.0, "%")],
        ),
        tr(
            "object_wipe",
            "Passing Object",
            CAMERA,
            m,
            vec![
                direction(),
                num("width", "Object Width", 90.0, 200.0, "%"),
                num("softness", "Softness", 35.0, 100.0, "%"),
                colour("color", "Object Color", [0.03, 0.03, 0.035, 1.0]),
                seed(),
            ],
        ),
        tr("shake_cut", "Shake Cut", CAMERA, m, vec![num("amount", "Amount", 50.0, 100.0, "%"), motion_blur(), seed()]),
        tr(
            "zoom_through",
            "Zoom Through",
            CAMERA,
            m,
            vec![ch("way", "Direction", ZOOM_WAYS, 0), range("zoom", "Zoom", 300.0, 110.0, 1000.0, "%"), motion_blur(), centre()],
        ),
        tr(
            "spiral_zoom",
            "Spiral Zoom",
            CAMERA,
            m,
            vec![
                ch("spin", "Spin Direction", SPIN_OPTS, 0),
                range("rotation", "Rotation", 180.0, 0.0, 1080.0, "°"),
                range("zoom", "Zoom", 250.0, 100.0, 1000.0, "%"),
                motion_blur(),
            ],
        ),
        tr(
            "punch_in",
            "Punch In",
            CAMERA,
            m,
            vec![range("steps", "Steps", 3.0, 1.0, 8.0, ""), num("amount", "Amount", 30.0, 100.0, "%"), motion_blur(), centre()],
        ),
        tr(
            "fly_over",
            "Fly Over",
            CAMERA,
            m,
            vec![
                angle("angle", "Angle", 30.0),
                range("distance", "Distance", 2.0, 1.0, 8.0, ""),
                range("zoom", "Zoom Out", 25.0, 0.0, 80.0, "%"),
                motion_blur(),
            ],
        ),
        tr("lens_bulge", "Lens Bulge", CAMERA, m, vec![num("amount", "Amount", 70.0, 100.0, "%"), num("split", "Color Split", 30.0, 100.0, "%")]),
        tr(
            "color_split_zoom",
            "Color Split Zoom",
            CAMERA,
            m,
            vec![num("amount", "Amount", 50.0, 100.0, "%"), num("split", "Color Split", 60.0, 100.0, "%"), centre()],
        ),
        tr(
            "eye_blink",
            "Eye Blink",
            CAMERA,
            m,
            vec![range("blinks", "Blinks", 1.0, 1.0, 4.0, ""), num("softness", "Softness", 35.0, 100.0, "%"), num("blur", "Blur", 40.0, 100.0, "%")],
        ),
        tr(
            "camera_shutter",
            "Camera Shutter",
            CAMERA,
            m,
            vec![range("blades", "Blades", 7.0, 3.0, 16.0, ""), colour("color", "Color", [0.05, 0.05, 0.06, 1.0]), num("flash", "Flash", 40.0, 100.0, "%")],
        ),
        tr(
            "cutout_stack",
            "Cutout Stack",
            PAPER,
            m,
            vec![
                range("pieces", "Pieces", 10.0, 2.0, 40.0, ""),
                num("edge", "White Edge", 8.0, 60.0, "px"),
                num("mono", "Black & White", 100.0, 100.0, "%"),
                num("grain", "Film Grain", 40.0, 100.0, "%"),
                seed(),
            ],
        ),
        tr(
            "torn_paper",
            "Paper Tear",
            PAPER,
            m,
            vec![
                direction(),
                num("roughness", "Roughness", 50.0, 100.0, "%"),
                num("edge", "White Edge", 45.0, 300.0, "px"),
                num("shadow", "Shadow", 50.0, 100.0, "%"),
                seed(),
            ],
        ),
        tr(
            "ink_spread",
            "Ink Spread",
            PAPER,
            m,
            vec![
                range("drops", "Drops", 5.0, 1.0, 20.0, ""),
                num("roughness", "Roughness", 50.0, 100.0, "%"),
                colour("color", "Ink", [0.03, 0.03, 0.08, 1.0]),
                num("edge", "Ink Edge", 35.0, 100.0, "%"),
                seed(),
            ],
        ),
        tr(
            "brush_paint",
            "Paint Strokes",
            PAPER,
            m,
            vec![range("strokes", "Strokes", 6.0, 2.0, 20.0, ""), num("roughness", "Roughness", 50.0, 100.0, "%"), angle("angle", "Angle", -8.0), seed()],
        ),
        tr(
            "paint_wave",
            "Paint Waves",
            PAPER,
            m,
            vec![
                direction(),
                num("waves", "Waves", 40.0, 100.0, "%"),
                colour("color1", "Color 1", [0.96, 0.4, 0.35, 1.0]),
                colour("color2", "Color 2", [1.0, 0.78, 0.3, 1.0]),
                colour("color3", "Color 3", [0.25, 0.65, 0.75, 1.0]),
            ],
        ),
        tr(
            "picture_melt",
            "Melting Picture",
            PAPER,
            m,
            vec![range("columns", "Columns", 60.0, 4.0, 400.0, ""), num("variation", "Variation", 50.0, 100.0, "%"), seed()],
        ),
        tr(
            "color_bars",
            "Color Bars",
            SHAPES,
            m,
            vec![
                direction(),
                range("bars", "Bars", 6.0, 1.0, 30.0, ""),
                num("stagger", "Stagger", 50.0, 100.0, "%"),
                colour("color1", "Color 1", [0.1, 0.1, 0.12, 1.0]),
                colour("color2", "Color 2", [0.95, 0.75, 0.2, 1.0]),
            ],
        ),
        tr(
            "color_rings",
            "Color Circles",
            SHAPES,
            m,
            vec![
                colour("color1", "Color 1", [0.95, 0.35, 0.3, 1.0]),
                colour("color2", "Color 2", [0.98, 0.9, 0.75, 1.0]),
                num("spacing", "Spacing", 45.0, 100.0, "%"),
                centre(),
            ],
        ),
        tr("honeycomb", "Honeycomb", SHAPES, m, vec![range("size", "Size", 120.0, 16.0, 600.0, "px"), num("stagger", "Stagger", 60.0, 100.0, "%"), centre()]),
        tr(
            "tile_grow",
            "Growing Tiles",
            SHAPES,
            m,
            vec![
                direction(),
                range("columns", "Columns", 12.0, 2.0, 60.0, ""),
                num("stagger", "Stagger", 60.0, 100.0, "%"),
                num("round", "Round Corners", 0.0, 100.0, "%"),
            ],
        ),
        tr(
            "spiral_wipe",
            "Spiral Wipe",
            SHAPES,
            m,
            vec![
                ch("spin", "Spin Direction", SPIN_OPTS, 0),
                range("turns", "Turns", 5.0, 1.0, 12.0, ""),
                num("softness", "Softness", 10.0, 100.0, "%"),
                centre(),
            ],
        ),
        tr(
            "zigzag_wipe",
            "Zigzag Wipe",
            SHAPES,
            m,
            vec![
                direction(),
                range("teeth", "Teeth", 7.0, 1.0, 40.0, ""),
                num("depth", "Depth", 15.0, 100.0, "%"),
                num("band", "Band Width", 90.0, 600.0, "px"),
                colour("color", "Band Color", [1.0, 0.82, 0.1, 1.0]),
            ],
        ),
        tr(
            "falling_tiles",
            "Falling Tiles",
            SHAPES,
            m,
            vec![range("columns", "Columns", 10.0, 2.0, 24.0, ""), num("variation", "Variation", 60.0, 100.0, "%"), seed()],
        ),
        tr(
            "card_swipe",
            "Card Swipe",
            SHAPES,
            m,
            vec![
                direction(),
                range("size", "Card Size", 82.0, 40.0, 100.0, "%"),
                num("radius", "Round Corners", 50.0, 300.0, "px"),
                colour("color", "Background", [0.07, 0.07, 0.09, 1.0]),
            ],
        ),
        tr(
            "stage_curtain",
            "Stage Curtain",
            SHAPES,
            m,
            vec![colour("color", "Color", [0.6, 0.03, 0.06, 1.0]), range("folds", "Folds", 9.0, 2.0, 30.0, ""), num("shade", "Shading", 60.0, 100.0, "%")],
        ),
        tr(
            "speed_lines",
            "Speed Lines",
            SHAPES,
            m,
            vec![
                colour("color1", "Color 1", [1.0, 1.0, 1.0, 1.0]),
                colour("color2", "Color 2", [0.05, 0.05, 0.07, 1.0]),
                range("lines", "Lines", 90.0, 10.0, 400.0, ""),
                seed(),
                centre(),
            ],
        ),
        tr(
            "film_burn",
            "Film Burn",
            NATURE,
            m,
            vec![colour("color", "Color", [1.0, 0.42, 0.1, 1.0]), num("strength", "Strength", 70.0, 100.0, "%"), num("size", "Size", 50.0, 100.0, "%"), seed()],
        ),
        tr(
            "smoke_cover",
            "Smoke",
            NATURE,
            m,
            vec![
                colour("color", "Color", [0.75, 0.77, 0.8, 1.0]),
                num("density", "Density", 80.0, 100.0, "%"),
                num("size", "Size", 50.0, 100.0, "%"),
                num("rise", "Rise", 50.0, 100.0, "%"),
                seed(),
            ],
        ),
        tr(
            "shatter_glass",
            "Shattering Glass",
            NATURE,
            m,
            vec![
                range("pieces", "Pieces", 30.0, 4.0, 60.0, ""),
                num("gravity", "Gravity", 50.0, 100.0, "%"),
                num("turn", "Turn", 50.0, 100.0, "%"),
                seed(),
                centre(),
            ],
        ),
        tr("water_drop", "Water Drop", NATURE, m, vec![num("amount", "Wave Height", 50.0, 100.0, "%"), range("waves", "Waves", 4.0, 1.0, 16.0, ""), centre()]),
        tr(
            "swirl_twist",
            "Whirlpool",
            NATURE,
            m,
            vec![
                ch("spin", "Spin Direction", SPIN_OPTS, 0),
                range("rotation", "Rotation", 270.0, 0.0, 1440.0, "°"),
                range("size", "Size", 100.0, 20.0, 200.0, "%"),
                centre(),
            ],
        ),
        tr(
            "dream_waves",
            "Dream Waves",
            NATURE,
            m,
            vec![num("amount", "Waves", 50.0, 100.0, "%"), num("glow", "Glow", 60.0, 100.0, "%"), num("blur", "Blur", 40.0, 100.0, "%")],
        ),
        tr(
            "dust_away",
            "Blown to Dust",
            NATURE,
            m,
            vec![direction(), range("grain", "Grain Size", 3.0, 1.0, 30.0, "px"), num("wind", "Wind", 50.0, 100.0, "%"), seed()],
        ),
        tr(
            "lightning_strike",
            "Lightning Strike",
            NATURE,
            m,
            vec![range("bolts", "Bolts", 2.0, 1.0, 6.0, ""), num("flash", "Flash", 70.0, 100.0, "%"), colour("color", "Color", [0.65, 0.75, 1.0, 1.0]), seed()],
        ),
    ]
}
