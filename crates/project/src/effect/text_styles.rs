//! The text styles: ready-made looks for titles, logos and cut-out pictures (chrome and other solid letters, neon,
//! paper, print, liquid, glitch, glass and lines). They are YeluStudio's design styles, layer styles and chrome looks with
//! the same settings and starting values; `filmcraft_render::text_styles` draws them. Each is one effect on a clip, so the text itself stays
//! editable and every setting can be keyframed.

use super::{EffectDef, ParamDef, ang, b, col, fs, video};

/// The Effects panel's folder that holds one folder per [`Family`].
pub const TEXT_STYLES: &str = "Text Styles";

/// Styles that are drawn the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Paper,
    Solid,
    Print,
    Neon,
    Liquid,
    Glitch,
    Optic,
    Metal,
    Light,
    Plastic,
    Relief,
    Outline,
    ChromeLook,
}

impl Family {
    /// Every family, in the order they are listed.
    pub const ALL: [Self; 13] = [
        Self::Solid,
        Self::ChromeLook,
        Self::Metal,
        Self::Neon,
        Self::Light,
        Self::Outline,
        Self::Paper,
        Self::Relief,
        Self::Plastic,
        Self::Optic,
        Self::Print,
        Self::Liquid,
        Self::Glitch,
    ];

    /// Its folder in the Effects panel.
    pub const fn folder(self) -> &'static [&'static str] {
        match self {
            Self::Paper => &[TEXT_STYLES, "Paper Collage"],
            Self::Solid => &[TEXT_STYLES, "3D Letters"],
            Self::Print => &[TEXT_STYLES, "Print"],
            Self::Neon => &[TEXT_STYLES, "Neon & Retro"],
            Self::Liquid => &[TEXT_STYLES, "Liquid"],
            Self::Glitch => &[TEXT_STYLES, "Glitch"],
            Self::Optic => &[TEXT_STYLES, "Glass & Lines"],
            Self::Metal => &[TEXT_STYLES, "Metal"],
            Self::Light => &[TEXT_STYLES, "Glow"],
            Self::Plastic => &[TEXT_STYLES, "Glass & Plastic"],
            Self::Relief => &[TEXT_STYLES, "Relief"],
            Self::Outline => &[TEXT_STYLES, "Outline & Shadow"],
            Self::ChromeLook => &[TEXT_STYLES, "Chrome Looks"],
        }
    }

    /// Whether its styles are built from layer effects such as strokes, shadows and bevels.
    pub const fn is_layered(self) -> bool {
        matches!(self, Self::Metal | Self::Light | Self::Plastic | Self::Relief | Self::Outline | Self::ChromeLook)
    }

    pub fn name(self) -> &'static str {
        self.folder().last().copied().unwrap_or(TEXT_STYLES)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Amount,
    Angle,
    Switch,
}

/// One setting of a style. `slot` is its place in the list of numbers the drawing code reads.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub slot: usize,
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub range: (f64, f64),
    pub default: f64,
}

const fn setting(slot: usize, id: &'static str, label: &'static str, kind: Kind, range: (f64, f64), default: f64) -> Setting {
    Setting { slot, id, label, kind, range, default }
}

#[derive(Debug)]
pub struct TextStyle {
    /// The effect's id.
    pub id: &'static str,
    pub name: &'static str,
    pub family: Family,
    /// Its number in the family's drawing code.
    pub number: i32,
    pub settings: &'static [Setting],
    /// What each colour is for, and the colour (`0xRRGGBB`).
    pub colors: &'static [(&'static str, u32)],
    /// A background the style shows well on, for its thumbnail.
    pub background: u32,
}

/// The ids of a style's colours, in the order of [`TextStyle::colors`].
pub const COLOR_IDS: [&str; 4] = ["color1", "color2", "color3", "color4"];
/// The setting that gives scratches, tears, waves and grain another shape.
pub const SEED: &str = "seed";

/// The style an effect id names.
pub fn text_style(effect: &str) -> Option<&'static TextStyle> {
    TEXT_STYLE_LIST.iter().find(|s| s.id == effect)
}

/// `0xRRGGBB` as a colour setting's value.
pub fn rgb(hex: u32) -> [f32; 4] {
    let part = |shift: u32| (hex >> shift & 0xFF) as f32 / 255.0;
    [part(16), part(8), part(0), 1.0]
}

