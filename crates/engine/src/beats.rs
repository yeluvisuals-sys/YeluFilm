//! Clip ▸ Beat: markers on the beats of a music clip, and clips cut to them (the beats come from
//! [`filmcraft_audio_dsp::remix`]).
//!
//! | command | what it does |
//! |---|---|
//! | `clip.beat.mark` | a sequence marker named Beat on every beat (or every `every`th), replacing the ones already there |
//! | `clip.beat.cutEvery1` / `2` / `4` | shortens the selected video clips at their end, so each cut falls on a beat, and closes the gaps |
//!
//! The music is the selected audio clip that isn't the sound of a selected video clip, else the longest audio clip
//! without a picture, else the longest audio clip. Without selected video clips, the cut takes every clip of the
//! lowest video track that has some. A clip too short for its number of beats ends on the last beat it reaches, and
//! one that reaches no beat stays whole.

use filmcraft_edit::{self as edit, Edge};
use filmcraft_project::{ClipId, Label, Marker, MarkerId, MarkerKind, Sequence, TrackItem, TrackKind};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, bad, clip_p, clips_p, has_seq, u64_p};
use crate::{EngineError, Result, Session};

const MARKER: &str = "Beat";

fn kind_of(seq: &Sequence, id: ClipId) -> Option<TrackKind> {
    seq.find_item(id).and_then(|(t, _)| seq.track(t)).map(|t| t.kind)
}

/// The clip whose beats count.
fn music(s: &Session, p: &Value, cmd: &str) -> Result<ClipId> {
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    if let Some(id) = clip_p(p, "music") {
        return if kind_of(seq, id) == Some(TrackKind::Audio) { Ok(id) } else { Err(bad(cmd, "`music` must be an audio clip")) };
    }
    let pictures: Vec<u64> = seq.video_tracks.iter().flat_map(|t| &t.items).filter_map(|i| i.link).collect();
    let alone = |i: &TrackItem| i.link.is_none_or(|l| !pictures.contains(&l));
    let sounds: Vec<&TrackItem> = seq.audio_tracks.iter().flat_map(|t| &t.items).filter(|i| i.enabled).collect();
    let selected = |i: &&&TrackItem| s.state.selection.contains(&i.id);
    let picked = sounds.iter().filter(selected).find(|i| alone(i)).or_else(|| {
        // the sound of a selected video clip counts only when it was selected by itself
        let video = s.state.selection.iter().any(|c| kind_of(seq, *c) == Some(TrackKind::Video));
        sounds.iter().filter(selected).find(|_| !video)
    });
    picked
        .or_else(|| sounds.iter().filter(|i| alone(i)).max_by_key(|i| i.duration))
        .or_else(|| sounds.iter().max_by_key(|i| i.duration))
        .map(|i| i.id)
        .ok_or_else(|| bad(cmd, "put music on an audio track first"))
}

/// The beats of clip `id` while it plays, in sequence time.
fn beats(s: &Session, id: ClipId, cmd: &str) -> Result<Vec<Tick>> {
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let sr = i64::from(seq.settings.sample_rate.max(1));
    let rate = seq.settings.frame_rate;
    let (_, it) = seq.find_item(id).ok_or_else(|| bad(cmd, "no such clip"))?;
    if it.reverse {
        return Err(bad(cmd, "the music plays backwards"));
    }
    let remix = filmcraft_render::remix::Remix::of(it);
    let speed = if remix.is_none() && it.speed.is_finite() && it.speed > 0.0 { it.speed } else { 1.0 };
    let span = remix.as_ref().map_or_else(|| Tick((it.duration.0 as f64 * speed).round() as i64), |r| r.original);
    let analysis = crate::remix::analysis(s, it.item, it.source_in, span, "find the beat")?;
    let heard = analysis.beats.iter().map(|b| Tick::from_units(*b, sr));
    let mut out: Vec<Tick> = match &remix {
        None => heard.map(|b| it.start + Tick((b.0 as f64 / speed).round() as i64)).collect(),
        Some(r) => {
            // the pieces play one after the other
            let heard: Vec<Tick> = heard.map(|b| it.source_in + b).collect();
            let mut at = it.start;
            let mut out = Vec::new();
            for piece in &r.pieces {
                out.extend(heard.iter().filter(|b| **b >= piece.src && **b < piece.src + piece.len).map(|b| at + (*b - piece.src)));
                at += piece.len;
            }
            out
        }
    };
    out.iter_mut().for_each(|t| *t = rate.snap(*t));
    out.retain(|t| *t >= it.start && *t < it.end());
    out.dedup();
    if out.is_empty() { Err(bad(cmd, "no beat found in the audio")) } else { Ok(out) }
}

