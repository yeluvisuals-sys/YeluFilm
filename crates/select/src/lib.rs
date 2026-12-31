//! Smart selection: points out a person, an object, the sky… in a picture and follows it from frame to frame.
//!
//! Everything runs on this computer, on the CPU, with models that are part of the program (`models/`, see
//! `ATTRIBUTION.md`):
//!
//! - **MobileSAM** outlines the thing a box or a click names;
//! - **YOLOX-s** finds people, animals and everyday things, so a click on a sleeve takes the whole person;
//! - **DeepLab v3+** (MobileNet v2, ADE20K classes) tells the sky, water, plants and buildings apart.
//!
//! [`Follower::start`] makes the selection on one frame; [`Follower::next`] carries it to the frame beside it. The
//! outline is sharpened on the picture itself ([`refine`]), so hair and leaves keep soft edges.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

mod follow;
mod models;
pub mod refine;

pub use follow::{Click, Follower, Want};

/// What can go wrong; the text is for the person.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("nothing like that was found in this picture")]
    NotFound,
    #[error("the picture is empty")]
    NoPicture,
    #[error("the selection model could not run: {0}")]
    Model(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A frame: 8-bit RGBA, row by row.
#[derive(Clone, Debug)]
pub struct Picture {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Picture {
    pub fn new(w: usize, h: usize, rgba: Vec<u8>) -> Result<Self> {
        if w == 0 || h == 0 || rgba.len() != w * h * 4 {
            return Err(Error::NoPicture);
        }
        Ok(Self { w, h, rgba })
    }
    pub fn width(&self) -> usize {
        self.w
    }
    pub fn height(&self) -> usize {
        self.h
    }

    /// The colour 0..255 at a position between pixels, `None` outside the picture.
    fn sample(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        if x < -0.5 || y < -0.5 || x > self.w as f32 - 0.5 || y > self.h as f32 - 0.5 {
            return None;
        }
        let (x, y) = (x.clamp(0.0, (self.w - 1) as f32), y.clamp(0.0, (self.h - 1) as f32));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize, c: usize| f32::from(self.rgba[(y * self.w + x) * 4 + c]);
        Some([0, 1, 2].map(|c| (at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx) * (1.0 - fy) + (at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx) * fy))
    }

    /// The colour averaged over a square of `step` pixels around a position, `None` outside the picture.
    fn sample_area(&self, x: f32, y: f32, step: f32) -> Option<[f32; 3]> {
        if step <= 1.25 {
            return self.sample(x, y);
        }
        let mut sum = [0.0; 3];
        let mut n = 0.0;
        for (ox, oy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
            if let Some(c) = self.sample(x + ox * step, y + oy * step) {
                sum.iter_mut().zip(c).for_each(|(s, v)| *s += v);
                n += 1.0;
            }
        }
        (n > 0.0).then(|| sum.map(|s| s / n))
    }

    /// The picture at another size, as three planes of 0..1.
    pub(crate) fn planes(&self, w: usize, h: usize) -> [Vec<f32>; 3] {
        use rayon::prelude::*;
        let (sx, sy) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        let px: Vec<[f32; 3]> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                self.sample_area(x * sx - 0.5, y * sy - 0.5, sx.max(sy)).unwrap_or_default().map(|v| v / 255.0)
            })
            .collect();
        [0, 1, 2].map(|c| px.iter().map(|p| p[c]).collect())
    }
}
