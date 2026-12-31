//! Making a selection on one frame and carrying it to the next.

use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::models::{Area, Hint, LOW_SIDE, Object, Outline, PERSON, Pick, Rect, Seen, models};
use crate::{Error, Picture, Result, refine};

/// Frames between two looks of the object network, which keeps the selection from drifting off the thing.
const CHECK_EVERY: usize = 4;
/// Frames a thing may be out of sight before it is given up.
const PATIENCE: usize = 25;
/// How far a thing may go between two looks, as a share of its smaller side, for its earlier outline to be a good hint
/// and for a frame in between to be halfway.
const FAST: f32 = 0.15;
/// People smaller than this share of the tallest one stand in the background and aren't selected.
const BACKGROUND_HEIGHT: f32 = 0.45;

/// Where the person clicked, as shares of the picture's width and height (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub x: f32,
    pub y: f32,
}

/// What to select.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// Everyone in the picture, but for people far in the background.
    People,
    /// The thing under a click.
    Thing(Click),
    Sky,
    Water,
    Plants,
    Buildings,
}

impl Want {
    /// The scene network's classes (ADE20K's list, from 1).
    fn classes(self) -> &'static [usize] {
        match self {
            Want::Sky => &[3],
            Want::Water => &[22, 27, 61, 110, 129],
            Want::Plants => &[5, 10, 18, 67, 73],
            Want::Buildings => &[2, 26, 49, 85],
            Want::People | Want::Thing(_) => &[],
        }
    }
}

/// One thing being followed.
#[derive(Clone, Debug)]
struct Thing {
    /// Tells it from the others for as long as it is followed.
    id: usize,
    outline: Outline,
    rect: Rect,
    /// Picture pixels it moves by from one frame to the next.
    speed: [f32; 2],
    /// The object network's class, if it knows the thing.
    class: Option<usize>,
    /// Frames since it was last seen.
    lost: usize,
}

#[derive(Clone, Debug)]
enum Subject {
    Things { things: Vec<Thing>, everyone: bool },
    Scene { want: Want, sure: Vec<f32> },
}

/// A selection on its way through a clip. Clone it on the first frame to follow both ways.
#[derive(Clone, Debug)]
pub struct Follower {
    /// Size of the coverage pictures it gives.
    size: (usize, usize),
    subject: Subject,
    frames: usize,
}

impl Follower {
    /// Selects what `want` names in `p`. Gives the follower and the coverage on this frame (`size`, 0 = outside, 255 =
    /// inside).
    pub fn start(p: &Picture, want: Want, size: (usize, usize)) -> Result<(Self, Vec<u8>)> {
        if size.0 == 0 || size.1 == 0 {
            return Err(Error::NoPicture);
        }
        let subject = match want {
            Want::People => Subject::Things { things: people(p)?, everyone: true },
            Want::Thing(click) => Subject::Things { things: vec![thing_at(p, click)?], everyone: false },
            _ => {
                let sure = models()?.scene(p, want.classes(), size.0, size.1)?;
                if sure.iter().filter(|v| **v > 0.5).count() * 200 < sure.len() {
                    return Err(Error::NotFound);
                }
                Subject::Scene { want, sure }
            }
        };
        let follower = Self { size, subject, frames: 0 };
        let coverage = follower.coverage(p);
        Ok((follower, coverage))
    }

    /// Carries the selection to `p`, the frame beside the last one, and gives its coverage there.
    pub fn next(&mut self, p: &Picture) -> Result<Vec<u8>> {
        self.carry(p, 1)?;
        Ok(self.coverage(p))
    }

    /// Carries the selection to `p`, `ahead` frames on.
    fn carry(&mut self, p: &Picture, ahead: usize) -> Result<()> {
        self.frames += ahead;
        match &mut self.subject {
            Subject::Things { things, everyone } => {
                // a thing the object network knows is found by it on every frame: its box keeps the outline from leaking
                let known = things.iter().any(|t| t.class.is_some());
                let look = known || self.frames % CHECK_EVERY < ahead || things.iter().any(|t| t.lost > 0) || things.is_empty();
                follow(p, things, *everyone, look, ahead as f32)?;
            }
            Subject::Scene { want, sure } => {
                let now = models()?.scene(p, want.classes(), self.size.0, self.size.1)?;
                // the network wavers from frame to frame where the scene doesn't
                sure.par_iter_mut().zip(now).for_each(|(s, n)| *s = *s * 0.4 + n * 0.6);
            }
        }
        Ok(())
    }

