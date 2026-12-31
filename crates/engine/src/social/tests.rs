use super::*;
use filmcraft_project::ClipId;

/// A 16:9 sequence with a full-frame clip on V1 and the same clip small in the top right corner on V2.
fn session() -> (Session, ItemId) {
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"name": "Trip", "width": 1920, "height": 1080, "fps": 25.0, "video": 2, "audio": 1})).unwrap();
    let trip = s.state.active_sequence.unwrap();
    s.execute("file.newColorMatte", json!({"color": "#ff0000", "width": 1920, "height": 1080})).unwrap();
    let matte = s.project.items.keys().max().copied().unwrap();
    for track in ["V1", "V2"] {
        s.execute("timeline.place", json!({"item": matte.0, "track": track, "seconds": 0.0})).unwrap();
    }
    let small = s.active_sequence().unwrap().video_tracks[1].items[0].id;
    s.edit_sequence("t", |q, _, _| {
        let motion = q.find_item_mut(small).unwrap().1.effect_mut("motion").unwrap();
        motion.param_mut("position").unwrap().value = ParamValue::Vec2(filmcraft_geom::Vec2::new(1440.0, 270.0));
        motion.param_mut("scale").unwrap().value = ParamValue::Float(30.0);
        Ok(())
    })
    .unwrap();
    (s, trip)
}

#[test]
fn a_platform_gets_its_own_copy() {
    let (mut s, trip) = session();
    s.execute("captions.newTrack", json!({})).unwrap();
    let before = s.project.sequence(trip).unwrap().clone();
    let r = s.execute("sequence.format.tiktok", json!({})).unwrap();
    assert_eq!((r["copied"].as_bool(), r["reframed"].as_u64()), (Some(true), Some(1)));
    assert_eq!(s.project.sequence(trip), Some(&before), "the original stays as it was");
    let id = s.state.active_sequence.unwrap();
    assert_eq!(s.project.item(id).unwrap().name, "Trip - TikTok");
    let q = s.project.sequence(id).unwrap();
    let (full, small) = (&q.video_tracks[0].items[0], &q.video_tracks[1].items[0]);
    assert!(fills_frame(&s.project, q, full) && full.effect("auto_reframe").is_some());
    // the small one stays small, in the top right corner
    assert!(!fills_frame(&s.project, q, small) && small.effect("auto_reframe").is_none());
    let at = small.effect("motion").unwrap().vec2_at("position", Tick::ZERO);
    assert!(at.x > 540.0 && at.x < 1080.0 && at.y < 960.0, "{at:?}");
    // captions clear of the app's own words
    assert!(q.caption_tracks[0].style.margin > platform("tiktok").unwrap().covered.unwrap()[3]);

    // from the copy to another shape: named after the original, still following its subject once
    s.execute("sequence.format.square", json!({})).unwrap();
    let id = s.state.active_sequence.unwrap();
    assert_eq!(s.project.item(id).unwrap().name, "Trip - Instagram 1:1");
    let full: ClipId = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    assert_eq!(s.active_sequence().unwrap().find_item(full).unwrap().1.effects.iter().filter(|e| e.effect == "auto_reframe").count(), 1);

    s.execute("edit.undo", json!({})).unwrap();
    assert!(!s.project.items.values().any(|i| i.name.contains("1:1")), "one undo step");
}

#[test]
fn an_empty_sequence_changes_shape_itself() {
    let mut s = Session::default();
    s.execute("sequence.format.reels", json!({})).unwrap();
    let id = s.state.active_sequence.unwrap();
    assert_eq!(current(&s), Some((id, (1080, 1920))));
    s.execute("sequence.format.youtube", json!({})).unwrap();
    assert_eq!(current(&s), Some((id, (1920, 1080))));
}
