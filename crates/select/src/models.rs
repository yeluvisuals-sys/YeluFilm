//! The three networks and how a picture goes into and comes out of each.

use std::sync::OnceLock;

use rayon::prelude::*;
use rten::{Model, ValueOrView};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};

use crate::{Error, Picture, Result};

/// Side of the picture MobileSAM looks at, of the outline it draws, and of the features between the two.
const SAM_SIDE: usize = 1024;
pub(crate) const LOW_SIDE: usize = 256;
const OBJECT_SIDE: usize = 640;
const SCENE_SIDE: usize = 513;
/// Side of the scene network's answer.
const SCENE_GRID: usize = 129;
/// Things the object network is less sure of are left out.
const OBJECT_SCORE: f32 = 0.4;

pub(crate) struct Models {
    encoder: Model,
    decoder: Model,
    objects: Model,
    scene: Model,
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Model(e.to_string())
}

/// The networks, read on first use and kept.
pub(crate) fn models() -> Result<&'static Models> {
    static MODELS: OnceLock<std::result::Result<Models, String>> = OnceLock::new();
    let read = || -> std::result::Result<Models, String> {
        let load = |bytes: &'static [u8]| Model::load_static_slice(bytes).map_err(|e| e.to_string());
        Ok(Models {
            encoder: load(include_bytes!("../models/sam_encoder.onnx"))?,
            decoder: load(include_bytes!("../models/sam_decoder.onnx"))?,
            objects: load(include_bytes!("../models/objects.onnx"))?,
            scene: load(include_bytes!("../models/scene.onnx"))?,
        })
    };
    MODELS.get_or_init(read).as_ref().map_err(|e| Error::Model(e.clone()))
}

/// A box in picture pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn w(&self) -> f32 {
        (self.x1 - self.x0).max(0.0)
    }
    pub fn h(&self) -> f32 {
        (self.y1 - self.y0).max(0.0)
    }
    pub fn area(&self) -> f32 {
        self.w() * self.h()
    }
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x0 && p[0] <= self.x1 && p[1] >= self.y0 && p[1] <= self.y1
    }
    pub fn union(&self, o: &Self) -> Self {
        Self { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    /// How much two boxes are the same one, 0..1 (intersection over union).
    pub fn overlap(&self, o: &Self) -> f32 {
        let both = Self { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }.area();
        both / (self.area() + o.area() - both).max(1e-6)
    }
}

/// A thing the object network knows, with its class (0 is a person).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Object {
    pub class: usize,
    pub score: f32,
    pub rect: Rect,
}

pub(crate) const PERSON: usize = 0;

/// The square of the picture a network looks at, in picture pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub x: f32,
    pub y: f32,
    pub side: f32,
}

impl Area {
    pub fn whole(p: &Picture) -> Self {
        Self { x: 0.0, y: 0.0, side: p.w.max(p.h) as f32 }
    }
}

/// MobileSAM's view of one area of a frame.
pub(crate) struct Seen {
    pub area: Area,
    features: Tensor<f32>,
}

/// An outline as MobileSAM draws it: `LOW_SIDE`² values over an area, above 0 inside.
#[derive(Clone, Debug)]
pub(crate) struct Outline {
    pub area: Area,
    pub values: Vec<f32>,
}

/// Outside an outline's area nothing is selected.
const OUTSIDE: f32 = -12.0;

impl Outline {
    /// The value at a position in picture pixels, bilinear.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let k = LOW_SIDE as f32 / self.area.side;
        let (x, y) = ((x - self.area.x) * k - 0.5, (y - self.area.y) * k - 0.5);
        let last = (LOW_SIDE - 1) as f32;
        if x < -0.5 || y < -0.5 || x > last + 0.5 || y > last + 0.5 {
            return OUTSIDE;
        }
        let (x, y) = (x.clamp(0.0, last), y.clamp(0.0, last));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(LOW_SIDE - 1), (y0 + 1).min(LOW_SIDE - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| self.values[y * LOW_SIDE + x];
        (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy) + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy
    }

