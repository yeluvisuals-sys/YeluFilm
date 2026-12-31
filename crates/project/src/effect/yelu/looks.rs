//! The larger set of YeluFilm's own effects: film and tape looks, drawing styles, movement on the
//! beat, light and weather, screens and frames. Their pixels live in `filmcraft_render::vfx`
//! (`yelu_looks`, `yelu_motion`, `yelu_light`, `yelu_frames`).

use super::super::{EffectDef, ParamDef, ang, b, ch, col, f, fs, pt, video};

const FILM: &[&str] = &["YeluFilm", "Film & Retro"];
const DRAWN: &[&str] = &["YeluFilm", "Drawing & Print"];
const MOVE: &[&str] = &["YeluFilm", "Beat & Movement"];
const LIGHT: &[&str] = &["YeluFilm", "Light & Weather"];
const FRAME: &[&str] = &["YeluFilm", "Screens & Frames"];

pub const DITHER_COLORS: &[&str] = &["Black & White", "Green Handheld", "Pink & Blue", "Picture Colors"];
pub const DOT_STYLES: &[&str] = &["Four-Color Print", "One Ink"];
pub const CHARACTER_COLORS: &[&str] = &["Green on Black", "White on Black", "Picture Colors"];
pub const COLOR_MAPS: &[&str] = &["Heat Camera", "Night Vision", "X-Ray", "Blue & Orange", "Purple & Pink", "Own Colors"];
pub const DRAWING_STYLES: &[&str] = &["Pencil", "Comic", "Neon Lines", "Blueprint"];
pub const BEAT_FLASHES: &[&str] = &["Color", "Black", "Negative"];
pub const PARTICLES: &[&str] = &["Snow", "Rain", "Confetti", "Embers", "Dust", "Bubbles"];
pub const SHADOWS: &[&str] = &["Blinds", "Window", "Leaves"];
pub const BAR_RATIOS: &[&str] = &["2.39:1", "2:1", "1.85:1", "4:3", "1:1", "4:5", "9:16"];
pub const AXES: &[&str] = &["Horizontal", "Vertical"];

fn pct(id: &'static str, label: &'static str, def: f64) -> ParamDef {
    f(id, label, def, 0.0, 100.0, "%")
}
fn speed(def: f64) -> ParamDef {
    fs("speed", "Speed", def, (0.0, 1000.0), (0.0, 300.0), "%", 0)
}
fn size(id: &'static str, label: &'static str, def: f64, min: f64, max: f64) -> ParamDef {
    fs(id, label, def, (min, max * 4.0), (min, max), "px", 0)
}
fn count(id: &'static str, label: &'static str, def: f64, min: f64, max: f64) -> ParamDef {
    fs(id, label, def, (min, max), (min, max), "", 0)
}
fn seed() -> ParamDef {
    fs("seed", "Random Seed", 0.0, (0.0, 10000.0), (0.0, 1000.0), "", 0)
}
fn bpm() -> ParamDef {
    fs("bpm", "Beats per Minute", 120.0, (20.0, 400.0), (60.0, 200.0), "", 1)
}
fn beat_start() -> ParamDef {
    fs("offset", "First Beat (seconds)", 0.0, (0.0, 60.0), (0.0, 2.0), "", 2)
}