    /// Whether something goes too fast to look at every other frame only.
    fn fast(&self) -> bool {
        match &self.subject {
            Subject::Things { things, .. } => things.iter().any(|t| t.lost == 0 && is_fast(&t.rect, t.speed.map(|v| v * 2.0))),
            Subject::Scene { .. } => false,
        }
    }

    /// Carries the selection two frames on, to `p`, and gives its coverage on the frame between, `middle`, and there.
    /// Only `p` goes through the networks while things move calmly: between two frames a thing is halfway, and the picture
    /// itself shows where its edge is. A fast thing is looked at on both.
    pub fn next_two(&mut self, middle: &Picture, p: &Picture) -> Result<(Vec<u8>, Vec<u8>)> {
        if !self.fast() {
            let before = self.clone();
            self.carry(p, 2)?;
            if !self.fast() {
                let between = Self { size: self.size, subject: halfway(&before.subject, &self.subject), frames: self.frames };
                return Ok((between.coverage(middle), self.coverage(p)));
            }
            *self = before;
        }
        Ok((self.next(middle)?, self.next(p)?))
    }

    fn coverage(&self, p: &Picture) -> Vec<u8> {
        let (w, h) = self.size;
        let (rough, radius) = match &self.subject {
            Subject::Scene { sure, .. } => (sure.iter().map(|v| ((v - 0.2) / 0.6).clamp(0.0, 1.0)).collect(), w.max(h) / 90),
            Subject::Things { things, .. } => {
                let (sx, sy) = (p.width() as f32 / w as f32, p.height() as f32 / h as f32);
                let seen: Vec<&Thing> = things.iter().filter(|t| t.lost == 0).collect();
                if seen.is_empty() {
                    return vec![0; w * h];
                }
                let rough: Vec<f32> = (0..w * h)
                    .into_par_iter()
                    .map(|i| {
                        let (x, y) = (((i % w) as f32 + 0.5) * sx, ((i / w) as f32 + 0.5) * sy);
                        let v = seen.iter().map(|t| t.outline.sample(x, y)).fold(f32::NEG_INFINITY, f32::max);
                        // steeper than the network's own answer: a thing it is unsure of is no haze in the picture
                        1.0 / (1.0 + (-v * 1.8).exp())
                    })
                    .collect();
                // as wide as the outline is coarse: one of its values, in coverage pixels
                let coarse = seen.iter().map(|t| t.outline.area.side / LOW_SIDE as f32 / sx).fold(1.0, f32::max);
                (rough, (coarse * 1.6).ceil() as usize)
            }
        };
        let fitted = refine::guided(&rough, &p.planes(w, h), self.size, radius.max(2), 4e-5);
        fitted.par_iter().map(|v| (((v - 0.1) / 0.8).clamp(0.0, 1.0) * 255.0).round() as u8).collect()
    }
}

/// What is selected between two frames.
fn halfway(before: &Subject, after: &Subject) -> Subject {
    match (before, after) {
        (Subject::Scene { sure: a, .. }, Subject::Scene { want, sure: b }) => {
            Subject::Scene { want: *want, sure: a.iter().zip(b).map(|(a, b)| (a + b) / 2.0).collect() }
        }
        (Subject::Things { things: old, .. }, Subject::Things { things: new, everyone }) => {
            let middle = |r: &Rect| [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0];
            let things = new.iter().map(|now| {
                let mut thing = now.clone();
                let Some(was) = old.iter().find(|o| o.id == now.id && o.lost == 0 && now.lost == 0) else { return thing };
                let (from, to) = (middle(&was.rect), middle(&now.rect));
                let half = [0, 1].map(|i| (to[i] - from[i]) / 2.0);
                let area = now.outline.area;
                let (a, b) = (was.outline.over(area, half), now.outline.over(area, half.map(|v| -v)));
                thing.outline.values = a.iter().zip(&b).map(|(a, b)| (a + b) / 2.0).collect();
                thing
            });
            Subject::Things { things: things.collect(), everyone: *everyone }
        }
        _ => after.clone(),
    }
}

/// Whether going `by` is far for a thing of this size.
fn is_fast(rect: &Rect, by: [f32; 2]) -> bool {
    by[0].hypot(by[1]) > rect.w().min(rect.h()) * FAST
}

/// The square to look at for things in `rects`: close enough to see their edges, with room to move.
fn area_for(p: &Picture, rects: impl Iterator<Item = Rect>) -> Area {
    let whole = Area::whole(p);
    let Some(all) = rects.reduce(|a, b| a.union(&b)) else { return whole };
    let side = (all.w().max(all.h()) * 1.5).max(whole.side * 0.15);
    if side > whole.side * 0.8 {
        return whole;
    }
    let place = |from: f32, to: f32, length: usize| ((from + to - side) / 2.0).clamp(0.0, (length as f32 - side).max(0.0));
    Area { x: place(all.x0, all.x1, p.width()), y: place(all.y0, all.y1, p.height()), side }
}

