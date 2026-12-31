//! `motion.follow`: a clip (a title, a sticker, any layer) moves along with something in the picture under it.
//!
//! The person points at the thing in the Program monitor. The clip that shows there is tracked around that point with
//! the mask tracker ([`filmcraft_render::track`]), from the playhead to both ends of the time the two clips share, and
//! the follower gets a Motion keyframe on every frame. The whole run is one undo step, written when it is done.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use filmcraft_geom::{Affine, Vec2};
use filmcraft_media::SharedSource;
use filmcraft_project::{ClipId, ItemId, ItemKind, Param, ParamValue, TrackItem, TrackKind, TrackMethod};
use filmcraft_render::track::{Gray, Prepared, features, track_step};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, clip_p, f64_p, has_seq};
use crate::{EngineError, Result, Session};

const FOLLOW: &str = "motion.follow";
/// Longest side of the frames the tracker works on.
const TRACK_MAX_SIDE: f64 = 960.0;
/// The tracked circle around the point, as a share of the picture's height; the next one is tried when a circle holds
/// too little detail.
const RADII: [f64; 3] = [0.06, 0.11, 0.2];
/// Features a circle needs before it is tracked.
const ENOUGH_FEATURES: usize = 10;

/// What the follower's Motion becomes at one sequence time.
#[derive(Clone, Copy, Debug)]
struct Key {
    time: Tick,
    position: Vec2,
    /// Factor on Scale.
    scale: f64,
    /// Degrees on top of Rotation.
    rotation: f64,
}

/// A running follow job, see [`poll`].
pub struct PendingFollow {
    pub job: u64,
    pub clip: ClipId,
    seq: ItemId,
    keys: Arc<Mutex<Vec<Key>>>,
    scale: bool,
    rotation: bool,
    /// `Session::document_epoch` when the job started.
    epoch: u64,
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: has_seq,
        run,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        spec(
            FOLLOW,
            "Follow Something in the Picture",
            r#"{"clip":id?,"at":[x,y] (sequence pixels, at the playhead),"source":id? (the clip to look at; default: the one that shows at `at`),"scale":bool=false,"rotation":bool=false,"radius":px?,"wait":bool?}"#,
            follow,
        ),
        spec("motion.stopFollowing", "Stop Following", r#"{"clip":id?}"#, stop_following),
    ]
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The clip that follows: `clip`, else the first selected video clip.
fn follower(s: &Session, p: &Value) -> Result<ClipId> {
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let video = |c: &ClipId| seq.find_item(*c).and_then(|(t, _)| seq.track(t)).is_some_and(|t| t.kind == TrackKind::Video);
    clip_p(p, "clip")
        .or_else(|| s.state.selection.iter().copied().find(video))
        .filter(video)
        .ok_or_else(|| bad(FOLLOW, "select the title or sticker that has to follow"))
}

/// The clip whose own picture shows at the sequence point `at`, topmost first, and that point in its pixels.
pub(crate) fn clip_under(s: &Session, at: Vec2, time: Tick, only: Option<ClipId>, not: Option<ClipId>) -> Option<(TrackItem, Vec2)> {
    let seq = s.active_sequence()?;
    seq.video_tracks.iter().rev().filter(|t| t.enabled).flat_map(|t| &t.items).find_map(|it| {
        if Some(it.id) == not || !it.enabled || only.is_some_and(|c| c != it.id) || time < it.start || time >= it.end() {
            return None;
        }
        // a title or an adjustment layer has nothing of its own to follow
        if matches!(s.project.item(it.item)?.kind, ItemKind::Graphic { .. } | ItemKind::AdjustmentLayer { .. }) {
            return None;
        }
        s.source(it.item)?;
        let size = filmcraft_render::source_size(&s.project, it.item)?;
        let q = to_sequence(s, it, size, time)?.inverse()?.apply(at);
        ((0.0..f64::from(size.0)).contains(&q.x) && (0.0..f64::from(size.1)).contains(&q.y)).then(|| (it.clone(), q))
    })
}

/// Clip pixels to sequence pixels at a sequence time.
fn to_sequence(s: &Session, it: &TrackItem, size: (u32, u32), time: Tick) -> Option<Affine> {
    let par = filmcraft_render::source_par(&s.project, it.item);
    Some(filmcraft_render::layer_matrix(&s.project, s.active_sequence()?, it, size, par, it.effect_time_at(time)))
}

/// The value of a Motion parameter, or `auto` where the project leaves it to the frame.
fn motion_at(it: &TrackItem, id: &str, t: Tick, auto: f64) -> f64 {
    it.effect("motion").map(|m| m.f64_at(id, t)).filter(|v| v.is_finite()).unwrap_or(auto)
}

/// Everything the worker needs: it doesn't touch the session.
struct Work {
    source: SharedSource,
    /// Width of the clip in its own pixels, and the scale its frames are decoded at.
    width: f64,
    decode: f32,
    /// Sequence time, media time and clip → sequence matrix of each frame; `start` is the playhead's.
    frames: Vec<(Tick, Tick, Affine)>,
    start: usize,
    point: Vec2,
    radii: Vec<f64>,
    method: TrackMethod,
    position: Vec2,
    keys: Arc<Mutex<Vec<Key>>>,
}

impl Work {
    fn gray(&self, media: Tick) -> Option<(Prepared, f64)> {
        let f = self.source.video_frame(filmcraft_media::FrameRequest { time: media, scale: self.decode }).ok()?;
        let g = Gray::from_rgba8(f.width as usize, f.height as usize, &f.to_rgba8());
        Some((Prepared::new(g), f64::from(f.width) / self.width.max(1.0)))
    }

