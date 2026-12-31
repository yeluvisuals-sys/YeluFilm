//! Music and Sounds: the built-in library of music and sound effects, and music files from elsewhere.
//!
//! | command | does |
//! |---|---|
//! | `sounds.list` | the library's music and effects, all or those that fit `query` |
//! | `sounds.render` | make a sound in a background job into the cache, so preview and add return at once |
//! | `sounds.preview` | make a sound without changing the project; the host plays [`Session::sound_preview`] |
//! | `sounds.add` | make a sound, write it as a WAV, import it and place it on a free audio track (one undo step) |
//! | `sounds.addFile` | the same for a music file on disk, keeping the credit its licence asks for with the item (`copy` keeps the file with the project) |
//! | `sounds.credits` | the credits of the music the active sequence uses |
//!
//! The library is composed and synthesized by `filmcraft-sounds`: it holds no recordings, so its sounds may be used
//! in any video. Files go where voice-over recordings go, and a clip is placed as a narration is
//! ([`crate::narration`]): on the first free audio track, never over another clip. With `fit`, music that would run
//! past the end of the video stops there with a fade.

use std::sync::{Arc, Mutex, PoisonError};

use filmcraft_project::{ClipId, ItemId, TrackKind};
use filmcraft_sounds::{self as sounds, Audio, Kind, Sound};
use filmcraft_time::{Tick, TimeRange};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, bool_p, has_seq, str_p, time_p};
use crate::{EngineError, Result, Session};

/// Item metadata that holds the line to put below the video.
pub const CREDIT: &str = "Credit";
/// Item metadata that holds the page the music is from.
pub const SOURCE: &str = "Source";
/// Item metadata that names the library sound and its length, so that adding it again reuses the item.
const SOUND: &str = "Library Sound";

/// How long music fades when it stops at the end of the video.
const FADE_SECONDS: i64 = 2;
/// Music is not fitted to less video than this.
const MIN_FIT_SECONDS: i64 = 5;
/// The largest music file read, in bytes.
const MAX_FILE: u64 = 512 << 20;
/// Sounds kept ready, newest last.
const CACHE_ENTRIES: usize = 8;

/// Sounds made so far by id and length.
pub type SoundCache = Arc<Mutex<Vec<(String, Arc<Audio>)>>>;