/// Outlines what `hints` name, then once more with that outline as a hint, which straightens its edges.
fn outline_twice(seen: &Seen, hints: &[Hint], pick: Pick) -> Result<Outline> {
    let models = models()?;
    let (first, _) = models.outline(seen, hints, None, pick)?;
    let (second, _) = models.outline(seen, hints, Some(first.values.clone()), Pick::Clear)?;
    Ok(if likeness(&first.values, &second.values) > 0.7 { second } else { first })
}

/// How much two outlines over one area are the same, 0..1 (intersection over union).
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (both, any) = a.iter().zip(b).fold((0u32, 0u32), |(both, any), (a, b)| {
        let (a, b) = (*a > 0.0, *b > 0.0);
        (both + u32::from(a && b), any + u32::from(a || b))
    });
    both as f32 / (any as f32).max(1.0)
}

fn thing(outline: Outline, class: Option<usize>) -> Option<Thing> {
    let (rect, _) = outline.bounds()?;
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    Some(Thing { id: NEXT.fetch_add(1, Ordering::Relaxed), outline, rect, speed: [0.0; 2], class, lost: 0 })
}

/// Everyone in the picture who isn't far in the background.
fn people(p: &Picture) -> Result<Vec<Thing>> {
    let objects = models()?.objects(p)?;
    let people: Vec<Rect> = objects.iter().filter(|o| o.class == PERSON).map(|o| o.rect).collect();
    let tallest = people.iter().map(Rect::h).fold(0.0, f32::max);
    let near: Vec<Rect> = people.into_iter().filter(|r| r.h() >= tallest * BACKGROUND_HEIGHT).collect();
    let seen = models()?.see(p, area_for(p, near.iter().copied()))?;
    let things = near.iter().filter_map(|r| outline_twice(&seen, &[Hint::Box(*r)], Pick::Clear).map(|o| thing(o, Some(PERSON))).transpose());
    let things = things.collect::<Result<Vec<_>>>()?;
    if things.is_empty() { Err(Error::NotFound) } else { Ok(things) }
}

/// The thing under a click: the whole person, animal or object if the object network knows it, else what MobileSAM
/// takes for one thing there.
fn thing_at(p: &Picture, click: Click) -> Result<Thing> {
    let at = [click.x.clamp(0.0, 1.0) * p.width() as f32, click.y.clamp(0.0, 1.0) * p.height() as f32];
    let mut known: Vec<Object> = models()?.objects(p)?.into_iter().filter(|o| o.rect.contains(at)).collect();
    known.sort_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
    for object in known {
        let seen = models()?.see(p, area_for(p, std::iter::once(object.rect)))?;
        let outline = outline_twice(&seen, &[Hint::Box(object.rect)], Pick::Clear)?;
        // a click beside the thing, inside its box, means something else
        if outline.sample(at[0], at[1]) > 0.0
            && let Some(thing) = thing(outline, Some(object.class))
        {
            return Ok(thing);
        }
    }
    let far = models()?.see(p, Area::whole(p))?;
    let first = outline_twice(&far, &[Hint::Inside(at)], Pick::Best)?;
    let rough = thing(first, None).ok_or(Error::NotFound)?;
    let area = area_for(p, std::iter::once(rough.rect));
    if area == far.area {
        return Ok(rough);
    }
    // once more from close by
    let near = models()?.see(p, area)?;
    let before = rough.outline.over(area, [0.0; 2]);
    let (close, _) = models()?.outline(&near, &[Hint::Box(rough.rect), Hint::Inside(at)], Some(before.clone()), Pick::Clear)?;
    if likeness(&close.values, &before) < 0.5 {
        return Ok(rough);
    }
    Ok(thing(close, None).unwrap_or(rough))
}

fn moved(r: &Rect, by: [f32; 2]) -> Rect {
    Rect { x0: r.x0 + by[0], y0: r.y0 + by[1], x1: r.x1 + by[0], y1: r.y1 + by[1] }
}

/// A box with some room around it, inside the picture.
fn roomy(r: &Rect, p: &Picture, share: f32) -> Rect {
    let (dx, dy) = (r.w() * share, r.h() * share);
    Rect { x0: (r.x0 - dx).max(0.0), y0: (r.y0 - dy).max(0.0), x1: (r.x1 + dx).min(p.width() as f32), y1: (r.y1 + dy).min(p.height() as f32) }
}