impl TextStyle {
    fn def(&self) -> EffectDef {
        let mut params: Vec<ParamDef> = Vec::new();
        for (id, (label, hex)) in COLOR_IDS.iter().zip(self.colors) {
            params.push(col(id, label, rgb(*hex)));
        }
        for s in self.settings {
            params.push(match s.kind {
                Kind::Amount => fs(s.id, s.label, s.default, s.range, s.range, "", 1),
                Kind::Angle => ang(s.id, s.label, s.default),
                Kind::Switch => b(s.id, s.label, s.default > 0.5),
            });
        }
        if !matches!(self.family, Family::Solid | Family::Neon) && !self.family.is_layered() {
            params.push(fs(SEED, "Random Seed", 1.0, (0.0, 9999.0), (0.0, 100.0), "", 0));
        }
        EffectDef { accelerated: false, ..video(self.id, self.name, self.family.folder(), params) }
    }
}

pub(super) fn defs() -> impl Iterator<Item = EffectDef> {
    Family::ALL.iter().flat_map(|f| TEXT_STYLE_LIST.iter().filter(move |s| s.family == *f)).map(TextStyle::def)
}

/// The settings every layered style has; its sizes follow the letters, and `size` changes them from there.
const LAYERED: &[Setting] = &[
    setting(0, "size", "Size", Kind::Amount, (10.0, 400.0), 100.0),
    setting(1, "strength", "Strength", Kind::Amount, (0.0, 100.0), 100.0),
    setting(5, "turn", "Turn Light", Kind::Angle, (-180.0, 180.0), 0.0),
];
const SPARKLING: &[Setting] = &[LAYERED[0], LAYERED[1], LAYERED[2], setting(9, "sparkles", "Sparkles", Kind::Switch, (0.0, 1.0), 1.0)];