    /// The same outline over another area, moved by `by` picture pixels.
    pub fn over(&self, area: Area, by: [f32; 2]) -> Vec<f32> {
        let k = area.side / LOW_SIDE as f32;
        let at = |i: usize| ((i % LOW_SIDE) as f32 + 0.5, (i / LOW_SIDE) as f32 + 0.5);
        (0..LOW_SIDE * LOW_SIDE).map(at).map(|(x, y)| self.sample(area.x + x * k - by[0], area.y + y * k - by[1])).collect()
    }

    /// The box around what is inside, in picture pixels, and the number of inside values. Specks far smaller than the
    /// rest don't stretch the box: a row or column counts from two values up.
    pub fn bounds(&self) -> Option<(Rect, usize)> {
        let (mut rows, mut columns) = (vec![0usize; LOW_SIDE], vec![0usize; LOW_SIDE]);
        for (i, _) in self.values.iter().enumerate().filter(|(_, v)| **v > 0.0) {
            rows[i / LOW_SIDE] += 1;
            columns[i % LOW_SIDE] += 1;
        }
        let span = |n: &[usize]| Some((n.iter().position(|c| *c > 1)?, n.iter().rposition(|c| *c > 1)? + 1));
        let ((x0, x1), (y0, y1)) = (span(&columns)?, span(&rows)?);
        let k = self.area.side / LOW_SIDE as f32;
        let rect = Rect { x0: self.area.x + x0 as f32 * k, y0: self.area.y + y0 as f32 * k, x1: self.area.x + x1 as f32 * k, y1: self.area.y + y1 as f32 * k };
        Some((rect, rows.iter().sum()))
    }

    /// Nothing outside `r` is selected any more.
    pub fn keep_inside(&mut self, r: &Rect) {
        let k = self.area.side / LOW_SIDE as f32;
        for (i, v) in self.values.iter_mut().enumerate() {
            let at = [self.area.x + ((i % LOW_SIDE) as f32 + 0.5) * k, self.area.y + ((i / LOW_SIDE) as f32 + 0.5) * k];
            if !r.contains(at) {
                *v = v.min(OUTSIDE);
            }
        }
    }

    /// The inside point farthest from the edge, in picture pixels.
    pub fn heart(&self) -> Option<[f32; 2]> {
        let inside: Vec<f32> = self.values.iter().map(|v| if *v > 0.0 { 1.0 } else { 0.0 }).collect();
        // steps to the edge, there and back (city-block distance)
        let mut d = inside;
        let near = |d: &[f32], i: usize, back: bool| {
            let (x, y) = (i % LOW_SIDE, i / LOW_SIDE);
            let last = LOW_SIDE - 1;
            let side = |edge: bool, at: usize| if edge { 0.0 } else { d.get(at).copied().unwrap_or(0.0) };
            if back {
                side(x == last, i + 1).min(side(y == last, i + LOW_SIDE))
            } else {
                side(x == 0, i.wrapping_sub(1)).min(side(y == 0, i.wrapping_sub(LOW_SIDE)))
            }
        };
        for i in 0..d.len() {
            if d[i] > 0.0 {
                d[i] = near(&d, i, false) + 1.0;
            }
        }
        for i in (0..d.len()).rev() {
            if d[i] > 0.0 {
                d[i] = d[i].min(near(&d, i, true) + 1.0);
            }
        }
        let (i, _) = d.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).filter(|(_, v)| **v > 0.0)?;
        let k = self.area.side / LOW_SIDE as f32;
        Some([self.area.x + ((i % LOW_SIDE) as f32 + 0.5) * k, self.area.y + ((i / LOW_SIDE) as f32 + 0.5) * k])
    }
}

/// What MobileSAM is told about the thing: points in picture pixels with a label.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Hint {
    Inside([f32; 2]),
    Box(Rect),
}

/// Which of MobileSAM's answers to take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pick {
    /// The one answer to a question that is clear.
    Clear,
    /// The best of the part, the object and the whole, for a single click.
    Best,
}

