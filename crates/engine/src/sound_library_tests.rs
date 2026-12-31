//! Tests of [`crate::sound_library`]: library sounds are placed without overwriting, once per file, as one undo step.

use super::*;
use filmcraft_project::ClipId;
use serde_json::json;

fn dir(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("filmcraft-sounds-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn clip(s: &Session, id: &serde_json::Value) -> filmcraft_project::TrackItem {
    s.active_sequence().unwrap().find_item(ClipId(id.as_u64().unwrap())).unwrap().1.clone()
}

#[test]
fn a_sound_added_twice_is_one_file_on_free_tracks_and_undoes_in_one_step() {
    let mut s = demo();
    let dir = dir("twice");
    let before = s.project.clone();
    let first = s.execute("sounds.add", json!({"id": "whoosh-fast", "dir": dir, "time": 0})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(*s.project, *before, "one undo step");
    s.execute("edit.redo", json!({})).unwrap();
    let second = s.execute("sounds.add", json!({"id": "whoosh-fast", "dir": dir, "time": 0})).unwrap();
    assert_eq!(first["item"], second["item"], "the file is reused");
    assert_ne!(first["track"], second["track"], "never over another clip");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
}

#[test]
fn music_longer_than_the_video_stops_with_it_and_its_credit_is_listed() {
    let mut s = demo();
    let dir = dir("fit");
    std::fs::create_dir_all(&dir).unwrap();
    let video_end = s.active_sequence().unwrap().video_tracks.iter().map(filmcraft_project::Track::end).max().unwrap();
    let samples = vec![0.1f32; 8_000 * (video_end.seconds() as usize + 30)];
    let path = format!("{dir}/song.wav");
    std::fs::write(&path, filmcraft_export::write_wav(&samples, 1, 8_000, filmcraft_export::SampleFormat::Int16).unwrap()).unwrap();

    let whole = s.execute("sounds.addFile", json!({"path": path, "time": 0})).unwrap();
    assert!(clip(&s, &whole["clip"]).end() > video_end);
    assert!(crate::sound_library::credits(&s).is_empty());

    let fitted =
        s.execute("sounds.addFile", json!({"path": path, "time": 0, "fit": true, "credit": "Song by A (CC BY)", "source": "https://example.org/a"})).unwrap();
    let placed = clip(&s, &fitted["clip"]);
    assert_eq!(placed.end(), video_end);
    let fades = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| &t.transitions).filter(|t| t.from == Some(placed.id)).count();
    assert_eq!(fades, 1);
    assert_eq!(crate::sound_library::credits(&s), ["Song by A (CC BY)"]);
}

/// `length` is how long the music is, never where it goes.
#[test]
fn music_of_a_length_starts_at_the_playhead() {
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 2.0})).unwrap();
    let playhead = s.playhead();
    let added = s.execute("sounds.add", json!({"id": "morning-light", "length": 12, "dir": dir("length")})).unwrap();
    let placed = clip(&s, &added["clip"]);
    assert_eq!(placed.start, playhead);
    assert!((11.0..14.0).contains(&placed.duration.seconds()), "{:?}", placed.duration);
}