/// The library's music and effects whose name, group or other words hold every word of `query`. `translate` turns
/// an English name into the interface's language, so both are found.
pub fn search(query: &str, translate: impl Fn(&'static str) -> &'static str) -> Vec<&'static Sound> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    sounds::SOUNDS
        .iter()
        .filter(|sound| {
            let text = [sound.name, sound.group, translate(sound.name), translate(sound.group), sound.words].join(" ").to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .collect()
}

fn list(_: &mut Session, p: &Value) -> Result<Value> {
    let kind = match str_p(p, "kind") {
        None => None,
        Some("music") => Some(Kind::Music),
        Some("effect") => Some(Kind::Effect),
        Some(other) => return Err(bad("sounds.list", format!("unknown kind `{other}` (music, effect)"))),
    };
    let found: Vec<Value> = search(str_p(p, "query").unwrap_or_default(), |name| name)
        .into_iter()
        .filter(|sound| kind.is_none_or(|kind| sound.kind() == kind))
        .map(|sound| {
            let kind = if sound.kind() == Kind::Music { "music" } else { "effect" };
            json!({"id": sound.id, "name": sound.name, "group": sound.group, "kind": kind, "bpm": sound.bpm()})
        })
        .collect();
    Ok(json!({"sounds": found, "seconds": {"min": sounds::MIN_SECONDS, "max": sounds::MAX_SECONDS, "default": sounds::DEFAULT_SECONDS}}))
}

/// The sound and the music length a command asks for (`length`: `seconds` is a place on the timeline in every command).
fn wanted(cmd: &str, p: &Value) -> Result<(&'static Sound, f64)> {
    let id = str_p(p, "id").ok_or_else(|| bad(cmd, "`id` is required"))?;
    let sound = sounds::find(id).ok_or_else(|| bad(cmd, format!("unknown sound `{id}` (see sounds.list)")))?;
    let seconds = match p.get("length").filter(|v| !v.is_null()) {
        Some(v) => v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`length` must be a number of seconds"))?,
        None => f64::from(sounds::DEFAULT_SECONDS),
    };
    Ok((sound, seconds.clamp(f64::from(sounds::MIN_SECONDS), f64::from(sounds::MAX_SECONDS))))
}

/// An effect has one length, music one per whole second.
fn key(sound: &Sound, seconds: f64) -> String {
    if sound.kind() == Kind::Music { format!("{} {seconds:.0} s", sound.id) } else { sound.id.to_string() }
}

fn cached(cache: &SoundCache, key: &str) -> Option<Arc<Audio>> {
    cache.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(k, _)| k == key).map(|(_, audio)| audio.clone())
}

fn make(cache: &SoundCache, sound: &Sound, seconds: f64) -> std::result::Result<Arc<Audio>, String> {
    let key = key(sound, seconds);
    if let Some(audio) = cached(cache, &key) {
        return Ok(audio);
    }
    let audio = Arc::new(sounds::render(sound.id, seconds.round() as f32).ok_or("the sound could not be made")?);
    let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
    cache.push((key, audio.clone()));
    let extra = cache.len().saturating_sub(CACHE_ENTRIES);
    cache.drain(..extra);
    Ok(audio)
}

fn render(s: &mut Session, p: &Value) -> Result<Value> {
    let (sound, seconds) = wanted("sounds.render", p)?;
    if cached(&s.sound_cache, &key(sound, seconds)).is_some() {
        return Ok(json!({"job": null, "cached": true}));
    }
    let job = crate::narration::new_job(s, format!("Making {}", sound.name));
    let (progress, result, cache) = (job.progress.clone(), job.result.clone(), s.sound_cache.clone());
    let id = crate::narration::spawn(s, job, bool_p(p, "wait").unwrap_or(false), "filmcraft-sounds", move || {
        let start = web_time::Instant::now();
        let made = make(&cache, sound, seconds).map(|audio| format!("{:.1} s of sound", audio.seconds()));
        crate::narration::finish(&progress, &result, made, start);
    })?;
    Ok(json!({"job": id, "cached": false}))
}

fn preview(s: &mut Session, p: &Value) -> Result<Value> {
    let (sound, seconds) = wanted("sounds.preview", p)?;
    let audio = make(&s.sound_cache, sound, seconds).map_err(EngineError::Other)?;
    let length = audio.seconds();
    s.sound_preview = Some(audio);
    Ok(json!({"id": sound.id, "seconds": length}))
}

/// `name` without what a file name can't hold.
fn file_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric() || " -_'&()".contains(*c)).take(80).collect();
    let kept = kept.trim();
    if kept.is_empty() { "Sound".into() } else { kept.to_string() }
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sounds.add";
    let (sound, seconds) = wanted(cmd, p)?;
    let audio = make(&s.sound_cache, sound, seconds).map_err(EngineError::Other)?;
    let made = key(sound, seconds);
    s.one_undo_step_or_none("Add Sound", |s| {
        let known = item_with(s, SOUND, &made);
        let item = match known {
            Some(item) => item,
            None => {
                let dir = crate::voiceover::media_dir(s, p, "Sounds")?;
                let path = crate::voiceover::unique_wav_path(s, &dir, &file_name(str_p(p, "name").unwrap_or(sound.name)))?;
                if !cfg!(target_arch = "wasm32") {
                    std::fs::create_dir_all(&dir).map_err(|e| EngineError::Other(format!("{dir}: {e}")))?;
                }
                let bytes =
                    filmcraft_export::write_wav(&audio.interleaved(), 2, sounds::RATE, filmcraft_export::SampleFormat::Int16).map_err(EngineError::Other)?;
                s.services.write_file(&path, &bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
                let item = crate::commands::import_bytes(s, &path, bytes.into(), None)?;
                note(s, item, &[(SOUND, Some(made.as_str()))])?;
                item
            }
        };
        place(s, cmd, p, item)
    })
}

