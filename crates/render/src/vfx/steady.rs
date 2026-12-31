//! Steadying a clip around a point the person chose: where that point is on every frame.
//!
//! From the frame it was chosen on, the point is followed to both ends of the clip. Each step moves
//! it along with the whole picture and by what the subject did itself just before, or failing that
//! by what the small circle around it did ([`crate::track`]), and then lines it up with a kept
//! picture of that circle, so the tiny errors of the steps don't add up. The kept picture is
//! renewed as the subject changes, but only while it is still recognised: something that passes in
//! front of it is never taken for it. While the point is hidden or out of the picture it moves
//! along with the picture as a whole, and is looked for around there until it is found again.
//!
//! The result is a [`StabilizerPath`] like the automatic one, whose steps carry the point from
//! frame to frame and take the turn and zoom from the whole picture.

use std::sync::Arc;

use filmcraft_project::TrackMethod;

use super::temporal::{ANALYSIS_BLOCK, StabilizerPath, analysis_frames, chunked_steps_with, gray_of, whole_step};
use super::{Affine, FxEnv, Vec2};
use crate::track::{Gray, Prepared, features, track_step};

/// Width of the frames the point is followed on.
const WIDTH: f32 = 960.0;
/// The followed circle, as a share of the picture's height; the next one is tried when a circle
/// holds too little detail.
const RADII: [f64; 3] = [0.06, 0.11, 0.2];
/// Features a circle needs before it is followed.
const ENOUGH: usize = 10;
/// Frames the kept picture may go unrecognised (a blurred moment) while the circle itself is still
/// followed.
const PATIENCE: usize = 2;
/// How alike (correlation) the subject and its kept picture are at least, and below which the
/// picture is renewed.
const ALIKE: f64 = 0.7;
const RENEW: f64 = 0.9;

/// A point to steady a clip around: in clip pixels, on frame `frame` of the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SteadyPoint {
    pub at: Vec2,
    pub frame: usize,
}

/// Why a clip could not be analysed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StabilizerError {
    /// Stopped, or no frame could be read.
    Unreadable,
    /// The chosen point has nothing to hold on to.
    TooPlain,
}

/// A small picture around a point, to recognise it by.
struct Template(Prepared);

/// Follows the point from one frame to the next.
struct Follower {
    at: Vec2,
    radius: f64,
    template: Template,
    /// What the subject did by itself in the last step, on top of the whole picture's motion.
    own: Vec2,
    /// Frames since the template was last recognised.
    unseen: usize,
    lost: u32,
}

fn circle(c: Vec2, r: f64) -> Vec<Vec2> {
    (0..32).map(|i| f64::from(i) / 32.0 * std::f64::consts::TAU).map(|a| c + Vec2::new(a.cos() * r, a.sin() * r)).collect()
}