impl Models {
    /// A square of the picture as a network's input: `value` turns a colour (or `None` past the edge) into channels.
    fn input(p: &Picture, area: Area, side: usize, value: impl Fn(Option<[f32; 3]>) -> [f32; 3] + Sync) -> NdTensor<f32, 4> {
        let k = area.side / side as f32;
        let px: Vec<[f32; 3]> = (0..side * side)
            .into_par_iter()
            .map(|i| {
                let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
                value(p.sample_area(area.x + x * k - 0.5, area.y + y * k - 0.5, k))
            })
            .collect();
        let data: Vec<f32> = [0, 1, 2].into_iter().flat_map(|c| px.iter().map(move |v| v[c])).collect();
        NdTensor::from_data([1, 3, side, side], data)
    }

    fn run(model: &Model, input: NdTensor<f32, 4>) -> Result<Tensor<f32>> {
        model.run_one(input.into_dyn().into(), None).map_err(failed)?.into_tensor::<f32>().ok_or_else(|| failed("an answer of another kind"))
    }

    pub fn see(&self, p: &Picture, area: Area) -> Result<Seen> {
        const MEAN: [f32; 3] = [123.675, 116.28, 103.53];
        const SPREAD: [f32; 3] = [58.395, 57.12, 57.375];
        let input = Self::input(p, area, SAM_SIDE, |c| c.map_or([0.0; 3], |c| [0, 1, 2].map(|i| (c[i] - MEAN[i]) / SPREAD[i])));
        Ok(Seen { area, features: Self::run(&self.encoder, input)? })
    }

    /// Outlines what the hints (and an earlier outline over the same area) name, with MobileSAM's own idea of how good
    /// the outline is (0..1).
    pub fn outline(&self, seen: &Seen, hints: &[Hint], before: Option<Vec<f32>>, pick: Pick) -> Result<(Outline, f32)> {
        let k = SAM_SIDE as f32 / seen.area.side;
        let (mut points, mut labels) = (Vec::new(), Vec::new());
        let mut push = |p: [f32; 2], label: f32| {
            points.extend([(p[0] - seen.area.x) * k, (p[1] - seen.area.y) * k]);
            labels.push(label);
        };
        for hint in hints {
            match hint {
                Hint::Inside(p) => push(*p, 1.0),
                Hint::Box(r) => {
                    push([r.x0, r.y0], 2.0);
                    push([r.x1, r.y1], 3.0);
                }
            }
        }
        let n = labels.len();
        let has = if before.is_some() { 1.0f32 } else { 0.0 };
        let before = before.unwrap_or_else(|| vec![0.0; LOW_SIDE * LOW_SIDE]);
        let node = |name: &str| self.decoder.node_id(name).map_err(failed);
        let inputs: Vec<(rten::NodeId, ValueOrView)> = vec![
            (node("emb")?, seen.features.view().into()),
            (node("coords")?, Tensor::from_data(&[1, n, 2], points).into()),
            (node("labels")?, Tensor::from_data(&[1, n], labels).into()),
            (node("mask_in")?, Tensor::from_data(&[1, 1, LOW_SIDE, LOW_SIDE], before).into()),
            (node("has_mask")?, Tensor::from_data(&[1], vec![has]).into()),
        ];
        let [masks, scores] = self.decoder.run_n(inputs, [node("masks")?, node("iou")?], None).map_err(failed)?;
        let other = || failed("an answer of another kind");
        let masks = masks.into_tensor::<f32>().ok_or_else(other)?.to_vec();
        let scores = scores.into_tensor::<f32>().ok_or_else(other)?.to_vec();
        let cells = LOW_SIDE * LOW_SIDE;
        let at = match pick {
            Pick::Clear => 0,
            Pick::Best => {
                let size = |i: usize| masks.iter().skip(i * cells).take(cells).filter(|v| **v > 0.0).count();
                let best = scores.iter().skip(1).copied().fold(0.0, f32::max);
                // among answers that are about as good, the larger one: the whole sign, not one letter
                (1..scores.len()).filter(|i| scores[*i] > best - 0.08).max_by_key(|i| size(*i)).unwrap_or(0)
            }
        };
        let values = masks.get(at * cells..(at + 1) * cells).ok_or_else(other)?.to_vec();
        Ok((Outline { area: seen.area, values }, scores.get(at).copied().unwrap_or(0.0)))
    }