fn add_file(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sounds.addFile";
    let path = str_p(p, "path").ok_or_else(|| bad(cmd, "`path` is required"))?;
    let (credit, source) = (str_p(p, "credit"), str_p(p, "source"));
    s.one_undo_step_or_none("Add Music", |s| {
        let known = source.and_then(|source| item_with(s, SOURCE, source));
        let item = match known {
            Some(item) => item,
            None => {
                let bytes = s.services.read_file_bounded(path, MAX_FILE).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
                let kept = if bool_p(p, "copy").unwrap_or(false) { copy(s, p, path, &bytes)? } else { path.to_string() };
                let item = crate::commands::import_bytes(s, &kept, bytes.into(), None)?;
                note(s, item, &[(CREDIT, credit), (SOURCE, source)])?;
                item
            }
        };
        if !s.project.item(item).is_some_and(|item| item.has_audio()) {
            return Err(bad(cmd, "the file has no sound"));
        }
        place(s, cmd, p, item)
    })
}

/// Puts a copy of the file at `path` where the project keeps its sounds.
fn copy(s: &Session, p: &Value, path: &str, bytes: &[u8]) -> Result<String> {
    let dir = crate::voiceover::media_dir(s, p, "Sounds")?;
    let Some(name) = std::path::Path::new(path).file_name() else { return Ok(path.to_string()) };
    let kept = std::path::Path::new(&dir).join(name).to_string_lossy().into_owned();
    if s.services.file_size(&kept).is_ok() {
        // the same download from before; anything else by that name is not touched
        let same = s.services.read_file_bounded(&kept, MAX_FILE).is_ok_and(|there| there == bytes);
        return Ok(if same { kept } else { path.to_string() });
    }
    if !cfg!(target_arch = "wasm32") {
        std::fs::create_dir_all(&dir).map_err(|e| EngineError::Other(format!("{dir}: {e}")))?;
    }
    s.services.write_file(&kept, bytes).map_err(|e| EngineError::Other(format!("{kept}: {e}")))?;
    Ok(kept)
}

fn item_with(s: &Session, field: &str, value: &str) -> Option<ItemId> {
    s.project.items.iter().find(|(_, item)| item.metadata.get(field).is_some_and(|v| v == value)).map(|(id, _)| *id)
}

/// Writes metadata on an item that was just imported.
fn note(s: &mut Session, item: ItemId, fields: &[(&str, Option<&str>)]) -> Result<()> {
    s.edit("Add Sound", |project, _| {
        let item = project.item_mut(item).ok_or(EngineError::Other("the sound was not imported".into()))?;
        for (field, value) in fields {
            if let Some(value) = value {
                item.metadata.insert((*field).to_string(), (*value).to_string());
            }
        }
        Ok(())
    })
}

/// How much of a sound of `length` at `at` plays: up to the end of the pictures when `fit` is asked for and enough
/// video follows.
fn played(s: &Session, p: &Value, at: Tick, length: Tick) -> Tick {
    let end = s.active_sequence().and_then(|q| q.video_tracks.iter().map(filmcraft_project::Track::end).max()).unwrap_or(Tick::ZERO);
    let room = end - at;
    if bool_p(p, "fit").unwrap_or(false) && room < length && room >= Tick::from_units(MIN_FIT_SECONDS, 1) { room } else { length }
}