impl Template {
    /// Half the side of the patch: the circle, and room for the tracker's window around it.
    fn half(radius: f64) -> usize {
        radius.ceil() as usize + 12
    }
    fn cut(frame: &Prepared, at: Vec2, radius: f64) -> Prepared {
        let half = Self::half(radius);
        let side = 2 * half + 1;
        let g = frame.base();
        let px = (0..side * side)
            .map(|i| {
                let (x, y) = ((i % side) as f64 - half as f64, (i / side) as f64 - half as f64);
                g.sample((at.x + x) as f32, (at.y + y) as f32)
            })
            .collect();
        Prepared::new(Gray::new(side, side, px))
    }
    fn region(radius: f64) -> Vec<Vec2> {
        let half = Self::half(radius) as f64;
        circle(Vec2::new(half, half), radius)
    }
    fn new(frame: &Prepared, at: Vec2, radius: f64) -> Self {
        Self(Self::cut(frame, at, radius))
    }
    /// Where the subject is near `at` on `frame` and how alike it is; `None` when it isn't
    /// recognised there.
    fn find(&self, frame: &Prepared, at: Vec2, radius: f64) -> Option<(Vec2, f64)> {
        // with its turn and size, or a tilted camera would shift the middle a little
        let step = track_step(&self.0, &Self::cut(frame, at, radius), &Self::region(radius), TrackMethod::PositionScaleRotation)?;
        let half = Self::half(radius) as f64;
        let middle = Vec2::new(half, half);
        let off = step.transform.apply(middle) - middle;
        if off.length() >= radius * 0.75 {
            return None;
        }
        let alike = alike(self.0.base(), Self::cut(frame, at + off, radius).base(), radius);
        (alike > ALIKE).then_some((at + off, alike))
    }
    /// [`Self::find`] for a subject that was out of sight: also around `at`, the most alike place.
    fn search(&self, frame: &Prepared, at: Vec2, radius: f64) -> Option<(Vec2, f64)> {
        let g = frame.base();
        let places = (-3..=3).flat_map(|y| (-3..=3).map(move |x| Vec2::new(f64::from(x), f64::from(y)) * (radius * 0.6)));
        places
            .map(|o| at + o)
            .filter(|p| (0.0..g.w as f64).contains(&p.x) && (0.0..g.h as f64).contains(&p.y))
            .filter_map(|p| self.find(frame, p, radius))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// The correlation of two patches of the same size within `radius` of their middle: 1 for the same
/// picture, whatever its brightness and contrast.
fn alike(a: &Gray, b: &Gray, radius: f64) -> f64 {
    let half = a.w as f64 / 2.0 - 0.5;
    let inside = |i: &usize| ((i % a.w) as f64 - half).hypot((i / a.w) as f64 - half) <= radius;
    let pairs = || (0..a.px.len()).filter(inside).filter_map(|i| Some((f64::from(*a.px.get(i)?), f64::from(*b.px.get(i)?))));
    let (n, sa, sb) = pairs().fold((0.0, 0.0, 0.0), |(n, sa, sb), (x, y)| (n + 1.0, sa + x, sb + y));
    if n < 1.0 {
        return 0.0;
    }
    let (ma, mb) = (sa / n, sb / n);
    let (ab, aa, bb) = pairs().fold((0.0, 0.0, 0.0), |(ab, aa, bb), (x, y)| {
        let (x, y) = (x - ma, y - mb);
        (ab + x * y, aa + x * x, bb + y * y)
    });
    ab / (aa * bb).sqrt().max(1e-12)
}

impl Follower {
    /// Starts at `at` on `frame`, with the smallest circle that holds enough detail.
    fn start(frame: &Prepared, at: Vec2) -> Option<Self> {
        let height = frame.base().h as f64;
        let radius = RADII.iter().map(|r| r * height).find(|r| features(frame.base(), &circle(at, *r), ENOUGH, 4.0).len() >= ENOUGH)?;
        Some(Self { at, radius, template: Template::new(frame, at, radius), own: Vec2::ZERO, unseen: 0, lost: 0 })
    }

    fn inside(&self, frame: &Prepared) -> bool {
        let g = frame.base();
        (0.0..g.w as f64).contains(&self.at.x) && (0.0..g.h as f64).contains(&self.at.y)
    }

    /// Adds the point on `next` to `points`, given the whole picture's motion from `prev`.
    fn step(&mut self, prev: &Prepared, next: &Prepared, whole: &Affine, points: &mut Vec<Vec2>) {
        // Shake moves the whole picture and a subject moves smoothly in it, so this lands close by.
        // It also tells the subject from what looks just like it, such as the next window of a building.
        let carried = whole.apply(self.at);
        let was = self.at;
        self.at = carried + self.own;
        let look = |f: &Self| f.inside(next).then(|| f.template.find(next, f.at, f.radius)).flatten();
        let mut found = look(self);
        if found.is_none() {
            let seen = self.unseen <= PATIENCE && (0.0..prev.base().w as f64).contains(&was.x) && (0.0..prev.base().h as f64).contains(&was.y);
            let near = seen.then(|| track_step(prev, next, &circle(was, self.radius), TrackMethod::Position)).flatten();
            self.at = near.map_or(carried, |s| s.transform.apply(was));
            found = look(self).or_else(|| self.template.search(next, self.at, self.radius));
        }
        if let Some((at, alike)) = found {
            // the way it went out of sight is a guess: spread the difference over it, so the picture
            // doesn't jump when the subject shows again
            let (gap, off) = (self.unseen, at - self.at);
            let from = points.len() - gap.min(points.len());
            for (i, p) in points.iter_mut().skip(from).enumerate() {
                *p = *p + off * ((i + 1) as f64 / (gap + 1) as f64);
            }
            self.own = if gap == 0 { at - carried } else { Vec2::ZERO };
            self.at = at;
            self.unseen = 0;
            if alike < RENEW {
                self.template = Template::new(next, at, self.radius);
            }
        } else {
            self.own = Vec2::ZERO;
            self.unseen += 1;
            self.lost += 1;
        }
        points.push(self.at);
    }
}

/// Follows `order(0)`, `order(1)`, … (`n` frames): the point on each of them after the first, and
/// the whole picture's step to each.
#[allow(clippy::type_complexity)]
fn follow(
    n: usize,
    frame: &(dyn Fn(usize) -> Option<Prepared> + Sync),
    at: Vec2,
    method: TrackMethod,
    on_frame: Option<&(dyn Fn(usize) + Sync)>,
) -> Result<(Vec<Affine>, Vec<Vec2>, u32), StabilizerError> {
    let mut follower: Option<Follower> = None;
    let mut plain = false;
    let mut points = Vec::with_capacity(n);
    let mut block = |frames: &[Option<Prepared>], steps: &[Affine]| {
        if follower.is_none()
            && !plain
            && let Some(first) = frames.iter().flatten().next()
        {
            follower = Follower::start(first, at);
            plain = follower.is_none();
        }
        for (pair, whole) in frames.windows(2).zip(steps) {
            let Some(f) = follower.as_mut() else { break };
            match pair {
                [Some(a), Some(b)] => f.step(a, b, whole, &mut points),
                // a frame that can't be read
                _ => points.push(f.at),
            }
        }
        !plain
    };
    let steps = chunked_steps_with(
        n,
        ANALYSIS_BLOCK,
        frame,
        |p: &Prepared| (p.base().w, p.base().h),
        |a: &Prepared, b: &Prepared, size| whole_step(a, b, size, method),
        filmcraft_media::cancel::cancelled,
        on_frame,
        Some(&mut block),
    );
    if plain {
        return Err(StabilizerError::TooPlain);
    }
    let (steps, _) = steps.ok_or(StabilizerError::Unreadable)?;
    Ok((steps, points, follower.map_or(0, |f| f.lost)))
}

/// Analyses the clip `env` describes around `point`.
pub(super) fn point_path(
    env: &dyn FxEnv,
    point: SteadyPoint,
    method: TrackMethod,
    on_frame: Option<&(dyn Fn(usize) + Sync)>,
) -> Result<Arc<StabilizerPath>, StabilizerError> {
    let fps = env.frame_rate().max(1.0);
    let n = analysis_frames(env.clip_seconds(), fps);
    let from = point.frame.min(n - 1);
    let source_w = env.source_size().0.max(1) as f32;
    let scale = (WIDTH / source_w).min(1.0);
    let decode = |k: usize| env.source_frame(k as f64 / fps, scale).map(|f| Prepared::new(gray_of(&f)));
    let first = decode(from).ok_or(StabilizerError::Unreadable)?;
    let (w, h) = (first.base().w, first.base().h);
    let at = point.at * (w as f64 / f64::from(source_w));
    if Follower::start(&first, at).is_none() {
        return Err(StabilizerError::TooPlain);
    }
    drop(first);
    let (after, points, lost_after) = follow(n - from, &|i| decode(from + i), at, method, on_frame)?;
    // the frame the point was chosen on is counted already
    let back = |i: usize| {
        if let (Some(on_frame), true) = (on_frame, i > 0) {
            on_frame(from - i);
        }
    };
    let (before, earlier, lost_before) = follow(from + 1, &|i| decode(from - i), at, method, Some(&back))?;
    if filmcraft_media::cancel::cancelled() {
        return Err(StabilizerError::Unreadable);
    }
    // frame 0 … the last one: the way back was followed backwards
    let places: Vec<Vec2> = earlier.into_iter().rev().chain([at]).chain(points).collect();
    let whole = before.iter().rev().map(|s| s.inverse().unwrap_or(Affine::IDENTITY)).chain(after);
    let steps = whole
        .zip(places.windows(2))
        .map(|(whole, pair)| {
            let [a, b] = pair else { return whole };
            let turned = Affine { e: 0.0, f: 0.0, ..whole };
            let t = *b - turned.apply(*a);
            Affine { e: t.x, f: t.y, ..turned }
        })
        .collect();
    Ok(Arc::new(StabilizerPath { w, h, steps, fps, point: places.first().copied(), lost: lost_after + lost_before }))
}