fn mark(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "clip.beat.mark";
    let id = music(s, p, CMD)?;
    let every = u64_p(p, "every").unwrap_or(1).clamp(1, 64) as usize;
    let beats: Vec<Tick> = beats(s, id, CMD)?.into_iter().step_by(every).collect();
    let n = beats.len();
    s.edit_sequence("Mark Beats", |q, ctx, _| {
        let range = q.find_item(id).map(|(_, i)| i.range()).ok_or(EngineError::NoSequence)?;
        q.markers.retain(|m| !(m.name == MARKER && m.comment.is_empty() && m.start >= range.start && m.start < range.end()));
        for start in beats {
            q.markers.push(Marker {
                url: String::new(),
                author: String::new(),
                custom_color: None,
                id: MarkerId(ctx.alloc()),
                start,
                duration: Tick::ZERO,
                name: MARKER.into(),
                comment: String::new(),
                kind: MarkerKind::Comment,
                color: Label::Mango,
            });
        }
        q.markers.sort_by_key(|m| m.start);
        Ok(())
    })?;
    Ok(json!({"music": id.0, "beats": n}))
}

/// Where clips of `durations` laid from `start` on end, each `every` beats after the last cut.
fn cuts(durations: &[Tick], start: Tick, beats: &[Tick], every: usize, shortest: Tick) -> Vec<Tick> {
    let mut at = start;
    // half a beat: a first cut nearer than this to the start would only flash
    let half = beats.windows(2).map(|w| w[1] - w[0]).min().map_or(shortest, |d| Tick(d.0 / 2).max(shortest));
    durations
        .iter()
        .map(|d| {
            let next = beats.partition_point(|b| *b < at + half);
            let reach = beats.partition_point(|b| *b <= at + *d);
            // the `every`th beat from here; a clip that doesn't last so long ends on the last beat it reaches
            let end = if next < reach { beats[(next + every - 1).min(reach - 1)] } else { at + *d };
            at = end;
            end
        })
        .collect()
}

fn cut(s: &mut Session, p: &Value, every: usize) -> Result<Value> {
    const CMD: &str = "clip.beat.cut";
    let music = music(s, p, CMD)?;
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let mut clips: Vec<ClipId> = clips_p(s, p).into_iter().filter(|c| kind_of(seq, *c) == Some(TrackKind::Video)).collect();
    if clips.is_empty() {
        clips = seq.video_tracks.iter().find(|t| !t.items.is_empty()).map(|t| t.items.iter().map(|i| i.id).collect()).unwrap_or_default();
    }
    let mut items: Vec<&TrackItem> = clips.iter().filter_map(|c| seq.find_item(*c).map(|(_, i)| i)).collect();
    items.sort_by_key(|i| i.start);
    items.dedup_by_key(|i| i.id);
    let Some(first) = items.first() else { return Err(bad(CMD, "put video clips on the timeline first")) };
    let track = seq.find_item(first.id).map(|(t, _)| t);
    if items.iter().any(|i| seq.find_item(i.id).map(|(t, _)| t) != track) {
        return Err(bad(CMD, "select clips on one video track"));
    }
    let beats = beats(s, music, CMD)?;
    let durations: Vec<Tick> = items.iter().map(|i| i.duration).collect();
    let ends = cuts(&durations, first.start, &beats, every, seq.settings.frame_rate.frame_duration());
    // per clip: how far it moves and how much its end gives up
    let mut at = first.start;
    let mut moves: Vec<(ClipId, Option<u64>, Tick, Tick)> = Vec::new();
    let mut on_beat = 0;
    for (item, end) in items.iter().zip(&ends) {
        moves.push((item.id, item.link, at - item.start, *end - at - item.duration));
        on_beat += usize::from(beats.binary_search(end).is_ok());
        at = *end;
    }
    let n = moves.len();
    s.edit_sequence("Cut to the Beat", |q, ctx, _| {
        for track in q.video_tracks.iter_mut().chain(&mut q.audio_tracks) {
            let mut moved = Vec::new();
            for item in &mut track.items {
                let Some((_, _, by, cut)) = moves.iter().find(|(id, link, ..)| *id == item.id || (item.id != music && link.is_some() && *link == item.link))
                else {
                    continue;
                };
                if track.locked {
                    return Err(EngineError::Edit(edit::EditError::Locked));
                }
                let old = (item.start, item.end());
                let cut = (*cut).max(ctx.min_duration - item.duration).min(Tick::ZERO);
                edit::move_edge(item, Edge::Out, cut, false);
                item.start += *by;
                moved.push((item.id, item.start - old.0, item.end() - old.1));
            }
            for tr in &mut track.transitions {
                let start_of = tr.to.and_then(|c| moved.iter().find(|m| m.0 == c)).map(|m| m.1);
                let end_of = tr.from.and_then(|c| moved.iter().find(|m| m.0 == c)).map(|m| m.2);
                if let Some(by) = start_of.or(end_of) {
                    tr.start += by;
                }
            }
            track.sort();
            if track.items.windows(2).any(|w| w[0].end() > w[1].start) {
                return Err(EngineError::Other(format!("another clip is in the way on {}", track.name)));
            }
        }
        Ok(())
    })?;
    Ok(json!({"music": music.0, "clips": n, "onBeat": on_beat}))
}

