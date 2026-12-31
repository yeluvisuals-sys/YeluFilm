//! `masks.smartSelect`: a person, the sky or the thing under a click becomes a mask, on every frame of the clip.
//!
//! The selection is made on the playhead's frame by `filmcraft-select` (on this computer) and then carried to the end
//! and to the start of the clip in a background job. Its frames go into a [`Matte`] as they arrive, so the result shows
//! at once and stopping keeps what is done. Without the `smart-select` feature (the web build) the command says that
//! this build can't do it.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use filmcraft_geom::Vec2;
use filmcraft_media::SharedSource;
use filmcraft_project::{ClipId, EffectKind, ItemId, ItemKind, Mask, MaskMode, MaskPath, Matte, ParamValue, TrackItem, TrackKind, find_effect};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, clip_p, has_seq, str_p, u64_p};
use crate::follow::clip_under;
use crate::masks::MaskSel;
use crate::{EngineError, Result, Session};

const CMD: &str = "masks.smartSelect";
/// Longest side of the frames that are looked at.
const LOOK_MAX_SIDE: f64 = 1920.0;
/// Time between two writes into the project, each of which redraws the picture.
const WRITE_EVERY: std::time::Duration = std::time::Duration::from_millis(1500);
/// Blurriness of a blurred background.
const BACKGROUND_BLUR: f64 = 45.0;

/// What to select.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    People,
    /// The thing at a place in the picture, as shares of its width and height.
    Thing(f32, f32),
    Sky,
    Water,
    Plants,
    Buildings,
}

impl What {
    /// Name of the mask it makes.
    fn name(self) -> &'static str {
        match self {
            What::People => "Person",
            What::Thing(..) => "Object",
            What::Sky => "Sky",
            What::Water => "Water",
            What::Plants => "Plants",
            What::Buildings => "Buildings",
        }
    }
}

/// What happens with the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    /// Everything else becomes transparent.
    CutOut,
    /// Everything else is blurred.
    Blur,
    /// The selection gets a colour node of its own.
    Color,
    /// Everything else loses its colour.
    Gray,
}

impl Use {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "cutout" => Use::CutOut,
            "blur" => Use::Blur,
            "color" => Use::Color,
            "gray" => Use::Gray,
            _ => return None,
        })
    }
    /// The effect works on what is not selected.
    fn on_the_rest(self) -> bool {
        matches!(self, Use::Blur | Use::Gray)
    }
}

/// Where the mask goes.
#[derive(Clone, Debug)]
enum Place {
    New(Use),
    /// Beside the masks of an effect; `take` takes the selection away from them.
    Beside {
        effect: usize,
        take: bool,
    },
}

/// A frame as the selection looks at it: 8-bit RGBA.
struct Look {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// A selection on its way through the clip.
trait Eye: Send {
    fn next(&mut self, look: Look) -> std::result::Result<Vec<u8>, String>;
    /// Two frames on: the coverage of both.
    fn next_two(&mut self, middle: Look, look: Look) -> std::result::Result<(Vec<u8>, Vec<u8>), String> {
        Ok((self.next(middle)?, self.next(look)?))
    }
    fn twin(&self) -> Box<dyn Eye>;
}

type Opened = std::result::Result<(Box<dyn Eye>, Vec<u8>), String>;

/// Whether this build can make selections.
pub const AVAILABLE: bool = cfg!(any(feature = "smart-select", test));

#[cfg(all(feature = "smart-select", not(test)))]
mod eye {
    use super::{Eye, Look, Opened, What};
    use filmcraft_select::{Click, Follower, Picture, Want};

    struct Model(Follower);

    impl Eye for Model {
        fn next(&mut self, look: Look) -> Result<Vec<u8>, String> {
            let picture = Picture::new(look.width, look.height, look.rgba).map_err(|e| e.to_string())?;
            self.0.next(&picture).map_err(|e| e.to_string())
        }
        fn next_two(&mut self, middle: Look, look: Look) -> Result<(Vec<u8>, Vec<u8>), String> {
            let picture = |l: Look| Picture::new(l.width, l.height, l.rgba).map_err(|e| e.to_string());
            self.0.next_two(&picture(middle)?, &picture(look)?).map_err(|e| e.to_string())
        }
        fn twin(&self) -> Box<dyn Eye> {
            Box::new(Model(self.0.clone()))
        }
    }