#[rustfmt::skip]
pub static TEXT_STYLE_LIST: &[TextStyle] = &[
    TextStyle { id: "text_paper_sticker", name: "Sticker", family: Family::Paper, number: 0, settings: &[setting(0, "border", "Border", Kind::Amount, (0.0, 20.0), 4.0), setting(2, "tex", "Paper Texture", Kind::Amount, (0.0, 100.0), 0.0), setting(3, "crumple", "Wrinkles", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 45.0), setting(5, "lift", "Lift", Kind::Amount, (0.0, 100.0), 25.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(8, "tape", "Tape", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Border", 0xffffff)], background: 0xf3c9d6 },
    TextStyle { id: "text_paper_scissors", name: "Scissor Cut", family: Family::Paper, number: 1, settings: &[setting(0, "border", "Border", Kind::Amount, (0.0, 20.0), 4.5), setting(1, "rough", "Roughness", Kind::Amount, (0.0, 100.0), 50.0), setting(2, "tex", "Paper Texture", Kind::Amount, (0.0, 100.0), 35.0), setting(3, "crumple", "Wrinkles", Kind::Amount, (0.0, 100.0), 12.0), setting(4, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 50.0), setting(5, "lift", "Lift", Kind::Amount, (0.0, 100.0), 25.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(8, "tape", "Tape", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Paper", 0xfbf8f1)], background: 0xe8b04a },
    TextStyle { id: "text_paper_torn", name: "Torn Paper", family: Family::Paper, number: 2, settings: &[setting(0, "border", "Border", Kind::Amount, (0.0, 20.0), 6.0), setting(1, "rough", "Roughness", Kind::Amount, (0.0, 100.0), 55.0), setting(2, "tex", "Paper Texture", Kind::Amount, (0.0, 100.0), 55.0), setting(3, "crumple", "Wrinkles", Kind::Amount, (0.0, 100.0), 25.0), setting(4, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 55.0), setting(5, "lift", "Lift", Kind::Amount, (0.0, 100.0), 25.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(8, "tape", "Tape", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Paper", 0xf4efe4)], background: 0x7d8f69 },
    TextStyle { id: "text_paper_news", name: "Newspaper", family: Family::Paper, number: 3, settings: &[setting(0, "border", "Border", Kind::Amount, (0.0, 20.0), 7.0), setting(1, "rough", "Roughness", Kind::Amount, (0.0, 100.0), 40.0), setting(2, "tex", "Paper Texture", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "crumple", "Wrinkles", Kind::Amount, (0.0, 100.0), 25.0), setting(4, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 50.0), setting(5, "lift", "Lift", Kind::Amount, (0.0, 100.0), 25.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(7, "dots", "Halftone", Kind::Amount, (0.0, 100.0), 45.0), setting(8, "tape", "Tape", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Paper", 0xe9e0c9), ("Ink", 0x1d1b1a)], background: 0xc8412b },
    TextStyle { id: "text_paper_kraft", name: "Kraft", family: Family::Paper, number: 4, settings: &[setting(0, "border", "Border", Kind::Amount, (0.0, 20.0), 5.0), setting(1, "rough", "Roughness", Kind::Amount, (0.0, 100.0), 45.0), setting(2, "tex", "Paper Texture", Kind::Amount, (0.0, 100.0), 70.0), setting(3, "crumple", "Wrinkles", Kind::Amount, (0.0, 100.0), 8.0), setting(4, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 55.0), setting(5, "lift", "Lift", Kind::Amount, (0.0, 100.0), 30.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(8, "tape", "Tape", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Cardboard", 0xc39a6b)], background: 0xefe7da },
    TextStyle { id: "text_paper_instant", name: "Instant Photo", family: Family::Paper, number: 5, settings: &[setting(0, "border", "Border", Kind::Amount, (0.0, 20.0), 5.0), setting(2, "tex", "Paper Texture", Kind::Amount, (0.0, 100.0), 15.0), setting(3, "crumple", "Wrinkles", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 50.0), setting(5, "lift", "Lift", Kind::Amount, (0.0, 100.0), 30.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(8, "tape", "Tape", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Frame", 0xfbfaf6), ("Behind the Picture", 0xd9dcd6)], background: 0xd8c7ad },
    TextStyle { id: "text_solid_chrome", name: "Chrome", family: Family::Solid, number: 0, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), -24.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 14.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 34.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 6.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 40.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 35.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 85.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 35.0)], colors: &[("Tint", 0xe8edf6)], background: 0x1c1f2b },
    TextStyle { id: "text_solid_gold", name: "Gold", family: Family::Solid, number: 1, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), 22.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 14.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 34.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 6.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 35.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 35.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 80.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 35.0)], colors: &[("Tint", 0xffc24d)], background: 0x2a1410 },
    TextStyle { id: "text_solid_glass", name: "Glass", family: Family::Solid, number: 2, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), -20.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 12.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 40.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 7.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 20.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 35.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 85.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 15.0)], colors: &[("Tint", 0x9fd8ff)], background: 0x26408f },
    TextStyle { id: "text_solid_matte", name: "Matte Plastic", family: Family::Solid, number: 3, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), -26.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 16.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 45.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 4.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 0.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 40.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 125.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 15.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 45.0), setting(9, "own", "Use Layer Colors", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Front", 0xff5a3c), ("Side", 0xc9341d)], background: 0xffd9a8 },
    TextStyle { id: "text_solid_balloon", name: "Inflated", family: Family::Solid, number: 4, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), -14.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 10.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 6.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 3.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 100.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 30.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 90.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 35.0), setting(9, "own", "Use Layer Colors", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Color", 0xff4fa3)], background: 0xffd3ea },
    TextStyle { id: "text_solid_block", name: "Retro Block", family: Family::Solid, number: 5, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), -30.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 22.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 70.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 0.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 0.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 0.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 120.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 0.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 0.0), setting(9, "own", "Use Layer Colors", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Front", 0xfff1cf), ("Side", 0xe4572e), ("Bottom", 0x7b1e3a)], background: 0x2ba59a },
    TextStyle { id: "text_solid_fabric", name: "Puffy Fabric", family: Family::Solid, number: 6, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), -10.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 10.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 10.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 5.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 90.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 25.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 125.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 8.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 40.0)], colors: &[("Check", 0xd8452f), ("Fabric", 0xfff1e6)], background: 0x8ec5f2 },
    TextStyle { id: "text_solid_aqua", name: "Glossy Gel", family: Family::Solid, number: 7, settings: &[setting(0, "turn", "Rotate Y", Kind::Angle, (-75.0, 75.0), 0.0), setting(1, "tilt", "Rotate X", Kind::Angle, (-75.0, 75.0), 8.0), setting(2, "depth", "Extrusion Depth", Kind::Amount, (1.0, 150.0), 12.0), setting(3, "round", "Bevel", Kind::Amount, (0.0, 20.0), 6.0), setting(4, "puff", "Inflate", Kind::Amount, (0.0, 100.0), 70.0), setting(5, "persp", "Perspective", Kind::Amount, (0.0, 100.0), 20.0), setting(6, "angle", "Light Angle", Kind::Angle, (-180.0, 180.0), 110.0), setting(7, "shine", "Shine", Kind::Amount, (0.0, 100.0), 90.0), setting(8, "shadow", "Shadow", Kind::Amount, (0.0, 100.0), 30.0)], colors: &[("Top", 0x0a6fd6), ("Lower", 0x8ff0ff)], background: 0xdff6ff },
    TextStyle { id: "text_print_riso", name: "Risograph", family: Family::Print, number: 0, settings: &[setting(0, "size", "Dot Size", Kind::Amount, (5.0, 100.0), 22.0), setting(1, "angle", "Screen Angle", Kind::Angle, (-90.0, 90.0), 30.0), setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 55.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 15.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 15.0), setting(6, "shift", "Misregistration", Kind::Amount, (0.0, 100.0), 35.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Ink 1", 0x1f3fae), ("Ink 2", 0xff5a5f), ("Paper", 0xf6f0e2)], background: 0xf6f0e2 },
    TextStyle { id: "text_print_comic", name: "Comic Dots", family: Family::Print, number: 1, settings: &[setting(0, "size", "Dot Size", Kind::Amount, (5.0, 100.0), 35.0), setting(1, "angle", "Screen Angle", Kind::Angle, (-90.0, 90.0), 15.0), setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 10.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 5.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 5.0), setting(6, "shift", "Misregistration", Kind::Amount, (0.0, 100.0), 20.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Lines", 0x16130f), ("Dots", 0xff3b30), ("Paper", 0xfff4d6)], background: 0xffd21f },
    TextStyle { id: "text_print_halftone", name: "Halftone", family: Family::Print, number: 2, settings: &[setting(0, "size", "Dot Size", Kind::Amount, (5.0, 100.0), 30.0), setting(1, "angle", "Screen Angle", Kind::Angle, (-90.0, 90.0), 45.0), setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 15.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 10.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 5.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Ink", 0x141414), ("Paper", 0xf4efe6)], background: 0xf4efe6 },
    TextStyle { id: "text_print_stamp", name: "Rubber Stamp", family: Family::Print, number: 3, settings: &[setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 55.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 45.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 45.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 45.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 0.0)], colors: &[("Ink", 0xb3202a), ("Paper", 0xf7f3ea)], background: 0xf7f3ea },
    TextStyle { id: "text_print_screen", name: "Screen Print", family: Family::Print, number: 4, settings: &[setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 35.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 20.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 25.0), setting(6, "shift", "Misregistration", Kind::Amount, (0.0, 100.0), 25.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Dark", 0x1d1a3a), ("Middle", 0xd9413b), ("Light", 0xf2a93b), ("Paper", 0xf5ecd8)], background: 0xf5ecd8 },
    TextStyle { id: "text_print_lines", name: "Engraving", family: Family::Print, number: 5, settings: &[setting(0, "size", "Dot Size", Kind::Amount, (5.0, 100.0), 22.0), setting(1, "angle", "Screen Angle", Kind::Angle, (-90.0, 90.0), 20.0), setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 10.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 5.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 15.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Ink", 0x1c2f2b), ("Paper", 0xeef0df)], background: 0xeef0df },
    TextStyle { id: "text_print_worn", name: "Worn Poster", family: Family::Print, number: 6, settings: &[setting(2, "tone", "Ink Density", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "grain", "Ink Grain", Kind::Amount, (0.0, 100.0), 45.0), setting(4, "wear", "Wear", Kind::Amount, (0.0, 100.0), 55.0), setting(5, "edge", "Rough Edges", Kind::Amount, (0.0, 100.0), 35.0), setting(6, "shift", "Misregistration", Kind::Amount, (0.0, 100.0), 10.0), setting(7, "paper", "Paper", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Paper", 0xefe4cc)], background: 0xefe4cc },
    TextStyle { id: "text_neon_tube", name: "Neon Tube", family: Family::Neon, number: 0, settings: &[setting(0, "thick", "Thickness", Kind::Amount, (5.0, 100.0), 35.0), setting(1, "glow", "Glow", Kind::Amount, (0.0, 100.0), 65.0), setting(2, "reach", "Glow Size", Kind::Amount, (0.0, 100.0), 50.0)], colors: &[("Neon", 0xff2bd6)], background: 0x120a1f },
    TextStyle { id: "text_neon_double", name: "Double Neon", family: Family::Neon, number: 1, settings: &[setting(0, "thick", "Thickness", Kind::Amount, (5.0, 100.0), 25.0), setting(1, "glow", "Glow", Kind::Amount, (0.0, 100.0), 60.0), setting(2, "reach", "Glow Size", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "gap", "Offset", Kind::Amount, (0.0, 100.0), 35.0)], colors: &[("Inner", 0x19e3ff), ("Outer", 0xff2bd6)], background: 0x0d0b22 },
    TextStyle { id: "text_neon_filled", name: "Glowing Fill", family: Family::Neon, number: 2, settings: &[setting(1, "glow", "Glow", Kind::Amount, (0.0, 100.0), 70.0), setting(2, "reach", "Glow Size", Kind::Amount, (0.0, 100.0), 60.0)], colors: &[("Light", 0xff7a1a)], background: 0x160b10 },
    TextStyle { id: "text_neon_outline", name: "Neon Outline", family: Family::Neon, number: 3, settings: &[setting(0, "thick", "Thickness", Kind::Amount, (5.0, 100.0), 30.0), setting(1, "glow", "Glow", Kind::Amount, (0.0, 100.0), 65.0), setting(2, "reach", "Glow Size", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "gap", "Offset", Kind::Amount, (0.0, 100.0), 25.0)], colors: &[("Neon", 0x3dff8b)], background: 0x0a1514 },
    TextStyle { id: "text_neon_eighties", name: "80s Chrome", family: Family::Neon, number: 4, settings: &[setting(0, "thick", "Thickness", Kind::Amount, (5.0, 100.0), 25.0), setting(1, "glow", "Glow", Kind::Amount, (0.0, 100.0), 55.0), setting(2, "reach", "Glow Size", Kind::Amount, (0.0, 100.0), 50.0), setting(4, "lines", "Stripes", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[("Sky", 0x1f3dff), ("Horizon", 0xffffff), ("Ground", 0xff2fa0), ("Border", 0xffe9ff)], background: 0x1a0633 },
    TextStyle { id: "text_neon_sunset", name: "Synthwave Stripes", family: Family::Neon, number: 5, settings: &[setting(1, "glow", "Glow", Kind::Amount, (0.0, 100.0), 45.0), setting(2, "reach", "Glow Size", Kind::Amount, (0.0, 100.0), 50.0), setting(4, "lines", "Stripes", Kind::Amount, (0.0, 100.0), 55.0)], colors: &[("Top", 0xffd23f), ("Middle", 0xff5d8f), ("Lower", 0x8a2be2)], background: 0x1b0638 },
    TextStyle { id: "text_neon_seventies", name: "70s Outlines", family: Family::Neon, number: 6, settings: &[setting(0, "thick", "Thickness", Kind::Amount, (5.0, 100.0), 35.0)], colors: &[("Letters", 0xfff3dc), ("Edge 1", 0xf2a541), ("Edge 2", 0xe4572e), ("Edge 3", 0x7a2e3a)], background: 0x3a1c20 },
    TextStyle { id: "text_neon_trail", name: "Rainbow Trail", family: Family::Neon, number: 7, settings: &[setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), -45.0), setting(6, "length", "Length", Kind::Amount, (0.0, 100.0), 45.0)], colors: &[("Letters", 0xfff7e6), ("Trail 1", 0xffb703), ("Trail 2", 0xf0532d), ("Trail 3", 0x1e7f8c)], background: 0x12303a },
    TextStyle { id: "text_liquid_waves", name: "Waves", family: Family::Liquid, number: 0, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 40.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 45.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 0.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[], background: 0xe9e4ff },
    TextStyle { id: "text_liquid_melt", name: "Melt", family: Family::Liquid, number: 1, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 50.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 40.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 25.0), setting(3, "pos", "Position", Kind::Amount, (0.0, 100.0), 45.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[], background: 0xffe3d1 },
    TextStyle { id: "text_liquid_stretch", name: "Stretch", family: Family::Liquid, number: 2, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 50.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 30.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 0.0), setting(3, "pos", "Position", Kind::Amount, (0.0, 100.0), 55.0), setting(4, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 0.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[], background: 0xe2e8dc },
    TextStyle { id: "text_liquid_liquify", name: "Liquify", family: Family::Liquid, number: 3, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 45.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 50.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 20.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[], background: 0xd3ecff },
    TextStyle { id: "text_liquid_goo", name: "Gooey Drops", family: Family::Liquid, number: 4, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 20.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 40.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 80.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 75.0)], colors: &[], background: 0xfff0c2 },
    TextStyle { id: "text_liquid_twist", name: "Twist", family: Family::Liquid, number: 5, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 40.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 70.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 0.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[], background: 0xffe0ee },
    TextStyle { id: "text_liquid_bulge", name: "Bulge", family: Family::Liquid, number: 6, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 55.0), setting(1, "size", "Scale", Kind::Amount, (5.0, 100.0), 65.0), setting(2, "goo", "Gooey", Kind::Amount, (0.0, 100.0), 0.0), setting(5, "gloss", "Gloss", Kind::Amount, (0.0, 100.0), 0.0)], colors: &[], background: 0xdff5e6 },
    TextStyle { id: "text_glitch_split", name: "Color Fringe", family: Family::Glitch, number: 0, settings: &[setting(2, "split", "RGB Split", Kind::Amount, (0.0, 100.0), 45.0), setting(3, "scan", "Scanlines", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "noise", "Noise", Kind::Amount, (0.0, 100.0), 10.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 0.0)], colors: &[("Color 1", 0x00e5ff), ("Color 2", 0xff1f5a)], background: 0x15151c },
    TextStyle { id: "text_glitch_slices", name: "Slices", family: Family::Glitch, number: 1, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 50.0), setting(1, "size", "Size", Kind::Amount, (5.0, 100.0), 40.0), setting(2, "split", "RGB Split", Kind::Amount, (0.0, 100.0), 30.0), setting(3, "scan", "Scanlines", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "noise", "Noise", Kind::Amount, (0.0, 100.0), 10.0)], colors: &[("Color 1", 0x00e5ff), ("Color 2", 0xff1f5a)], background: 0x15151c },
    TextStyle { id: "text_glitch_vhs", name: "VHS", family: Family::Glitch, number: 2, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 45.0), setting(1, "size", "Size", Kind::Amount, (5.0, 100.0), 40.0), setting(2, "split", "RGB Split", Kind::Amount, (0.0, 100.0), 35.0), setting(3, "scan", "Scanlines", Kind::Amount, (0.0, 100.0), 55.0), setting(4, "noise", "Noise", Kind::Amount, (0.0, 100.0), 45.0)], colors: &[("Color 1", 0x2be0ff), ("Color 2", 0xff3a6e)], background: 0x10131f },
    TextStyle { id: "text_glitch_blocks", name: "Datamosh Blocks", family: Family::Glitch, number: 3, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 50.0), setting(1, "size", "Size", Kind::Amount, (5.0, 100.0), 45.0), setting(2, "split", "RGB Split", Kind::Amount, (0.0, 100.0), 30.0), setting(3, "scan", "Scanlines", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "noise", "Noise", Kind::Amount, (0.0, 100.0), 10.0)], colors: &[("Color 1", 0xb6ff00), ("Color 2", 0xff2bd6)], background: 0x15151c },
    TextStyle { id: "text_glitch_blur", name: "Motion Haze", family: Family::Glitch, number: 4, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 45.0), setting(2, "split", "RGB Split", Kind::Amount, (0.0, 100.0), 20.0), setting(4, "noise", "Noise", Kind::Amount, (0.0, 100.0), 35.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 0.0)], colors: &[("Color 1", 0xff9d3a), ("Color 2", 0x4c6bff)], background: 0x1a1a22 },
    TextStyle { id: "text_glitch_smear", name: "Scanner Smear", family: Family::Glitch, number: 5, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 55.0), setting(1, "size", "Size", Kind::Amount, (5.0, 100.0), 45.0), setting(2, "split", "RGB Split", Kind::Amount, (0.0, 100.0), 15.0), setting(4, "noise", "Noise", Kind::Amount, (0.0, 100.0), 10.0)], colors: &[("Color 1", 0x00e5ff), ("Color 2", 0xff1f5a)], background: 0x15151c },
    TextStyle { id: "text_glitch_dither", name: "1-bit Dither", family: Family::Glitch, number: 6, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 50.0), setting(1, "size", "Size", Kind::Amount, (5.0, 100.0), 30.0)], colors: &[("Dark", 0x1b1464), ("Light", 0xff9ecb)], background: 0xff9ecb },
    TextStyle { id: "text_optic_reeded", name: "Reeded Glass", family: Family::Optic, number: 0, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 45.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 45.0), setting(3, "shade", "Shading", Kind::Amount, (0.0, 100.0), 45.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 0.0)], colors: &[], background: 0xdfe6ea },
    TextStyle { id: "text_optic_fan", name: "Fluted Fan", family: Family::Optic, number: 1, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 60.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 40.0), setting(3, "shade", "Shading", Kind::Amount, (0.0, 100.0), 50.0), setting(4, "vary", "Variation", Kind::Amount, (0.0, 100.0), 40.0), setting(6, "x", "Center X", Kind::Amount, (-50.0, 150.0), 85.0), setting(7, "y", "Center Y", Kind::Amount, (-50.0, 150.0), 95.0)], colors: &[], background: 0x1b1410 },
    TextStyle { id: "text_optic_slats", name: "Slats", family: Family::Optic, number: 2, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 35.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 40.0), setting(3, "shade", "Shading", Kind::Amount, (0.0, 100.0), 0.0), setting(4, "vary", "Variation", Kind::Amount, (0.0, 100.0), 30.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 0.0)], colors: &[], background: 0xe9e5da },
    TextStyle { id: "text_optic_echo", name: "Outline Echo", family: Family::Optic, number: 3, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 60.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 45.0), setting(3, "shade", "Shading", Kind::Amount, (0.0, 100.0), 0.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), -90.0), setting(8, "thick", "Line Weight", Kind::Amount, (0.0, 100.0), 20.0), setting(9, "paper", "Solid Ground", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Line", 0x1a1a1a)], background: 0xe8e8e6 },
    TextStyle { id: "text_optic_stripes", name: "Line Shift", family: Family::Optic, number: 4, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 50.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 30.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 90.0), setting(9, "paper", "Solid Ground", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Line", 0x111111), ("Ground", 0xf4f1ea)], background: 0xf4f1ea },
    TextStyle { id: "text_optic_moire", name: "Moire", family: Family::Optic, number: 5, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 100.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 25.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 45.0), setting(9, "paper", "Solid Ground", Kind::Switch, (0.0, 1.0), 1.0)], colors: &[("Letters", 0x3f8f6b), ("Lines", 0x2b4a78), ("Ground", 0x07080c)], background: 0x07080c },
    TextStyle { id: "text_optic_scales", name: "Dot Relief", family: Family::Optic, number: 6, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 60.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 28.0), setting(2, "bulge", "Bulge", Kind::Amount, (0.0, 100.0), 45.0), setting(5, "angle", "Direction", Kind::Angle, (-180.0, 180.0), 20.0)], colors: &[("Dot", 0xffffff), ("Ground", 0x0a0a0a)], background: 0x8a8a8a },
    TextStyle { id: "text_optic_shatter", name: "Shatter", family: Family::Optic, number: 7, settings: &[setting(0, "amount", "Amount", Kind::Amount, (0.0, 100.0), 35.0), setting(1, "size", "Size", Kind::Amount, (0.0, 100.0), 50.0), setting(3, "shade", "Shading", Kind::Amount, (0.0, 100.0), 20.0), setting(6, "x", "Center X", Kind::Amount, (-50.0, 150.0), 50.0), setting(7, "y", "Center Y", Kind::Amount, (-50.0, 150.0), 50.0)], colors: &[], background: 0xffffff },
    TextStyle { id: "text_metal_polished", name: "Polished Chrome", family: Family::Metal, number: 0, settings: LAYERED, colors: &[], background: 0x1d1f2b },
    TextStyle { id: "text_metal_dark", name: "Dark Chrome", family: Family::Metal, number: 1, settings: LAYERED, colors: &[], background: 0x5a606b },
    TextStyle { id: "text_metal_mercury", name: "Liquid Chrome", family: Family::Metal, number: 2, settings: LAYERED, colors: &[], background: 0x1d1f2b },
    TextStyle { id: "text_metal_silver", name: "Brushed Silver", family: Family::Metal, number: 3, settings: LAYERED, colors: &[], background: 0x2b3038 },
    TextStyle { id: "text_metal_gold", name: "Polished Gold", family: Family::Metal, number: 4, settings: LAYERED, colors: &[], background: 0x2a1410 },
    TextStyle { id: "text_metal_softgold", name: "Soft Gold", family: Family::Metal, number: 5, settings: LAYERED, colors: &[], background: 0x2a1410 },
    TextStyle { id: "text_metal_rose", name: "Rose Gold", family: Family::Metal, number: 6, settings: LAYERED, colors: &[], background: 0x2b1a1c },
    TextStyle { id: "text_metal_copper", name: "Copper", family: Family::Metal, number: 7, settings: LAYERED, colors: &[], background: 0x22140e },
    TextStyle { id: "text_glow_blue", name: "Blue Neon", family: Family::Light, number: 8, settings: LAYERED, colors: &[("Neon", 0x00b4ff), ("Inside", 0x8fe6ff)], background: 0x070b18 },
    TextStyle { id: "text_glow_pink", name: "Pink Neon", family: Family::Light, number: 9, settings: LAYERED, colors: &[("Neon", 0xff2bb1), ("Inside", 0xffb0e2)], background: 0x140616 },
    TextStyle { id: "text_glow_green", name: "Green Neon", family: Family::Light, number: 10, settings: LAYERED, colors: &[("Neon", 0x2dff6a), ("Inside", 0xb8ffcc)], background: 0x06140c },
    TextStyle { id: "text_glow_edge", name: "Glowing Edge", family: Family::Light, number: 11, settings: LAYERED, colors: &[("Line", 0xfff3e6), ("Glow", 0xff6a1f)], background: 0x160b10 },
    TextStyle { id: "text_glow_halo", name: "Soft Glow", family: Family::Light, number: 12, settings: LAYERED, colors: &[("Glow", 0xffffff)], background: 0x20242c },
    TextStyle { id: "text_glow_fire", name: "Fire Glow", family: Family::Light, number: 13, settings: LAYERED, colors: &[], background: 0x140805 },
    TextStyle { id: "text_plastic_glass", name: "Clear Glass", family: Family::Plastic, number: 14, settings: LAYERED, colors: &[], background: 0x3f6fb5 },
    TextStyle { id: "text_plastic_water", name: "Water Drop", family: Family::Plastic, number: 15, settings: LAYERED, colors: &[], background: 0x3a9bc4 },
    TextStyle { id: "text_plastic_gel", name: "Shiny Plastic", family: Family::Plastic, number: 16, settings: LAYERED, colors: &[], background: 0xffe3d2 },
    TextStyle { id: "text_relief_press", name: "Pressed", family: Family::Relief, number: 17, settings: LAYERED, colors: &[], background: 0xc9bda9 },
    TextStyle { id: "text_relief_emboss", name: "Blind Emboss", family: Family::Relief, number: 18, settings: LAYERED, colors: &[], background: 0xc9bda9 },
    TextStyle { id: "text_relief_chisel", name: "Chiseled", family: Family::Relief, number: 19, settings: LAYERED, colors: &[], background: 0xd8c9ae },
    TextStyle { id: "text_relief_paper", name: "Paper Sheet", family: Family::Relief, number: 20, settings: LAYERED, colors: &[("Paper", 0xf4efe6)], background: 0x7f9270 },
    TextStyle { id: "text_outline_soft", name: "Soft Shadow", family: Family::Outline, number: 21, settings: LAYERED, colors: &[], background: 0xf4f1ea },
    TextStyle { id: "text_outline_float", name: "Floating", family: Family::Outline, number: 22, settings: LAYERED, colors: &[], background: 0xf4f1ea },
    TextStyle { id: "text_outline_hard", name: "Hard Shadow", family: Family::Outline, number: 23, settings: LAYERED, colors: &[("Shadow", 0x111111)], background: 0xffd21f },
    TextStyle { id: "text_outline_line", name: "Outline Only", family: Family::Outline, number: 24, settings: LAYERED, colors: &[("Line", 0xffffff)], background: 0x2b4a78 },
    TextStyle { id: "text_outline_double", name: "Double Outline", family: Family::Outline, number: 25, settings: LAYERED, colors: &[("Edge 1", 0xffffff), ("Edge 2", 0x000000)], background: 0x3aa79b },
    TextStyle { id: "text_outline_sticker", name: "White Edge", family: Family::Outline, number: 26, settings: LAYERED, colors: &[("Border", 0xffffff)], background: 0xf3c9d6 },
    TextStyle { id: "text_outline_retro", name: "Retro Outlines", family: Family::Outline, number: 27, settings: LAYERED, colors: &[("Edge 1", 0xfff4d6), ("Edge 2", 0xd8432b), ("Edge 3", 0x1f2f4a)], background: 0xf2b84b },
    TextStyle { id: "text_chrome_y2k", name: "Y2K Chrome", family: Family::ChromeLook, number: 28, settings: SPARKLING, colors: &[], background: 0x0d1330 },
    TextStyle { id: "text_chrome_sunset", name: "Purple & Orange Chrome", family: Family::ChromeLook, number: 29, settings: SPARKLING, colors: &[], background: 0x0b0410 },
    TextStyle { id: "text_chrome_rainbow", name: "Rainbow Chrome", family: Family::ChromeLook, number: 30, settings: LAYERED, colors: &[], background: 0xe9e9ee },
    TextStyle { id: "text_chrome_violet", name: "Purple & Pink Chrome", family: Family::ChromeLook, number: 31, settings: SPARKLING, colors: &[], background: 0x0a0620 },
    TextStyle { id: "text_chrome_midnight", name: "Midnight Chrome", family: Family::ChromeLook, number: 32, settings: LAYERED, colors: &[], background: 0x05060d },
];