/// Places `item` at `time` (the playhead) on a free audio track, as part of the caller's undo step.
fn place(s: &mut Session, cmd: &str, p: &Value, item: ItemId) -> Result<Value> {
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let at = time_p(s, p, "").unwrap_or(s.playhead());
    if at < Tick::ZERO {
        return Err(bad(cmd, "the start time cannot be negative"));
    }
    let length = s.project.item(item).map(|item| item.duration()).unwrap_or_default();
    let rate = s.sequence_rate();
    let duration = rate.snap_nearest(played(s, p, at, length)).max(rate.frame_duration());
    let track = match crate::narration::placement(s, cmd, p, TimeRange::new(at, duration))? {
        Some(track) => track,
        None => crate::narration::add_track(s)?,
    };
    let clip: ClipId = s.edit("Add Sound", |project, state| {
        let clip = project
            .make_track_item(item, TrackKind::Audio, at, TimeRange::new(Tick::ZERO, duration), rate)
            .ok_or(EngineError::Other("the sound can't be placed".into()))?;
        let id = clip.id;
        let seq = project.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?;
        let track = seq.audio_tracks.iter_mut().find(|t| t.id == track).ok_or_else(|| bad(cmd, "the audio track was deleted"))?;
        let position = track.items.partition_point(|x| x.start <= at);
        track.items.insert(position, clip);
        seq.check().map_err(EngineError::Other)?;
        state.selection = vec![id];
        Ok(id)
    })?;
    let cut = duration + rate.frame_duration() < length;
    if cut {
        let frames = rate.frame_at(Tick::from_units(FADE_SECONDS, 1));
        s.execute("sequence.applyAudioTransition", json!({"clip": clip.0, "edge": "out", "effect": "exponential_fade", "frames": frames}))?;
    }
    let seq = s.project.sequence(seq_id).ok_or(EngineError::NoSequence)?;
    Ok(json!({"item": item.0, "clip": clip.0, "track": crate::mixer::strip_label(seq, track), "start": at.0, "duration": duration.0, "fitted": cut}))
}

/// The credits of the music in the active sequence, in the order it plays, each once.
pub fn credits(s: &Session) -> Vec<String> {
    let Some(seq) = s.active_sequence() else { return Vec::new() };
    let mut clips: Vec<_> = seq.audio_tracks.iter().flat_map(|track| &track.items).collect();
    clips.sort_by_key(|clip| clip.start);
    let mut credits: Vec<String> = Vec::new();
    for credit in clips.into_iter().filter_map(|clip| s.project.item(clip.item)?.metadata.get(CREDIT)) {
        if !credits.contains(credit) {
            credits.push(credit.clone());
        }
    }
    credits
}

fn list_credits(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"credits": credits(s)}))
}

fn spec(
    id: &'static str,
    label: &'static str,
    params: &'static str,
    enabled: fn(&Session) -> std::result::Result<(), String>,
    run: fn(&mut Session, &Value) -> Result<Value>,
) -> CommandSpec {
    let journal = matches!(id, "sounds.add" | "sounds.addFile");
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        spec("sounds.list", "List Music and Sounds", r#"{"query":str?,"kind":"music|effect"?}"#, always, list),
        spec("sounds.render", "Make Sound", r#"{"id":str,"length":f64?,"wait":bool?}"#, always, render),
        spec("sounds.preview", "Listen to Sound", r#"{"id":str,"length":f64?}"#, always, preview),
        spec("sounds.add", "Add Sound", r#"{"id":str,"length":f64?,"name":str?,"time":ticks?,"track":"A1"|id?,"fit":bool?,"dir":str?}"#, has_seq, add),
        spec(
            "sounds.addFile",
            "Add Music File",
            r#"{"path":str,"credit":str?,"source":str?,"time":ticks?,"track":"A1"|id?,"fit":bool?,"copy":bool?}"#,
            has_seq,
            add_file,
        ),
        spec("sounds.credits", "List Music Credits", "{}", always, list_credits),
    ]
}