    pub fn open(look: Look, what: What, size: (usize, usize)) -> Opened {
        let want = match what {
            What::People => Want::People,
            What::Thing(x, y) => Want::Thing(Click { x, y }),
            What::Sky => Want::Sky,
            What::Water => Want::Water,
            What::Plants => Want::Plants,
            What::Buildings => Want::Buildings,
        };
        let picture = Picture::new(look.width, look.height, look.rgba).map_err(|e| e.to_string())?;
        let (follower, coverage) = Follower::start(&picture, want, size).map_err(|e| e.to_string())?;
        Ok((Box::new(Model(follower)), coverage))
    }
}

/// Tests select what is bright, so they check the work around the networks and not the networks.
#[cfg(test)]
mod eye {
    use super::{Eye, Look, Opened, What};

    #[derive(Clone)]
    struct Bright((usize, usize));

    impl Eye for Bright {
        fn next(&mut self, look: Look) -> Result<Vec<u8>, String> {
            let (w, h) = self.0;
            let at = |x: usize, y: usize| look.rgba[(y * look.height / h * look.width + x * look.width / w) * 4];
            Ok((0..w * h).map(|i| if at(i % w, i / w) > 128 { 255 } else { 0 }).collect())
        }
        fn twin(&self) -> Box<dyn Eye> {
            Box::new(self.clone())
        }
    }