/// Finds every thing again on `p`, `ahead` frames on; with `look` the object network checks them, and people who came in join.
fn follow(p: &Picture, things: &mut Vec<Thing>, everyone: bool, look: bool, ahead: f32) -> Result<()> {
    let objects = if look && (everyone || things.iter().any(|t| t.class.is_some())) { models()?.objects(p)? } else { Vec::new() };
    // the known object that is this thing now
    let mut taken = vec![false; objects.len()];
    let found: Vec<Option<Rect>> = things
        .iter()
        .map(|t| {
            let due = moved(&t.rect, t.speed.map(|v| v * ahead));
            let least = if t.lost > 0 { 0.1 } else { 0.35 };
            let (i, o) = objects
                .iter()
                .enumerate()
                .filter(|(i, o)| !taken[*i] && Some(o.class) == t.class && o.rect.overlap(&due) > least)
                .max_by(|a, b| a.1.rect.overlap(&due).total_cmp(&b.1.rect.overlap(&due)))?;
            taken[i] = true;
            Some(o.rect)
        })
        .collect();
    let tallest = things.iter().map(|t| t.rect.h()).fold(0.0, f32::max);
    let new: Vec<Rect> = objects
        .iter()
        .zip(&taken)
        .filter(|(o, taken)| everyone && !**taken && o.class == PERSON && o.score > 0.6 && o.rect.h() >= tallest * BACKGROUND_HEIGHT)
        .filter(|(o, _)| !things.iter().any(|t| t.lost == 0 && t.rect.overlap(&o.rect) > 0.35))
        .map(|(o, _)| o.rect)
        .collect();
    let due = things.iter().zip(&found).map(|(t, f)| f.unwrap_or_else(|| moved(&t.rect, t.speed.map(|v| v * ahead))));
    let area = area_for(p, due.chain(new.iter().copied()));
    let seen = models()?.see(p, area)?;
    for (thing, found) in things.iter_mut().zip(found) {
        again(p, &seen, thing, found, ahead)?;
    }
    things.retain(|t| t.lost <= PATIENCE);
    for r in new {
        things.extend(thing(outline_twice(&seen, &[Hint::Box(r)], Pick::Clear)?, Some(PERSON)));
    }
    Ok(())
}

/// Finds one thing again. `found` is its box if the object network saw it on this frame.
fn again(p: &Picture, seen: &Seen, thing: &mut Thing, found: Option<Rect>, ahead: f32) -> Result<()> {
    let models = models()?;
    if thing.lost > 0 && thing.class.is_some() && found.is_none() {
        thing.lost += 1;
        return Ok(());
    }
    let by = found.map_or(thing.speed.map(|v| v * ahead), |f| {
        let c = |r: &Rect| [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0];
        let (a, b) = (c(&thing.rect), c(&f));
        [b[0] - a[0], b[1] - a[1]]
    });
    let before = thing.outline.over(seen.area, by);
    let mut hints = vec![Hint::Box(found.unwrap_or_else(|| roomy(&moved(&thing.rect, by), p, 0.04)))];
    if let Some(heart) = thing.outline.heart().filter(|_| thing.lost == 0) {
        hints.push(Hint::Inside([heart[0] + by[0], heart[1] + by[1]]));
    }
    // how well an outline fills the box the object network gives
    let fits = |o: &Outline| found.map_or(1.0, |f| o.bounds().map_or(0.0, |(r, _)| r.overlap(&f)));
    let (mut now, mut good) = models.outline(seen, &hints, Some(before.clone()), Pick::Clear)?;
    if likeness(&now.values, &before) < 0.75 || good < 0.7 || fits(&now) < 0.85 || is_fast(&thing.rect, by) {
        // the earlier outline may be what misleads: ask without it, and believe the better answer
        let (fresh, sure) = models.outline(seen, &hints[..1], None, Pick::Clear)?;
        if sure * fits(&fresh) > good * fits(&now) {
            (now, good) = (fresh, sure);
        }
    }
    if let Some(f) = found {
        now.keep_inside(&roomy(&f, p, 0.08));
    }
    match now.bounds() {
        Some((rect, _)) if good > 0.45 && (found.is_some() || likeness(&now.values, &before) > 0.3) => {
            let step = [(rect.x0 + rect.x1 - thing.rect.x0 - thing.rect.x1) / 2.0, (rect.y0 + rect.y1 - thing.rect.y0 - thing.rect.y1) / 2.0];
            thing.speed = [0, 1].map(|i| thing.speed[i] * 0.5 + step[i] / ahead * 0.5);
            (thing.outline, thing.rect, thing.lost) = (now, rect, 0);
        }
        _ => {
            thing.lost += 1;
            thing.speed = [0.0; 2];
        }
    }
    Ok(())
}