    /// The circle to track, in clip pixels: the smallest one with enough detail in it.
    fn region(&self, frame: &Prepared, k: f64) -> Option<Vec<Vec2>> {
        let circle = |r: f64| -> Vec<Vec2> {
            (0..32).map(|i| f64::from(i) / 32.0 * std::f64::consts::TAU).map(|a| self.point + Vec2::new(a.cos() * r, a.sin() * r)).collect()
        };
        self.radii.iter().map(|r| circle(*r)).find(|c| {
            let c: Vec<Vec2> = c.iter().map(|p| *p * k).collect();
            features(frame.base(), &c, ENOUGH_FEATURES, 5.0).len() >= ENOUGH_FEATURES
        })
    }

    /// The follower's Motion on frame `i`, once the thing has moved by `moved` in clip pixels.
    fn key(&self, i: usize, moved: &Affine) -> Option<Key> {
        let (time, _, now) = self.frames.get(i)?;
        let first = self.frames.get(self.start)?.2;
        let m = now.then_apply(moved).then_apply(&first.inverse()?);
        let point = first.apply(self.point);
        let (scale, turn) = match self.method {
            TrackMethod::Position => (1.0, 0.0),
            _ => (m.determinant().abs().sqrt(), m.b.atan2(m.a).to_degrees()),
        };
        let arm = Affine::rotate_deg(turn).apply((self.position - point) * scale);
        Some(Key { time: *time, position: m.apply(point) + arm, scale, rotation: turn })
    }