    pub fn open(look: Look, _: What, size: (usize, usize)) -> Opened {
        let mut eye = Bright(size);
        let coverage = eye.next(look)?;
        if coverage.iter().all(|c| *c == 0) { Err("nothing like that was found in this picture".into()) } else { Ok((Box::new(eye), coverage)) }
    }
}

#[cfg(not(any(feature = "smart-select", test)))]
mod eye {
    pub fn open(_: super::Look, _: super::What, _: (usize, usize)) -> super::Opened {
        Err("this build of YeluFilm can't make smart selections".into())
    }
}

type Frames = Arc<Mutex<Vec<(Tick, Vec<u8>)>>>;

/// A running selection, see [`poll`].
pub struct PendingSelect {
    pub job: u64,
    pub clip: ClipId,
    seq: ItemId,
    what: What,
    place: Place,
    /// Frames that aren't in the project yet.
    frames: Frames,
    /// Size of the coverage pictures and of the clip.
    size: (u32, u32),
    clip_size: (u32, u32),
    /// The matte as last written: it finds the mask again wherever it moved to.
    written: Option<Arc<Matte>>,
    at: Option<web_time::Instant>,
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
            CMD,
            "Smart Selection",
            r#"{"clip":id?,"what":"person"|"object"|"sky"|"water"|"plants"|"buildings","at":[x,y]? (sequence pixels at the playhead; needed for an object),"use":"cutout"|"blur"|"color"|"gray"="cutout","effect":index? (add to the masks of this effect instead),"mode":"add"|"subtract"?,"wait":bool?}"#,
            start,
        ),
        spec("masks.stopSmartSelect", "Stop Smart Selection", r#"{"clip":id?}"#, stop),
    ]
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The clip to select in and the point `at` in its pixels: `clip`, else the one that shows at `at`, else the selected
/// one, else the topmost picture at the playhead.
fn target(s: &Session, p: &Value, at: Option<Vec2>, time: Tick) -> Result<(TrackItem, Option<Vec2>)> {
    let given = clip_p(p, "clip");
    if let Some(at) = at {
        return clip_under(s, at, time, given, None).map(|(it, q)| (it, Some(q))).ok_or_else(|| bad(CMD, "there is no video at that point"));
    }
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let shows = |it: &&TrackItem| {
        let picture = s.project.item(it.item).is_some_and(|i| !matches!(i.kind, ItemKind::Graphic { .. } | ItemKind::AdjustmentLayer { .. }));
        picture && it.enabled && time >= it.start && time < it.end() && s.source(it.item).is_some()
    };
    let items = || seq.video_tracks.iter().rev().filter(|t| t.enabled && t.kind == TrackKind::Video).flat_map(|t| &t.items);
    let named = |id: ClipId| items().filter(shows).find(|it| it.id == id);
    let found = match given {
        Some(id) => named(id),
        None => s.state.selection.iter().find_map(|id| named(*id)).or_else(|| items().find(shows)),
    };
    found.map(|it| (it.clone(), None)).ok_or_else(|| bad(CMD, "move the playhead to a video clip"))
}

/// Everything the worker needs: it doesn't touch the session.
struct Work {
    source: SharedSource,
    decode: f32,
    /// The time effects run at and the picture's media time, one per different picture; `start` is the playhead's.
    times: Vec<(Tick, Tick)>,
    start: usize,
    what: What,
    size: (usize, usize),
    frames: Frames,
}

impl Work {
    fn look(&self, i: usize) -> std::result::Result<Look, String> {
        let time = self.times.get(i).map(|t| t.1).unwrap_or_default();
        let f = self.source.video_frame(filmcraft_media::FrameRequest { time, scale: self.decode }).map_err(|e| format!("the clip can't be read: {e}"))?;
        Ok(Look { width: f.width as usize, height: f.height as usize, rgba: f.to_rgba8() })
    }
    fn give(&self, i: usize, coverage: Vec<u8>) {
        lock(&self.frames).extend(self.times.get(i).map(|t| (t.0, coverage)));
    }
    /// Selects on the first frame, then follows to the end and to the start.
    fn run(&self, progress: &filmcraft_export::Progress) -> std::result::Result<(), String> {
        let (eye, coverage) = eye::open(self.look(self.start)?, self.what, self.size)?;
        self.give(self.start, coverage);
        let back = eye.twin();
        let forward: Vec<usize> = (self.start + 1..self.times.len()).collect();
        let backward: Vec<usize> = (0..self.start).rev().collect();
        for (mut eye, order) in [(eye, forward), (back, backward)] {
            for pair in order.chunks(2) {
                if progress.cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                match *pair {
                    [middle, last] => {
                        let (a, b) = eye.next_two(self.look(middle)?, self.look(last)?)?;
                        self.give(middle, a);
                        self.give(last, b);
                    }
                    [only] => self.give(only, eye.next(self.look(only)?)?),
                    _ => {}
                }
                progress.done.fetch_add(pair.len() as u64, Ordering::Relaxed);
            }
        }
        Ok(())
    }
}

fn start(s: &mut Session, p: &Value) -> Result<Value> {
    if !AVAILABLE {
        return Err(bad(CMD, "this build of YeluFilm can't make smart selections"));
    }
    let at = p.get("at").and_then(Value::as_array).and_then(|a| Some(Vec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let rate = s.active_sequence().ok_or(EngineError::NoSequence)?.settings.frame_rate;
    let playhead = rate.tick_of(rate.frame_at(s.playhead()));
    let (it, point) = target(s, p, at, playhead)?;
    if s.select_jobs.iter().any(|j| j.clip == it.id) {
        return Err(bad(CMD, "this clip is still being selected; wait or press Stop"));
    }
    let unreadable = || bad(CMD, "that clip has no picture to select in");
    let source = s.source(it.item).ok_or_else(unreadable)?;
    let clip_size = filmcraft_render::source_size(&s.project, it.item).ok_or_else(unreadable)?;
    let what = match (str_p(p, "what").unwrap_or("object"), point) {
        ("person", _) => What::People,
        ("sky", _) => What::Sky,
        ("water", _) => What::Water,
        ("plants", _) => What::Plants,
        ("buildings", _) => What::Buildings,
        ("object", Some(q)) => What::Thing((q.x / f64::from(clip_size.0.max(1))) as f32, (q.y / f64::from(clip_size.1.max(1))) as f32),
        ("object", None) => return Err(bad(CMD, "need `at`: the point to select at")),
        (other, _) => return Err(bad(CMD, format!("can't select `{other}`"))),
    };
    let place = match u64_p(p, "effect").and_then(|i| usize::try_from(i).ok()) {
        Some(effect) => {
            let video = it.effects.get(effect).and_then(|e| e.def()).is_some_and(|d| d.kind == EffectKind::Video && d.id != "motion");
            if !video {
                return Err(bad(CMD, "no such effect on the clip"));
            }
            Place::Beside { effect, take: str_p(p, "mode") == Some("subtract") }
        }
        None => Place::New(str_p(p, "use").map_or(Some(Use::CutOut), Use::from_name).ok_or_else(|| bad(CMD, "`use` is cutout, blur, color or gray"))?),
    };
    // a picture that shows on several sequence frames is looked at once
    let step = source.info().video.as_ref().map_or(rate, |v| v.frame_rate);
    let mut times: Vec<(Tick, Tick)> = Vec::new();
    let mut start = 0;
    for t in (rate.frame_at(it.start)..=rate.frame_at(it.end())).map(|f| rate.tick_of(f)).filter(|t| *t >= it.start && *t < it.end()) {
        let (effect, media) = (it.effect_time_at(t), it.source_time_at(t));
        if times.last().is_none_or(|l| step.frame_at(l.1) != step.frame_at(media)) {
            times.push((effect, media));
        }
        if t <= playhead {
            start = times.len().saturating_sub(1);
        }
    }
    if times.is_empty() {
        times.push((it.effect_time_at(playhead), it.source_time_at(playhead)));
    }
    let size = Matte::size_for(clip_size.0, clip_size.1);
    let frames = Frames::default();
    let total = times.len();
    let work = Work {
        source,
        decode: (LOOK_MAX_SIDE / f64::from(clip_size.0.max(clip_size.1).max(1))).min(1.0) as f32,
        times,
        start,
        what,
        size: (size.0 as usize, size.1 as usize),
        frames: frames.clone(),
    };
    let id = s.next_job_id();
    let job = crate::Job::new(id, format!("Smart Selection: {}", it.name), crate::JobKind::Other);
    job.progress.total.store(total as u64 - 1, Ordering::Relaxed);
    let (progress, result) = (job.progress.clone(), job.result.clone());
    let run = move || {
        let began = web_time::Instant::now();
        let outcome = work.run(&progress);
        let done = progress.done.load(Ordering::Relaxed) + 1;
        let seconds = began.elapsed().as_secs_f64();
        *lock(&progress.status) = match &outcome {
            Ok(()) => format!("Selected {done} of {total} frames in {seconds:.1} s"),
            Err(e) => e.clone(),
        };
        let report = filmcraft_export::Report { frames: done, seconds, render_fps: done as f64 / seconds.max(1e-6), ..Default::default() };
        *lock(&result) = Some(outcome.map(|()| report));
        progress.finished.store(true, Ordering::Release);
    };
    let run = crate::export_tools::guard_job(job.progress.clone(), job.result.clone(), run);
    s.jobs.push(job);
    s.select_jobs.push(PendingSelect {
        job: id,
        clip: it.id,
        seq: seq_id,
        what,
        place,
        frames,
        size,
        clip_size,
        written: None,
        at: None,
        epoch: s.document_epoch,
    });
    if bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32") {
        run();
        poll(s);
    } else {
        crate::export_tools::spawn_job(s, id, "filmcraft-smart-select", run)?;
    }
    let status = s.jobs.iter().find(|j| j.id == id).map(crate::Job::to_json).unwrap_or(Value::Null);
    Ok(json!({"job": id, "clip": it.id.0, "frames": total, "status": status}))
}

/// Stops the selections being made (of one clip, or all); what is done stays.
fn stop(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = clip_p(p, "clip");
    let ids: Vec<u64> = s.select_jobs.iter().filter(|j| clip.is_none_or(|c| c == j.clip)).map(|j| j.job).collect();
    for job in s.jobs.iter().filter(|j| ids.contains(&j.id)) {
        job.progress.cancel.store(true, Ordering::Relaxed);
    }
    Ok(json!({"stopped": ids.len()}))
}

/// Writes new frames into the project (one undo step for the whole selection) and drops finished jobs. Called from
/// [`Session::poll_persistence`], before each top-level command and after a synchronous run.
pub fn poll(s: &mut Session) {
    let mut i = 0;
    while i < s.select_jobs.len() {
        let mut pending = s.select_jobs.remove(i);
        let (finished, failure) = match s.jobs.iter().find(|j| j.id == pending.job) {
            // read before the frames: a finished job adds none
            Some(j) if j.progress.finished.load(Ordering::Acquire) => (true, lock(&j.result).as_ref().and_then(|r| r.as_ref().err().cloned())),
            Some(_) => (false, None),
            None => (true, None),
        };
        let cancel = |s: &Session| {
            if let Some(j) = s.jobs.iter().find(|j| j.id == pending.job) {
                j.progress.cancel.store(true, Ordering::Relaxed);
            }
        };
        if pending.epoch != s.document_epoch {
            cancel(s);
            continue;
        }
        let due = finished || pending.at.is_none_or(|at| at.elapsed() >= WRITE_EVERY);
        let new = if due { std::mem::take(&mut *lock(&pending.frames)) } else { Vec::new() };
        if !new.is_empty() {
            match write(s, &pending, &new) {
                Ok(matte) => (pending.written, pending.at) = (Some(matte), Some(web_time::Instant::now())),
                Err(e) => {
                    // undoing or deleting the selection while it is being made stops it, without a complaint
                    cancel(s);
                    if pending.written.is_none() {
                        s.error_toast(CMD, e.to_string());
                    }
                    continue;
                }
            }
        }
        if finished {
            if let Some(e) = failure {
                s.error_toast(CMD, e);
            }
            continue;
        }
        s.select_jobs.insert(i, pending);
        i += 1;
    }
}

/// Cancels and drops the pending jobs; called when the project is replaced.
pub fn discard_jobs(s: &mut Session) {
    for pending in std::mem::take(&mut s.select_jobs) {
        if let Some(j) = s.jobs.iter().find(|j| j.id == pending.job) {
            j.progress.cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn write(s: &mut Session, pending: &PendingSelect, new: &[(Tick, Vec<u8>)]) -> Result<Arc<Matte>> {
    let mut matte = match &pending.written {
        Some(m) => (**m).clone(),
        None => Matte::new(pending.size.0, pending.size.1, pending.clip_size).ok_or_else(|| bad(CMD, "the clip has no size"))?,
    };
    for (time, coverage) in new {
        matte.put(*time, coverage);
    }
    let matte = Arc::new(matte);
    let (clip, seq) = (pending.clip, pending.seq);
    let key = format!("smart-select-{}", pending.job);
    s.edit_merged("Smart Selection", &key, |pr, st| {
        let q = pr.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        if let Some(written) = &pending.written {
            let mask = it.effects.iter_mut().flat_map(|e| &mut e.masks).find(|m| m.matte.as_ref().is_some_and(|m| Arc::ptr_eq(m, written)));
            mask.ok_or_else(|| bad(CMD, "the selection is gone"))?.matte = Some(matte.clone());
            return Ok(());
        }
        let (effect, mask) = place(it, pending, matte.clone())?;
        // a click elsewhere since then keeps its own selection
        st.selected_mask = Some(MaskSel { clip, effect, mask });
        st.selected_effect = None;
        Ok(())
    })?;
    Ok(matte)
}

/// Puts the selection's mask on the clip; the effect's and the mask's index.
fn place(it: &mut TrackItem, pending: &PendingSelect, matte: Arc<Matte>) -> Result<(usize, usize)> {
    let (w, h) = (f64::from(pending.clip_size.0), f64::from(pending.clip_size.1));
    let mut mask = Mask::new(pending.what.name(), MaskPath::rect(0.0, 0.0, w, h));
    mask.feather.value = ParamValue::Float(0.0);
    mask.matte = Some(matte);
    let gone = || bad(CMD, "the effect is gone");
    let effect = match pending.place {
        Place::Beside { effect, take } => {
            let masks = &it.effects.get(effect).ok_or_else(gone)?.masks;
            // an effect on the rest holds the selection turned around, and joining turns around with it
            let rest = masks.first().is_some_and(|m| m.inverted);
            mask.inverted = rest && !take;
            mask.mode = match (rest, take) {
                _ if masks.is_empty() => MaskMode::Add,
                (false, false) | (true, true) => MaskMode::Add,
                (false, true) => MaskMode::Subtract,
                (true, false) => MaskMode::Intersect,
            };
            effect
        }
        Place::New(Use::CutOut) => it.effects.iter().position(|e| e.effect == "opacity").ok_or_else(gone)?,
        Place::New(what) => {
            mask.inverted = what.on_the_rest();
            let id = if what == Use::Blur { "gaussian_blur" } else { "lumetri" };
            let mut effect = find_effect(id).ok_or_else(gone)?.instance();
            let mut set = |id: &str, value: ParamValue| {
                if let Some(param) = effect.params.get_mut(id) {
                    param.value = value;
                }
            };
            match what {
                Use::Blur => {
                    set("blurriness", ParamValue::Float(BACKGROUND_BLUR));
                    set("repeat_edge", ParamValue::Bool(true));
                }
                Use::Gray => set("saturation", ParamValue::Float(0.0)),
                Use::Color | Use::CutOut => {}
            }
            if id == "lumetri" {
                effect.label = Some(pending.what.name().to_string());
            }
            it.effects.push(effect);
            it.effects.len() - 1
        }
    };
    let masks = &mut it.effects.get_mut(effect).ok_or_else(gone)?.masks;
    masks.push(mask);
    Ok((effect, masks.len() - 1))
}