pub fn commands() -> Vec<CommandSpec> {
    const CUT: &str = r#"{"clips":[id]?,"music":id?}"#;
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &["Clip", "Beat"],
        shortcut: None,
        params,
        enabled: has_seq,
        run,
        journal: true,
        named: NamedKeys::NONE,
    };
    vec![
        spec("clip.beat.mark", "Mark Beats", r#"{"music":id?,"every":n=1}"#, mark),
        spec("clip.beat.cutEvery1", "Cut Clips on Every Beat", CUT, |s, p| cut(s, p, 1)),
        spec("clip.beat.cutEvery2", "Cut Clips on Every 2nd Beat", CUT, |s, p| cut(s, p, 2)),
        spec("clip.beat.cutEvery4", "Cut Clips on Every 4th Beat", CUT, |s, p| cut(s, p, 4)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cuts land `every` beats apart; a short clip ends on the last beat it reaches, one that reaches none stays whole, and
    /// the beat right after an off-beat cut is not counted.
    #[test]
    fn cuts_land_on_beats() {
        let beats: Vec<Tick> = (0..20).map(|i| Tick(i * 100)).collect();
        let cuts = cuts(&[500, 250, 60, 500].map(Tick), Tick(0), &beats, 4, Tick(1));
        assert_eq!(cuts, [400, 600, 660, 1100].map(Tick));
    }

    /// Clips with their sound, cut to 120 BPM music: every cut on a beat, no gaps, the music untouched.
    #[test]
    fn clips_follow_the_music() {
        let mut s = Session::default();
        let sr = 48_000;
        let (m, _) = filmcraft_audio_dsp::remix::test_music(sr, 120.0, 8, 5);
        let inter: Vec<f32> = m[0].iter().zip(&m[1]).flat_map(|(a, b)| [*a, *b]).collect();
        s.execute("file.newSequence", json!({"name": "beat", "width": 320, "height": 180, "fps": 25.0, "video": 1, "audio": 2})).unwrap();
        let bytes: std::sync::Arc<[u8]> = crate::previews::write_wav_f32(&inter, sr).into();
        let item = crate::commands::import_bytes(&mut s, "/music.wav", bytes, None).unwrap();
        let music = s.execute("timeline.place", json!({"item": item.0, "audioTrack": "A2", "seconds": 0.0})).unwrap()["clips"][0].as_u64().unwrap();
        s.execute("file.newColorMatte", json!({"color": "#ff0000"})).unwrap();
        let matte = s.project.items.keys().max().copied().unwrap();
        for at in [0.0, 3.0, 6.0] {
            let clip = s.execute("timeline.place", json!({"item": matte.0, "track": "V1", "seconds": at})).unwrap()["clips"][0].as_u64().unwrap();
            s.edit_sequence("t", |q, _, _| {
                q.find_item_mut(ClipId(clip)).unwrap().1.duration = Tick::from_seconds_f64(2.6);
                Ok(())
            })
            .unwrap();
        }
        let sound = s.active_sequence().unwrap().audio_tracks[1].items[0].clone();
        s.state.selection.clear();

        s.execute("clip.beat.mark", json!({})).unwrap();
        let marks: Vec<Tick> = s.active_sequence().unwrap().markers.iter().map(|m| m.start).collect();
        s.execute("clip.beat.mark", json!({})).unwrap();
        assert_eq!(s.active_sequence().unwrap().markers.len(), marks.len(), "marking again replaces the markers");
        let gaps: Vec<f64> = marks.windows(2).map(|w| (w[1] - w[0]).seconds()).collect();
        assert!(gaps.len() > 10 && gaps.iter().all(|g| (g - 0.5).abs() < 0.09), "{gaps:?}");

        let r = s.execute("clip.beat.cutEvery4", json!({})).unwrap();
        assert_eq!((r["music"].as_u64(), r["onBeat"].as_u64()), (Some(music), Some(3)), "{r}");
        let q = s.active_sequence().unwrap();
        let clips = &q.video_tracks[0].items;
        assert!(clips.iter().all(|c| marks.contains(&c.end())));
        assert!(clips.windows(2).all(|w| w[0].end() == w[1].start));
        assert_eq!(q.audio_tracks[1].items[0], sound);
    }
}
