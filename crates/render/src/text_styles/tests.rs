use super::*;
use filmcraft_color::WorkingSpace;
use filmcraft_project::effect::text_styles::{TEXT_STYLE_LIST, TextStyle};
use filmcraft_project::find_effect;
use filmcraft_time::Tick;

fn cx() -> FxCtx<'static> {
    FxCtx {
        t: Tick(0),
        px_scale: 1.0,
        mask_scale: 1.0,
        seconds: 0.0,
        timecode: "",
        clip_name: "",
        project: None,
        env: None,
        frame_rate: 25.0,
        working: WorkingSpace::default(),
    }
}

/// A word in one colour, as a title clip draws it.
fn title(w: usize, h: usize, size: f32) -> Image {
    let mut img = Image::new(w, h);
    let style = filmcraft_text::TextStyle { family: "Inter".into(), style: "Bold".into(), size, ..Default::default() };
    let layout = filmcraft_text::layout("YELU", &style, &filmcraft_text::ParagraphStyle::default());
    let (mask, x, y) = filmcraft_text::render::rasterize(&layout, &filmcraft_text::render::at(w as f32 * 0.25, h as f32 * 0.6));
    crate::graphics::paint_mask(&mut img, &mask, x, y, [0.9, 0.3, 0.1, 1.0], 1.0);
    img
}

fn drawn(style: &TextStyle, img: &Image) -> Image {
    let mut out = img.clone();
    assert!(apply(&mut out, &find_effect(style.id).unwrap().instance(), &cx()), "{}", style.id);
    out
}

/// The mean of every channel over the picture.
fn means(img: &Image) -> [f32; 4] {
    std::array::from_fn(|k| img.px.iter().skip(k).step_by(4).sum::<f32>() / (img.w * img.h) as f32)
}

#[test]
fn every_style_draws_something_else_and_stays_a_valid_picture() {
    let plain = title(480, 270, 110.0);
    for style in TEXT_STYLE_LIST {
        let out = drawn(style, &plain);
        let changed = out.px.iter().zip(&plain.px).filter(|(a, b)| (*a - *b).abs() > 0.02).count();
        assert!(changed > 200, "{} hardly changes the text: {changed} numbers", style.id);
        for p in out.px.as_chunks::<4>().0 {
            assert!(p.iter().all(|v| v.is_finite() && *v >= 0.0) && p[3] <= 1.0 + 1e-4, "{} writes {p:?}", style.id);
            assert!(p[..3].iter().all(|v| *v <= p[3] + 1e-3), "{} has more colour than cover: {p:?}", style.id);
        }
    }
}

/// The preview draws a smaller picture than the export, and a style must look the same in both.
#[test]
fn a_style_looks_the_same_at_every_resolution() {
    let (small, large) = (title(480, 270, 110.0), title(960, 540, 220.0));
    for style in TEXT_STYLE_LIST {
        let (a, b) = (means(&drawn(style, &small)), means(&drawn(style, &large)));
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.03), "{}: {a:?} and {b:?}", style.id);
    }
}

#[test]
fn an_empty_picture_and_a_picture_that_fills_the_frame_are_fine() {
    let empty = Image::new(64, 36);
    let mut full = Image::new(64, 36);
    full.px.fill(1.0);
    for style in TEXT_STYLE_LIST {
        assert_eq!(drawn(style, &empty).px, empty.px, "{}", style.id);
        assert!(drawn(style, &full).px.iter().all(|v| v.is_finite()), "{}", style.id);
    }
}