    /// Follows from the playhead to one end; the frames done, and the frame it was lost on.
    fn run(&self, order: impl Iterator<Item = usize>, start: (&Prepared, f64), region: &[Vec2], tick: &impl Fn() -> bool) -> std::result::Result<(), Tick> {
        let (mut held, mut k_prev) = (None::<Prepared>, start.1);
        let mut moved = Affine::IDENTITY;
        for i in order {
            if !tick() {
                return Ok(());
            }
            let Some((time, media, _)) = self.frames.get(i).copied() else { return Ok(()) };
            let (next, k) = self.gray(media).ok_or(time)?;
            let now: Vec<Vec2> = region.iter().map(|p| moved.apply(*p) * k_prev).collect();
            let step = track_step(held.as_ref().unwrap_or(start.0), &next, &now, self.method).ok_or(time)?;
            moved = Affine::scale(1.0 / k, 1.0 / k).then_apply(&step.transform).then_apply(&Affine::scale(k_prev, k_prev)).then_apply(&moved);
            let key = self.key(i, &moved).ok_or(time)?;
            lock(&self.keys).push(key);
            (held, k_prev) = (Some(next), k);
        }
        Ok(())
    }
}

fn follow(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = follower(s, p)?;
    if s.follow_jobs.iter().any(|j| j.clip == clip) {
        return Err(bad(FOLLOW, "this clip is already learning to follow"));
    }
    let point = p.get("at").and_then(Value::as_array).and_then(|a| Some(Vec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    let point = point.ok_or_else(|| bad(FOLLOW, "need `at`: the point to follow"))?;
    let (scale, rotation) = (bool_p(p, "scale").unwrap_or(false), bool_p(p, "rotation").unwrap_or(false));
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let rate = seq.settings.frame_rate;
    let own = seq.find_item(clip).map(|(_, it)| it.clone()).ok_or_else(|| bad(FOLLOW, "no such clip"))?;
    let playhead = rate.tick_of(rate.frame_at(s.playhead()));
    if playhead < own.start || playhead >= own.end() {
        return Err(bad(FOLLOW, "move the playhead to where the title or sticker shows"));
    }
    let (target, at) =
        clip_under(s, point, playhead, clip_p(p, "source"), Some(clip)).ok_or_else(|| bad(FOLLOW, "there is no video to follow at that point"))?;
    let source = s.source(target.item).ok_or_else(|| bad(FOLLOW, "that clip has no picture to follow"))?;
    let size = filmcraft_render::source_size(&s.project, target.item).ok_or_else(|| bad(FOLLOW, "that clip has no picture to follow"))?;
    let (from, to) = (own.start.max(target.start), own.end().min(target.end()));
    let frames: Vec<(Tick, Tick, Affine)> = (rate.frame_at(from)..=rate.frame_at(to))
        .map(|f| rate.tick_of(f))
        .filter(|t| *t >= from && *t < to)
        .filter_map(|t| Some((t, target.source_time_at(t), to_sequence(s, &target, size, t)?)))
        .collect();
    let start = frames.iter().position(|f| f.0 == playhead).ok_or_else(|| bad(FOLLOW, "the clips do not share this moment"))?;
    if frames.len() < 2 {
        return Err(bad(FOLLOW, "the clips share only one frame"));
    }
    let first = frames.get(start).map(|f| f.2).unwrap_or_default();
    // the circle is sized in the clip's pixels
    let height = f64::from(size.1);
    let radii = match f64_p(p, "radius") {
        Some(r) if r.is_finite() && r > 0.0 => vec![r / first.determinant().abs().sqrt().max(1e-6)],
        _ => RADII.iter().map(|r| r * height).collect(),
    };
    let motion_time = own.effect_time_at(playhead);
    let centre = (f64::from(seq.settings.width) / 2.0, f64::from(seq.settings.height) / 2.0);
    let position = own.effect("motion").map(|m| m.vec2_at("position", motion_time)).filter(|v| v.x.is_finite() && v.y.is_finite());
    let work = Work {
        source,
        width: f64::from(size.0),
        decode: (TRACK_MAX_SIDE / f64::from(size.0.max(size.1).max(1))).min(1.0) as f32,
        start,
        point: at,
        radii,
        method: match (scale, rotation) {
            (false, false) => TrackMethod::Position,
            _ => TrackMethod::PositionScaleRotation,
        },
        position: position.unwrap_or(Vec2::new(centre.0, centre.1)),
        keys: Arc::default(),
        frames,
    };
    let id = s.next_job_id();
    let job = crate::Job::new(id, format!("Follow: {}", own.name), crate::JobKind::Other);
    let steps = work.frames.len() - 1;
    job.progress.total.store(steps as u64, Ordering::Relaxed);
    let (progress, result, keys) = (job.progress.clone(), job.result.clone(), work.keys.clone());
    let run = move || {
        let began = web_time::Instant::now();
        let outcome = track_all(&work, &progress);
        let done = lock(&work.keys).len() as u64;
        let seconds = began.elapsed().as_secs_f64();
        *lock(&progress.status) = match &outcome {
            Err(e) => e.clone(),
            Ok(Some(lost)) => {
                format!("Followed {done} of {} frames; it was lost at {:.1} s", steps + 1, lost.0 as f64 / filmcraft_time::TICKS_PER_SECOND as f64)
            }
            Ok(None) => format!("Followed {done} frames in {seconds:.1} s"),
        };
        let report = filmcraft_export::Report { frames: done, seconds, render_fps: done as f64 / seconds.max(1e-6), ..Default::default() };
        progress.finished.store(true, Ordering::Relaxed);
        *lock(&result) = Some(outcome.map(|_| report));
    };
    let run = crate::export_tools::guard_job(job.progress.clone(), job.result.clone(), run);
    s.jobs.push(job);
    s.follow_jobs.push(PendingFollow { job: id, clip, seq: seq_id, keys, scale, rotation, epoch: s.document_epoch });
    if bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32") {
        run();
        poll(s);
    } else {
        crate::export_tools::spawn_job(s, id, "filmcraft-follow", run)?;
    }
    let status = s.jobs.iter().find(|j| j.id == id).map(crate::Job::to_json).unwrap_or(Value::Null);
    Ok(json!({"job": id, "clip": clip.0, "source": target.id.0, "frames": steps + 1, "status": status}))
}

/// Follows to both ends; where it was lost, if it was.
fn track_all(work: &Work, progress: &filmcraft_export::Progress) -> std::result::Result<Option<Tick>, String> {
    let media = work.frames.get(work.start).map(|f| f.1).unwrap_or_default();
    let (frame, k) = work.gray(media).ok_or("the clip can't be read")?;
    let region = work.region(&frame, k).ok_or("there is too little detail there to follow; point at something with a clear edge or pattern")?;
    lock(&work.keys).extend(work.key(work.start, &Affine::IDENTITY));
    let tick = || {
        progress.done.fetch_add(1, Ordering::Relaxed);
        !progress.cancel.load(Ordering::Relaxed)
    };
    let forward = work.run(work.start + 1..work.frames.len(), (&frame, k), &region, &tick);
    let backward = work.run((0..work.start).rev(), (&frame, k), &region, &tick);
    if progress.cancel.load(Ordering::Relaxed) {
        return Err("stopped".into());
    }
    let lost = forward.err().or(backward.err());
    if lost.is_some() && lock(&work.keys).len() < 2 {
        return Err("it was lost right away; point at something with a clear edge or pattern".into());
    }
    Ok(lost)
}

/// Writes finished runs as Motion keyframes. Called from [`Session::poll_persistence`], before each top-level command
/// and after a synchronous run.
pub fn poll(s: &mut Session) {
    let mut i = 0;
    while let Some(pending) = s.follow_jobs.get(i) {
        let (id, stale) = (pending.job, pending.epoch != s.document_epoch);
        let job = s.jobs.iter().find(|j| j.id == id);
        if stale && let Some(job) = job {
            job.progress.cancel.store(true, Ordering::Relaxed);
        }
        let result = job.map(|j| (j.progress.finished.load(Ordering::Relaxed), lock(&j.result).clone()));
        let done = match result {
            Some((false, _)) if !stale => {
                i += 1;
                continue;
            }
            Some((_, result)) => result,
            None => None,
        };
        let pending = s.follow_jobs.remove(i);
        if stale {
            continue;
        }
        match done {
            Some(Ok(_)) => {
                if let Err(e) = write(s, &pending) {
                    s.error_toast(FOLLOW, e.to_string());
                }
            }
            Some(Err(e)) if e != "stopped" => s.error_toast(FOLLOW, e),
            _ => {}
        }
    }
}

/// Cancels and drops the pending jobs; called when the project is replaced.
pub fn discard_jobs(s: &mut Session) {
    for pending in std::mem::take(&mut s.follow_jobs) {
        if let Some(j) = s.jobs.iter().find(|j| j.id == pending.job) {
            j.progress.cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn write(s: &mut Session, pending: &PendingFollow) -> Result<()> {
    let mut keys = std::mem::take(&mut *lock(&pending.keys));
    let start = keys.first().map(|k| k.time);
    keys.sort_by_key(|k| k.time);
    let (clip, seq) = (pending.clip, pending.seq);
    let (scale, rotation) = (pending.scale, pending.rotation);
    s.edit("Follow Something in the Picture", move |pr, _| {
        let q = pr.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        let at = start.map_or(it.source_in, |t| it.effect_time_at(t));
        let size = motion_at(it, "scale", at, 100.0);
        let wide = motion_at(it, "scale_width", at, 100.0);
        let turned = motion_at(it, "rotation", at, 0.0);
        let times: Vec<Tick> = keys.iter().map(|k| it.effect_time_at(k.time)).collect();
        let motion = it.effect_mut("motion").ok_or_else(|| bad(FOLLOW, "the clip has no Motion"))?;
        motion.enabled = true;
        let mut animate = |id: &str, value: &dyn Fn(&Key) -> ParamValue| {
            let Some(first) = keys.first() else { return };
            let param = motion.params.entry(id.to_string()).or_insert_with(|| Param::new(value(first)));
            param.keyframes.clear();
            for (key, time) in keys.iter().zip(&times) {
                param.put_keyframe(*time, value(key));
            }
        };
        animate("position", &|k| ParamValue::Vec2(k.position));
        if scale {
            animate("scale", &|k| ParamValue::Float(size * k.scale));
            animate("scale_width", &|k| ParamValue::Float(wide * k.scale));
        }
        if rotation {
            animate("rotation", &|k| ParamValue::Float(turned + k.rotation));
        }
        Ok(())
    })
}

/// Takes the movement off again: Motion keeps the values it has at the playhead.
fn stop_following(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = follower(s, p)?;
    let seq = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let playhead = s.playhead();
    s.edit("Stop Following", move |pr, _| {
        let q = pr.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let rate = q.settings.frame_rate;
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        let t = it.effect_time_at(it.playhead_edit_time(playhead, rate));
        let motion = it.effect_mut("motion").ok_or_else(|| bad(FOLLOW, "the clip has no Motion"))?;
        // size and turn only where following keyed them too, not where the person did
        let keys = motion.params.get("position").map_or(0, |p| p.keyframes.len());
        for id in ["position", "scale", "scale_width", "rotation"] {
            if let Some(param) = motion.params.get_mut(id).filter(|p| p.is_animated() && p.keyframes.len() == keys) {
                param.value = param.value_at(t);
                param.keyframes.clear();
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}