    /// The people, animals and things in the picture, the surest first.
    pub fn objects(&self, p: &Picture) -> Result<Vec<Object>> {
        let area = Area::whole(p);
        // the network was trained on blue-green-red 0..255 with grey past the edge
        let input = Self::input(p, area, OBJECT_SIDE, |c| c.map_or([114.0; 3], |c| [c[2], c[1], c[0]]));
        let out = Self::run(&self.objects, input)?.to_vec();
        let k = area.side / OBJECT_SIDE as f32;
        let mut found = Vec::new();
        let cells = [8usize, 16, 32].into_iter().flat_map(|step| {
            let n = OBJECT_SIDE / step;
            (0..n * n).map(move |i| ((i % n) as f32, (i / n) as f32, step as f32))
        });
        for ((cx, cy, step), row) in cells.zip(out.as_chunks::<85>().0) {
            let Some((class, best)) = row[5..].iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
            let score = row[4] * best;
            if score < OBJECT_SCORE {
                continue;
            }
            let (x, y, w, h) = ((row[0] + cx) * step * k, (row[1] + cy) * step * k, row[2].exp() * step * k, row[3].exp() * step * k);
            let rect = Rect { x0: (x - w / 2.0).max(0.0), y0: (y - h / 2.0).max(0.0), x1: (x + w / 2.0).min(p.w as f32), y1: (y + h / 2.0).min(p.h as f32) };
            found.push(Object { class, score, rect });
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut kept: Vec<Object> = Vec::new();
        for o in found {
            if !kept.iter().any(|k| k.class == o.class && k.rect.overlap(&o.rect) > 0.5) {
                kept.push(o);
            }
        }
        Ok(kept)
    }

    /// How sure the scene network is that each position belongs to one of `classes`, as a `w` × `h` grid over the picture.
    pub fn scene(&self, p: &Picture, classes: &[usize], w: usize, h: usize) -> Result<Vec<f32>> {
        let area = Area::whole(p);
        let input = Self::input(p, area, SCENE_SIDE, |c| c.map_or([0.0; 3], |c| c.map(|v| v / 127.5 - 1.0)));
        let out = Self::run(&self.scene, input)?.to_vec();
        let cells = SCENE_GRID * SCENE_GRID;
        let count = out.len() / cells;
        let sure: Vec<f32> = (0..cells)
            .into_par_iter()
            .map(|i| {
                let top = (0..count).map(|c| out[c * cells + i]).fold(f32::NEG_INFINITY, f32::max);
                let share = |c: usize| (out[c * cells + i] - top).exp();
                let all: f32 = (0..count).map(share).sum();
                classes.iter().filter(|c| **c < count).map(|c| share(*c)).sum::<f32>() / all
            })
            .collect();
        // the grid's corners sit on the corners of the network's picture
        let (sx, sy) = (p.w as f32 / w as f32 / area.side, p.h as f32 / h as f32 / area.side);
        let last = (SCENE_GRID - 1) as f32;
        Ok((0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = ((((i % w) as f32 + 0.5) * sx * last).min(last), (((i / w) as f32 + 0.5) * sy * last).min(last));
                let (x0, y0) = (x as usize, y as usize);
                let (x1, y1) = ((x0 + 1).min(SCENE_GRID - 1), (y0 + 1).min(SCENE_GRID - 1));
                let (fx, fy) = (x - x0 as f32, y - y0 as f32);
                let at = |x: usize, y: usize| sure[y * SCENE_GRID + x];
                (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy) + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy
            })
            .collect())
    }
}