pub(super) fn defs() -> Vec<EffectDef> {
    vec![
        // ---- Film & Retro ----
        video(
            "tape_look",
            "Video Tape",
            FILM,
            vec![
                pct("wear", "Wear", 45.0),
                pct("bleed", "Color Bleed", 50.0),
                pct("noise", "Noise", 35.0),
                pct("tracking", "Tracking Stripe", 50.0),
                pct("fade", "Faded Colors", 35.0),
            ],
        ),
        video(
            "old_film",
            "Old Film",
            FILM,
            vec![
                pct("tone", "Sepia", 70.0),
                pct("flicker", "Flicker", 40.0),
                pct("dust", "Dust", 40.0),
                pct("scratches", "Scratches", 40.0),
                pct("shake", "Shake", 30.0),
                pct("grain", "Film Grain", 40.0),
            ],
        ),
        video(
            "film_look",
            "Film Look",
            FILM,
            vec![
                pct("halation", "Red Glow around Lights", 45.0),
                pct("grain", "Film Grain", 30.0),
                pct("fade", "Lifted Blacks", 30.0),
                pct("contrast", "Soft Contrast", 40.0),
                f("warmth", "Warmth", 15.0, -100.0, 100.0, "%"),
            ],
        ),
        video(
            "tube_screen",
            "Tube Television",
            FILM,
            vec![
                pct("curve", "Curved Glass", 35.0),
                pct("lines", "Scan Lines", 50.0),
                pct("dots", "Color Dots", 35.0),
                pct("roll", "Rolling Band", 25.0),
                pct("edges", "Dark Edges", 50.0),
            ],
        ),
        video(
            "color_map",
            "Color Camera",
            FILM,
            vec![
                ch("map", "Look", COLOR_MAPS, 0),
                col("dark", "Dark Color", [0.1, 0.05, 0.35, 1.0]),
                col("light", "Light Color", [1.0, 0.85, 0.4, 1.0]),
                pct("grain", "Noise", 10.0),
                pct("amount", "Amount", 100.0),
            ],
        ),
        // ---- Drawing & Print ----
        video(
            "drawing_look",
            "Drawing",
            DRAWN,
            vec![
                ch("style", "Style", DRAWING_STYLES, 0),
                pct("lines", "Lines", 60.0),
                size("detail", "Line Width", 2.0, 1.0, 12.0),
                pct("amount", "Amount", 100.0),
            ],
        ),
        video(
            "print_dots",
            "Print Dots",
            DRAWN,
            vec![
                ch("style", "Style", DOT_STYLES, 0),
                size("size", "Dot Size", 10.0, 3.0, 60.0),
                ang("angle", "Angle", 45.0),
                col("ink", "Ink", [0.08, 0.08, 0.1, 1.0]),
                col("paper", "Paper", [0.96, 0.94, 0.88, 1.0]),
            ],
        ),
        video(
            "pixel_dither",
            "Pixel Art",
            DRAWN,
            vec![size("size", "Pixel Size", 6.0, 1.0, 40.0), ch("colors", "Colors", DITHER_COLORS, 3), pct("dither", "Dither", 70.0)],
        ),
        video(
            "character_art",
            "Text Characters",
            DRAWN,
            vec![size("size", "Character Size", 22.0, 6.0, 60.0), ch("colors", "Colors", CHARACTER_COLORS, 0), b("invert", "Invert", false)],
        ),
        video(
            "pixel_streaks",
            "Pixel Streaks",
            DRAWN,
            vec![
                ch("axis", "Direction", AXES, 1),
                pct("threshold", "Start from Brightness", 45.0),
                pct("length", "Length", 35.0),
                pct("amount", "Amount", 100.0),
                seed(),
            ],
        ),
        video(
            "broken_glass",
            "Broken Glass",
            DRAWN,
            vec![
                count("pieces", "Pieces", 7.0, 2.0, 30.0),
                size("shift", "Shift", 40.0, 0.0, 200.0),
                pct("edge", "Bright Edges", 50.0),
                pct("turn", "Turn", 30.0),
                seed(),
            ],
        ),
        // ---- Beat & Movement ----
        video(
            "beat_pulse",
            "Beat Pulse",
            MOVE,
            vec![
                bpm(),
                beat_start(),
                pct("zoom", "Zoom", 30.0),
                pct("shake", "Shake", 25.0),
                pct("split", "Color Split", 20.0),
                pct("flash", "Flash", 15.0),
                pct("decay", "Fade-Out Time", 50.0),
            ],
        ),
        video(
            "beat_flash",
            "Beat Flash",
            MOVE,
            vec![
                bpm(),
                beat_start(),
                ch("style", "Flash", BEAT_FLASHES, 0),
                col("color", "Color", [1.0, 1.0, 1.0, 1.0]),
                pct("strength", "Strength", 80.0),
                pct("length", "Length", 30.0),
            ],
        ),
        video(
            "slow_zoom",
            "Slow Zoom",
            MOVE,
            vec![
                fs("start", "Start Size", 100.0, (100.0, 1000.0), (100.0, 200.0), "%", 0),
                fs("rate", "Zoom per Second", 4.0, (-100.0, 100.0), (-20.0, 20.0), "%", 1),
                fs("turn", "Turn per Second", 0.0, (-90.0, 90.0), (-10.0, 10.0), "°", 1),
                pt("center", "Center", f64::NAN, f64::NAN),
            ],
        ),
        video("dizzy", "Dizzy", MOVE, vec![pct("amount", "Sway", 40.0), pct("ghosts", "Double Vision", 50.0), pct("blur", "Blur", 25.0), speed(100.0)]),
        video(
            "slow_prism",
            "Prism",
            MOVE,
            vec![
                count("copies", "Copies", 5.0, 1.0, 12.0),
                pct("distance", "Distance", 35.0),
                pct("strength", "Strength", 55.0),
                pct("split", "Color Split", 40.0),
                speed(30.0),
            ],
        ),
        video(
            "mirror_shapes",
            "Mirror Shapes",
            MOVE,
            vec![
                count("segments", "Segments", 8.0, 2.0, 32.0),
                ang("angle", "Angle", 0.0),
                speed(20.0),
                fs("zoom", "Zoom", 100.0, (10.0, 1000.0), (25.0, 300.0), "%", 0),
            ],
        ),
        video(
            "endless_tunnel",
            "Endless Tunnel",
            MOVE,
            vec![
                f("step", "Size of the Next Picture", 60.0, 20.0, 95.0, "%"),
                f("turn", "Turn", 0.0, -90.0, 90.0, "°"),
                speed(50.0),
                pct("shade", "Darker in the Distance", 30.0),
            ],
        ),
        video("time_slices", "Time Slices", MOVE, vec![ch("axis", "Direction", AXES, 0), count("slices", "Slices", 10.0, 2.0, 24.0), delay(1.0)]),
        // ---- Light & Weather ----
        video(
            "light_streaks",
            "Lens Streaks",
            LIGHT,
            vec![
                pct("threshold", "Start from Brightness", 80.0),
                pct("length", "Length", 50.0),
                pct("strength", "Strength", 40.0),
                col("color", "Color", [0.35, 0.6, 1.0, 1.0]),
            ],
        ),
        video(
            "club_lights",
            "Club Lights",
            LIGHT,
            vec![
                pct("strength", "Strength", 70.0),
                speed(100.0),
                col("color1", "Color 1", [1.0, 0.1, 0.5, 1.0]),
                col("color2", "Color 2", [0.1, 0.4, 1.0, 1.0]),
                col("color3", "Color 3", [0.5, 0.1, 1.0, 1.0]),
            ],
        ),
        video(
            "cast_shadow",
            "Window Shadow",
            LIGHT,
            vec![
                ch("pattern", "Pattern", SHADOWS, 0),
                pct("strength", "Strength", 60.0),
                ang("angle", "Angle", 15.0),
                size("size", "Size", 90.0, 10.0, 400.0),
                pct("softness", "Softness", 35.0),
                speed(30.0),
            ],
        ),
        video(
            "falling_particles",
            "Particles",
            LIGHT,
            vec![
                ch("kind", "Kind", PARTICLES, 0),
                count("count", "Count", 200.0, 1.0, 1000.0),
                fs("size", "Size", 100.0, (10.0, 1000.0), (25.0, 300.0), "%", 0),
                speed(100.0),
                f("wind", "Wind", 10.0, -100.0, 100.0, "%"),
                pct("strength", "Strength", 90.0),
                seed(),
            ],
        ),
        video(
            "drifting_fog",
            "Fog",
            LIGHT,
            vec![
                pct("density", "Density", 50.0),
                pct("height", "Height", 70.0),
                size("size", "Size", 500.0, 50.0, 1500.0),
                speed(100.0),
                col("color", "Color", [0.82, 0.85, 0.9, 1.0]),
                seed(),
            ],
        ),
        video(
            "underwater",
            "Underwater",
            LIGHT,
            vec![pct("waves", "Waves", 40.0), pct("light", "Light Play", 45.0), pct("tint", "Blue Water", 55.0), speed(100.0)],
        ),
        video(
            "water_ripples",
            "Water Ripples",
            LIGHT,
            vec![pct("height", "Height", 35.0), size("size", "Size", 120.0, 20.0, 600.0), speed(100.0), pt("center", "Center", f64::NAN, f64::NAN)],
        ),
        video(
            "heat_haze",
            "Heat Haze",
            LIGHT,
            vec![pct("amount", "Amount", 40.0), size("size", "Size", 60.0, 10.0, 300.0), pct("height", "Height", 100.0), speed(100.0)],
        ),
        // ---- Screens & Frames ----
        video(
            "camera_viewfinder",
            "Camera Viewfinder",
            FRAME,
            vec![
                col("color", "Color", [1.0, 1.0, 1.0, 1.0]),
                pct("margin", "Margin", 6.0),
                b("grid", "Grid", false),
                b("recording", "Recording Light", true),
                pct("opacity", "Opacity", 90.0),
            ],
        ),
        video(
            "cinema_bars",
            "Cinema Bars",
            FRAME,
            vec![
                ch("ratio", "Picture Shape", BAR_RATIOS, 0),
                fs("slide", "Slide In (seconds)", 0.0, (0.0, 60.0), (0.0, 5.0), "", 1),
                col("color", "Color", [0.0, 0.0, 0.0, 1.0]),
                pct("opacity", "Opacity", 100.0),
            ],
        ),
        video(
            "blurred_frame",
            "Blurred Frame",
            FRAME,
            vec![
                f("scale", "Picture Size", 80.0, 10.0, 100.0, "%"),
                size("blur", "Blur", 40.0, 0.0, 150.0),
                size("radius", "Round Corners", 30.0, 0.0, 200.0),
                pct("darken", "Darken Background", 25.0),
                pct("shadow", "Shadow", 50.0),
            ],
        ),
        video(
            "time_grid",
            "Echo Grid",
            FRAME,
            vec![count("columns", "Columns", 3.0, 1.0, 5.0), count("rows", "Rows", 3.0, 1.0, 5.0), delay(1.0), size("gap", "Gap", 0.0, 0.0, 40.0)],
        ),
        video(
            "miniature",
            "Miniature",
            FRAME,
            vec![
                f("position", "Sharp Area", 55.0, 0.0, 100.0, "%"),
                pct("width", "Sharp Area Height", 25.0),
                size("blur", "Blur", 14.0, 0.0, 60.0),
                pct("color", "Bright Colors", 40.0),
            ],
        ),
    ]
}

/// How far back the oldest picture of a time effect lies.
fn delay(def: f64) -> ParamDef {
    fs("delay", "Delay (seconds)", def, (0.0, 10.0), (0.0, 4.0), "", 2)
}
